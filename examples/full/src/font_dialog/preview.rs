//! One selection-driven font preview, with worker-owned CPU rasterization.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use neocogi_com_sdk::{ComPtr, ComRef, NcCopyFromBufferOffset, NcOutputBuffer, NcStatus};
use neocogi_demo_host::Host;
use neocogi_platform_contracts::render::{abi::ITextureFactoryAbi, source::initial_bytes};
use neocogi_ui_contracts::*;

use crate::app::rect;
use super::{Rasterizer, catalog::Source, points_to_pixels, rows::RowTheme};
use neocogi_ui_contracts::gfx::abi::{MAX_FONT_PREVIEW_HEIGHT, MAX_FONT_PREVIEW_WIDTH, MIN_FONT_PREVIEW_SIDE};

const PREVIEW_TEXT: &str = "The quick brown fox jumps over the lazy dog.";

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

/// Owned preview coverage returned by the worker for texture upload.
pub(super) struct Mask {
    /// Exact pane extent used by the request.
    size: Size,
    /// Tightly packed coverage copied out of the GFX call.
    coverage: Vec<u8>,
}

impl Mask {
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
            width: state.rect.width.clamp(0, MAX_FONT_PREVIEW_WIDTH),
            height: state.rect.height.clamp(0, MAX_FONT_PREVIEW_HEIGHT),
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
        size.width >= MIN_FONT_PREVIEW_SIDE && size.height >= MIN_FONT_PREVIEW_SIDE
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

/// Asks GFX for coverage of the selected face on the worker's calling thread.
pub(super) fn rasterize(rasterizer: &Rasterizer, request: &Request) -> Result<Mask, PreviewFailure> {
    let (bytes, index) = request.source.read().map_err(|_| PreviewFailure::Source)?;
    let mut output = NcOutputBuffer::new();
    let count = (request.size.width * request.size.height) as usize;
    rasterizer.preview(
        NcCopyFromBufferOffset::new(0, bytes.as_ref()),
        index,
        points_to_pixels(request.points),
        request.size,
        NcCopyFromBufferOffset::new(0, PREVIEW_TEXT.as_bytes()),
        output.output(0, count),
    ).map_err(|_| PreviewFailure::Face)?;
    if output.len() != count {
        return Err(PreviewFailure::Face);
    }
    Ok(Mask { size: request.size, coverage: output.into_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocogi_demo_assets::BundledFont;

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
