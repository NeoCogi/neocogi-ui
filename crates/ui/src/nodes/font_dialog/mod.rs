//! Provider-owned modal, selection state and phase-ordered font jobs.
mod catalog;
mod preview;
mod raster;
mod rows;
mod worker;
mod writer;

use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, mpsc::Receiver},
};

use neocogi_com_sdk::{
    ComBox, ComInterface, ComPtr, ComRef, ComStringExt, NcCopyFromBufferOffset, NcStatus, WeakComBox, NC_E_DROPPED, NC_E_INVALID_ARG, NC_E_NOT_FOUND,
    NC_E_OUT_OF_RANGE, com_object,
};
use neocogi_platform_contracts::render::abi::ITextureFactoryAbi;
use neocogi_ui_contracts::{
    events::{EventMessage, EventOrigin, IEventReceiverAbi},
    abi::{
        core::UiRuntimeAbi,
        nodes::{FontDialogField, FontPreviewStatus, IFontDialog, IFontDialogAbi, UiFactoryAbi},
    },
    *,
};

use catalog::{Face, Family, Source};
use preview::Preview;
use rows::{RowTheme, Selector};
use worker::{Job, Reply, Worker};

const SIZES: [u16; 12] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 32, 48];
const INITIAL_SIZE: u16 = 16;
const FLEX: LayoutTrack = LayoutTrack::Flex { weight: 1. };

/// Bounds fallback metadata independently of the retained encoded bytes.
const MAX_FALLBACK_FACES: usize = 64;

/// Uses the same 96 DPI conversion for both preview and Writer.
fn points_to_pixels(points: u16) -> f32 {
    f32::from(points) * 96. / 72.
}

/// A confirmed choice identifies a face beyond the dialog's lifetime.
struct FontChoice {
    /// Exact selected font source and collection face.
    face: Face,
    /// Point size before conversion to fractional drawable pixels.
    points: u16,
}

/// Modal acceptance holds Writer's input until the matching font is applied or cancelled.
enum Completion {
    Cancelled,
    Accepted(FontChoice),
    Preparing,
    Prepared(FontChoice, writer::ReadyFont),
    Rejected,
    Applied,
}

/// All weak controls and draft values belong to the current modal only.
struct Session {
    id: u64,
    window: ComPtr<IWindowAbi>,
    theme: Rc<Cell<RowTheme>>,
    families: Vec<Family>,
    filtered: Vec<usize>,
    family: Option<usize>,
    style: usize,
    points: Option<u16>,
    family_rows: Selector,
    style_rows: Selector,
    size_rows: Selector,
    search: TextboxWidget,
    size: TextboxWidget,
    style_value: TextBlockWidget,
    preview: Preview,
    #[cfg(target_os = "linux")]
    catalog_requested: bool,
    ok: ButtonWidget,
    cancel: ButtonWidget,
    completion: Option<Completion>,
}

/// Current chooser session and reusable editor-bound font keys.
struct FontDialog {
    session: Option<Session>,
    /// Reuse existing editor-owned sheets when a choice is repeated.
    applied_fonts: Vec<(Source, u16, u64)>,
    next_session: u64,
    /// Fallback faces registered before the modal opens.
    bundled: Vec<Face>,
    /// Total encoded bytes owned by the face list.
    bundled_bytes: usize,
    worker: Option<Worker>,
    #[cfg(target_os = "linux")]
    discovered: Option<Vec<Face>>,
}

impl FontDialog {
    /// Starts with no open modal or scheduled work.
    fn new() -> Self {
        Self {
            session: None,
            applied_fonts: Vec::new(),
            next_session: 0,
            bundled: Vec::new(),
            bundled_bytes: 0,
            worker: None,
            #[cfg(target_os = "linux")]
            discovered: None,
        }
    }

    /// Opens a hidden modal with its complete tree before assigning visible intent.
    fn open(&mut self, ui: &Ui, owner: &ComPtr<IWindowAbi>, queue: &ComPtr<IEventReceiverAbi>) -> Result<(), NcStatus> {
        if self.session.is_some() {
            return Ok(());
        }
        let theme = Rc::new(Cell::new(RowTheme::read(ui)?));
        let id = self.next_session.checked_add(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        let families = catalog::group(&self.bundled, Vec::new());
        if families.is_empty() {
            return Err(NC_E_NOT_FOUND);
        }
        let mut shell = column(ui)?;
        let mut selectors = ui.widgets().linear(FlowDirection::LeftToRight, CrossSize::Stretch)?;
        let search = ui.widgets().textbox_with_queue("", Some(queue.as_com_ref()))?;
        let search_handle = search.handle();
        let family = families.iter().position(|family| family.name.as_ref() == "Open Sans").unwrap_or(0);
        let (family_rows, family_owner) = Selector::attach(ui, queue, theme.clone(), families.iter().map(|f| f.name.clone()).collect(), Some(family))?;
        append(
            &mut selectors,
            selector_column(ui, "Family", search, family_owner)?,
            LayoutTrack::Flex { weight: 2. },
        )?;

        let style = families[family].default_style();
        let mut style_value = label(ui, &families[family].faces[style].style)?;
        style_value.replace_flags(WidgetOptions::FRAME | WidgetOptions::NO_INTERACT)?;
        let style_value_handle = style_value.handle();
        let (style_rows, style_owner) = Selector::attach(ui, queue, theme.clone(), families[family].styles(), Some(style))?;
        append(&mut selectors, selector_column(ui, "Style", style_value, style_owner)?, FLEX)?;

        let size = ui.widgets().textbox_with_queue(&INITIAL_SIZE.to_string(), Some(queue.as_com_ref()))?;
        let size_handle = size.handle();
        let (size_rows, size_owner) = Selector::attach(
            ui,
            queue,
            theme.clone(),
            SIZES.iter().map(|size| Arc::from(size.to_string())).collect(),
            size_index(INITIAL_SIZE),
        )?;
        append(
            &mut selectors,
            selector_column(ui, "Size (pt)", size, size_owner)?,
            LayoutTrack::Flex { weight: 0.55 },
        )?;
        append(&mut shell, selectors, FLEX)?;

        append(&mut shell, label(ui, "Preview")?, LayoutTrack::Content)?;
        let (preview, pane) = Preview::create(ui, theme.clone())?;
        append(&mut shell, pane, LayoutTrack::Fixed { extent: 68 })?;

        let mut footer = ui.widgets().linear(FlowDirection::LeftToRight, CrossSize::Content)?;
        append(&mut footer, label(ui, "")?, FLEX)?;
        let cancel = ui.widgets().button_with_queue("Cancel", Some(queue.as_com_ref()))?;
        let ok = ui.widgets().button_with_queue("OK", Some(queue.as_com_ref()))?;
        let (cancel_handle, ok_handle) = (cancel.handle(), ok.handle());
        append(&mut footer, cancel, LayoutTrack::Fixed { extent: 72 })?;
        append(&mut footer, ok, LayoutTrack::Fixed { extent: 72 })?;
        append(&mut shell, footer, LayoutTrack::Content)?;

        let outer = owner.snapshot()?.rect;
        let width = outer.width.clamp(1, 568);
        let height = outer.height.clamp(1, 408);
        let bounds = rect(
            outer.x.saturating_add((outer.width - width) / 2),
            outer.y.saturating_add((outer.height - height) / 2),
            width,
            height,
        );
        let window = ui
            .dialog_with_queue(owner.as_com_ref(), "Font", bounds, shell, Some(queue.as_com_ref()))
            .map_err(|(status, _)| status)?;
        let filtered = (0..families.len()).collect();
        self.next_session = id;
        self.session = Some(Session {
            id,
            window,
            theme,
            families,
            filtered,
            family: Some(family),
            style,
            points: Some(INITIAL_SIZE),
            family_rows,
            style_rows,
            size_rows,
            search: search_handle,
            size: size_handle,
            style_value: style_value_handle,
            preview,
            ok: ok_handle,
            cancel: cancel_handle,
            completion: None,
            #[cfg(target_os = "linux")]
            catalog_requested: false,
        });
        let session = self.session.as_ref().expect("just mounted");
        if let Err(status) = session.window.set_visibility(Visibility::Visible) {
            self.cancel();
            self.close()?;
            return Err(status);
        }
        if self.worker.is_none() {
            self.worker = Worker::new().ok();
        }
        Ok(())
    }

    /// Refreshes bundle-local paint data before any row records into the new bundle.
    fn refresh_theme(&mut self, ui: &Ui) -> Result<(), NcStatus> {
        if let Some(session) = &mut self.session {
            session.theme.set(RowTheme::read(ui)?);
            session.preview.invalidate_bounds();
        }
        Ok(())
    }

    /// Records Escape or owner withdrawal for post-route teardown.
    fn cancel(&mut self) {
        if let Some(session) = &mut self.session
            && !matches!(session.completion, Some(Completion::Applied))
        {
            session.completion = Some(Completion::Cancelled);
        }
    }

    /// Applies a cached sheet immediately or waits for the owned worker result before restoring focus.
    fn settle(&mut self, owner: &ComPtr<IWindowAbi>, editor: &mut RichTextAreaWidget) -> Result<bool, NcStatus> {
        let Some(session) = &mut self.session else { return Ok(false) };
        let change = match session.completion.take() {
            Some(Completion::Accepted(choice)) => {
                let Some((_, _, key)) = self
                    .applied_fonts
                    .iter()
                    .find(|(source, points, _)| *source == choice.face.source && *points == choice.points)
                else {
                    session.completion = Some(Completion::Accepted(choice));
                    return Ok(false);
                };
                editor.as_interface_mut().apply_style_change(TextStyleChange::SetCustomFont(*key))
            }
            Some(Completion::Prepared(choice, sheet)) => sheet.apply(editor).map(|key| {
                self.applied_fonts.push((choice.face.source, choice.points, key));
            }),
            Some(Completion::Rejected) => {
                session.resume_draft()?;
                return Ok(true);
            }
            other => {
                session.completion = other;
                return self.close_and_focus(owner, editor);
            }
        };
        if change.is_err() {
            session.resume_draft()?;
            return Ok(true);
        }
        session.completion = Some(Completion::Applied);
        self.close_and_focus(owner, editor)
    }

    fn close_and_focus(&mut self, owner: &ComPtr<IWindowAbi>, editor: &RichTextAreaWidget) -> Result<bool, NcStatus> {
        if !self.close()? {
            return Ok(false);
        }
        let editor = editor.node_interface()?;
        match owner.focus_widget(editor.as_com_ref()) {
            Ok(()) | Err(UI_E_POLICY | UI_E_CLOSED) => Ok(true),
            Err(error) => Err(error),
        }
    }

    /// Closes a completed modal once and returns whether its topology was removed.
    fn close(&mut self) -> Result<bool, NcStatus> {
        let Some(session) = &mut self.session else { return Ok(false) };
        if !matches!(session.completion, Some(Completion::Cancelled | Completion::Applied)) {
            return Ok(false);
        }
        match session.window.close() {
            Ok(()) | Err(UI_E_CLOSED) => {}
            Err(UI_E_BUSY) => return Ok(false),
            Err(_) if matches!(session.window.snapshot(), Err(UI_E_CLOSED)) => {}
            Err(error) => return Err(error),
        }
        self.session = None;
        #[cfg(target_os = "linux")]
        {
            self.discovered = None;
        }
        Ok(true)
    }

    /// Applies scroll requests after replacement datasets have committed their viewport geometry.
    fn reveal_replacements(&mut self) -> Result<bool, NcStatus> {
        let Some(session) = self.session.as_mut().filter(|session| session.completion.is_none()) else {
            return Ok(false);
        };
        let family = session.family_rows.reveal_replacement()?;
        let style = session.style_rows.reveal_replacement()?;
        Ok(family || style)
    }

    /// Applies new metadata before layout and input. Existing leaves keep their focus identities.
    #[cfg(target_os = "linux")]
    fn publish_catalog(&mut self) -> Result<(), NcStatus> {
        if let Some(session) = self.session.as_mut().filter(|session| session.completion.is_none())
            && let Some(faces) = self.discovered.take().filter(|faces| !faces.is_empty())
        {
            session.replace_catalog(&self.bundled, faces)?;
        }
        Ok(())
    }

    /// Schedules only the latest laid-out choice and publishes matched coverage on the render owner.
    fn after_update(&mut self, textures: &ComPtr<ITextureFactoryAbi>, size: Size, seconds: f64) -> Result<(), NcStatus> {
        if let Some(session) = self.session.as_mut().filter(|session| session.completion.is_none()) {
            let window = session.window.snapshot()?.rect;
            let choice = session.choice();
            session.preview.observe_layout(window, size);
            session
                .preview
                .choose(session.id, choice.as_ref().map(|value| (&value.face.source, value.points)), seconds)?;
        }
        let reply = self.worker.as_mut().and_then(Worker::poll);
        match reply {
            Some(Reply::Preview(key, mask)) => {
                if let Some(session) = self.session.as_ref().filter(|session| session.completion.is_none()) {
                    session.preview.complete(textures, key, mask);
                }
            }
            Some(Reply::Writer(id, choice, sheet)) => {
                if let Some(session) = self
                    .session
                    .as_mut()
                    .filter(|session| session.id == id && matches!(session.completion, Some(Completion::Preparing)))
                {
                    if let Some(sheet) = sheet.and_then(|sheet| sheet.upload(textures).ok()) {
                        session.completion = Some(Completion::Prepared(choice, sheet));
                    } else {
                        session.completion = Some(Completion::Rejected);
                    }
                }
            }
            #[cfg(target_os = "linux")]
            Some(Reply::Catalog(id, faces)) if self.session.as_ref().is_some_and(|session| session.id == id) => {
                self.discovered = Some(faces);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Some(Reply::Disconnected) => self.worker = None,
            _ => {}
        }
        let Some(session) = &mut self.session else { return Ok(()) };
        let Some(worker) = &mut self.worker else {
            if matches!(session.completion, Some(Completion::Accepted(_) | Completion::Preparing)) {
                session.completion = Some(Completion::Rejected);
            } else if session.completion.is_none() {
                session.preview.unavailable();
            }
            return Ok(());
        };
        if !worker.idle() {
            return Ok(());
        }
        if matches!(session.completion, Some(Completion::Accepted(_))) {
            let Some(Completion::Accepted(choice)) = session.completion.replace(Completion::Preparing) else {
                unreachable!()
            };
            if !worker.start(Job::Writer(session.id, choice)) {
                self.worker = None;
                session.completion = Some(Completion::Rejected);
            }
            return Ok(());
        }
        if session.completion.is_some() || !session.preview.has_bounds() {
            return Ok(());
        }
        let job = session.preview.next(seconds).map(Job::Preview);
        #[cfg(target_os = "linux")]
        let job = job.or_else(|| {
            if session.catalog_requested {
                return None;
            }
            session.catalog_requested = true;
            Some(Job::Catalog(session.id))
        });
        if let Some(job) = job
            && !worker.start(job)
        {
            self.worker = None;
            session.preview.unavailable();
        }
        Ok(())
    }

    /// Handles only current modal and selector identities.
    fn handle(&mut self, message: &EventMessage) -> Result<bool, NcStatus> {
        let Some(session) = &mut self.session else { return Ok(false) };
        match &message.origin {
            EventOrigin::Service(origin) if origin.same_object(&session.window.downgrade()?) => {
                if message.query::<IWindowCloseRequestedEventAbi>()?.is_some()
                    || message.query::<IWindowHiddenEventAbi>()?.is_some()
                    || message.query::<IWindowDestroyedEventAbi>()?.is_some()
                {
                    self.cancel();
                }
                Ok(true)
            }
            EventOrigin::Widget(origin) if origin.is_alive() && origin.same_object(session.cancel.as_interface()) => {
                if message.query::<IActivatedEventAbi>()?.is_some() {
                    self.cancel();
                }
                Ok(true)
            }
            EventOrigin::Widget(origin) if origin.is_alive() && session.completion.is_none() => {
                if origin.same_object(session.search.as_interface()) {
                    if let Some(event) = message.query::<ITextChangedEventAbi>()? {
                        session.search(&event.text()?.to_string()?)?;
                    }
                } else if origin.same_object(session.size.as_interface()) {
                    if let Some(event) = message.query::<ITextChangedEventAbi>()? {
                        session.points = parse_size(&event.text()?.to_string()?);
                        session.size_rows.select(session.points.and_then(size_index))?;
                        session.refresh()?;
                    } else if message.query::<ITextSubmittedEventAbi>()?.is_some() {
                        session.accept()?;
                    }
                } else if origin.same_object(session.ok.as_interface()) {
                    if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept()?;
                    }
                } else if origin.same_object(&session.family_rows.identity) {
                    if let Some(index) = changed_row(message, &session.family_rows)? {
                        session.family_rows.select(Some(index))?;
                        session.select_family(session.filtered.get(index).copied(), None)?;
                    } else if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept()?;
                    }
                } else if origin.same_object(&session.style_rows.identity) {
                    if let Some(index) = changed_row(message, &session.style_rows)? {
                        session.style = index;
                        session.style_rows.select(Some(index))?;
                        session.refresh()?;
                    } else if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept()?;
                    }
                } else if origin.same_object(&session.size_rows.identity) {
                    if let Some(index) = changed_row(message, &session.size_rows)? {
                        if let Some(&size) = SIZES.get(index) {
                            session.size.set_text(&size.to_string())?;
                            session.points = Some(size);
                            session.size_rows.select(Some(index))?;
                            session.refresh()?;
                        }
                    } else if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept()?;
                    }
                } else {
                    return Ok(false);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

/// Owner-thread controller with a private queue distinct from the application's event inbox.
#[com_object(interfaces(neocogi_ui_contracts::abi::nodes::IFontDialog), ownership = exclusive)]
struct DialogController {
    /// Runtime and matching nodes used to build and restyle the modal.
    ui: Ui,
    /// Parent window used for geometry, modal ownership and focus restoration.
    owner: ComPtr<IWindowAbi>,
    /// Borrowed-lifetime writer target. The controller never owns the widget.
    editor: RichTextAreaWidget,
    /// Renderer capability used only at the post-layout publication boundary.
    textures: ComPtr<ITextureFactoryAbi>,
    /// Current and future modal controls send through this queue.
    queue: ComPtr<IEventReceiverAbi>,
    /// Private, ordered events drained in the application's normal dispatch budget.
    inbox: Receiver<EventMessage>,
    /// Selection, catalog and CPU work state owned by this controller.
    dialog: FontDialog,
}

/// Binds the chooser to the runtime pair and validates the editor's allocating host.
pub(super) fn create(
    runtime: ComRef<'_, UiRuntimeAbi>,
    factory: ComRef<'_, UiFactoryAbi>,
    owner: ComRef<'_, IWindowAbi>,
    editor: WeakComBox<IRichTextAreaAbi>,
    textures: ComRef<'_, ITextureFactoryAbi>,
) -> Result<ComBox<IFontDialogAbi>, NcStatus> {
    let editor = RichTextAreaWidget::from_interface(editor);
    let target_host = editor.node_interface()?.host()?;
    let runtime_host = runtime.construction_host()?.host()?;
    if !target_host.as_com_ref().same_object(runtime_host.as_com_ref()) {
        return Err(UI_E_OWNER);
    }
    let ui = Ui::from_interfaces(runtime.try_add_ref()?, factory.try_add_ref()?)?;
    let (queue, inbox) = neocogi_ui_contracts::events::channel();
    DialogController::into_box(DialogController {
        ui,
        owner: owner.try_add_ref()?,
        editor,
        textures: textures.try_add_ref()?,
        queue,
        inbox,
        dialog: FontDialog::new(),
    })
    .query()
    .map_err(|(status, _candidate)| status)
}

impl IFontDialog for DialogController {
    /// Validates labels and limits before changing the fallback catalog.
    fn add_face(
        &mut self,
        family: NcCopyFromBufferOffset<'_, u8>,
        style: NcCopyFromBufferOffset<'_, u8>,
        font: NcCopyFromBufferOffset<'_, u8>,
        face: u32,
    ) -> Result<(), NcStatus> {
        if self.dialog.session.is_some() {
            return Err(UI_E_BUSY);
        }
        let family = face_label(family)?;
        let style = face_label(style)?;
        if font.offset() != 0 || font.is_empty() {
            return Err(NC_E_INVALID_ARG);
        }
        let bytes = self.dialog.bundled_bytes.checked_add(font.len()).ok_or(NC_E_OUT_OF_RANGE)?;
        if bytes > raster::MAX_FONT_SOURCE_BYTES || self.dialog.bundled.len() == MAX_FALLBACK_FACES {
            return Err(NC_E_OUT_OF_RANGE);
        }
        self.dialog.bundled.push(Face {
            family: family.into(),
            style: style.into(),
            source: Source::Bundled(Arc::from(font.as_slice()), face),
        });
        self.dialog.bundled_bytes = bytes;
        Ok(())
    }

    /// Installs the complete modal before it can receive input.
    fn open(&mut self) -> Result<(), NcStatus> {
        if !self.editor.as_interface().is_alive() {
            return Err(NC_E_DROPPED);
        }
        self.dialog.open(&self.ui, &self.owner, &self.queue)
    }

    /// Defers release until routed widget methods have returned.
    fn cancel(&mut self) -> Result<(), NcStatus> {
        self.dialog.cancel();
        Ok(())
    }

    /// Updates paint resources and adopts new catalog metadata before layout.
    fn before_update(&mut self, theme_changed: bool) -> Result<(), NcStatus> {
        if theme_changed {
            self.dialog.refresh_theme(&self.ui)?;
        }
        #[cfg(target_os = "linux")]
        self.dialog.publish_catalog()?;
        Ok(())
    }

    /// Services one private event per call, then settles pending editing and scroll work.
    fn settle(&mut self) -> Result<bool, NcStatus> {
        if !self.editor.as_interface().is_alive() {
            self.dialog.cancel();
            return self.dialog.close();
        }
        if let Ok(event) = self.inbox.try_recv() {
            self.dialog.handle(&event)?;
            return Ok(true);
        }
        if self.dialog.settle(&self.owner, &mut self.editor)? {
            return Ok(true);
        }
        self.dialog.reveal_replacements()
    }

    /// Works only from committed geometry and a finite elapsed time on the renderer owner.
    fn after_update(&mut self, size: Size, seconds: f64) -> Result<(), NcStatus> {
        if !seconds.is_finite() || seconds < 0. || size.width < 0 || size.height < 0 {
            return Err(NC_E_INVALID_ARG);
        }
        self.dialog.after_update(&self.textures, size, seconds)
    }

    /// Tests logical presence at a settled dispatch boundary.
    fn active(&self) -> Result<bool, NcStatus> {
        Ok(self.dialog.session.is_some())
    }

    /// Returns the live modal for normal window operations.
    fn window(&self) -> Result<ComPtr<IWindowAbi>, NcStatus> {
        Ok(self.dialog.session.as_ref().ok_or(NC_E_NOT_FOUND)?.window.clone())
    }

    /// Focuses the mounted list through the modal's ordinary window contract.
    fn focus(&self, field: FontDialogField) -> Result<(), NcStatus> {
        let session = self.dialog.session.as_ref().ok_or(NC_E_NOT_FOUND)?;
        let selector = match field {
            FontDialogField::Family => &session.family_rows,
            FontDialogField::Style => &session.style_rows,
            FontDialogField::Size => &session.size_rows,
            _ => return Err(NC_E_INVALID_ARG),
        };
        session.window.focus_widget(selector.identity.as_com_ref())
    }

    /// Observes the current preview revision and its drawable readiness.
    fn preview_status(&self) -> Result<FontPreviewStatus, NcStatus> {
        let (revision, ready) = self.dialog.session.as_ref().ok_or(NC_E_NOT_FOUND)?.preview.observation();
        Ok(FontPreviewStatus { revision, ready })
    }
}

impl Drop for DialogController {
    /// Retires an abandoned modal while its runtime is still retained.
    fn drop(&mut self) {
        self.dialog.cancel();
        let _ = self.dialog.close();
    }
}

/// Checks one label before allocating fallback metadata.
fn face_label(field: NcCopyFromBufferOffset<'_, u8>) -> Result<&str, NcStatus> {
    if field.offset() != 0 || !(1..=256).contains(&field.len()) {
        return Err(NC_E_INVALID_ARG);
    }
    let label = std::str::from_utf8(field.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
    if label.trim().is_empty() || label.chars().any(char::is_control) {
        return Err(NC_E_INVALID_ARG);
    }
    Ok(label)
}

/// Creates the dialog's vertical/stretch composite.
fn column(ui: &Ui) -> Result<OwnedWidget<LinearAbi>, NcStatus> {
    ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch)
}

/// Installs a child at the end, disposing rejected ownership after COM returns.
fn append<I: ComInterface>(parent: &mut OwnedWidget<LinearAbi>, child: OwnedWidget<I>, track: LayoutTrack) -> Result<(), NcStatus> {
    let candidate = child.into_interface().query::<IWidgetAbi>().map_err(|(status, _)| status)?;
    let parent = parent.as_interface_mut();
    let index = parent.children()?.child_count()?;
    parent.insert(index, candidate, LinearEdge::new(track)).map_err(|(status, _)| status)
}

/// Builds an ordinary unwrapped text label for the selector.
fn label(ui: &Ui, text: &str) -> Result<OwnedWidget<TextBlockAbi>, NcStatus> {
    ui.widgets().text_block(text, TextWrapping::None)
}

/// Forms one drawable rectangle in the window's coordinate space.
fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect { x, y, width, height }
}

impl Session {
    /// Captures an exact, valid draft once before attempting close.
    fn accept(&mut self) -> Result<(), NcStatus> {
        if let Some(choice) = self.choice() {
            self.search.set_flags(WidgetOptions::NO_INTERACT)?;
            self.size.set_flags(WidgetOptions::NO_INTERACT)?;
            self.completion = Some(Completion::Accepted(choice));
            self.preview.message("Preparing font...");
        }
        Ok(())
    }

    /// Restores draft interaction inside the layout-aware application boundary.
    fn resume_draft(&mut self) -> Result<(), NcStatus> {
        self.search.clear_flags(WidgetOptions::NO_INTERACT)?;
        self.size.clear_flags(WidgetOptions::NO_INTERACT)?;
        self.preview.message("This font or size could not be applied");
        Ok(())
    }

    /// Resolves the current face and size from authoritative catalog indices.
    fn choice(&self) -> Option<FontChoice> {
        Some(FontChoice {
            face: self.selected_face()?.clone(),
            points: self.points?,
        })
    }

    /// Filters metadata and invalidates events from the previous result set.
    fn search(&mut self, query: &str) -> Result<(), NcStatus> {
        let filtered = self.matching_families(query);
        if filtered != self.filtered {
            self.replace_filter(filtered)?;
        }
        if self.family.is_some_and(|family| !self.filtered.contains(&family)) {
            self.select_family(None, None)?;
        }
        Ok(())
    }

    fn matching_families(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.families
            .iter()
            .enumerate()
            .filter(|(_, family)| family.search_name.contains(&query))
            .map(|(index, _)| index)
            .collect()
    }

    fn replace_filter(&mut self, filtered: Vec<usize>) -> Result<(), NcStatus> {
        let selected = self.family.and_then(|selected| filtered.iter().position(|&index| index == selected));
        self.family_rows
            .replace(filtered.iter().map(|&index| self.families[index].name.clone()).collect(), selected)?;
        self.filtered = filtered;
        Ok(())
    }

    /// Keeps the search, size, exact draft face and focused leaf when discovery arrives.
    #[cfg(target_os = "linux")]
    fn replace_catalog(&mut self, bundled: &[Face], discovered: Vec<Face>) -> Result<(), NcStatus> {
        let query = self.search.text()?;
        let source = self.selected_face().map(|face| face.source.clone());
        self.families = catalog::group(bundled, discovered);
        let family = source
            .as_ref()
            .and_then(|source| self.families.iter().position(|family| family.faces.iter().any(|face| face.source == *source)));
        self.family = None;
        self.select_family(family, source.as_ref())?;
        self.replace_filter(self.matching_families(&query))
    }

    /// Selects a family's default face and updates the actual style rows.
    fn select_family(&mut self, family: Option<usize>, source: Option<&Source>) -> Result<(), NcStatus> {
        if family != self.family {
            let (labels, selected) = family.map_or_else(
                || (Vec::new(), None),
                |index| {
                    let family = &self.families[index];
                    let style = source
                        .and_then(|source| family.faces.iter().position(|face| face.source == *source))
                        .unwrap_or_else(|| family.default_style());
                    (family.styles(), Some(style))
                },
            );
            self.style_rows.replace(labels, selected)?;
            self.family = family;
            self.style = selected.unwrap_or(0);
        }
        self.refresh()
    }

    fn selected_face(&self) -> Option<&Face> {
        self.families.get(self.family?)?.faces.get(self.style)
    }

    /// Synchronizes selection readouts and disables acceptance of an incomplete draft.
    fn refresh(&mut self) -> Result<(), NcStatus> {
        let face = self.family.and_then(|index| self.families[index].faces.get(self.style));
        self.style_value.set_text(face.map_or("", |face| face.style.as_ref()))?;
        if face.is_some() && self.points.is_some() {
            self.ok.clear_flags(WidgetOptions::NO_INTERACT)
        } else {
            self.ok.set_flags(WidgetOptions::NO_INTERACT)
        }
    }
}

/// Builds a labeled column with a finite input track and a scrollable data viewport.
fn selector_column<I: ComInterface>(ui: &Ui, title: &str, field: OwnedWidget<I>, list: OwnedWidget<ScrollAreaAbi>) -> Result<OwnedWidget<LinearAbi>, NcStatus> {
    let mut root = column(ui)?;
    append(&mut root, label(ui, title)?, LayoutTrack::Fixed { extent: 22 })?;
    append(&mut root, field, LayoutTrack::Fixed { extent: 29 })?;
    append(&mut root, list, FLEX)?;
    Ok(root)
}

/// Returns the selected row from the existing typed choice event.
fn changed_row(message: &EventMessage, selector: &Selector) -> Result<Option<usize>, NcStatus> {
    let Some(event) = message.query::<IChoiceChangedEventAbi>()? else {
        return Ok(None);
    };
    Ok(match event.selection()? {
        ChoiceSelection::Selected(row) => selector.decode(row),
        _ => None,
    })
}

/// Reports the exact suggestion only when it equals the entered point size.
fn size_index(points: u16) -> Option<usize> {
    SIZES.iter().position(|&size| size == points)
}

/// Parses the complete point size, including intermediate empty or invalid drafts.
fn parse_size(text: &str) -> Option<u16> {
    text.trim().parse::<u16>().ok().filter(|size| (1..=512).contains(size))
}

#[cfg(test)]
mod tests {
    use super::{parse_size, size_index};

    #[test]
    fn point_size_accepts_custom_values_and_clears_invalid_drafts() {
        assert_eq!(parse_size("17"), Some(17));
        assert_eq!(size_index(17), None);
        assert_eq!(size_index(16), Some(6));
        for invalid in ["", "0", "513", "-1", "12pt"] {
            assert_eq!(parse_size(invalid), None);
        }
    }
}
