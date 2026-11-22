//! Private pixel sources and placement for the two-stage atlas experiment.

use super::super::packer::Packer;
use fontdue::{Font, FontSettings};
use neocogi_com_sdk::{NC_E_INVALID_ARG, NC_E_NOT_FOUND, NC_E_OUT_OF_MEMORY, NC_E_OUT_OF_RANGE, NcStatus};
use neocogi_platform_contracts::render::abi::{Rect, Size, rgba_bytes};
use std::collections::{BTreeMap, BTreeSet};

mod composition;
pub(in crate::gfx) mod probe;

/// Bounded decoded payload retained independently of its main atlas residence.
const SOURCE_BYTES: usize = 16 * 1024 * 1024;

/// An experiment-owned decoded image or one raster size of a registered glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EntryKey {
    /// Stable serial assigned when an image is stored.
    Icon(u32),
    /// Indexed outline within a registered face, rasterized at one pixel size.
    Glyph {
        /// Face registration index.
        face: u32,
        /// Pixel size used for bitmap coverage.
        px: u16,
        /// Glyph ID assigned by the face.
        glyph: u16,
    },
}

/// A sheet pool never mixes face or raster-size lifetimes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Pool {
    /// Shared decoded icon sheets.
    Icons,
    /// Coverage sheets for one face and size.
    Font(u32, u16),
}

impl EntryKey {
    /// Selects the stage-one sheet pool.
    pub(super) fn pool(self) -> Pool {
        match self {
            Self::Icon(_) => Pool::Icons,
            Self::Glyph { face, px, .. } => Pool::Font(face, px),
        }
    }
}

/// Pixel payload retained once after decoding or rasterization.
enum Pixels {
    /// Straight RGBA bytes in row-major order.
    Rgba(Box<[u8]>),
    /// One alpha byte per glyph pixel.
    Coverage(Box<[u8]>),
}

/// Raw source extent and its retained payload.
pub(super) struct Bitmap {
    /// Positive dimensions before adding the sample gutter.
    pub(super) size: Size,
    /// Original decoded bytes or compact glyph alpha.
    pixels: Pixels,
}

impl Bitmap {
    /// Materializes a standalone RGBA texture for the same-scene control.
    pub(super) fn rgba(&self) -> Result<Vec<u8>, NcStatus> {
        let mut output = page(self.size)?;
        self.write_pixels(
            self.size,
            &mut output,
            Rect {
                x: 0,
                y: 0,
                width: self.size.width,
                height: self.size.height,
            },
            0,
        );
        Ok(output)
    }

    /// Copies a full rectangle, extending outer texels into its gutter.
    pub(super) fn write_padded(&self, size: Size, output: &mut [u8], rect: Rect) {
        self.write_pixels(size, output, rect, 1);
    }

    /// Iterates only rectangles already bounds-checked by the packer.
    fn write_pixels(&self, size: Size, output: &mut [u8], rect: Rect, gutter: i32) {
        debug_assert_eq!(rect.width, self.size.width + 2 * gutter);
        debug_assert_eq!(rect.height, self.size.height + 2 * gutter);
        let width = self.size.width as usize;
        let pitch = size.width as usize * 4;
        let gutter_bytes = gutter as usize * 4;
        for y in 0..rect.height {
            let source = (y - gutter).clamp(0, self.size.height - 1) as usize * width;
            let start = (rect.y + y) as usize * pitch + rect.x as usize * 4;
            let row = &mut output[start..start + rect.width as usize * 4];
            let (prefix, pixels) = row.split_at_mut(gutter_bytes);
            let (pixels, suffix) = pixels.split_at_mut(width * 4);
            match &self.pixels {
                Pixels::Rgba(bytes) => pixels.copy_from_slice(&bytes[source * 4..(source + width) * 4]),
                Pixels::Coverage(alpha) => {
                    for (pixel, &coverage) in pixels.chunks_exact_mut(4).zip(&alpha[source..source + width]) {
                        pixel.copy_from_slice(&[255, 255, 255, coverage]);
                    }
                }
            }
            if gutter != 0 {
                prefix.copy_from_slice(&pixels[..4]);
                suffix.copy_from_slice(&pixels[pixels.len() - 4..]);
            }
        }
    }
}

/// Metrics and optional ink identity derived together from one face lookup.
pub(super) struct MeasuredGlyph {
    /// An empty outline still carries layout metrics.
    pub(super) key: Option<EntryKey>,
    /// Exact dimensions and placement for the producing face and raster size.
    pub(super) metrics: fontdue::Metrics,
}

/// One authoritative decoded payload per registered bitmap identity.
#[derive(Default)]
pub(super) struct Sources {
    /// Live sources indexed independently of every GPU sheet or main placement.
    bitmaps: BTreeMap<EntryKey, Bitmap>,
    /// Loaded faces used to measure and rasterize first requests.
    faces: Vec<Font>,
    /// Next icon serial, checked before accepting new pixels.
    next_icon: u32,
    /// Actual retained payload bytes, excluding parsed face internals.
    bytes: usize,
    /// Count of successful new glyph rasters for the experiment's evidence.
    pub(super) rasterizations: usize,
}

impl Sources {
    /// Owns a single complete caller-supplied RGBA bitmap.
    pub(super) fn icon(&mut self, size: Size, rgba: Vec<u8>) -> Result<EntryKey, NcStatus> {
        if rgba_bytes(size)? != rgba.len() {
            return Err(NC_E_INVALID_ARG);
        }
        let bytes = self.admit_bytes(rgba.len())?;
        let key = EntryKey::Icon(self.next_icon);
        let next = self.next_icon.checked_add(1).ok_or(NC_E_OUT_OF_RANGE)?;
        self.bitmaps.insert(
            key,
            Bitmap {
                size,
                pixels: Pixels::Rgba(rgba.into_boxed_slice()),
            },
        );
        self.bytes = bytes;
        self.next_icon = next;
        Ok(key)
    }

    /// Registers one parsed face within the bounded experiment fixture.
    pub(super) fn face(&mut self, bytes: &[u8]) -> Result<u32, NcStatus> {
        if bytes.len() > SOURCE_BYTES || self.faces.len() >= 16 {
            return Err(NC_E_OUT_OF_RANGE);
        }
        let face = Font::from_bytes(bytes, FontSettings::default()).map_err(|_| NC_E_INVALID_ARG)?;
        let id = self.faces.len() as u32;
        self.faces.try_reserve(1).map_err(|_| NC_E_OUT_OF_MEMORY)?;
        self.faces.push(face);
        Ok(id)
    }

    /// Resolves an ink identity and layout metrics without loading a bitmap.
    pub(super) fn glyph(&self, face: u32, px: u16, scalar: char) -> Result<MeasuredGlyph, NcStatus> {
        if !(1..=512).contains(&px) {
            return Err(NC_E_INVALID_ARG);
        }
        let font = self.faces.get(face as usize).ok_or(NC_E_NOT_FOUND)?;
        let glyph = font.lookup_glyph_index(scalar);
        let metrics = font.metrics_indexed(glyph, f32::from(px));
        let key = EntryKey::Glyph { face, px, glyph };
        Ok(MeasuredGlyph {
            key: (metrics.width != 0 && metrics.height != 0).then_some(key),
            metrics,
        })
    }

    /// Admits visible ink once, charging its complete payload before rasterization.
    pub(super) fn retain_glyph(&mut self, measured: &MeasuredGlyph) -> Result<(), NcStatus> {
        let Some(key) = measured.key else { return Ok(()) };
        let EntryKey::Glyph { face, px, glyph } = key else {
            return Err(NC_E_INVALID_ARG);
        };
        if self.bitmaps.contains_key(&key) {
            return Ok(());
        }
        let font = self.faces.get(face as usize).ok_or(NC_E_NOT_FOUND)?;
        if !(1..=512).contains(&px) || glyph >= font.glyph_count() {
            return Err(NC_E_INVALID_ARG);
        }
        let metrics = font.metrics_indexed(glyph, f32::from(px));
        let area = metrics.width.checked_mul(metrics.height).ok_or(NC_E_OUT_OF_RANGE)?;
        let total = self.admit_bytes(area)?;
        let size = Size {
            width: i32::try_from(metrics.width).map_err(|_| NC_E_OUT_OF_RANGE)?,
            height: i32::try_from(metrics.height).map_err(|_| NC_E_OUT_OF_RANGE)?,
        };
        rgba_bytes(size)?;
        let (drawn, coverage) = font.rasterize_indexed(glyph, f32::from(px));
        if drawn != metrics || coverage.len() != area {
            return Err(NC_E_INVALID_ARG);
        }
        self.bitmaps.insert(
            key,
            Bitmap {
                size,
                pixels: Pixels::Coverage(coverage.into_boxed_slice()),
            },
        );
        self.bytes = total;
        self.rasterizations += 1;
        Ok(())
    }

    /// Looks up a source without materializing pixels.
    pub(super) fn get(&self, key: EntryKey) -> Result<&Bitmap, NcStatus> {
        self.bitmaps.get(&key).ok_or(NC_E_NOT_FOUND)
    }

    /// Checks the total before an allocation or publication.
    fn admit_bytes(&self, add: usize) -> Result<usize, NcStatus> {
        self.bytes.checked_add(add).filter(|&total| total <= SOURCE_BYTES).ok_or(NC_E_OUT_OF_RANGE)
    }
}

/// Allocates one initialized scratch image within the common portable cap.
pub(super) fn page(size: Size) -> Result<Vec<u8>, NcStatus> {
    let count = rgba_bytes(size)?;
    let mut page = Vec::new();
    page.try_reserve_exact(count).map_err(|_| NC_E_OUT_OF_MEMORY)?;
    page.resize(count, 0);
    Ok(page)
}

/// The sampled content inside a packed one-texel gutter.
pub(super) fn content(rect: Rect) -> Rect {
    Rect {
        x: rect.x + 1,
        y: rect.y + 1,
        width: rect.width - 2,
        height: rect.height - 2,
    }
}

/// Converts packed drawable pixels to nearest-sampled normalized endpoints.
pub(super) fn uv(rect: Rect, size: Size) -> [f32; 4] {
    [
        rect.x as f32 / size.width as f32,
        rect.y as f32 / size.height as f32,
        (rect.x + rect.width) as f32 / size.width as f32,
        (rect.y + rect.height) as f32 / size.height as f32,
    ]
}

/// Keeps old source-independent locations until an actual packing candidate commits.
#[derive(Clone)]
pub(super) struct Layout {
    /// Full texture dimensions selected for this immutable snapshot.
    pub(super) size: Size,
    /// Incremental packing state for these exact placements.
    packer: Packer,
    /// Padded rectangles indexed by logical bitmap identity.
    pub(super) rects: BTreeMap<EntryKey, Rect>,
    /// Complete imported baked image including its duplicated edge, if used as the main page.
    pub(super) bake: Option<Rect>,
}

impl Layout {
    /// Starts a size trial with no native allocations or copied pixels.
    fn empty(size: Size) -> Result<Self, NcStatus> {
        rgba_bytes(size)?;
        Ok(Self {
            size,
            packer: Packer::new(size.width, size.height),
            rects: BTreeMap::new(),
            bake: None,
        })
    }

    /// Leaves the previous skyline untouched if this individual entry does not fit.
    fn place(&mut self, key: EntryKey, size: Size) -> bool {
        if self.rects.contains_key(&key) {
            return true;
        }
        let Some(rect) = pack(&mut self.packer, size) else {
            return false;
        };
        self.rects.insert(key, rect);
        true
    }

    /// Copies the authoritative stage-one pixels for this layout only.
    pub(super) fn compose(&self, sources: &Sources, baked: Option<&Bitmap>) -> Result<Vec<u8>, NcStatus> {
        let mut pixels = page(self.size)?;
        match (self.bake, baked) {
            (Some(rect), Some(bitmap)) if rect.width - 2 == bitmap.size.width && rect.height - 2 == bitmap.size.height => {
                bitmap.write_padded(self.size, &mut pixels, rect);
            }
            (None, None) => {}
            _ => return Err(NC_E_INVALID_ARG),
        }
        for (&key, &rect) in &self.rects {
            sources.get(key)?.write_padded(self.size, &mut pixels, rect);
        }
        Ok(pixels)
    }
}

/// Adds one explicit texel gutter on each side before applying packer spacing.
fn pack(packer: &mut Packer, size: Size) -> Option<Rect> {
    packer.pack(size.width.checked_add(2)?, size.height.checked_add(2)?, false)
}

/// Main page working set. Scores are credited only after a successful output frame.
pub(super) struct Residency {
    /// Fixed requested main page extent.
    size: Size,
    /// Padded bake dimensions depend only on the installed immutable bundle.
    bake: Size,
    /// Last published geometry, paired with the compositor's current texture.
    pub(super) current: Option<Layout>,
    /// Credits indexed by resident identity.
    uses: BTreeMap<EntryKey, Use>,
    /// Number of successful submitted frames.
    frames: u64,
}

/// Age-decayed successful visible frame usage.
#[derive(Clone, Copy, Default)]
struct Use {
    /// Saturating score as of the most recently touched age bucket.
    score: u8,
    /// Last successful use, or zero for no use yet.
    last: u64,
}

impl Use {
    /// Halves once per elapsed 64-frame bucket without scanning unused entries each frame.
    fn at(self, frame: u64) -> u8 {
        self.score.checked_shr((frame / 64 - self.last / 64).min(8) as u32).unwrap_or(0)
    }
}

impl Residency {
    /// Validates the configured main page and pins the bake at the first skyline location.
    pub(super) fn new(size: Size, bake: Size) -> Result<Self, NcStatus> {
        rgba_bytes(bake)?;
        let state = Self {
            size,
            bake,
            current: None,
            uses: BTreeMap::new(),
            frames: 0,
        };
        state.empty()?;
        Ok(state)
    }

    /// Every main rebuild places the same baked footprint before any runtime entries.
    fn empty(&self) -> Result<Layout, NcStatus> {
        let mut layout = Layout::empty(self.size)?;
        layout.bake = Some(pack(&mut layout.packer, self.bake).ok_or(NC_E_OUT_OF_RANGE)?);
        Ok(layout)
    }

    /// Tries stable append first, then at most one compact pass retaining all visible hits.
    pub(super) fn plan(&self, sources: &Sources, visible: &[EntryKey]) -> Result<Option<Layout>, NcStatus> {
        let resident = |key: &EntryKey| self.current.as_ref().is_some_and(|layout| layout.rects.contains_key(key));
        if visible.iter().all(resident) {
            return Ok(None);
        }

        let seed = self.empty()?;
        let mut append = self.current.clone().unwrap_or_else(|| seed.clone());
        let mut required = Vec::new();
        let mut pressure = false;
        for &key in visible {
            let size = sources.get(key)?.size;
            if resident(&key) || append.place(key, size) {
                required.push((key, size));
            } else if pack(&mut seed.packer.clone(), size).is_some() {
                // An impossible miss cannot prevent a different visible entry from being admitted.
                required.push((key, size));
                pressure = true;
            }
        }

        if pressure {
            let mut compact = seed;
            required.sort_by_key(|&(key, size)| (std::cmp::Reverse(size.height), std::cmp::Reverse(size.width), key));
            if required.iter().all(|&(key, size)| compact.place(key, size)) {
                if let Some(current) = &self.current {
                    let protected: BTreeSet<_> = required.iter().map(|&(key, _)| key).collect();
                    let mut cold: Vec<_> = current.rects.keys().filter(|key| !protected.contains(key)).copied().collect();
                    cold.sort_by_key(|&key| {
                        let usage = self.uses.get(&key).copied().unwrap_or_default();
                        (std::cmp::Reverse(usage.at(self.frames)), std::cmp::Reverse(usage.last), key)
                    });
                    for key in cold {
                        if !compact.place(key, sources.get(key)?.size) {
                            break;
                        }
                    }
                }
                return Ok(Some(compact));
            }
        }

        let previous = self.current.as_ref().map_or(0, |layout| layout.rects.len());
        Ok((append.rects.len() > previous).then_some(append))
    }

    /// Publishes the matching prepared geometry. Missing old entries lose usage credit.
    pub(super) fn publish(&mut self, layout: Layout) {
        self.uses.retain(|key, _| layout.rects.contains_key(key));
        self.current = Some(layout);
    }

    /// Credits the caller's distinct visible residents after a successful submission.
    pub(super) fn credit(&mut self, visible: &[EntryKey]) {
        self.frames = self.frames.saturating_add(1);
        if let Some(current) = &self.current {
            for &key in visible {
                if current.rects.contains_key(&key) {
                    let usage = self.uses.entry(key).or_default();
                    *usage = Use {
                        score: usage.at(self.frames).saturating_add(1),
                        last: self.frames,
                    };
                }
            }
        }
    }
}

/// Tries source-sheet placements without allocating pixels at intermediate sizes.
pub(super) fn grow_sheet(
    current: Option<&Layout>,
    sources: &Sources,
    additions: &[EntryKey],
    max_side: i32,
    max_bytes: usize,
) -> Result<Option<Layout>, NcStatus> {
    let mut size = current.map_or(Size { width: 64, height: 64 }, |layout| layout.size);
    let admitted = |size: Size| size.width <= max_side && size.height <= max_side && rgba_bytes(size).is_ok_and(|bytes| bytes <= max_bytes);
    if !admitted(size) {
        return Ok(None);
    }
    let mut trial = current.cloned().map_or_else(|| Layout::empty(size), Ok)?;
    for &key in additions {
        sources.get(key)?;
    }
    if additions.iter().all(|&key| trial.place(key, sources.bitmaps[&key].size)) {
        return Ok(Some(trial));
    }

    let mut keys: Vec<_> = current
        .into_iter()
        .flat_map(|layout| layout.rects.keys().copied())
        .chain(additions.iter().copied())
        .collect();
    keys.sort_by_key(|key| {
        let size = sources.bitmaps[key].size;
        (std::cmp::Reverse(size.height), std::cmp::Reverse(size.width), *key)
    });
    keys.dedup();
    loop {
        if size.width == size.height {
            size.width = size.width.checked_mul(2).ok_or(NC_E_OUT_OF_RANGE)?;
        } else {
            size.height = size.height.checked_mul(2).ok_or(NC_E_OUT_OF_RANGE)?;
        }
        if !admitted(size) {
            return Ok(None);
        }
        trial = Layout::empty(size)?;
        if keys.iter().all(|&key| trial.place(key, sources.bitmaps[&key].size)) {
            return Ok(Some(trial));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes every source texel distinguishable from zeroed page padding.
    fn add(sources: &mut Sources, w: i32, h: i32, value: u8) -> EntryKey {
        sources.icon(Size { width: w, height: h }, vec![value; (w * h * 4) as usize]).unwrap()
    }

    /// Growth repacks layout from cached pixels and honors the configured cap.
    #[test]
    fn sheets_grow_width_then_height() {
        let mut sources = Sources::default();
        let mut sheet = None;
        for (i, expect) in [(64, 64), (128, 64), (128, 128), (128, 128), (256, 128)].into_iter().enumerate() {
            let key = add(&mut sources, 40, 40, i as u8 + 1);
            let previous = sheet.take();
            let candidate = grow_sheet(previous.as_ref(), &sources, &[key], 256, SOURCE_BYTES).unwrap().unwrap();
            assert_eq!(candidate.size, Size { width: expect.0, height: expect.1 });
            let pixels = candidate.compose(&sources, None).unwrap();
            for (&entry, &rect) in &candidate.rects {
                let offset = ((rect.y * candidate.size.width + rect.x) * 4) as usize;
                assert_eq!(&pixels[offset..offset + 4], &sources.get(entry).unwrap().rgba().unwrap()[..4]);
            }
            if i == 4 {
                assert!(grow_sheet(previous.as_ref(), &sources, &[key], 128, SOURCE_BYTES).unwrap().is_none());
            }
            sheet = Some(candidate);
        }
    }

    /// Late visible hits stay eligible even when earlier misses require compaction.
    #[test]
    fn pressure_pins_late_hits_and_skips_impossible_misses() {
        let mut sources = Sources::default();
        let a = add(&mut sources, 2, 2, 1);
        let b = add(&mut sources, 2, 2, 2);
        let pin = add(&mut sources, 2, 2, 3);
        let fresh = add(&mut sources, 3, 4, 4);
        let impossible = add(&mut sources, 12, 1, 5);
        let mut resident = Residency::new(Size { width: 12, height: 12 }, Size { width: 2, height: 2 }).unwrap();
        let initial = resident.plan(&sources, &[a, b, pin]).unwrap().unwrap();
        let baked = initial.bake;
        let previous_pin = initial.rects[&pin];
        resident.publish(initial);
        resident.credit(&[pin]);
        assert_eq!(resident.uses[&pin].at(resident.frames), 1);
        assert!(resident.plan(&sources, &[pin]).unwrap().is_none());
        let next = resident.plan(&sources, &[impossible, fresh, pin]).unwrap().unwrap();
        assert_eq!(next.bake, baked);
        assert!(next.rects.contains_key(&fresh));
        assert_ne!(next.rects[&pin], previous_pin);
        assert_eq!(next.rects.len(), 2);
        assert!(!next.rects.contains_key(&impossible));
        assert_eq!(resident.current.as_ref().unwrap().rects[&pin], previous_pin);
        assert_eq!(resident.current.as_ref().unwrap().rects.len(), 3);
    }

    /// If the complete visible set cannot fit, the fitting append prefix retains old UVs.
    #[test]
    fn overflowing_visible_set_keeps_the_fitting_append() {
        let mut sources = Sources::default();
        let keys: Vec<_> = (0..4).map(|value| add(&mut sources, 2, 2, value)).collect();
        let mut resident = Residency::new(Size { width: 12, height: 12 }, Size { width: 2, height: 2 }).unwrap();
        let initial = resident.plan(&sources, &keys[..1]).unwrap().unwrap();
        let fixed = initial.rects[&keys[0]];
        resident.publish(initial);
        let next = resident.plan(&sources, &[keys[1], keys[2], keys[3], keys[0]]).unwrap().unwrap();
        assert_eq!(next.rects[&keys[0]], fixed);
        assert!(next.rects.contains_key(&keys[1]));
        assert!(next.rects.contains_key(&keys[2]));
        assert!(!next.rects.contains_key(&keys[3]));
    }

    /// Copied corners retain each component, including hidden RGB in transparent texels.
    #[test]
    fn gutters_duplicate_straight_rgba_edges() {
        let mut sources = Sources::default();
        let key = sources
            .icon(Size { width: 2, height: 2 }, vec![1, 2, 3, 0, 4, 5, 6, 128, 7, 8, 9, 255, 10, 11, 12, 16])
            .unwrap();
        let layout = grow_sheet(None, &sources, &[key], 64, SOURCE_BYTES).unwrap().unwrap();
        let bytes = layout.compose(&sources, None).unwrap();
        let rect = layout.rects[&key];
        let sample = |x, y| {
            let offset = (((rect.y + y) * layout.size.width + rect.x + x) * 4) as usize;
            &bytes[offset..offset + 4]
        };
        assert_eq!(sample(0, 0), [1, 2, 3, 0]);
        assert_eq!(sample(3, 0), [4, 5, 6, 128]);
        assert_eq!(sample(0, 3), [7, 8, 9, 255]);
        assert_eq!(sample(3, 3), [10, 11, 12, 16]);
        assert_eq!(sample(1, 2), [7, 8, 9, 255]);
    }

    /// Changing residency or source sheets cannot recreate a retained coverage bitmap.
    #[test]
    fn glyph_sources_rasterize_once_and_whitespace_keeps_advance() {
        let mut sources = Sources::default();
        let face = sources.face(include_bytes!("../../../tests/package-inputs/assets/NORMAL.ttf")).unwrap();
        let space = sources.glyph(face, 19, ' ').unwrap();
        assert_eq!(space.key, None);
        assert!(space.metrics.advance_width > 0.0);
        let visible = sources.glyph(face, 19, 'é').unwrap();
        let key = visible.key.unwrap();
        assert_eq!(sources.rasterizations, 0);
        sources.retain_glyph(&visible).unwrap();
        assert!(grow_sheet(None, &sources, &[key], 32, SOURCE_BYTES).unwrap().is_none());
        let sheet = grow_sheet(None, &sources, &[key], 128, SOURCE_BYTES).unwrap().unwrap();
        assert_eq!(sheet.rects.len(), 1);
        let repeated = sources.glyph(face, 19, 'é').unwrap();
        assert_eq!(repeated.key, visible.key);
        assert_eq!(repeated.metrics, visible.metrics);
        sources.retain_glyph(&visible).unwrap();
        assert_eq!(sources.rasterizations, 1);
        assert_eq!(key.pool(), Pool::Font(face, 19));
        assert!(uv(content(sheet.rects[&key]), sheet.size)[0] > 0.0);
    }

    /// A font pool's growing sheets and main-atlas eviction use the same retained coverage.
    #[test]
    fn font_sheet_growth_and_readmission_reuse_coverage() {
        let mut sources = Sources::default();
        let face = sources.face(include_bytes!("../../../tests/package-inputs/assets/NORMAL.ttf")).unwrap();
        let mut sheet = None;
        for scalar in 'A'..='Z' {
            let measured = sources.glyph(face, 48, scalar).unwrap();
            sources.retain_glyph(&measured).unwrap();
            sheet = grow_sheet(sheet.as_ref(), &sources, &[measured.key.unwrap()], 512, SOURCE_BYTES).unwrap();
            assert!(sheet.is_some());
        }
        let sheet = sheet.unwrap();
        assert_eq!(sheet.rects.len(), 26);
        assert!(sheet.size.width >= 128 && sheet.size.height >= 128);

        let measured = sources.glyph(face, 19, 'é').unwrap();
        let key = measured.key.unwrap();
        sources.retain_glyph(&measured).unwrap();
        let mut residency = Residency::new(Size { width: 32, height: 32 }, Size { width: 2, height: 2 }).unwrap();
        residency.publish(residency.plan(&sources, &[key]).unwrap().unwrap());
        let competing = add(&mut sources, 23, 23, 42);
        residency.publish(residency.plan(&sources, &[competing]).unwrap().unwrap());
        assert!(!residency.current.as_ref().unwrap().rects.contains_key(&key));
        sources.retain_glyph(&measured).unwrap();
        let readmitted = residency.plan(&sources, &[key]).unwrap().unwrap();
        assert!(readmitted.rects.contains_key(&key));
        assert_eq!(sources.rasterizations, 27);
    }
}
