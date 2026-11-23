//
// Copyright 2026-Present (c) Raja Lehtihet & Wael El Oraiby
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
// this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
// this list of conditions and the following disclaimer in the documentation
// and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
// may be used to endorse or promote products derived from this software without
// specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
// AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
// LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
// CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
// SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
// INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
// CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
// ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.

//! Versioned COM JSON theme decoding and compilation into portable appearance tables.

mod encoding;

use neocogi_com_sdk::{ComSerialize, ComDeserialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

mod live;
pub use live::ThemeCompiler;

use neocogi_com_sdk::{ComPtr, ComRef, ComStringExt, NcCopyFromBufferOffset, NcStatus};
#[cfg(feature = "builder")]
use neocogi_ui::gfx::{AssetLoaderObject, AssetPublisherObject};
use neocogi_ui_contracts::appearance::{AppearanceTables, rgba};
use neocogi_ui_contracts::gfx::abi::*;
use neocogi_ui_contracts::gfx::abi::Insets as SliceInsets;
#[cfg(feature = "builder")]
use neocogi_ui_contracts::gfx::AssetData;
use neocogi_ui_contracts::gfx::AssetTables;
use neocogi_ui_contracts::gfx::{ChromeState, ControlState, MenuState, PointerState, SurfaceState};

/// Explicit byte source for a theme's referenced fonts and images.
pub trait AssetSource {
    /// Reads one anchored asset path; implementations own their storage and I/O policy.
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>>;
}

/// Filesystem source with the same allocation bounds as atlas construction.
pub struct FileAssets;

impl AssetSource for FileAssets {
    /// Reads a bounded file without exposing a hidden capture or callback.
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        read_asset_file(path)
    }
}

/// Reads one complete external theme resource without pulling the GFX builder into Skin.
fn read_asset_file(path: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_ASSET_PIXELS_BYTES as u64 {
        return Err(io::Error::other(format!("{} exceeds 64 MiB", path.display())));
    }
    let mut bytes = Vec::new();
    file.take(MAX_ASSET_PIXELS_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_ASSET_PIXELS_BYTES {
        return Err(io::Error::other(format!("{} exceeds 64 MiB", path.display())));
    }
    Ok(bytes)
}

/// Theme-file schema version understood by this crate release.
pub const THEME_SCHEMA_VERSION: u32 = 3;

/// Theme source shares the existing 64 MiB asset-input ceiling; syntax budgets remain independent.
fn theme_text_limits() -> crate::json::Limits {
    crate::json::Limits {
        bytes: MAX_ASSET_PIXELS_BYTES,
        ..crate::json::limits()
    }
}

/// Named, fully resolved resource tables produced by a theme definition.
#[cfg(feature = "builder")]
#[derive(Clone)]
pub struct LoadedTheme {
    /// Human-readable name supplied by the COM JSON definition.
    name: String,
    /// Validated pixels, resource metadata and appearance tables ready for publication.
    data: AssetData,
}

#[cfg(feature = "builder")]
impl LoadedTheme {
    /// Borrows the authored selection label without retaining the source document.
    pub fn name(&self) -> &str {
        // The parser has already rejected empty labels.
        &self.name
    }

    /// Borrows the complete resource revision for build-time export.
    pub fn data(&self) -> &AssetData {
        // Pixels and appearances stay paired throughout export and publication.
        &self.data
    }

    /// Transfers the compiled storage to ordinary bundle publication.
    pub fn into_data(self) -> AssetData {
        // Moving the data avoids another copy of the packed atlas.
        self.data
    }
}

/// Concrete failure produced while reading, decoding, validating, or compiling a theme.
#[derive(Debug)]
pub enum ThemeLoadError {
    /// The COM JSON definition file could not be read.
    DefinitionRead {
        /// Exact path requested by the caller.
        path: PathBuf,
        /// Concrete filesystem failure.
        source: io::Error,
    },
    /// The definition is not valid COM JSON for the strict schema.
    DefinitionSyntax {
        /// Exact COM JSON path whose bytes were parsed.
        path: PathBuf,
        /// Owned COM provider diagnostic.
        source: crate::json::Error,
    },
    /// Authoring data could not be encoded as a COM JSON document.
    DefinitionWrite(crate::json::Error),
    /// A programmatic edit introduced a value outside the closed authoring domain.
    InvalidValue {
        /// Concrete document field or category containing the rejected value.
        location: &'static str,
        /// Human-readable explanation suitable for an inspector diagnostic.
        message: String,
    },
    /// The document targets a different schema version.
    UnsupportedSchema {
        /// Current COM JSON schema emitted and accepted by this crate.
        expected: u32,
        /// Version declared by the document.
        actual: u32,
    },
    /// The document's display name is empty or whitespace-only.
    EmptyName,
    /// Destination or source slice insets contain a negative component.
    InvalidInsets {
        /// Semantic appearance key containing the invalid value.
        appearance: String,
        /// Schema field that supplied the invalid value.
        field: &'static str,
        /// Complete rejected inset value.
        insets: SliceInsets,
    },
    /// One resolved font or image resource could not be read from the selected source.
    ResourceRead {
        /// Exact anchored path requested from the source.
        path: PathBuf,
        /// Concrete source failure retained for programmatic inspection.
        source: io::Error,
    },
    /// The explicitly supplied GFX capability rejected one construction operation.
    GfxBuild {
        /// Stable operation category without exposing a GFX implementation type.
        operation: &'static str,
        /// Optional authored resource involved in the rejected operation.
        asset: Option<PathBuf>,
        /// Exact status returned across the typed plugin boundary.
        status: NcStatus,
        /// Owned diagnostic snapshot supplied by the responsible GFX object, when available.
        diagnostic: Option<String>,
    },
}

impl fmt::Display for ThemeLoadError {
    /// Formats each failure with the relevant document, appearance, or nested asset diagnostic.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keep classifications visible in text while retaining structured sources for callers.
        match self {
            Self::DefinitionRead { path, source } => write!(formatter, "failed to read theme definition {}: {source}", path.display()),
            Self::DefinitionSyntax { path, source } => write!(formatter, "invalid theme definition {}: {source}", path.display()),
            Self::UnsupportedSchema { expected, actual } => {
                write!(formatter, "unsupported theme schema {actual}; expected {expected}")
            }
            Self::DefinitionWrite(source) => write!(formatter, "failed to serialize theme: {source}"),
            Self::InvalidValue { location, message } => write!(formatter, "invalid {location}: {message}"),
            Self::EmptyName => formatter.write_str("theme name must not be empty"),
            Self::InvalidInsets { appearance, field, insets } => write!(
                formatter,
                "invalid {field} for appearance `{appearance}`: left={}, top={}, right={}, bottom={}",
                insets.left, insets.top, insets.right, insets.bottom
            ),
            Self::ResourceRead { path, source } => write!(formatter, "failed to read theme resource {}: {source}", path.display()),
            Self::GfxBuild { operation, asset, status, diagnostic } => {
                write!(formatter, "GFX {operation}")?;
                if let Some(path) = asset {
                    write!(formatter, " for {}", path.display())?;
                }
                write!(formatter, " failed while building the theme: {status}")?;
                if let Some(detail) = diagnostic {
                    write!(formatter, ": {detail}")?;
                }
                Ok(())
            }
        }
    }
}

impl Error for ThemeLoadError {
    /// Exposes concrete I/O, COM JSON, image, or texture causes without erasing theme classifications.
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        // Schema and inset errors are fully represented by their own fields and have no lower cause.
        match self {
            Self::DefinitionRead { source, .. } => Some(source),
            Self::DefinitionSyntax { source, .. } | Self::DefinitionWrite(source) => Some(source),
            Self::ResourceRead { source, .. } => Some(source),
            Self::UnsupportedSchema { .. } | Self::EmptyName | Self::InvalidInsets { .. } | Self::GfxBuild { .. } | Self::InvalidValue { .. } => None,
        }
    }
}

/// Owned authoring snapshot whose intrinsic values passed preflight before asset work.
struct CheckedTheme(ThemeDocument);

/// One parsed theme converted into the only executable construction plan.
///
/// Schema validation and path anchoring are complete before this value exists. The recipe keeps
/// Skin-owned appearance policy beside a typed resource plan, while the executor delegates all
/// decoding, rasterization, packing, validation, and publication to supplied GFX capabilities.
struct ThemeRecipe {
    /// Human-readable selector label copied into offline build output.
    name: String,
    /// Optional atlas derivation expressed without a native builder implementation type.
    resources: ResourceRecipe,
    /// Scalar geometry, caption policy, and flat appearance fallbacks.
    skin: ThemeSkinDocument,
    /// Sparse authored appearance overrides whose image paths are already anchored.
    appearances: AppearanceCatalogDocument,
}

/// Closed resource-construction alternatives for one theme.
#[derive(Clone, Debug, PartialEq)]
enum ResourceRecipe {
    /// A resource-free theme applies appearance policy directly to the supplied base bundle.
    ReuseBase,
    /// Fonts or images require exactly one derived GFX construction session.
    Derive(DerivedResourceRecipe),
}

/// Complete inputs for one derived GFX atlas transaction.
#[derive(Clone, Debug, PartialEq)]
struct DerivedResourceRecipe {
    /// Requested output dimensions after falling back to the base bundle when fonts omit sizing.
    size: Size,
    /// Explicit all-or-nothing semantic replacement policy passed unchanged to GFX.
    options: AssetDeriveOptions,
    /// Semantic fonts in stable NCIDL role order.
    fonts: Vec<FontResourceRecipe>,
    /// Semantic icons followed by deduplicated private appearance images.
    images: Vec<ImageResourceRecipe>,
}

/// One semantic font insertion owned by the resolved recipe.
#[derive(Clone, Debug, PartialEq)]
struct FontResourceRecipe {
    /// Canonical NCIDL role name used as the atlas resource key.
    name: &'static str,
    /// Anchored source path read only when the recipe executes.
    path: PathBuf,
    /// Positive raster size passed to the GFX construction capability.
    pixels: u32,
}

/// One image insertion and its Skin-side placement purpose.
#[derive(Clone, Debug, PartialEq)]
struct ImageResourceRecipe {
    /// Anchored source path read only when the recipe executes.
    path: PathBuf,
    /// Whether the returned placement participates in appearance compilation.
    purpose: ImagePurpose,
}

/// Typed disposition of the placement returned for one image insertion.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ImagePurpose {
    /// Semantic icons are resolved later by their canonical resource names.
    Semantic(IconRole),
    /// Appearance images must retain their placement under this exact anchored path.
    Appearance,
}

/// GFX-owned atlas revision and the placement returned for each authored appearance image.
struct BuiltResources {
    /// Immutable resource revision constructed and validated by the selected GFX plugin.
    bundle: ComPtr<IAssetBundleAbi>,
    /// Fully resolved image paths mapped to bundle-local slots.
    images: BTreeMap<PathBuf, u32>,
}

/// One completely published theme before an entrypoint chooses its return representation.
struct PublishedTheme {
    /// Human-readable name independent of resource construction and transport.
    name: String,
    /// Immutable bundle produced through the shared GFX execution path.
    bundle: ComPtr<IAssetBundleAbi>,
}

impl PublishedTheme {
    /// Separates author-facing metadata from the portable bundle at the entrypoint boundary.
    fn into_parts(self) -> (String, ComPtr<IAssetBundleAbi>) {
        // Offline export retains both values, while the runtime contract intentionally publishes
        // only the bundle and drops the COM JSON selector label.
        (self.name, self.bundle)
    }
}

/// Fully resolved appearance policy awaiting either offline installation or GFX publication.
///
/// This private value is deliberately resource-free: COM JSON interpretation ends here, while GFX
/// remains responsible for pairing these records with pixels and publishing an immutable bundle.
struct CompiledTheme {
    /// Complete scalar geometry selected by the theme.
    metrics: AssetMetrics,
    /// Complete caption and backdrop policy selected by the theme.
    chrome: AssetChrome,
    /// Complete fixed role/state tables with all sparse overrides resolved.
    appearance: AppearanceTables,
}

impl CompiledTheme {
    /// Transfers complete appearance records to GFX for validation and immutable publication.
    fn publish(self, publisher: ComRef<'_, AssetPublisherAbi>, base: ComRef<'_, IAssetBundleAbi>) -> Result<ComPtr<IAssetBundleAbi>, ThemeLoadError> {
        let Self { metrics, chrome, appearance } = self;
        let diagnostics = publisher.try_add_ref().and_then(|owner| owner.query::<IGfxDiagnosticsAbi>()).ok();
        publisher
            .revise_appearance(
                base,
                AssetAppearanceRevision { metrics, chrome },
                NcCopyFromBufferOffset::new(0, &appearance.surfaces),
                NcCopyFromBufferOffset::new(0, &appearance.controls),
                NcCopyFromBufferOffset::new(0, &appearance.menus),
                NcCopyFromBufferOffset::new(0, &appearance.window_chrome),
            )
            .map_err(|status| gfx_failure("appearance revision publication", None, status, diagnostics.as_ref()))
    }
}

/// Editable syntax tree and compiler input for one self-contained COM JSON theme file.
///
/// The document deliberately has no parent link or overlay semantics. Optional fields mean
/// "retain the built-in fallback" rather than "search another document," so every authored value
/// has one source directory and one unambiguous effect.
///
/// Clones share immutable skin, appearance, font and icon sections. Candidate edits
/// use the explicit `*_mut` methods to copy only a changed section; published
/// versions can therefore remain behind `Arc<ThemeDocument>` without locks.
/// This is Rust authoring storage, never COM layout. COM serialization saves the
/// section values; no reference counts or sharing identities are persisted.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeDocument {
    /// Current schema version; parsing rejects other source schemas before editing.
    schema_version: u32,
    /// Human-readable selector label for the loaded theme.
    pub name: String,
    /// Optional complete semantic font recipe replacing the base atlas's semantic fonts.
    pub fonts: Option<Arc<FontCatalogDocument>>,
    /// Optional complete semantic icon recipe replacing the base atlas's semantic icons.
    pub icons: Option<Arc<IconCatalogDocument>>,
    /// Sparse scalar and flat-color overrides applied to the built-in skin.
    pub skin: Arc<ThemeSkinDocument>,
    /// Sparse appearance overrides applied after flat fallback construction.
    pub appearances: Arc<AppearanceCatalogDocument>,
}

/// Strict categorized appearance syntax for one source document.
///
/// Each COM map key is deserialized directly into its family's concrete role enum. The loader
/// therefore never receives an unvalidated role string and cannot acquire knowledge of the widget
/// or manager implementation that eventually consumes the visual.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppearanceCatalogDocument {
    /// Structural surface appearances keyed by their category-local names.
    pub surface: BTreeMap<SurfaceRole, SurfaceAppearanceDocument>,
    /// Interactive control appearances keyed by their category-local names.
    pub control: BTreeMap<ControlRole, ControlAppearanceDocument>,
    /// Compact menu appearances keyed by their category-local names.
    pub menu: BTreeMap<MenuRole, MenuAppearanceDocument>,
    /// Manager-owned window chrome appearances keyed by their category-local names.
    pub chrome: BTreeMap<ChromeRole, ChromeAppearanceDocument>,
}

/// Defines the COM JSON spelling owned by this asset format for one IDL role enum.
macro_rules! document_role {
    ($name:ty) => {
        impl crate::authoring::role_keys::DocumentKey for $name {
            const NAMES: &'static [&'static str] = &<$name>::NAMES;

            /// Uses the generated name vocabulary for serialization as well as parsing.
            fn name(&self) -> Option<&'static str> {
                // Generated canonical spellings are the only accepted document map keys.
                self.canonical_name()
            }

            /// Converts the decoder's checked name index without accepting raw integers.
            fn from_index(index: u32) -> Option<Self> {
                // The IDL generator has proved that `ALL` is contiguous and aligned with `NAMES`.
                usize::try_from(index).ok().and_then(|index| <$name>::ALL.get(index).copied())
            }
        }
    };
}

document_role!(SurfaceRole);
document_role!(ControlRole);
document_role!(MenuRole);
document_role!(ChromeRole);

impl AppearanceCatalogDocument {
    /// Resolves every authored image path relative to its declaring source document.
    fn resolve_paths(&mut self, directory: &Path) {
        // Each family keeps its concrete document shape; explicit loops avoid a typeless common
        // appearance object whose state fields would admit invalid combinations.
        for appearance in self.surface.values_mut() {
            appearance.resolve_paths(directory);
        }
        for appearance in self.control.values_mut() {
            appearance.resolve_paths(directory);
        }
        for appearance in self.menu.values_mut() {
            appearance.resolve_paths(directory);
        }
        for appearance in self.chrome.values_mut() {
            appearance.resolve_paths(directory);
        }
    }

    /// Returns every anchored image path once in deterministic private-resource order.
    fn image_paths(&self) -> BTreeSet<PathBuf> {
        // Image patch variants retain independent slicing and tint metadata, while one path set is
        // sufficient for immutable pixel packing. BTreeSet stabilizes generated resource names.
        let mut paths = BTreeSet::new();
        for appearance in self.surface.values() {
            for (_, visual) in appearance.states() {
                collect_image_path(visual, &mut paths);
            }
        }
        for appearance in self.control.values() {
            for (_, visual) in appearance.states() {
                collect_image_path(visual, &mut paths);
            }
        }
        for appearance in self.menu.values() {
            for (_, visual) in appearance.states() {
                collect_image_path(visual, &mut paths);
            }
        }
        for appearance in self.chrome.values() {
            for (_, visual) in appearance.states() {
                collect_image_path(visual, &mut paths);
            }
        }
        paths
    }
}

impl ThemeDocument {
    /// Mutates the small skin section on this candidate, copying it only when shared.
    /// Other document versions retain their original palette, metrics and chrome.
    pub fn skin_mut(&mut self) -> &mut ThemeSkinDocument {
        Arc::make_mut(&mut self.skin)
    }

    /// Mutates appearance overrides without copying unchanged skin or resource recipes.
    /// Sharing is section-granular: editing a role copies this catalog when shared.
    pub fn appearances_mut(&mut self) -> &mut AppearanceCatalogDocument {
        Arc::make_mut(&mut self.appearances)
    }

    /// Borrows an existing font recipe exclusively, preserving authored absence.
    pub fn fonts_mut(&mut self) -> Option<&mut FontCatalogDocument> {
        self.fonts.as_mut().map(Arc::make_mut)
    }

    /// Borrows an existing icon recipe exclusively, preserving authored absence.
    pub fn icons_mut(&mut self) -> Option<&mut IconCatalogDocument> {
        self.icons.as_mut().map(Arc::make_mut)
    }

    /// Starts an editable theme with the built-in geometry, palette, and resource fallbacks.
    pub fn new(name: impl Into<String>) -> Self {
        // Resource catalogs remain absent until the author explicitly replaces them.
        Self {
            schema_version: THEME_SCHEMA_VERSION,
            name: name.into(),
            fonts: None,
            icons: None,
            skin: Arc::default(),
            appearances: Arc::default(),
        }
    }

    /// Visits every authored external resource reference, preserving optional record absence.
    /// Project Save As and browser transport use this concrete schema traversal rather than
    /// reconstructing paths from compiled atlas slots or maintaining another schema copy.
    pub fn visit_resource_paths_mut(&mut self, mut visit: impl FnMut(&mut PathBuf)) {
        if let Some(fonts) = self.fonts_mut() {
            for font in [&mut fonts.body, &mut fonts.small, &mut fonts.title, &mut fonts.heading, &mut fonts.mono]
                .into_iter()
                .chain(&mut fonts.document_title)
            {
                visit(&mut font.path);
            }
        }
        if let Some(icons) = self.icons_mut() {
            for icon in [
                &mut icons.close,
                &mut icons.expand,
                &mut icons.collapse,
                &mut icons.check,
                &mut icons.expand_down,
                &mut icons.open_folder,
                &mut icons.closed_folder,
                &mut icons.file,
            ] {
                visit(&mut icon.path);
            }
        }
        let appearances = self.appearances_mut();
        // All state slots stay optional. This walk never creates a role or a visual.
        let surfaces = appearances.surface.values_mut().flat_map(|role| [&mut role.normal, &mut role.disabled]);
        let controls = appearances.control.values_mut().flat_map(|role| {
            [
                &mut role.disabled,
                &mut role.enabled.normal,
                &mut role.enabled.hovered,
                &mut role.enabled.pressed,
                &mut role.focused.normal,
                &mut role.focused.hovered,
                &mut role.focused.pressed,
            ]
        });
        let menus = appearances.menu.values_mut().flat_map(|role| {
            [
                &mut role.normal,
                &mut role.hovered,
                &mut role.pressed,
                &mut role.focused,
                &mut role.open,
                &mut role.disabled,
            ]
        });
        let chrome = appearances
            .chrome
            .values_mut()
            .flat_map(|role| [&mut role.base, &mut role.active, &mut role.disabled]);
        for visual in surfaces.chain(controls).chain(menus).chain(chrome).filter_map(Option::as_mut) {
            if let Some(PatchDocument::Image { path, .. }) = &mut visual.patch {
                visit(path);
            }
        }
    }

    /// Parses a document without rewriting its authored resource paths.
    pub fn from_bytes(formats: &neocogi_ui_contracts::serialization::Formats, path: &Path, bytes: &[u8]) -> Result<Self, ThemeLoadError> {
        // The current COM JSON schema is the only accepted source format.
        // Semantic validation precedes any external resource lookup.
        let document: Self = crate::json::from_slice_with_limits(formats, bytes, theme_text_limits())
            .map_err(|source| ThemeLoadError::DefinitionSyntax { path: path.to_path_buf(), source })?;
        document.validate_header()?;
        Ok(document)
    }

    /// Writes the current schema while retaining relative paths and optional overrides.
    pub fn to_bytes(&self, formats: &neocogi_ui_contracts::serialization::Formats) -> Result<Vec<u8>, ThemeLoadError> {
        // Compilation is the caller's validation boundary for resource-dependent
        // fields; serialization itself never reads files or constructs an atlas.
        self.validate_header()?;
        crate::json::to_vec_with_limits(formats, self, theme_text_limits()).map_err(ThemeLoadError::DefinitionWrite)
    }

    /// Compiles a snapshot through the supplied services, leaving authoring data unchanged.
    pub fn compile(
        &self,
        path: &Path,
        base: ComRef<'_, IAssetBundleAbi>,
        loader: ComRef<'_, AssetLoaderAbi>,
        publisher: ComRef<'_, AssetPublisherAbi>,
        source: &mut impl AssetSource,
    ) -> Result<ComPtr<IAssetBundleAbi>, ThemeLoadError> {
        // Only this disposable execution snapshot contains anchored paths.
        let mut resolved = self.clone();
        resolved.resolve_paths(path.parent().unwrap_or_else(|| Path::new(".")));
        let (_, bundle) = execute_definition(resolved.preflight()?, base, loader, publisher, source)?.into_parts();
        Ok(bundle)
    }

    /// Reads, validates, and anchors every asset in one COM JSON theme definition.
    fn read(formats: &neocogi_ui_contracts::serialization::Formats, path: &Path) -> Result<Self, ThemeLoadError> {
        // The file path is retained verbatim in diagnostics. Its lexical parent is sufficient to
        // anchor assets because one document is now their only possible owner.
        let bytes = read_asset_file(path).map_err(|source| ThemeLoadError::DefinitionRead { path: path.to_path_buf(), source })?;
        Self::read_bytes(formats, path, bytes.as_slice())
    }

    /// Parses one definition supplied by an embedding host and anchors its assets to `path`.
    fn read_bytes(formats: &neocogi_ui_contracts::serialization::Formats, path: &Path, bytes: &[u8]) -> Result<Self, ThemeLoadError> {
        let mut definition = Self::from_bytes(formats, path, bytes)?;

        let directory = path.parent().unwrap_or_else(|| Path::new("."));
        definition.resolve_paths(directory);
        Ok(definition)
    }

    /// Validates the root fields that require semantic checks beyond COM JSON deserialization.
    fn validate_header(&self) -> Result<(), ThemeLoadError> {
        // Keep schema and name validation next to decoding while giving filesystem and unit-test
        // entry points one identical contract.
        if self.schema_version != THEME_SCHEMA_VERSION {
            return Err(ThemeLoadError::UnsupportedSchema {
                expected: THEME_SCHEMA_VERSION,
                actual: self.schema_version,
            });
        }
        if self.name.trim().is_empty() {
            return Err(ThemeLoadError::EmptyName);
        }
        // Generated numeric codecs preserve unknown raw ABI values. Authored
        // metrics retain their closed domain before serialization or resource I/O.
        for (location, valid) in [
            ("skin.metrics.scrollbar_mode", self.skin.metrics.scrollbar_mode.canonical_name().is_some()),
            (
                "skin.metrics.window_scroll_layout",
                self.skin.metrics.window_scroll_layout.canonical_name().is_some(),
            ),
        ] {
            if !valid {
                return Err(ThemeLoadError::InvalidValue {
                    location,
                    message: "unknown layout selection".to_owned(),
                });
            }
        }
        // Public fields support ordinary mutable editing, so validate raw ABI
        // role values before the compiler uses them to index dense tables.
        for (location, valid) in [
            (
                "appearances.surface",
                self.appearances.surface.keys().all(|role| role.canonical_name().is_some()),
            ),
            (
                "appearances.control",
                self.appearances.control.keys().all(|role| role.canonical_name().is_some()),
            ),
            ("appearances.menu", self.appearances.menu.keys().all(|role| role.canonical_name().is_some())),
            ("appearances.chrome", self.appearances.chrome.keys().all(|role| role.canonical_name().is_some())),
        ] {
            if !valid {
                return Err(ThemeLoadError::InvalidValue {
                    location,
                    message: "unknown appearance role".to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Resolves every relative asset path against this document's directory exactly once.
    fn resolve_paths(&mut self, directory: &Path) {
        // Fonts, semantic icons, and appearance images share one source owner. No later compilation
        // stage needs to retain the definition filename or reinterpret a path.
        if let Some(fonts) = self.fonts_mut() {
            fonts.resolve_paths(directory);
        }
        if let Some(icons) = self.icons_mut() {
            icons.resolve_paths(directory);
        }
        self.appearances_mut().resolve_paths(directory);
    }

    /// Strictly parses one standalone source string for schema-focused unit tests.
    #[cfg(all(test, feature = "test-support", feature = "builder"))]
    fn parse_for_test(source: &str) -> Result<Self, ThemeLoadError> {
        // A synthetic relative path keeps schema diagnostics and asset anchoring deterministic.
        let path = Path::new("theme.json");
        let mut definition: Self = crate::json::from_slice_with_limits(&crate::test_formats(), source.as_bytes(), theme_text_limits())
            .map_err(|source| ThemeLoadError::DefinitionSyntax { path: path.to_path_buf(), source })?;
        definition.validate_header()?;
        definition.resolve_paths(Path::new("."));
        Ok(definition)
    }

    /// Checks all authored geometry before resolving atlas resources or preparing a provider.
    fn preflight(self) -> Result<CheckedTheme, ThemeLoadError> {
        self.validate_header()?;
        let metrics = self.skin.metrics;
        validate_non_negative("generic_frame", "skin.fallback_frame_insets", self.skin.fallback_frame_insets)?;
        validate_non_negative("window_content", "skin.metrics.window_content_insets", metrics.window_content_insets)?;
        validate_non_negative("window_frame", "skin.metrics.window_border", metrics.window_border)?;
        validate_non_negative("combo", "skin.metrics.combo_padding", metrics.combo_padding)?;
        validate_non_negative("choice_item", "skin.metrics.combo_row_padding", metrics.combo_row_padding)?;
        for (location, value) in [
            ("skin.metrics.combo_indicator_width", metrics.combo_indicator_width),
            ("skin.metrics.combo_indicator_spacing", metrics.combo_indicator_spacing),
        ] {
            if value < 0 {
                return Err(ThemeLoadError::InvalidValue { location, message: "must be zero or positive".to_owned() });
            }
        }
        if metrics.resize_grip_frame_overlap < 0
            || metrics.resize_grip_frame_overlap > metrics.window_border.right
            || metrics.resize_grip_frame_overlap > metrics.window_border.bottom
        {
            return Err(ThemeLoadError::InvalidValue {
                location: "skin.metrics.resize_grip_frame_overlap",
                message: "must be between zero and both right and bottom window border widths".to_owned(),
            });
        }
        metrics.validate().map_err(|_| ThemeLoadError::InvalidValue {
            location: "skin.metrics",
            message: "layout dimensions must be nonnegative".to_owned(),
        })?;
        self.skin.window_chrome.compile().validate().map_err(|_| ThemeLoadError::InvalidValue {
            location: "skin.window_chrome",
            message: "caption dimensions and backdrop padding must be nonnegative".to_owned(),
        })?;
        if let Some(fonts) = &self.fonts {
            fonts.validate_geometry()?;
        }
        for (role, document) in &self.appearances.surface {
            validate_visual_geometry(&format!("surface.{role:?}"), document.insets, document.states())?;
        }
        for (role, document) in &self.appearances.control {
            validate_visual_geometry(&format!("control.{role:?}"), document.insets, document.states())?;
        }
        for (role, document) in &self.appearances.menu {
            validate_visual_geometry(&format!("menu.{role:?}"), document.insets, document.states())?;
        }
        for (role, document) in &self.appearances.chrome {
            validate_visual_geometry(&format!("chrome.{role:?}"), document.insets, document.states())?;
        }
        Ok(CheckedTheme(self))
    }
}

impl CheckedTheme {
    /// Consumes validated syntax into the sole typed construction recipe.
    fn into_recipe(self, base: ComRef<'_, IAssetBundleAbi>) -> Result<ThemeRecipe, ThemeLoadError> {
        let ThemeDocument {
            schema_version: _,
            name,
            fonts,
            icons,
            skin,
            appearances,
        } = self.0;
        let image_paths = appearances.image_paths();
        let resources = ResourceRecipe::resolve(base, fonts.map(Arc::unwrap_or_clone), icons.map(Arc::unwrap_or_clone), image_paths)?;
        let skin = Arc::unwrap_or_clone(skin);
        let appearances = Arc::unwrap_or_clone(appearances);
        Ok(ThemeRecipe { name, resources, skin, appearances })
    }
}

impl ThemeRecipe {
    /// Resolves flat fallbacks and binds image patches to placements assigned by GFX.
    fn compile(skin: &ThemeSkinDocument, appearances: &AppearanceCatalogDocument, images: &BTreeMap<PathBuf, u32>) -> CompiledTheme {
        let metrics = skin.metrics;
        let chrome = skin.window_chrome.compile();
        let frame_insets = skin.fallback_frame_insets;
        let mut appearance = AppearanceTables::flat(frame_insets, &skin.palette);
        for (role, document) in &appearances.surface {
            // Shared role/state enums determine the wire-table order. Every authored override
            // replaces one concrete record without an intermediate runtime object.
            let role_index = role.raw() as usize;
            let destination_insets = document.insets.unwrap_or(appearance.surfaces[role_index].normal.insets);
            for (state, authored) in document.states() {
                let fallback = surface_visual(&appearance.surfaces[role_index], state);
                let visual = compile_visual(images, destination_insets, authored, fallback);
                *surface_visual_mut(&mut appearance.surfaces[role_index], state) = visual;
            }
        }
        for (role, document) in &appearances.control {
            let role_index = role.raw() as usize;
            let destination_insets = document.insets.unwrap_or(appearance.controls[role_index].enabled.normal.insets);
            for (state, authored) in document.states() {
                let fallback = control_visual(&appearance.controls[role_index], state);
                let visual = compile_visual(images, destination_insets, authored, fallback);
                *control_visual_mut(&mut appearance.controls[role_index], state) = visual;
            }
        }
        // Themes without a dedicated scrollbar-arrow role retain their authored command-button
        // face and states. An explicit arrow role can then vary independently by theme.
        if !appearances.control.contains_key(&ControlRole::ScrollbarArrow) {
            appearance.controls[ControlRole::ScrollbarArrow.raw() as usize] = appearance.controls[ControlRole::Button.raw() as usize];
        }
        // Existing themes keep the command-button face until they author a combo-specific part.
        if !appearances.control.contains_key(&ControlRole::ComboIndicator) {
            appearance.controls[ControlRole::ComboIndicator.raw() as usize] = appearance.controls[ControlRole::Button.raw() as usize];
        }
        for (role, document) in &appearances.menu {
            let role_index = role.raw() as usize;
            let destination_insets = document.insets.unwrap_or(appearance.menus[role_index].normal.insets);
            for (state, authored) in document.states() {
                let fallback = menu_visual(&appearance.menus[role_index], state);
                let visual = compile_visual(images, destination_insets, authored, fallback);
                *menu_visual_mut(&mut appearance.menus[role_index], state) = visual;
            }
        }
        for (role, document) in &appearances.chrome {
            let role_index = role.raw() as usize;
            let destination_insets = document.insets.unwrap_or(appearance.window_chrome[role_index].base.insets);
            for (state, authored) in document.states() {
                let fallback = chrome_visual(&appearance.window_chrome[role_index], state);
                let visual = compile_visual(images, destination_insets, authored, fallback);
                *chrome_visual_mut(&mut appearance.window_chrome[role_index], state) = visual;
            }
        }

        CompiledTheme { metrics, chrome, appearance }
    }

    /// Executes resources and appearance publication through one supplied GFX service pair.
    fn execute(
        self,
        base: ComRef<'_, IAssetBundleAbi>,
        loader: ComRef<'_, AssetLoaderAbi>,
        publisher: ComRef<'_, AssetPublisherAbi>,
        source: &mut impl AssetSource,
    ) -> Result<PublishedTheme, ThemeLoadError> {
        // Resource placement must precede appearance compilation because generated image patches
        // contain the exact bundle-local slots returned by this construction transaction.
        let Self { name, resources, skin, appearances } = self;
        let resources = resources.execute(base, loader, source)?;
        let compiled = Self::compile(&skin, &appearances, &resources.images);
        let bundle = compiled.publish(publisher, resources.bundle.as_com_ref())?;
        Ok(PublishedTheme { name, bundle })
    }
}

impl ResourceRecipe {
    /// Resolves schema-owned resource declarations into one closed construction alternative.
    fn resolve(
        base: ComRef<'_, IAssetBundleAbi>,
        fonts: Option<FontCatalogDocument>,
        icons: Option<IconCatalogDocument>,
        appearance_paths: BTreeSet<PathBuf>,
    ) -> Result<Self, ThemeLoadError> {
        match (fonts, icons, appearance_paths.is_empty()) {
            (None, None, true) => Ok(Self::ReuseBase),
            (fonts, icons, _) => {
                // A font catalog explicitly owns output dimensions. Image-only derivation retains
                // the base dimensions without interpreting any concrete bundle representation.
                let size = match &fonts {
                    Some(fonts) => Size {
                        width: fonts.texture_width,
                        height: fonts.texture_height,
                    },
                    None => base.info().map_err(|status| gfx_failure("base bundle metadata", None, status, None))?.size,
                };
                let replace_semantic_fonts = fonts.is_some();
                let replace_semantic_icons = icons.is_some();
                let fonts = match fonts {
                    Some(mut fonts) => {
                        if fonts.document_title.is_none() {
                            // Older recipes must keep this catalog name if the application already supplied it.
                            let tables = AssetTables::read(base).map_err(|status| gfx_failure("base font catalog", None, status, None))?;
                            let title_name = font_role_name(FontRole::DocumentTitle);
                            if tables.fonts.iter().any(|font| tables.name(font.name) == Ok(title_name)) {
                                fonts.document_title = Some(fonts.heading.clone());
                            }
                        }
                        fonts.into_entries().map(|(role, font)| FontResourceRecipe {
                            name: font_role_name(role),
                            path: font.path,
                            pixels: font.size,
                        }).collect()
                    }
                    None => Vec::new(),
                };
                let mut images = match icons {
                    Some(icons) => Vec::from(icons.into_entries().map(|(role, icon)| ImageResourceRecipe {
                        path: icon.path,
                        purpose: ImagePurpose::Semantic(role),
                    })),
                    None => Vec::new(),
                };
                images.reserve(appearance_paths.len());
                for path in appearance_paths {
                    images.push(ImageResourceRecipe { path, purpose: ImagePurpose::Appearance });
                }
                Ok(Self::Derive(DerivedResourceRecipe {
                    size,
                    options: AssetDeriveOptions {
                        replace_semantic_fonts,
                        replace_semantic_icons,
                    },
                    fonts,
                    images,
                }))
            }
        }
    }

    /// Runs the selected resource alternative without exposing GFX drafts to appearance policy.
    fn execute(
        self,
        base: ComRef<'_, IAssetBundleAbi>,
        loader: ComRef<'_, AssetLoaderAbi>,
        source: &mut impl AssetSource,
    ) -> Result<BuiltResources, ThemeLoadError> {
        match self {
            Self::ReuseBase => Ok(BuiltResources {
                bundle: base.try_add_ref().map_err(|status| gfx_failure("base bundle retention", None, status, None))?,
                images: BTreeMap::new(),
            }),
            Self::Derive(recipe) => recipe.execute(base, loader, source),
        }
    }
}

impl DerivedResourceRecipe {
    /// Creates and consumes one GFX draft while reading each external resource exactly once.
    fn execute(
        self,
        base: ComRef<'_, IAssetBundleAbi>,
        loader: ComRef<'_, AssetLoaderAbi>,
        source: &mut impl AssetSource,
    ) -> Result<BuiltResources, ThemeLoadError> {
        let loader_diagnostics = loader.try_add_ref().and_then(|owner| owner.query::<IGfxDiagnosticsAbi>()).ok();
        let builder = loader
            .derive_builder(self.size, base, self.options)
            .map_err(|status| gfx_failure("derived-atlas creation", None, status, loader_diagnostics.as_ref()))?;
        let builder_diagnostics = builder.query::<IGfxDiagnosticsAbi>().ok();

        for font in self.fonts {
            let bytes = read_resource(source, &font.path)?;
            builder
                .add_font_bytes(
                    NcCopyFromBufferOffset::new(0, font.name.as_bytes()),
                    NcCopyFromBufferOffset::new(0, bytes.as_slice()),
                    font.pixels,
                )
                .map_err(|status| gfx_failure("font rasterization", Some(font.path), status, builder_diagnostics.as_ref()))?;
        }

        let mut placements = BTreeMap::new();
        for image in self.images {
            let bytes = read_resource(source, &image.path)?;
            let png = NcCopyFromBufferOffset::new(0, bytes.as_slice());
            let placement = match image.purpose {
                ImagePurpose::Semantic(role) => builder.add_icon_bytes(NcCopyFromBufferOffset::new(0, icon_role_name(role).as_bytes()), png),
                ImagePurpose::Appearance => builder.add_artwork_bytes(png),
            }
            .map_err(|status| gfx_failure("image decoding", Some(image.path.clone()), status, builder_diagnostics.as_ref()))?;
            match image.purpose {
                ImagePurpose::Semantic(_) => {}
                ImagePurpose::Appearance => {
                    let previous = placements.insert(image.path, placement.index);
                    debug_assert!(previous.is_none(), "appearance paths were deduplicated while resolving the recipe");
                }
            }
        }

        let bundle = builder
            .finish()
            .map_err(|status| gfx_failure("atlas finalization", None, status, builder_diagnostics.as_ref()))?;
        Ok(BuiltResources { bundle, images: placements })
    }
}

/// Reads and compiles one self-contained COM JSON theme against the stable application resource atlas.
///
/// This is the filesystem-based offline entrypoint. Definition parsing, path anchoring, recipe
/// execution, and visual publication remain private stages that cannot be called out of order or
/// supplied with mismatched intermediate values.
#[cfg(feature = "builder")]
pub fn load(formats: &neocogi_ui_contracts::serialization::Formats, path: &Path, base: &AssetData) -> Result<LoadedTheme, ThemeLoadError> {
    // Offline construction instantiates the same concrete GFX services used by the plugin path;
    // no dynamic plugin load is needed and no second native builder algorithm exists in Skin.
    let definition = ThemeDocument::read(formats, path)?;
    load_offline(definition, base, &mut FileAssets)
}

/// Compiles an in-memory definition through an explicit source for referenced assets.
#[cfg(feature = "builder")]
pub fn load_bytes(
    formats: &neocogi_ui_contracts::serialization::Formats,
    path: &Path,
    bytes: &[u8],
    base: &AssetData,
    source: &mut impl AssetSource,
) -> Result<LoadedTheme, ThemeLoadError> {
    // Supplied bytes change only document and resource I/O; execution remains the common recipe.
    let definition = ThemeDocument::read_bytes(formats, path, bytes)?;
    load_offline(definition, base, source)
}

/// Executes one validated definition through statically linked instances of the GFX services.
#[cfg(feature = "builder")]
fn load_offline(definition: ThemeDocument, base: &AssetData, source: &mut impl AssetSource) -> Result<LoadedTheme, ThemeLoadError> {
    let definition = definition.preflight()?;
    // Publishing a temporary base gives the shared executor the identical capability shape used
    // at runtime. Reading the result back is confined to offline export, where complete pixels are
    // the requested output rather than duplicated live runtime state.
    let base = base
        .clone()
        .into_bundle()
        .map_err(|status| gfx_failure("offline base publication", None, status, None))?;
    let loader: ComPtr<AssetLoaderAbi> = AssetLoaderObject::from_value(AssetLoaderObject::default())
        .query()
        .map_err(|status| gfx_failure("offline loader construction", None, status, None))?;
    let publisher: ComPtr<AssetPublisherAbi> = AssetPublisherObject::from_value(AssetPublisherObject::default())
        .query()
        .map_err(|status| gfx_failure("offline publisher construction", None, status, None))?;
    let published = execute_definition(definition, base.as_com_ref(), loader.as_com_ref(), publisher.as_com_ref(), source)?;
    let (name, bundle) = published.into_parts();
    let data = AssetData::read(bundle.as_com_ref()).map_err(|status| gfx_failure("offline result extraction", None, status, None))?;
    Ok(LoadedTheme { name, data })
}

/// Compiles one external theme through an explicitly supplied GFX construction capability.
///
/// COM JSON and appearance policy remain local to Skin. Encoded resource bytes cross the ABI only
/// during this infrequent loading operation, and the resulting portable bundle contains no
/// parser, builder, filesystem, or provider-specific object.
pub fn load_with_gfx(
    formats: &neocogi_ui_contracts::serialization::Formats,
    path: &Path,
    base: ComRef<'_, IAssetBundleAbi>,
    loader: ComRef<'_, AssetLoaderAbi>,
    publisher: ComRef<'_, AssetPublisherAbi>,
) -> Result<ComPtr<IAssetBundleAbi>, ThemeLoadError> {
    let definition = ThemeDocument::read(formats, path)?;
    let (_, bundle) = execute_definition(definition.preflight()?, base, loader, publisher, &mut FileAssets)?.into_parts();
    Ok(bundle)
}

/// Converts one validated definition to a recipe and runs the sole construction executor.
fn execute_definition(
    definition: CheckedTheme,
    base: ComRef<'_, IAssetBundleAbi>,
    loader: ComRef<'_, AssetLoaderAbi>,
    publisher: ComRef<'_, AssetPublisherAbi>,
    source: &mut impl AssetSource,
) -> Result<PublishedTheme, ThemeLoadError> {
    definition.into_recipe(base)?.execute(base, loader, publisher, source)
}

/// Reads one bounded resource through the selected source and preserves its anchored identity.
fn read_resource(source: &mut impl AssetSource, path: &Path) -> Result<Vec<u8>, ThemeLoadError> {
    source
        .read(path)
        .map_err(|source| ThemeLoadError::ResourceRead { path: path.to_path_buf(), source })
}

/// Classifies one failed GFX operation with its owned downstream diagnostic snapshot.
fn gfx_failure(operation: &'static str, asset: Option<PathBuf>, status: NcStatus, diagnostics: Option<&ComPtr<IGfxDiagnosticsAbi>>) -> ThemeLoadError {
    // Diagnostics are advisory: the original status and operation remain intact if a foreign GFX
    // implementation cannot supply or encode its optional explanatory text.
    let diagnostic = diagnostics
        .and_then(|diagnostics| diagnostics.diagnostic().ok())
        .and_then(|diagnostic| diagnostic.to_string().ok())
        .filter(|diagnostic| !diagnostic.is_empty());
    ThemeLoadError::GfxBuild { operation, asset, status, diagnostic }
}

/// Returns the generated canonical resource name for one known semantic font role.
fn font_role_name(role: FontRole) -> &'static str {
    role.canonical_name().expect("FontRole::ALL contains only declared IDL values")
}

/// Returns the generated canonical resource name for one known semantic icon role.
fn icon_role_name(role: IconRole) -> &'static str {
    role.canonical_name().expect("IconRole::ALL contains only declared IDL values")
}

/// Selects one named surface branch without deriving a numeric state index.
fn surface_visual(values: &AssetSurfaceVisuals, state: SurfaceState) -> AssetVisual {
    match state {
        SurfaceState::Normal => values.normal,
        SurfaceState::Disabled => values.disabled,
    }
}

/// Selects one mutable named surface branch without deriving a numeric state index.
fn surface_visual_mut(values: &mut AssetSurfaceVisuals, state: SurfaceState) -> &mut AssetVisual {
    match state {
        SurfaceState::Normal => &mut values.normal,
        SurfaceState::Disabled => &mut values.disabled,
    }
}

/// Selects one named nested control branch without flattening [`ControlState`].
fn control_visual(values: &AssetControlVisuals, state: ControlState) -> AssetVisual {
    match state {
        ControlState::Disabled => values.disabled,
        ControlState::Enabled(PointerState::Normal) => values.enabled.normal,
        ControlState::Enabled(PointerState::Hovered) => values.enabled.hovered,
        ControlState::Enabled(PointerState::Pressed) => values.enabled.pressed,
        ControlState::Focused(PointerState::Normal) => values.focused.normal,
        ControlState::Focused(PointerState::Hovered) => values.focused.hovered,
        ControlState::Focused(PointerState::Pressed) => values.focused.pressed,
    }
}

/// Selects one mutable nested control branch without flattening [`ControlState`].
fn control_visual_mut(values: &mut AssetControlVisuals, state: ControlState) -> &mut AssetVisual {
    match state {
        ControlState::Disabled => &mut values.disabled,
        ControlState::Enabled(PointerState::Normal) => &mut values.enabled.normal,
        ControlState::Enabled(PointerState::Hovered) => &mut values.enabled.hovered,
        ControlState::Enabled(PointerState::Pressed) => &mut values.enabled.pressed,
        ControlState::Focused(PointerState::Normal) => &mut values.focused.normal,
        ControlState::Focused(PointerState::Hovered) => &mut values.focused.hovered,
        ControlState::Focused(PointerState::Pressed) => &mut values.focused.pressed,
    }
}

/// Selects one named menu branch without deriving a numeric state index.
fn menu_visual(values: &AssetMenuVisuals, state: MenuState) -> AssetVisual {
    match state {
        MenuState::Normal => values.normal,
        MenuState::Hovered => values.hovered,
        MenuState::Pressed => values.pressed,
        MenuState::Focused => values.focused,
        MenuState::Open => values.open,
        MenuState::Disabled => values.disabled,
    }
}

/// Selects one mutable named menu branch without deriving a numeric state index.
fn menu_visual_mut(values: &mut AssetMenuVisuals, state: MenuState) -> &mut AssetVisual {
    match state {
        MenuState::Normal => &mut values.normal,
        MenuState::Hovered => &mut values.hovered,
        MenuState::Pressed => &mut values.pressed,
        MenuState::Focused => &mut values.focused,
        MenuState::Open => &mut values.open,
        MenuState::Disabled => &mut values.disabled,
    }
}

/// Selects one named chrome branch without deriving a numeric state index.
fn chrome_visual(values: &AssetChromeVisuals, state: ChromeState) -> AssetVisual {
    match state {
        ChromeState::Base => values.base,
        ChromeState::Active => values.active,
        ChromeState::Disabled => values.disabled,
    }
}

/// Selects one mutable named chrome branch without deriving a numeric state index.
fn chrome_visual_mut(values: &mut AssetChromeVisuals, state: ChromeState) -> &mut AssetVisual {
    match state {
        ChromeState::Base => &mut values.base,
        ChromeState::Active => &mut values.active,
        ChromeState::Disabled => &mut values.disabled,
    }
}

/// Compiles one optional authored override over its exact family/state fallback visual.
fn compile_visual(
    images: &BTreeMap<PathBuf, u32>,
    destination_insets: SliceInsets,
    authored: Option<&VisualOverrideDocument>,
    mut visual: AssetVisual,
) -> AssetVisual {
    // Even an omitted state receives the role-wide destination geometry while retaining its own
    // fallback cells. Authored fields then replace only the explicitly selected visual channels.
    visual.insets = destination_insets;
    if let Some(authored) = authored {
        // State-specific geometry takes precedence over the role, independently
        // from image source slices and content color.
        if let Some(insets) = authored.insets {
            visual.insets = insets;
        }
        if let Some(visible) = authored.center_visible {
            visual.center_visible = u8::from(visible);
        }
        if let Some(content_color) = authored.content_color {
            // The patch and semantic content color remain one complete runtime value at the mutation boundary.
            visual.content_color = rgba(content_color);
        }
        if let Some(patch) = &authored.patch {
            visual.patch = patch.compile(images, visual.insets);
        }
    }
    visual
}

/// Adds the image path from one present image-backed visual to a deduplicated atlas work set.
fn collect_image_path(visual: Option<&VisualOverrideDocument>, paths: &mut BTreeSet<PathBuf>) {
    // Solid patches and content-color-only states have no resource dependency. Matching the closed
    // patch enum makes that distinction explicit without probing a group of loosely related fields.
    if let Some(VisualOverrideDocument {
        patch: Some(PatchDocument::Image { path, .. }),
        ..
    }) = visual
    {
        paths.insert(path.clone());
    }
}

/// Semantic font recipe for one rebuilt theme atlas.
#[derive(Clone, Debug, PartialEq, ComSerialize)]
pub struct FontCatalogDocument {
    /// Width in pixels of the rebuilt atlas texture.
    pub texture_width: i32,
    /// Height in pixels of the rebuilt atlas texture.
    pub texture_height: i32,
    /// Default font used by controls and ordinary text.
    pub body: FontDocument,
    /// Compact font used by supporting text.
    pub small: FontDocument,
    /// Font used by window titles and chrome.
    pub title: FontDocument,
    /// Larger font used by headings and typography demonstrations.
    pub heading: FontDocument,
    /// Fixed-width font used by console-oriented text.
    pub mono: FontDocument,
    /// Larger document title face. An omitted recipe uses the heading font.
    pub document_title: Option<FontDocument>,
}

impl FontCatalogDocument {
    /// Checks authored extents and raster sizes without opening any font file.
    fn validate_geometry(&self) -> Result<(), ThemeLoadError> {
        let size = Size {
            width: self.texture_width,
            height: self.texture_height,
        };
        neocogi_platform_contracts::render::abi::rgba_bytes(size).map_err(|_| ThemeLoadError::InvalidValue {
            location: "fonts",
            message: format!("atlas dimensions {} × {} must be positive and fit the RGBA byte limit", size.width, size.height),
        })?;
        for (role, font) in [
            (FontRole::Body, &self.body),
            (FontRole::Small, &self.small),
            (FontRole::Title, &self.title),
            (FontRole::Heading, &self.heading),
            (FontRole::Mono, &self.mono),
        ]
        .into_iter()
        .chain(self.document_title.as_ref().map(|font| (FontRole::DocumentTitle, font)))
        {
            if !(1..=i32::MAX as u32).contains(&font.size) {
                return Err(ThemeLoadError::InvalidValue {
                    location: "fonts",
                    message: format!("{role:?} raster size {} must be in 1..={}", font.size, i32::MAX),
                });
            }
        }
        Ok(())
    }

    /// Consumes the declared font recipes in stable role and atlas insertion order.
    fn into_entries(self) -> impl Iterator<Item = (FontRole, FontDocument)> {
        // The explicit table keeps COM JSON keys, public FontRole values, and atlas names aligned
        // without reflection, string-driven role dispatch, or cloned path storage.
        [
            (FontRole::Body, self.body),
            (FontRole::Small, self.small),
            (FontRole::Title, self.title),
            (FontRole::Heading, self.heading),
            (FontRole::Mono, self.mono),
        ]
        .into_iter()
        .chain(self.document_title.map(|font| (FontRole::DocumentTitle, font)))
    }

    /// Resolves every relative font filename against its declaring document directory.
    fn resolve_paths(&mut self, directory: &Path) {
        // Traverse through the same typed role list used by atlas insertion so no semantic font
        // retains a path whose base directory depends on a later compilation stage.
        self.body.resolve_path(directory);
        self.small.resolve_path(directory);
        self.title.resolve_path(directory);
        self.heading.resolve_path(directory);
        self.mono.resolve_path(directory);
        if let Some(font) = &mut self.document_title {
            font.resolve_path(directory);
        }
    }
}

/// One font file and raster size declared by a theme.
#[derive(Clone, Debug, PartialEq)]
pub struct FontDocument {
    /// Font file path resolved relative to the theme COM JSON directory.
    pub path: PathBuf,
    /// Pixel size rasterized into printable-ASCII atlas glyphs.
    pub size: u32,
}

/// Complete semantic icon recipe for one rebuilt theme atlas.
///
/// The object is deliberately all-or-nothing, just like [`FontCatalogDocument`]. A theme that
/// takes ownership of semantic iconography cannot accidentally leave one widget using pixels from
/// an unrelated base atlas, and every accepted key maps directly to one closed [`IconRole`].
#[derive(Clone, Debug, PartialEq, ComDeserialize, ComSerialize)]
pub struct IconCatalogDocument {
    /// Window and dialog close glyph.
    pub close: IconDocument,
    /// Collapsed disclosure glyph.
    pub expand: IconDocument,
    /// Expanded disclosure glyph.
    pub collapse: IconDocument,
    /// Checked checkbox and checked menu-item glyph.
    pub check: IconDocument,
    /// Combo-box dropdown glyph.
    pub expand_down: IconDocument,
    /// Open folder glyph used by file dialogs.
    pub open_folder: IconDocument,
    /// Closed folder glyph used by file dialogs.
    pub closed_folder: IconDocument,
    /// Regular file glyph used by file dialogs.
    pub file: IconDocument,
}

impl IconCatalogDocument {
    /// Consumes every semantic recipe in stable NCIDL role and atlas insertion order.
    fn into_entries(self) -> [(IconRole, IconDocument); IconRole::COUNT] {
        // This explicit table is the single bridge from schema fields to runtime roles. Widgets
        // remain unaware of filenames, while the recipe takes path ownership without cloning.
        [
            (IconRole::Close, self.close),
            (IconRole::Expand, self.expand),
            (IconRole::Collapse, self.collapse),
            (IconRole::Check, self.check),
            (IconRole::ExpandDown, self.expand_down),
            (IconRole::OpenFolder, self.open_folder),
            (IconRole::ClosedFolder, self.closed_folder),
            (IconRole::File, self.file),
        ]
    }

    /// Resolves every relative icon filename against its declaring document directory.
    fn resolve_paths(&mut self, directory: &Path) {
        // Traverse through the same typed table used for insertion so path ownership and resource
        // identity cannot diverge between parsing and atlas construction.
        self.close.resolve_path(directory);
        self.expand.resolve_path(directory);
        self.collapse.resolve_path(directory);
        self.check.resolve_path(directory);
        self.expand_down.resolve_path(directory);
        self.open_folder.resolve_path(directory);
        self.closed_folder.resolve_path(directory);
        self.file.resolve_path(directory);
    }
}

/// One PNG file declared for a semantic icon role.
#[derive(Clone, Debug, PartialEq)]
pub struct IconDocument {
    /// Icon path resolved relative to the theme COM JSON directory.
    pub path: PathBuf,
}

impl IconDocument {
    /// Makes this icon path independent of later compilation stages.
    fn resolve_path(&mut self, directory: &Path) {
        // Path::join also preserves an absolute source supplied by an embedding application.
        self.path = directory.join(self.path.as_path());
    }
}

impl FontDocument {
    /// Makes this font path independent of any later child document directory.
    fn resolve_path(&mut self, directory: &Path) {
        // Path::join preserves an already absolute path and anchors an ordinary relative path to
        // the source document that owns this concrete font recipe.
        self.path = directory.join(self.path.as_path());
    }
}

/// COM JSON title-alignment spelling translated directly to the portable record.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, ComSerialize, ComDeserialize)]
pub enum WindowTitleAlignmentDocument {
    /// Uses the title span from its leading edge.
    #[default]
    Leading,
    /// Centers text after reserving symmetric caption banks.
    Centered,
}

/// COM JSON caption-edge spelling translated directly to the portable record.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, ComSerialize, ComDeserialize)]
pub enum CaptionButtonSideDocument {
    /// Allocates the button from the leading edge.
    Leading,
    /// Allocates the button from the trailing edge.
    #[default]
    Trailing,
}

/// COM JSON reference used to measure the clearance around square caption controls.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, ComSerialize, ComDeserialize)]
pub enum CaptionPlacementDocument {
    /// Align visible control bounds with the outer top, side, and title-bottom edges.
    #[default]
    OuterEqual,
    /// Retain symmetric title-internal vertical spacing and balance insufficient outer side clearance.
    TitleCentered,
}

/// COM JSON ordering of minimize and maximize from the outer edge of each caption bank inward.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, ComSerialize, ComDeserialize)]
pub enum CaptionBankOrderDocument {
    /// Allocate maximize before minimize, retaining the conventional Windows order.
    #[default]
    MaximizeThenMinimize,
    /// Allocate minimize before maximize, placing Mac windowshade at the outer edge.
    MinimizeThenMaximize,
}

/// Asset-document fields controlling caption-button geometry and visibility.
#[derive(Copy, Clone, Debug, PartialEq, ComSerialize, ComDeserialize)]
#[com_deserialize(default)]
pub struct CaptionButtonsDocument {
    /// Edge used by the close button.
    pub close_side: CaptionButtonSideDocument,
    /// Edge used by the minimize button.
    pub minimize_side: CaptionButtonSideDocument,
    /// Edge used by the maximize or restore button.
    pub maximize_side: CaptionButtonSideDocument,
    /// Order of maximize and minimize within their selected caption banks.
    pub bank_order: CaptionBankOrderDocument,
    /// Reference from which the caption edge clearance is measured.
    pub placement: CaptionPlacementDocument,
    /// Clearance in pixels from the selected reference.
    pub edge_spacing: i32,
    /// Minimum square caption extent after applying the inset.
    pub minimum_extent: i32,
    /// Unstriped pixels between a caption bank and the title field.
    pub inner_spacing: i32,
    /// Whether caption controls and the resize grip remain visible without window activation.
    pub show_without_activation: bool,
}

impl Default for CaptionButtonsDocument {
    /// Returns the conventional trailing-edge document defaults.
    fn default() -> Self {
        Self {
            close_side: CaptionButtonSideDocument::Trailing,
            minimize_side: CaptionButtonSideDocument::Trailing,
            maximize_side: CaptionButtonSideDocument::Trailing,
            bank_order: CaptionBankOrderDocument::MaximizeThenMinimize,
            placement: CaptionPlacementDocument::OuterEqual,
            edge_spacing: 2,
            minimum_extent: 0,
            inner_spacing: 0,
            show_without_activation: true,
        }
    }
}

/// Optional flat title field in the asset document.
#[derive(Copy, Clone, Debug, PartialEq, ComSerialize, ComDeserialize)]
pub struct TitleBackdropDocument {
    /// Flat background color painted behind measured title text.
    pub color: Color,
    /// Horizontal pixels added on each side of the measured text.
    pub horizontal_padding: i32,
}

/// Asset-owned window-decoration syntax compiled to [`AssetChrome`].
#[derive(Copy, Clone, Debug, PartialEq, ComSerialize, ComDeserialize)]
#[com_deserialize(default)]
pub struct WindowChromeDocument {
    /// Title alignment and caption-bank reservation policy.
    pub title_alignment: WindowTitleAlignmentDocument,
    /// Independent caption placement, extent, and visibility policy.
    pub captions: CaptionButtonsDocument,
    /// Application-content height retained while minimized.
    pub minimized_content_height: i32,
    /// Optional active-title field painted behind measured text.
    pub active_title_backdrop: Option<TitleBackdropDocument>,
    /// Paint-only displacement of the optional shadow behind windows and dialogs.
    pub shadow_offset: Point,
}

impl WindowChromeDocument {
    /// Compiles this COM JSON document directly into the checked wire record.
    fn compile(self) -> AssetChrome {
        // No runtime skin model is constructed or retained by the skin plugin.
        let captions = self.captions;
        AssetChrome {
            title_alignment: match self.title_alignment {
                WindowTitleAlignmentDocument::Leading => TitleAlignment::Leading,
                WindowTitleAlignmentDocument::Centered => TitleAlignment::Centered,
            },
            close_side: compile_caption_side(captions.close_side),
            minimize_side: compile_caption_side(captions.minimize_side),
            maximize_side: compile_caption_side(captions.maximize_side),
            bank_order: match captions.bank_order {
                CaptionBankOrderDocument::MaximizeThenMinimize => CaptionBankOrder::MaximizeThenMinimize,
                CaptionBankOrderDocument::MinimizeThenMaximize => CaptionBankOrder::MinimizeThenMaximize,
            },
            placement: match captions.placement {
                CaptionPlacementDocument::OuterEqual => CaptionPlacement::OuterEqual,
                CaptionPlacementDocument::TitleCentered => CaptionPlacement::TitleCentered,
            },
            edge_spacing: captions.edge_spacing,
            minimum_extent: captions.minimum_extent,
            inner_spacing: captions.inner_spacing,
            show_without_activation: u8::from(captions.show_without_activation),
            minimized_content_height: self.minimized_content_height,
            has_backdrop: u8::from(self.active_title_backdrop.is_some()),
            backdrop_rgba: self.active_title_backdrop.map_or(0, |value| rgba(value.color)),
            backdrop_padding: self.active_title_backdrop.map_or(0, |value| value.horizontal_padding),
            shadow_offset: self.shadow_offset,
        }
    }
}

impl Default for WindowChromeDocument {
    /// Returns the conventional leading-title, trailing-caption recipe.
    fn default() -> Self {
        Self {
            title_alignment: WindowTitleAlignmentDocument::Leading,
            captions: CaptionButtonsDocument::default(),
            minimized_content_height: 2,
            active_title_backdrop: None,
            shadow_offset: Point { x: 0, y: 0 },
        }
    }
}

/// Converts an asset-document caption edge into its portable tag.
fn compile_caption_side(side: CaptionButtonSideDocument) -> CaptionSide {
    match side {
        CaptionButtonSideDocument::Leading => CaptionSide::Leading,
        CaptionButtonSideDocument::Trailing => CaptionSide::Trailing,
    }
}

/// Concrete runtime skin inputs applied before sparse appearance overrides.
///
/// The wrapper exists only to group independent runtime values in COM JSON. It does not mirror their
/// fields, translate names, or provide another customization API.
#[derive(Clone, Debug, PartialEq, ComDeserialize, ComSerialize)]
#[com_deserialize(default)]
pub struct ThemeSkinDocument {
    /// Layout values consumed directly by the runtime skin.
    pub metrics: AssetMetrics,
    /// Shared destination geometry used while compiling flat fallback patches.
    pub fallback_frame_insets: SliceInsets,
    /// Concrete semantic colors compiled into the complete fallback appearance catalog.
    pub palette: FlatPalette,
    /// Exact manager-owned title and caption-button policy.
    pub window_chrome: WindowChromeDocument,
}

impl Default for ThemeSkinDocument {
    /// Returns the default geometry and palette used by the asset compiler.
    fn default() -> Self {
        // COM named-record defaults copy from this complete value. Missing COM JSON fields cannot
        // therefore drift from programmatic defaults or require optional mirror fields.
        Self {
            metrics: AssetMetrics::default(),
            fallback_frame_insets: SliceInsets::uniform(1),
            palette: FlatPalette::default(),
            window_chrome: WindowChromeDocument::default(),
        }
    }
}

/// One structural surface role's destination insets and availability states.
#[derive(Clone, Debug, Default, PartialEq, ComDeserialize, ComSerialize)]
#[com_deserialize(default)]
pub struct SurfaceAppearanceDocument {
    /// Destination-space outer row and column sizes shared by both states.
    pub insets: Option<SliceInsets>,
    /// Enabled structural appearance.
    pub normal: Option<VisualOverrideDocument>,
    /// Disabled structural appearance.
    pub disabled: Option<VisualOverrideDocument>,
}

impl SurfaceAppearanceDocument {
    /// Resolves every surface PNG path against the declaring document directory.
    fn resolve_paths(&mut self, directory: &Path) {
        // Only the two valid structural states are traversed.
        resolve_visual_paths([self.normal.as_mut(), self.disabled.as_mut()], directory);
    }

    /// Returns every surface state paired with its optional authored value.
    fn states(&self) -> [(SurfaceState, Option<&VisualOverrideDocument>); 2] {
        // Declaration order matches the runtime surface catalog.
        [(SurfaceState::Normal, self.normal.as_ref()), (SurfaceState::Disabled, self.disabled.as_ref())]
    }
}

/// Pointer-state fields shared by the enabled and focused branches of a control.
#[derive(Clone, Debug, Default, PartialEq, ComDeserialize, ComSerialize)]
#[com_deserialize(default)]
pub struct PointerAppearanceDocument {
    /// Pointer-neutral branch appearance.
    pub normal: Option<VisualOverrideDocument>,
    /// Pointer-hover branch appearance.
    pub hovered: Option<VisualOverrideDocument>,
    /// Visible pointer-press branch appearance.
    pub pressed: Option<VisualOverrideDocument>,
}

impl PointerAppearanceDocument {
    /// Resolves every pointer-state image path against the declaring document directory.
    fn resolve_paths(&mut self, directory: &Path) {
        // The branch contains exactly the pointer states representable inside ControlState.
        resolve_visual_paths([self.normal.as_mut(), self.hovered.as_mut(), self.pressed.as_mut()], directory);
    }
}

/// One interactive control role's destination insets and nested control states.
#[derive(Clone, Debug, Default, PartialEq, ComDeserialize, ComSerialize)]
#[com_deserialize(default)]
pub struct ControlAppearanceDocument {
    /// Destination-space outer row and column sizes shared by every control state.
    pub insets: Option<SliceInsets>,
    /// Disabled appearance, with no contradictory pointer or focus substate.
    pub disabled: Option<VisualOverrideDocument>,
    /// Pointer appearances while the control is enabled without keyboard focus.
    pub enabled: PointerAppearanceDocument,
    /// Pointer appearances while the control owns visible keyboard focus.
    pub focused: PointerAppearanceDocument,
}

impl ControlAppearanceDocument {
    /// Resolves every control PNG path against the declaring document directory.
    fn resolve_paths(&mut self, directory: &Path) {
        // Disabled is terminal; enabled and focused branches resolve their concrete pointer states.
        resolve_visual_paths([self.disabled.as_mut()], directory);
        self.enabled.resolve_paths(directory);
        self.focused.resolve_paths(directory);
    }

    /// Returns every concrete nested control state and its optional authored value.
    fn states(&self) -> [(ControlState, Option<&VisualOverrideDocument>); 7] {
        // This order is the exact flattened storage order internal to the control family only.
        [
            (ControlState::Disabled, self.disabled.as_ref()),
            (ControlState::Enabled(PointerState::Normal), self.enabled.normal.as_ref()),
            (ControlState::Enabled(PointerState::Hovered), self.enabled.hovered.as_ref()),
            (ControlState::Enabled(PointerState::Pressed), self.enabled.pressed.as_ref()),
            (ControlState::Focused(PointerState::Normal), self.focused.normal.as_ref()),
            (ControlState::Focused(PointerState::Hovered), self.focused.hovered.as_ref()),
            (ControlState::Focused(PointerState::Pressed), self.focused.pressed.as_ref()),
        ]
    }
}

/// One menu role's destination insets and menu-specific selection states.
#[derive(Clone, Debug, Default, PartialEq, ComDeserialize, ComSerialize)]
#[com_deserialize(default)]
pub struct MenuAppearanceDocument {
    /// Destination-space outer row and column sizes shared by every menu state.
    pub insets: Option<SliceInsets>,
    /// Enabled menu appearance without transient selection.
    pub normal: Option<VisualOverrideDocument>,
    /// Pointer-hover selection appearance.
    pub hovered: Option<VisualOverrideDocument>,
    /// Visible pointer-press selection appearance.
    pub pressed: Option<VisualOverrideDocument>,
    /// Keyboard-navigation selection appearance.
    pub focused: Option<VisualOverrideDocument>,
    /// Appearance of an entry that owns an open popup.
    pub open: Option<VisualOverrideDocument>,
    /// Disabled menu appearance.
    pub disabled: Option<VisualOverrideDocument>,
}

impl MenuAppearanceDocument {
    /// Resolves every menu PNG path against the declaring document directory.
    fn resolve_paths(&mut self, directory: &Path) {
        // The fixed field list is the complete menu state vocabulary.
        resolve_visual_paths(
            [
                self.normal.as_mut(),
                self.hovered.as_mut(),
                self.pressed.as_mut(),
                self.focused.as_mut(),
                self.open.as_mut(),
                self.disabled.as_mut(),
            ],
            directory,
        );
    }

    /// Returns every menu state paired with its optional authored value.
    fn states(&self) -> [(MenuState, Option<&VisualOverrideDocument>); 6] {
        // Declaration order matches the runtime menu catalog.
        [
            (MenuState::Normal, self.normal.as_ref()),
            (MenuState::Hovered, self.hovered.as_ref()),
            (MenuState::Pressed, self.pressed.as_ref()),
            (MenuState::Focused, self.focused.as_ref()),
            (MenuState::Open, self.open.as_ref()),
            (MenuState::Disabled, self.disabled.as_ref()),
        ]
    }
}

/// One window chrome role's destination insets and activation states.
#[derive(Clone, Debug, Default, PartialEq, ComDeserialize, ComSerialize)]
#[com_deserialize(default)]
pub struct ChromeAppearanceDocument {
    /// Destination-space outer row and column sizes shared by every chrome state.
    pub insets: Option<SliceInsets>,
    /// Enabled chrome appearance without window activation.
    pub base: Option<VisualOverrideDocument>,
    /// Enabled chrome appearance with window activation.
    pub active: Option<VisualOverrideDocument>,
    /// Disabled chrome appearance.
    pub disabled: Option<VisualOverrideDocument>,
}

impl ChromeAppearanceDocument {
    /// Resolves every chrome PNG path against the declaring document directory.
    fn resolve_paths(&mut self, directory: &Path) {
        // Chrome has no pointer or keyboard-focus states to normalize.
        resolve_visual_paths([self.base.as_mut(), self.active.as_mut(), self.disabled.as_mut()], directory);
    }

    /// Returns every chrome state paired with its optional authored value.
    fn states(&self) -> [(ChromeState, Option<&VisualOverrideDocument>); 3] {
        // Declaration order matches the runtime chrome catalog.
        [
            (ChromeState::Base, self.base.as_ref()),
            (ChromeState::Active, self.active.as_ref()),
            (ChromeState::Disabled, self.disabled.as_ref()),
        ]
    }
}

/// Sparse overrides for one exact family role and state.
#[derive(Clone, Debug, Default, PartialEq, ComDeserialize, ComSerialize)]
#[com_deserialize(default)]
pub struct VisualOverrideDocument {
    /// Optional text and semantic-glyph color for this exact role and state.
    pub content_color: Option<Color>,
    /// Optional destination geometry overriding the role-wide insets for this state.
    pub insets: Option<SliceInsets>,
    /// Optional stretchable-center visibility; omission keeps this state's fallback.
    pub center_visible: Option<bool>,
    /// Optional concrete patch source replacing the exact state's flat fallback.
    pub patch: Option<PatchDocument>,
}

impl VisualOverrideDocument {
    /// Anchors this state's optional image path to the one containing theme document.
    fn resolve_path(&mut self, directory: &Path) {
        // Content colors and resource-free flat patches own no filesystem state. The closed patch
        // enum routes path handling only to the image variant that can legally contain a path.
        if let Some(patch) = &mut self.patch {
            patch.resolve_path(directory);
        }
    }
}

/// Concrete source for an authored visual patch.
///
/// Tagging the alternatives makes image-only fields structurally unavailable to flat patches.
/// A state that omits `patch` retains its exact family/state fallback instead of manufacturing an
/// empty image recipe.
#[derive(Clone, Debug, PartialEq)]
pub enum PatchDocument {
    /// A flat color painted across all nine destination cells.
    Solid {
        /// RGBA color covering the complete patch while role insets retain layout geometry.
        color: Color,
    },
    /// A resource-free three-by-three patch with one border and one center color.
    Framed {
        /// RGBA color painted into every fixed edge and corner cell.
        border: Color,
        /// RGBA color painted into the stretchable center cell.
        center: Color,
    },
    /// Nine independently authored colors in row-major order, including the center.
    Flat {
        /// Top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right.
        cells: [Color; 9],
    },
    /// One PNG divided into a typed three-by-three image patch.
    Image {
        /// PNG path resolved relative to the containing COM JSON document.
        path: PathBuf,
        /// Optional source-space slices; omission reuses the role's destination insets.
        source_insets: Option<SliceInsets>,
        /// Optional RGBA image modulation; omission preserves the source pixels.
        tint: Option<Color>,
    },
}

impl PatchDocument {
    /// Anchors an image patch path while leaving resource-free flat patches unchanged.
    fn resolve_path(&mut self, directory: &Path) {
        // Path ownership belongs to the concrete image variant, so no independent fields can fall
        // out of sync while the document advances from decoding to atlas construction.
        if let Self::Image { path, .. } = self {
            *path = directory.join(path.as_path());
        }
    }

    /// Resolves a validated patch using the slot assigned by the atlas builder.
    fn compile(&self, images: &BTreeMap<PathBuf, u32>, destination_insets: SliceInsets) -> AssetPatch {
        // Exhaustive matching keeps solid construction independent of atlas resources and confines
        // source slicing, tinting, and capability lookup to the image alternative.
        match self {
            Self::Solid { color } => flat_patch(*color, *color),
            Self::Framed { border, center } => flat_patch(*border, *center),
            Self::Flat { cells } => {
                // Keep the same transparent-cell canonicalization as solid/framed patches.
                let [top_left, top, top_right, left, center, right, bottom_left, bottom, bottom_right] =
                    cells.map(|color| if color.a == 0 { 0 } else { rgba(color) });
                AssetPatch::Flat {
                    top_left,
                    top,
                    top_right,
                    left,
                    center,
                    right,
                    bottom_left,
                    bottom,
                    bottom_right,
                }
            }
            Self::Image { path, source_insets, tint } => {
                let source_insets = source_insets.unwrap_or(destination_insets);
                let icon = *images.get(path).expect("the resource recipe assigns every declared image a slot");
                let tint = tint.unwrap_or(Color { r: 255, g: 255, b: 255, a: 255 });
                AssetPatch::Image {
                    icon,
                    source: source_insets,
                    tint: rgba(tint),
                }
            }
        }
    }
}

/// Resolves a fixed family-specific set of optional state paths.
fn resolve_visual_paths<const N: usize>(states: [Option<&mut VisualOverrideDocument>; N], directory: &Path) {
    // Missing states remain absent; every present recipe is anchored to the containing document.
    for state in states.into_iter().flatten() {
        state.resolve_path(directory);
    }
}

/// Rejects negative destination or source inset components.
fn validate_non_negative(appearance: &str, field: &'static str, insets: SliceInsets) -> Result<(), ThemeLoadError> {
    // Destination insets may exceed a tiny runtime allocation because NinePatch collapses them, but
    // negative authored values are always a schema error instead of being silently normalized.
    if insets.left < 0 || insets.top < 0 || insets.right < 0 || insets.bottom < 0 {
        return Err(ThemeLoadError::InvalidInsets {
            appearance: appearance.to_owned(),
            field,
            insets,
        });
    }
    Ok(())
}

/// Checks every authored inset for one role without resolving a source image placement.
fn validate_visual_geometry<'a, State, const N: usize>(
    appearance: &str,
    insets: Option<SliceInsets>,
    states: [(State, Option<&'a VisualOverrideDocument>); N],
) -> Result<(), ThemeLoadError> {
    if let Some(insets) = insets {
        validate_non_negative(appearance, "insets", insets)?;
    }
    for visual in states.into_iter().filter_map(|(_, visual)| visual) {
        if let Some(insets) = visual.insets {
            validate_non_negative(appearance, "state.insets", insets)?;
        }
        if let Some(PatchDocument::Image { source_insets: Some(insets), .. }) = &visual.patch {
            validate_non_negative(appearance, "source_insets", *insets)?;
        }
    }
    Ok(())
}

/// Produces nine flat cells with transparent colors canonicalized to empty.
fn flat_patch(border: Color, center: Color) -> AssetPatch {
    // Flat cells use alpha zero for absence, so discard invisible RGB values at compilation.
    let border = if border.a == 0 { 0 } else { rgba(border) };
    let center = if center.a == 0 { 0 } else { rgba(center) };
    AssetPatch::Flat {
        top_left: border,
        top: border,
        top_right: border,
        left: border,
        center,
        right: border,
        bottom_left: border,
        bottom: border,
        bottom_right: border,
    }
}

#[cfg(all(test, feature = "test-support", feature = "builder"))]
mod tests;

#[cfg(all(test, feature = "test-support"))]
mod snapshots;
