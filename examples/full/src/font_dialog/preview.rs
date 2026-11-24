//! One selection-driven font preview, with worker-owned CPU rasterization.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use fontdue::{
    Font, FontSettings,
    layout::{CoordinateSystem, HorizontalAlign, Layout, LayoutSettings, TextStyle, VerticalAlign},
};
use neocogi_com_sdk::{ComPtr, ComRef, NcStatus};
use neocogi_demo_host::Host;
use neocogi_platform_contracts::render::{abi::ITextureFactoryAbi, source::initial_bytes};
use neocogi_ui_contracts::*;

use crate::app::rect;
use super::{catalog::Source, rows::RowTheme};

const MAX_WIDTH: i32 = 512;
const MAX_HEIGHT: i32 = 128;
const PREVIEW_TEXT: &str = "The quick brown fox jumps over the lazy dog.";
/// Keep one glyph scratch allocation bounded independently of the pane.
const MAX_GLYPH_PIXELS: usize = 1024 * 1024;

/// A worker result distinguishes a file failure from a face with no rasterizable specimen.
pub(super) enum PreviewFailure {
    Source,
    Face,
}

/// Exact content and raster bounds. Scrolling never changes this key.
#[derive(Clone, PartialEq)]
pub(super) struct Request {
    pub(super) session: u64,
    pub(super) revision: u64,
    pub(super) source: Source,
    pub(super) points: u16,
    pub(super) size: Size,
}

/// Coverage for the bounded preview pane or one glyph on the worker.
pub(super) struct Mask {
    size: Size,
    coverage: Vec<u8>,
}

impl Mask {
    /// Composites the visible part of a glyph scanline by scanline.
    fn blend(&mut self, glyph: &Self, origin: Point) {
        let Point { x, y } = origin;
        let (min_x, min_y) = (x.max(0), y.max(0));
        let max_x = x.saturating_add(glyph.size.width).min(self.size.width);
        let max_y = y.saturating_add(glyph.size.height).min(self.size.height);
        if min_x >= max_x || min_y >= max_y {
            return;
        }
        for row in min_y..max_y {
            let input = ((row - y) * glyph.size.width + (min_x - x)) as usize;
            let output = (row * self.size.width + min_x) as usize;
            let count = (max_x - min_x) as usize;
            for (target, &alpha) in self.coverage[output..output + count].iter_mut().zip(&glyph.coverage[input..input + count]) {
                let combined = u16::from(alpha) + (u16::from(*target) * (255 - u16::from(alpha)) + 127) / 255;
                *target = combined as u8;
            }
        }
    }

    /// Prepares one exact-size white coverage texture on the existing render owner.
    fn upload(self, host: &Host) -> Result<Image, NcStatus> {
        let rgba = self.coverage.into_iter().flat_map(|alpha| [255, 255, 255, alpha]).collect::<Vec<_>>();
        let target = host.renderer.query::<ITextureFactoryAbi>()?;
        let texture = target.create_texture(self.size, initial_bytes(rgba).borrow()?).map_err(|error| error.status)?;
        Ok(Image { size: self.size, texture })
    }
}

/// Immutable backing retained by a single visible preview.
struct Image {
    size: Size,
    texture: ComPtr<ITextureAbi>,
}

/// Paint states are explicit, including pressure or an unavailable face.
#[derive(Clone)]
enum Display {
    Empty,
    Loading,
    Ready(Rc<Image>),
    Message(&'static str),
}

/// Shared paint-only state. Only the owner installs a new image.
struct PaneState {
    bounds: Cell<Size>,
    display: RefCell<Display>,
}

struct Pane {
    state: Rc<PaneState>,
    theme: Rc<Cell<RowTheme>>,
}

impl LeafContent for Pane {
    const FRAME: WidgetFrame = WidgetFrame::TextInput;

    fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size { width: 1, height: 68 })
    }

    fn paint(&mut self, state: WidgetPaint, painter: &mut Painter<'_>) -> Result<(), NcStatus> {
        let bounds = Size {
            width: state.rect.width.clamp(0, MAX_WIDTH),
            height: state.rect.height.clamp(0, MAX_HEIGHT),
        };
        self.state.bounds.set(bounds);
        // Release the local state borrow before calling any foreign painter method.
        let display = self.state.display.borrow().clone();
        match display {
            Display::Ready(image) if image.size == bounds => painter.texture(
                rect(
                    (state.rect.width - image.size.width) / 2,
                    (state.rect.height - image.size.height) / 2,
                    image.size.width,
                    image.size.height,
                ),
                self.theme.get().preview_ink,
                image.texture.as_com_ref(),
            ),
            Display::Empty => painter.text(state.rect, "Choose a family and enter a size from 1 to 512 pt"),
            Display::Message(text) => painter.text(state.rect, text),
            Display::Loading | Display::Ready(_) => painter.text(state.rect, "Updating preview..."),
        }
    }
}

/// One wanted key plus a deadline. A pending upload failure settles this key exactly once.
pub(super) struct Preview {
    pane: Rc<PaneState>,
    layout: Option<(Size, Size)>,
    request: Option<Request>,
    revision: u64,
    ready_at: f64,
    dispatched: bool,
}

impl Preview {
    /// Builds one fixed pane and its paint-only update handle.
    pub(super) fn create(ui: &Ui, theme: Rc<Cell<RowTheme>>) -> Result<(Self, OwnedWidget<IWidgetAbi>), NcStatus> {
        let pane = Rc::new(PaneState {
            bounds: Cell::new(Size { width: 0, height: 0 }),
            display: RefCell::new(Display::Empty),
        });
        let widget = ui
            .widgets()
            .leaf(Pane { state: pane.clone(), theme }, WidgetOptions::FRAME | WidgetOptions::NO_INTERACT)?;
        Ok((
            Self {
                pane,
                layout: None,
                request: None,
                revision: 0,
                ready_at: 0.,
                dispatched: false,
            },
            widget,
        ))
    }

    /// Discards the previous paint's sample before accepting a result after a resize or theme change.
    pub(super) fn invalidate_bounds(&self) {
        self.pane.bounds.set(Size { width: 0, height: 0 });
    }

    pub(super) fn observe_layout(&mut self, outer: Rect, drawable: Size) {
        let layout = (Size { width: outer.width, height: outer.height }, drawable);
        if self.layout.replace(layout).is_some_and(|previous| previous != layout) {
            self.invalidate_bounds();
        }
    }

    pub(super) fn has_bounds(&self) -> bool {
        let size = self.pane.bounds.get();
        size.width >= 16 && size.height >= 16
    }

    /// Replaces the wanted preview only when the draft face, size or pane bounds change.
    pub(super) fn choose(&mut self, session: u64, choice: Option<(&Source, u16)>, seconds: f64) -> Result<(), NcStatus> {
        let size = self.pane.bounds.get();
        let waiting = choice.is_some();
        let choice = choice.filter(|_| self.has_bounds());
        match (self.request.as_ref(), choice) {
            (Some(current), Some((source, points))) if current.source == *source && current.points == points && current.size == size => return Ok(()),
            (None, None) => {
                self.pane.display.replace(if waiting { Display::Loading } else { Display::Empty });
                return Ok(());
            }
            _ => {}
        }
        let first = self.revision == 0;
        self.revision = self.revision.checked_add(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        self.request = choice.map(|(source, points)| Request {
            session,
            revision: self.revision,
            source: source.clone(),
            points,
            size,
        });
        self.ready_at = if first { seconds } else { seconds + 0.075 };
        self.dispatched = false;
        self.pane.display.replace(if waiting { Display::Loading } else { Display::Empty });
        Ok(())
    }

    /// Dispatch is unique for a key, including while the worker is busy with an older key.
    pub(super) fn next(&mut self, seconds: f64) -> Option<Request> {
        if self.dispatched || seconds < self.ready_at {
            return None;
        }
        let request = self.request.clone()?;
        self.dispatched = true;
        Some(request)
    }

    /// The render owner uploads only a result that still belongs to this draft and session.
    pub(super) fn complete(&self, host: &Host, request: Request, mask: Result<Mask, PreviewFailure>) {
        if !self.matches(&request) {
            return;
        }
        let display = match mask {
            Ok(mask) => match mask.upload(host) {
                Ok(image) => Display::Ready(Rc::new(image)),
                Err(_) => Display::Message("Could not upload the font preview"),
            },
            Err(PreviewFailure::Source) => Display::Message("Could not read this font file"),
            Err(PreviewFailure::Face) => Display::Message("No drawable preview for this font"),
        };
        self.pane.display.replace(display);
    }

    pub(super) fn unavailable(&self) {
        if self.request.is_some() {
            self.message("The font preview worker is unavailable");
        }
    }

    /// Reports a pending or rejected Writer formatting command in the same pane.
    pub(super) fn message(&self, text: &'static str) {
        self.pane.display.replace(Display::Message(text));
    }

    /// All fields are authoritative, including the serial when a user revisits a previous face.
    fn matches(&self, request: &Request) -> bool {
        self.request.as_ref() == Some(request)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn observation(&self) -> (u64, bool) {
        (self.revision, matches!(&*self.pane.display.borrow(), Display::Ready(_)))
    }
}

/// Rasterizes the exact source once. The worker owns face, input bytes and glyph scratch.
pub(super) fn rasterize(request: &Request) -> Result<Mask, PreviewFailure> {
    let (bytes, index) = request.source.read().map_err(|_| PreviewFailure::Source)?;
    rasterize_bytes(request, bytes, index).ok_or(PreviewFailure::Face)
}

fn rasterize_bytes(request: &Request, bytes: impl AsRef<[u8]>, index: u32) -> Option<Mask> {
    let (width, height) = (request.size.width, request.size.height);
    if !(16..=MAX_WIDTH).contains(&width) || !(16..=MAX_HEIGHT).contains(&height) || !(1..=512).contains(&request.points) {
        return None;
    }
    // The English specimen uses individual mapped glyphs.
    let font = Font::from_bytes(
        bytes.as_ref(),
        FontSettings {
            collection_index: index,
            load_substitutions: false,
            ..Default::default()
        },
    )
    .ok()?;
    // A source can change on disk after Fontconfig's catalog was built.
    if PREVIEW_TEXT.chars().any(|scalar| font.lookup_glyph_index(scalar) == 0) {
        return None;
    }
    let pixels = f32::from(request.points) * 96. / 72.;
    let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
    layout.reset(&LayoutSettings {
        x: 6.,
        y: 4.,
        max_width: Some((width - 12) as f32),
        max_height: Some((height - 8) as f32),
        horizontal_align: HorizontalAlign::Center,
        vertical_align: VerticalAlign::Middle,
        ..Default::default()
    });
    layout.append(&[&font], &TextStyle::new(PREVIEW_TEXT, pixels, 0));
    let mut output = Mask {
        size: request.size,
        coverage: vec![0; width as usize * height as usize],
    };
    for glyph in layout.glyphs() {
        let origin = Point { x: glyph.x as i32, y: glyph.y as i32 };
        // Avoid raster scratch for glyphs wholly outside the pane.
        if origin.x >= width || origin.y >= height || origin.x.saturating_add(glyph.width as i32) <= 0 || origin.y.saturating_add(glyph.height as i32) <= 0 {
            continue;
        }
        if let Some(bitmap) = raster_glyph(&font, glyph.key.glyph_index, glyph.key.px, glyph.width, glyph.height) {
            output.blend(&bitmap, origin);
        }
    }
    if output.coverage.iter().any(|&alpha| alpha != 0) {
        return Some(output);
    }

    // A wrapped specimen can miss the entire pane at very large sizes. Crop one glyph at
    // the actual requested size around a covered pixel so the pane still shows real ink.
    for scalar in PREVIEW_TEXT.chars().filter(|scalar| !scalar.is_whitespace()) {
        let index = font.lookup_glyph_index(scalar);
        let metrics = font.metrics_indexed(index, pixels);
        let Some(bitmap) = raster_glyph(&font, index, pixels, metrics.width, metrics.height) else {
            continue;
        };
        let Some((anchor, _)) = bitmap
            .coverage
            .iter()
            .enumerate()
            .filter(|(_, alpha)| **alpha != 0)
            .max_by_key(|(_, alpha)| **alpha)
        else {
            continue;
        };
        let x = cropped_origin(width, bitmap.size.width, anchor as i32 % bitmap.size.width);
        let y = cropped_origin(height, bitmap.size.height, anchor as i32 / bitmap.size.width);
        output.blend(&bitmap, Point { x, y });
        return Some(output);
    }
    None
}

/// Centers a glyph that fits and anchors an oversized crop on an actual covered pixel.
fn cropped_origin(pane: i32, glyph: i32, anchor: i32) -> i32 {
    if glyph <= pane { (pane - glyph) / 2 } else { pane / 2 - anchor }
}

/// Rasterizes one bounded glyph at its exact scale.
fn raster_glyph(font: &Font, index: u16, pixels: f32, width: usize, height: usize) -> Option<Mask> {
    let area = width.checked_mul(height).filter(|area| (1..=MAX_GLYPH_PIXELS).contains(area))?;
    let (metrics, coverage) = font.rasterize_indexed(index, pixels);
    if (metrics.width, metrics.height) != (width, height) || coverage.len() != area {
        return None;
    }
    Some(Mask {
        size: Size {
            width: width as i32,
            height: height as i32,
        },
        coverage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocogi_demo_assets::BundledFont;

    #[test]
    fn large_point_sizes_keep_visible_ink_in_a_small_pane() {
        let request = Request {
            session: 1,
            revision: 1,
            source: Source::Bundled(BundledFont::Sans),
            points: 512,
            size: Size { width: 16, height: 16 },
        };
        let preview = rasterize_bytes(&request, include_bytes!("../../../../assets/NORMAL.ttf"), 0).unwrap();
        assert!(preview.coverage.iter().any(|&alpha| alpha > 0));
        assert_eq!(cropped_origin(16, 100, 42) + 42, 8);
    }

    #[test]
    fn paints_exact_bundled_font_and_size_in_bounded_coverage() {
        let mut request = Request {
            session: 1,
            revision: 1,
            source: Source::Bundled(BundledFont::Sans),
            points: 16,
            size: Size { width: 480, height: 72 },
        };
        let regular = rasterize_bytes(&request, include_bytes!("../../../../assets/NORMAL.ttf"), 0).unwrap();
        assert_eq!(regular.coverage.len(), 480 * 72);
        request.points = 24;
        assert_ne!(
            regular.coverage,
            rasterize_bytes(&request, include_bytes!("../../../../assets/NORMAL.ttf"), 0).unwrap().coverage
        );
        request.points = 16;
        request.source = Source::Bundled(BundledFont::SansBold);
        assert_ne!(
            regular.coverage,
            rasterize_bytes(&request, include_bytes!("../../../../assets/BOLD.ttf"), 0).unwrap().coverage
        );
        request.size.width = 513;
        assert!(rasterize_bytes(&request, include_bytes!("../../../../assets/BOLD.ttf"), 0).is_none());
    }

    #[test]
    fn rasterizes_the_requested_face_in_a_collection() {
        let regular = include_bytes!("../../../../assets/NORMAL.ttf");
        let bold = include_bytes!("../../../../assets/BOLD.ttf");
        let mut collection = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\0\0\0\0\0".to_vec();
        for (index, face) in [regular.as_slice(), bold.as_slice()].into_iter().enumerate() {
            collection.resize(collection.len().next_multiple_of(4), 0);
            let start = collection.len();
            collection[12 + index * 4..16 + index * 4].copy_from_slice(&(start as u32).to_be_bytes());
            collection.extend_from_slice(face);
            let tables = u16::from_be_bytes([face[4], face[5]]);
            // Collection table directories address the whole file, unlike standalone faces.
            for table in 0..usize::from(tables) {
                let field = start + 20 + table * 16;
                let offset = u32::from_be_bytes(collection[field..field + 4].try_into().unwrap());
                collection[field..field + 4].copy_from_slice(&(offset + start as u32).to_be_bytes());
            }
        }
        let request = Request {
            session: 1,
            revision: 1,
            source: Source::Bundled(BundledFont::Sans),
            points: 16,
            size: Size { width: 480, height: 72 },
        };
        for (index, face) in [regular.as_slice(), bold.as_slice()].into_iter().enumerate() {
            let standalone = rasterize_bytes(&request, face, 0).unwrap();
            assert_eq!(rasterize_bytes(&request, &collection, index as u32).unwrap().coverage, standalone.coverage);
        }
        assert!(rasterize_bytes(&request, &collection, 2).is_none());
    }

    #[test]
    fn coalesces_changes_and_rejects_previous_choice_session_and_bounds() {
        let size = Size { width: 480, height: 64 };
        let pane = Rc::new(PaneState {
            bounds: Cell::new(size),
            display: RefCell::new(Display::Empty),
        });
        let mut preview = Preview {
            pane,
            layout: None,
            request: None,
            revision: 0,
            ready_at: 0.,
            dispatched: false,
        };
        let source = Source::Bundled(BundledFont::Sans);
        preview.choose(4, Some((&source, 16)), 0.).unwrap();
        let first = preview.next(0.).unwrap();
        assert!(preview.matches(&first));
        preview.choose(4, Some((&source, 16)), 0.01).unwrap();
        assert!(preview.next(1.).is_none());
        preview.choose(4, Some((&source, 20)), 1.).unwrap();
        preview.choose(4, Some((&source, 16)), 1.05).unwrap();
        assert!(preview.next(1.09).is_none());
        let current = preview.next(1.13).unwrap();
        assert!(!preview.matches(&first));
        assert!(!preview.matches(&Request { session: 3, ..current.clone() }));
        let outer = rect(0, 0, 500, 400);
        preview.observe_layout(outer, size);
        preview.observe_layout(rect(0, 0, 460, 400), size);
        preview.choose(4, Some((&source, 16)), 2.).unwrap();
        assert!(!preview.matches(&current));
        assert!(preview.next(3.).is_none());
    }
}
