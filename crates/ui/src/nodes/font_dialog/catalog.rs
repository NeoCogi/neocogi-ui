//! Metadata-only catalog and exact preview face locators.
use std::{collections::BTreeMap, io, sync::Arc};
#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use super::raster::MAX_FONT_SOURCE_BYTES;

/// A concrete source, independent of the installed UI atlas or a displayed name.
#[derive(Clone, Debug)]
pub(super) enum Source {
    /// Bytes owned by the dialog. Cloned selections share the same allocation.
    Bundled(Arc<[u8]>, u32),
    #[cfg(target_os = "linux")]
    Installed { path: Arc<PathBuf>, collection_index: u32 },
}

impl PartialEq for Source {
    /// Compare installed path/index or the identity of an explicitly registered fallback.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bundled(left, a), Self::Bundled(right, b)) => Arc::ptr_eq(left, right) && a == b,
            #[cfg(target_os = "linux")]
            (Self::Installed { path: left, collection_index: a }, Self::Installed { path: right, collection_index: b }) => left == right && a == b,
            #[cfg(target_os = "linux")]
            (Self::Bundled(..), Self::Installed { .. }) | (Self::Installed { .. }, Self::Bundled(..)) => false,
        }
    }
}

impl Source {
    /// Returns the already immutable bundled input without opening or hashing a file.
    pub(super) fn bundled_revision(&self) -> Option<FontRevision> {
        match self {
            Self::Bundled(bytes, index) => Some(FontRevision::Bundled(bytes.clone(), *index)),
            #[cfg(target_os = "linux")]
            Self::Installed { .. } => None,
        }
    }

    /// Captures only the chosen face. Installed bytes and digest describe the same bounded read.
    pub(super) fn snapshot(&self) -> io::Result<FontSnapshot> {
        match self {
            Self::Bundled(bytes, index) => Ok(FontSnapshot {
                bytes: bytes.clone(), index: *index,
                #[cfg(target_os = "linux")]
                digest: None,
            }),
            #[cfg(target_os = "linux")]
            Self::Installed { path, collection_index } => {
                use sha2::{Digest, Sha256};
                use std::io::Read;
                let mut bytes = Vec::new();
                let file = std::fs::File::open(path.as_path())?;
                let metadata = file.metadata()?;
                if !metadata.is_file() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "font source is not a regular file"));
                }
                if metadata.len() > MAX_FONT_SOURCE_BYTES as u64 {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "font source exceeds preview byte limit"));
                }
                file.take(MAX_FONT_SOURCE_BYTES as u64 + 1).read_to_end(&mut bytes)?;
                if bytes.len() > MAX_FONT_SOURCE_BYTES {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "font source exceeds preview byte limit"));
                }
                let digest = Sha256::digest(&bytes).into();
                Ok(FontSnapshot { bytes: bytes.into(), index: *collection_index, digest: Some(digest) })
            }
        }
    }
}

/// Exact encoded input shared between one preview and its accepted Writer operation.
#[derive(Clone)]
pub(super) struct FontSnapshot {
    /// One bundled allocation or one bounded read of an installed font.
    pub(super) bytes: Arc<[u8]>,
    /// Face within the encoded collection.
    pub(super) index: u32,
    /// Installed revision identity, computed from the encoded bytes rather than file metadata.
    #[cfg(target_os = "linux")]
    digest: Option<[u8; 32]>,
}

impl FontSnapshot {
    /// Identifies the raster input without retaining the contents of an installed file in the editor cache.
    pub(super) fn revision(&self) -> FontRevision {
        #[cfg(target_os = "linux")]
        if let Some(digest) = self.digest {
            return FontRevision::Installed(digest, self.index);
        }
        FontRevision::Bundled(self.bytes.clone(), self.index)
    }
}

/// An applied font key is reusable only for the exact revision and collection face.
pub(super) enum FontRevision {
    /// The immutable bundled allocation and its collection index.
    Bundled(Arc<[u8]>, u32),
    /// A content digest and collection index, with no retained file bytes.
    #[cfg(target_os = "linux")]
    Installed([u8; 32], u32),
}

impl PartialEq for FontRevision {
    /// Bundled allocations carry identity directly. Installed locations can be replaced in place.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bundled(left, a), Self::Bundled(right, b)) => Arc::ptr_eq(left, right) && a == b,
            #[cfg(target_os = "linux")]
            (Self::Installed(left, a), Self::Installed(right, b)) => left == right && a == b,
            #[cfg(target_os = "linux")]
            (Self::Bundled(..), Self::Installed(..)) | (Self::Installed(..), Self::Bundled(..)) => false,
        }
    }
}

/// Descriptive metadata for one exact, selectable face.
#[derive(Clone)]
pub(super) struct Face {
    /// Display and grouping name.
    pub(super) family: Arc<str>,
    /// Display name within the family.
    pub(super) style: Arc<str>,
    /// Exact bytes or installed file and face index.
    pub(super) source: Source,
}

/// The selectable faces under a family label and its cached search representation.
pub(super) struct Family {
    pub(super) name: Arc<str>,
    pub(super) search_name: String,
    pub(super) faces: Vec<Face>,
}

impl Family {
    /// Returns the list labels in face order.
    pub(super) fn styles(&self) -> Vec<Arc<str>> {
        self.faces.iter().map(|face| face.style.clone()).collect()
    }

    /// Chooses a regular face when present, otherwise the family's first admitted face.
    pub(super) fn default_style(&self) -> usize {
        self.faces.iter().position(|face| face.style.eq_ignore_ascii_case("regular")).unwrap_or(0)
    }
}

/// Groups ready metadata. Keep the packaged or first stable discovered face for a duplicate label.
pub(super) fn group(bundled: &[Face], discovered: Vec<Face>) -> Vec<Family> {
    let mut families = BTreeMap::<String, Family>::new();
    for face in bundled.iter().cloned().chain(discovered) {
        let search_name = face.family.to_lowercase();
        let family = families.entry(search_name.clone()).or_insert_with(|| Family {
            name: face.family.clone(),
            search_name,
            faces: Vec::new(),
        });
        if !family.faces.iter().any(|old| old.style.eq_ignore_ascii_case(&face.style)) {
            family.faces.push(face);
        }
    }
    families.into_values().collect()
}

/// Requests local outline faces that cover printable English keyboard characters.
#[cfg(target_os = "linux")]
pub(super) fn installed() -> Vec<Face> {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };
    const CATALOG_LIMIT: usize = 4 * 1024 * 1024;
    const FORMAT: &str = "%{family[0]}\x1f%{style[0]}\x1f%{index}\x1f%{outline}\x1f%{file}\x1e";
    let Ok(mut child) = Command::new("fc-list")
        .args(["--format", FORMAT, ":outline=true:charset=20-7e"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(CATALOG_LIMIT as u64 + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > CATALOG_LIMIT {
        let _ = child.kill();
        let _ = child.wait();
        return Vec::new();
    }
    if !child.wait().is_ok_and(|status| status.success()) {
        return Vec::new();
    }
    let mut readable = BTreeMap::new();
    let mut faces = parse_installed(&bytes);
    // Stat each collection once before offering its faces. The worker rechecks the limit open.
    faces.retain(|face| {
        let Source::Installed { path, .. } = &face.source else {
            unreachable!("only installed faces were parsed")
        };
        *readable
            .entry(path.clone())
            .or_insert_with(|| std::fs::metadata(path.as_path()).is_ok_and(|info| info.is_file() && info.len() <= MAX_FONT_SOURCE_BYTES as u64))
    });
    faces
}

/// Preserves native path bytes, accepts regular collection indices, and drops unsupported instances.
#[cfg(target_os = "linux")]
fn parse_installed(bytes: &[u8]) -> Vec<Face> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};
    let mut records = bytes
        .split(|&byte| byte == 0x1e)
        .filter_map(|record| {
            let mut columns = record.splitn(5, |&byte| byte == 0x1f);
            let name = |raw: &[u8]| {
                let text = std::str::from_utf8(raw).ok()?.trim();
                (!text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control)).then(|| Arc::<str>::from(text))
            };
            let family = name(columns.next()?)?;
            let style = name(columns.next()?)?;
            let collection_index = std::str::from_utf8(columns.next()?).ok()?.parse::<u16>().ok()?;
            if columns.next()? != b"True" {
                return None;
            }
            let path = Path::new(OsStr::from_bytes(columns.next()?));
            if !path.is_absolute()
                || !path
                    .extension()
                    .and_then(OsStr::to_str)
                    .is_some_and(|ext| ["ttf", "otf", "ttc", "otc"].iter().any(|kind| ext.eq_ignore_ascii_case(kind)))
            {
                return None;
            }
            Some(Face {
                family,
                style,
                source: Source::Installed {
                    path: Arc::new(path.to_owned()),
                    collection_index: u32::from(collection_index),
                },
            })
        })
        .take(8_192)
        .collect::<Vec<_>>();
    records.sort_by(|a, b| match (&a.source, &b.source) {
        (Source::Installed { path: a_path, collection_index: a_index }, Source::Installed { path: b_path, collection_index: b_index }) => {
            a_path.cmp(b_path).then(a_index.cmp(b_index)).then(a.style.cmp(&b.style))
        }
        _ => unreachable!("catalog parser only emits installed sources"),
    });
    records
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn keeps_collection_index_and_skips_named_variation_instances() {
        use super::{Source, parse_installed};
        let rows = parse_installed(b"Example\x1fRegular\x1f2\x1fTrue\x1f/fonts/example.ttc\x1eExample\x1fBold\x1f65538\x1fTrue\x1f/fonts/example.ttc\x1eBitmap\x1fRegular\x1f0\x1fFalse\x1f/fonts/bitmap.ttf\x1e");
        assert_eq!(rows.len(), 1);
        assert!(matches!(rows[0].source, Source::Installed { collection_index: 2, .. }));
    }
}
