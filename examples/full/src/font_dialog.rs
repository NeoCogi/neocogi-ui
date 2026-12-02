//! Application-owned font chooser with a Qt-style selector layout.
mod catalog;
mod preview;
mod rows;
mod worker;
mod writer;

use std::{cell::Cell, rc::Rc, sync::Arc};

use neocogi_com_sdk::{ComInterface, ComPtr, ComStringExt, NcStatus, ThreadSafe};
use neocogi_demo_host::Host;
use neocogi_ui_contracts::{
    events::{EventMessage, EventOrigin, IEventReceiverAbi},
    gfx::abi::IFontRasterizerAbi,
    *,
};

use crate::app::{append, column, label, rect};
use catalog::{Face, Family, Source};
use preview::Preview;
use rows::{RowTheme, Selector};
use worker::{Job, Reply, Worker};

const SIZES: [u16; 12] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 32, 48];
const INITIAL_SIZE: u16 = 16;
const FLEX: LayoutTrack = LayoutTrack::Flex { weight: 1. };

/// Shared CPU capability that can be invoked on the dialog's worker.
type Rasterizer = ComPtr<IFontRasterizerAbi, ThreadSafe>;

/// Uses the same 96 DPI conversion for both preview and Writer.
fn points_to_pixels(points: u16) -> f32 {
    f32::from(points) * 96. / 72.
}

/// A confirmed choice identifies a face beyond the dialog's lifetime.
pub(super) struct FontChoice {
    pub(super) face: Face,
    pub(super) points: u16,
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

/// Coordinates the modal with the full demo's ordered application dispatch.
pub(super) struct FontDialog {
    session: Option<Session>,
    /// Reuse existing editor-owned sheets when a choice is repeated.
    applied_fonts: Vec<(Source, u16, u64)>,
    next_session: u64,
    /// Provider shared with workers created for this dialog's lifetime.
    rasterizer: Rasterizer,
    worker: Option<Worker>,
    #[cfg(target_os = "linux")]
    discovered: Option<Vec<Face>>,
}

impl FontDialog {
    /// Starts with no open modal or scheduled work.
    pub(super) fn new(rasterizer: Rasterizer) -> Self {
        Self {
            session: None,
            applied_fonts: Vec::new(),
            next_session: 0,
            rasterizer,
            worker: None,
            #[cfg(target_os = "linux")]
            discovered: None,
        }
    }

    /// Opens a hidden modal with its complete tree before assigning visible intent.
    pub(super) fn open(&mut self, ui: &Ui, owner: &ComPtr<IWindowAbi>, queue: &ComPtr<IEventReceiverAbi>) -> Result<(), NcStatus> {
        if self.session.is_some() {
            return Ok(());
        }
        let theme = Rc::new(Cell::new(RowTheme::read(ui)?));
        let id = self.next_session.checked_add(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        let families = catalog::group(Vec::new());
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

        let mut footer = crate::app::row(ui)?;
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
            self.worker = Worker::new(self.rasterizer.clone()).ok();
        }
        Ok(())
    }

    /// Refreshes bundle-local paint data before any row records into the new bundle.
    pub(super) fn refresh_theme(&mut self, ui: &Ui) -> Result<(), NcStatus> {
        if let Some(session) = &mut self.session {
            session.theme.set(RowTheme::read(ui)?);
            session.preview.invalidate_bounds();
        }
        Ok(())
    }

    /// Records Escape or owner withdrawal for post-route teardown.
    pub(super) fn cancel(&mut self) {
        if let Some(session) = &mut self.session
            && !matches!(session.completion, Some(Completion::Applied))
        {
            session.completion = Some(Completion::Cancelled);
        }
    }

    /// Applies a cached sheet immediately or waits for the owned worker result before restoring focus.
    pub(super) fn settle(&mut self, owner: &ComPtr<IWindowAbi>, editor: &mut RichTextAreaWidget) -> Result<bool, NcStatus> {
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
    pub(super) fn reveal_replacements(&mut self) -> Result<bool, NcStatus> {
        let Some(session) = self.session.as_mut().filter(|session| session.completion.is_none()) else {
            return Ok(false);
        };
        let family = session.family_rows.reveal_replacement()?;
        let style = session.style_rows.reveal_replacement()?;
        Ok(family || style)
    }

    #[cfg(test)]
    /// Exercises the actual mounted selector without using theme-dependent pixel coordinates.
    pub(super) fn focus_family(&self) -> Result<(), NcStatus> {
        let session = self.session.as_ref().expect("font dialog must be open");
        session.window.focus_widget(session.family_rows.identity.as_com_ref())
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn focus_style(&self) -> Result<(), NcStatus> {
        let session = self.session.as_ref().expect("font dialog must be open");
        session.window.focus_widget(session.style_rows.identity.as_com_ref())
    }

    #[cfg(test)]
    pub(super) fn focus_size(&self) -> Result<(), NcStatus> {
        let session = self.session.as_ref().expect("font dialog must be open");
        session.window.focus_widget(session.size_rows.identity.as_com_ref())
    }

    #[cfg(test)]
    /// Observes committed modal presence during acceptance tests.
    pub(super) fn is_open(&self) -> bool {
        self.session.is_some()
    }

    #[cfg(all(test, target_os = "linux"))]
    /// Exercises the catalog publication path on hosts with any installed font set.
    pub(super) fn queue_scroll_fixture(&mut self) {
        use neocogi_demo_assets::BundledFont;

        self.session.as_mut().expect("font dialog must be open").catalog_requested = true;
        self.discovered = Some(
            (0..48)
                .map(|index| Face {
                    family: format!("Family {index:02}").into(),
                    style: "Regular".into(),
                    source: Source::Bundled(BundledFont::Mono),
                })
                .collect(),
        );
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn observed_preview(&self) -> Option<(u64, bool, Point, ScrollInfo, Option<i32>)> {
        let session = self.session.as_ref()?;
        let window = session.window.snapshot().ok()?.rect;
        let (info, selected_y) = session.family_rows.scroll_observation().ok()?;
        let (revision, ready) = session.preview.observation();
        Some((revision, ready, Point { x: window.x + 24, y: window.y + 116 }, info, selected_y))
    }

    /// Applies new metadata before layout and input. Existing leaves keep their focus identities.
    #[cfg(target_os = "linux")]
    pub(super) fn publish_catalog(&mut self) -> Result<(), NcStatus> {
        if let Some(session) = self.session.as_mut().filter(|session| session.completion.is_none())
            && let Some(faces) = self.discovered.take().filter(|faces| !faces.is_empty())
        {
            session.replace_catalog(faces)?;
        }
        Ok(())
    }

    /// Schedules only the latest laid-out choice and publishes matched coverage on the render owner.
    pub(super) fn after_update(&mut self, host: &Host, size: Size, seconds: f64) -> Result<(), NcStatus> {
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
                    session.preview.complete(host, key, mask);
                }
            }
            Some(Reply::Writer(id, choice, sheet)) => {
                if let Some(session) = self
                    .session
                    .as_mut()
                    .filter(|session| session.id == id && matches!(session.completion, Some(Completion::Preparing)))
                {
                    if let Some(sheet) = sheet.and_then(|sheet| sheet.upload(host).ok()) {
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
        if let Some(job) = job && !worker.start(job) {
            self.worker = None;
            session.preview.unavailable();
        }
        Ok(())
    }

    /// Handles only current modal and selector identities.
    pub(super) fn handle(&mut self, message: &EventMessage) -> Result<bool, NcStatus> {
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
    fn replace_catalog(&mut self, discovered: Vec<Face>) -> Result<(), NcStatus> {
        let query = self.search.text()?;
        let source = self.selected_face().map(|face| face.source.clone());
        self.families = catalog::group(discovered);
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
