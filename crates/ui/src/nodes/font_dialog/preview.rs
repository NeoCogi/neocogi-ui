//! One selection-driven font preview, with worker-owned CPU rasterization.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use neocogi_com_sdk::{ComPtr, ComRef, NcStatus};
use neocogi_platform_contracts::render::{abi::ITextureFactoryAbi, source::initial_bytes};
use neocogi_ui_contracts::*;

use super::{catalog::{FontSnapshot, Source}, points_to_pixels, rect, rows::RowTheme};
use super::raster::{self, MAX_FONT_PREVIEW_HEIGHT, MAX_FONT_PREVIEW_WIDTH, MIN_FONT_PREVIEW_SIDE};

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
    /// Tightly packed coverage owned by this completed worker result.
    coverage: Vec<u8>,
}

/// Completed coverage and the immutable source that produced it.
pub(super) struct Sample {
    snapshot: FontSnapshot,
    mask: Mask,
}

impl Mask {
    /// Prepares one exact-size white coverage texture on the existing render owner.
    fn upload(self, textures: &ComPtr<ITextureFactoryAbi>, snapshot: FontSnapshot) -> Result<Image, NcStatus> {
        let rgba = self.coverage.into_iter().flat_map(|alpha| [255, 255, 255, alpha]).collect::<Vec<_>>();
        let texture = textures
            .create_texture(self.size, initial_bytes(rgba).borrow()?)
            .map_err(|error| error.status)?;
        Ok(Image { size: self.size, texture, snapshot })
    }
}

/// Immutable backing retained by a single visible preview.
struct Image {
    size: Size,
    texture: ComPtr<ITextureAbi>,
    /// Retained only as long as this preview can be accepted.
    snapshot: FontSnapshot,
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
    pub(super) fn complete(&self, textures: &ComPtr<ITextureFactoryAbi>, request: Request, sample: Result<Sample, PreviewFailure>) {
        if !self.matches(&request) {
            return;
        }
        let display = match sample {
            Ok(sample) => match sample.mask.upload(textures, sample.snapshot) {
                Ok(image) => Display::Ready(Rc::new(image)),
                Err(_) => Display::Message("Could not upload the font preview"),
            },
            Err(PreviewFailure::Source) => Display::Message("Could not read this font file"),
            Err(PreviewFailure::Face) => Display::Message("No drawable preview for this font"),
        };
        self.pane.display.replace(display);
    }

    /// Returns the exact source behind a ready preview of the current choice. A prior face or size cannot supply it.
    pub(super) fn snapshot(&self, source: &Source, points: u16) -> Option<FontSnapshot> {
        let request = self.request.as_ref()?;
        if request.source == *source && request.points == points
            && let Display::Ready(image) = &*self.pane.display.borrow()
        {
            return Some(image.snapshot.clone());
        }
        None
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

    /// Reports readiness only while the matching specimen is drawable.
    pub(super) fn observation(&self) -> (u64, bool) {
        (self.revision, matches!(&*self.pane.display.borrow(), Display::Ready(_)))
    }
}

/// Loads the exact face and fills one bounded plane on the worker.
pub(super) fn rasterize(request: &Request) -> Result<Sample, PreviewFailure> {
    let snapshot = request.source.snapshot().map_err(|_| PreviewFailure::Source)?;
    let pixels = points_to_pixels(request.points);
    let font = raster::load(&snapshot.bytes, snapshot.index, pixels).map_err(|_| PreviewFailure::Face)?;
    let coverage = raster::preview::rasterize(&font, pixels, request.size, PREVIEW_TEXT).ok_or(PreviewFailure::Face)?;
    Ok(Sample { snapshot, mask: Mask { size: request.size, coverage } })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A laid-out pane with no prior requests or upload state.
    fn laid_out_preview(size: Size) -> Preview {
        let pane = Rc::new(PaneState {
            bounds: Cell::new(size),
            display: RefCell::new(Display::Empty),
        });
        Preview {
            pane,
            layout: None,
            request: None,
            revision: 0,
            ready_at: 0.,
            dispatched: false,
        }
    }

    #[test]
    fn coalesces_changes_and_rejects_previous_choice_session_and_bounds() {
        let size = Size { width: 480, height: 64 };
        let mut preview = laid_out_preview(size);
        let source = Source::Bundled(std::sync::Arc::from([0u8]), 0);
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

    #[cfg(target_os = "linux")]
    mod installed {
        use super::*;
        use crate::nodes::font_dialog::{AppliedFont, FontChoice, cached_font, writer};
        use neocogi_com_sdk::{ComBox, NcValueRef, NC_E_NOINTERFACE, com_object};
        use neocogi_platform_contracts::render::abi::{
            IRenderDriverBound, IRenderDriverIdentityAbi, ITextureCreationResultAbi, ITextureFactory,
            InitialGpuData, RenderError, texture_creation_result,
        };
        use std::{fs, sync::Arc};

        /// Texture used to exercise the real preview upload and Ready transition without a display.
        #[com_object(interfaces(ITexture))]
        struct TestTexture(Size);

        impl IRenderDriverBound for TestTexture {
            fn driver_identity(&self) -> Result<ComPtr<IRenderDriverIdentityAbi>, NcStatus> { Err(NC_E_NOINTERFACE) }
        }

        impl ITexture for TestTexture {
            fn size(&self) -> Result<Size, NcStatus> { Ok(self.0) }
        }

        /// A CPU factory that accepts the chooser's actual upload through the COM boundary.
        #[com_object(interfaces(ITextureFactory))]
        struct TestTextures;

        impl IRenderDriverBound for TestTextures {
            fn driver_identity(&self) -> Result<ComPtr<IRenderDriverIdentityAbi>, NcStatus> { Err(NC_E_NOINTERFACE) }
        }

        impl ITextureFactory for TestTextures {
            fn create_texture_result(&self, size: Size, _: NcValueRef<'_, InitialGpuData>) -> Result<ComBox<ITextureCreationResultAbi>, NcStatus> {
                Ok(texture_creation_result(TestTexture::from_value(TestTexture(size)).query().map_err(RenderError::from)))
            }
        }

        #[test]
        fn installed_preview_and_writer_share_bytes_and_do_not_reuse_replaced_faces() {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("selected.ttf");
            let regular = include_bytes!("../../../tests/package-inputs/assets/NORMAL.ttf");
            let bold = include_bytes!("../../../tests/package-inputs/assets/BOLD.ttf");
            fs::write(&path, regular).unwrap();
            let source = Source::Installed { path: Arc::new(path.clone()), collection_index: 0 };
            let pane = Size { width: 480, height: 64 };
            let textures = TestTextures::from_value(TestTextures).query().unwrap();
            let render_sample = |session| {
                let mut preview = laid_out_preview(pane);
                preview.choose(session, Some((&source, 16)), 0.).unwrap();
                let request = preview.next(0.).unwrap();
                let sample = rasterize(&request);
                let coverage = sample.as_ref().ok().unwrap().mask.coverage.clone();
                preview.complete(&textures, request, sample);
                assert!(preview.observation().1);
                assert!(preview.snapshot(&source, 20).is_none());
                (preview, coverage)
            };
            let (first, regular_coverage) = render_sample(1);
            let replacement = directory.path().join("replacement.ttf");
            fs::write(&replacement, bold).unwrap();
            fs::rename(replacement, path).unwrap();

            let prepare = |previewed| writer::rasterize(FontChoice { source: source.clone(), previewed, points: 16 }).unwrap();
            let accepted = prepare(first.snapshot(&source, 16));
            let regular_font = raster::load(regular, 0, points_to_pixels(16)).unwrap();
            let expected = raster::sheet::rasterize(&regular_font, points_to_pixels(16)).unwrap();
            assert_eq!(accepted.sheet.pixels, expected.pixels, "Apply should keep the bytes behind the visible preview");
            let old = [AppliedFont { revision: accepted.revision, key: 7, points: accepted.points }];

            let (later, bold_coverage) = render_sample(2);
            assert_ne!(bold_coverage, regular_coverage);
            let replacement = prepare(later.snapshot(&source, 16));
            assert_eq!(cached_font(&old, &replacement.revision, 16), None);
            assert_eq!(cached_font(&old, &first.snapshot(&source, 16).unwrap().revision(), 16), Some(7));
            assert_eq!(replacement.sheet.pixels, prepare(None).sheet.pixels);
            assert_ne!(replacement.sheet.pixels, expected.pixels);
        }
    }
}
