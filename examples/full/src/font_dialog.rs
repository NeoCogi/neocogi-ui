//! Application-owned font chooser with a Qt-style selector layout.
mod rows;

use std::{cell::Cell, rc::Rc};

use neocogi_com_sdk::{ComInterface, ComPtr, ComStringExt, NcStatus};
use neocogi_ui_contracts::{events::{EventMessage, EventOrigin, IEventReceiverAbi}, *};

use crate::app::{append, column, label, rect};
use rows::{RowTheme, Selector};

const SIZES: [u16; 12] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 32, 48];
const INITIAL_SIZE: u16 = 16;
const FLEX: LayoutTrack = LayoutTrack::Flex { weight: 1. };

/// Exact identity in the bundled source catalog.
#[derive(Clone, Copy)]
enum FaceId {
    Fixedsys,
    OpenSans,
    OpenSansBold,
}

impl FaceId {
    /// The font family and human-readable style for this exact bundled face.
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Fixedsys => ("Fixedsys Excelsior 3.01", "Regular"),
            Self::OpenSans => ("Open Sans", "Regular"),
            Self::OpenSansBold => ("Open Sans", "Bold"),
        }
    }
}

/// One family with exact face identities in style order.
struct Family {
    name: Rc<str>,
    faces: Vec<FaceId>,
}

impl Family {
    /// Snapshots labels for the style selector without changing its face mapping.
    fn styles(&self) -> Vec<Rc<str>> {
        self.faces.iter().map(|face| Rc::from(face.labels().1)).collect()
    }
}

/// A confirmed choice identifies a face beyond the dialog's lifetime.
pub(super) struct FontChoice {
    face: FaceId,
    pub(super) points: u16,
}

impl FontChoice {
    /// Presents the accepted face and size in the demo log.
    pub(super) fn description(&self) -> String {
        let (family, style) = self.face.labels();
        format!("{family} / {style} / {} pt", self.points)
    }
}

/// A terminal decision survives a transient failure to close the modal.
enum Completion {
    Cancelled,
    Accepted(FontChoice),
}

/// All weak controls and draft values belong to the current modal only.
struct Session {
    window: ComPtr<IWindowAbi>,
    queue: ComPtr<IEventReceiverAbi>,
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
    preview: TextBlockWidget,
    ok: ButtonWidget,
    cancel: ButtonWidget,
    completion: Option<Completion>,
}

/// Coordinates the modal with the full demo's ordered application dispatch.
#[derive(Default)]
pub(super) struct FontDialog {
    session: Option<Session>,
    accepted: Option<FontChoice>,
}

impl FontDialog {
    /// Opens a hidden modal with its complete tree before assigning visible intent.
    pub(super) fn open(&mut self, ui: &Ui, owner: &ComPtr<IWindowAbi>, queue: &ComPtr<IEventReceiverAbi>) -> Result<(), NcStatus> {
        if self.session.is_some() {
            return Ok(());
        }
        let theme = Rc::new(Cell::new(RowTheme::read(ui)?));
        let families = [vec![FaceId::Fixedsys], vec![FaceId::OpenSans, FaceId::OpenSansBold]]
            .into_iter().map(|faces| Family { name: faces[0].labels().0.into(), faces }).collect::<Vec<_>>();
        let mut shell = column(ui)?;
        let mut selectors = ui.widgets().linear(FlowDirection::LeftToRight, CrossSize::Stretch)?;
        let search = ui.widgets().textbox_with_queue("", Some(queue.as_com_ref()))?;
        let search_handle = search.handle();
        let family = 1;
        let (family_rows, family_owner) = Selector::attach(ui, queue, theme.clone(), families.iter().map(|f| f.name.clone()).collect(), Some(family))?;
        append(&mut selectors, selector_column(ui, "Family", search, family_owner)?, LayoutTrack::Flex { weight: 2. })?;

        let mut style_value = label(ui, families[family].faces[0].labels().1)?;
        style_value.replace_flags(WidgetOptions::FRAME | WidgetOptions::NO_INTERACT)?;
        let style_value_handle = style_value.handle();
        let (style_rows, style_owner) = Selector::attach(ui, queue, theme.clone(), families[family].styles(), Some(0))?;
        append(&mut selectors, selector_column(ui, "Style", style_value, style_owner)?, FLEX)?;

        let size = ui.widgets().textbox_with_queue(&INITIAL_SIZE.to_string(), Some(queue.as_com_ref()))?;
        let size_handle = size.handle();
        let (size_rows, size_owner) = Selector::attach(
            ui, queue, theme.clone(), SIZES.iter().map(|size| Rc::from(size.to_string())).collect(), size_index(INITIAL_SIZE)
        )?;
        append(&mut selectors, selector_column(ui, "Size (pt)", size, size_owner)?, LayoutTrack::Flex { weight: 0.55 })?;
        append(&mut shell, selectors, FLEX)?;

        append(&mut shell, label(ui, "Preview")?, LayoutTrack::Content)?;
        let mut preview = label(ui, "Open Sans / Regular / 16 pt")?;
        preview.replace_flags(WidgetOptions::FRAME | WidgetOptions::ALIGN_CENTER | WidgetOptions::NO_INTERACT)?;
        let preview_handle = preview.handle();
        append(&mut shell, preview, LayoutTrack::Fixed { extent: 68 })?;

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
        let bounds = rect(outer.x.saturating_add((outer.width - width) / 2), outer.y.saturating_add((outer.height - height) / 2), width, height);
        let window = ui.dialog_with_queue(owner.as_com_ref(), "Font", bounds, shell, Some(queue.as_com_ref())).map_err(|(status, _)| status)?;
        let filtered = (0..families.len()).collect();
        self.session = Some(Session {
            window, queue: queue.clone(), theme, families, filtered, family: Some(family), style: 0, points: Some(INITIAL_SIZE),
            family_rows, style_rows, size_rows, search: search_handle, size: size_handle,
            style_value: style_value_handle, preview: preview_handle, ok: ok_handle, cancel: cancel_handle, completion: None,
        });
        let session = self.session.as_ref().expect("just mounted");
        if let Err(status) = session.window.set_visibility(Visibility::Visible) {
            self.cancel();
            self.settle()?;
            return Err(status);
        }
        Ok(())
    }

    /// Refreshes bundle-local paint data before any row records into the new bundle.
    pub(super) fn refresh_theme(&self, ui: &Ui) -> Result<(), NcStatus> {
        if let Some(session) = &self.session {
            session.theme.set(RowTheme::read(ui)?);
        }
        Ok(())
    }

    /// Records Escape or owner withdrawal for post-route teardown.
    pub(super) fn cancel(&mut self) {
        if let Some(session) = &mut self.session {
            session.completion.get_or_insert(Completion::Cancelled);
        }
    }

    /// Closes a completed modal once and returns whether its topology was removed.
    pub(super) fn settle(&mut self) -> Result<bool, NcStatus> {
        let Some(session) = &mut self.session else { return Ok(false) };
        if session.completion.is_none() {
            return Ok(false);
        }
        match session.window.close() {
            Ok(()) | Err(UI_E_CLOSED) => {}
            Err(UI_E_BUSY) => return Ok(false),
            Err(_) if matches!(session.window.snapshot(), Err(UI_E_CLOSED)) => {}
            Err(error) => return Err(error),
        }
        let session = self.session.take().expect("present while closing");
        if let Some(Completion::Accepted(choice)) = session.completion {
            self.accepted = Some(choice);
        }
        Ok(true)
    }

    /// Removes the exact result after the demo consumes it.
    pub(super) fn take_choice(&mut self) -> Option<FontChoice> {
        self.accepted.take()
    }

    #[cfg(test)]
    /// Exercises the actual mounted selector without using theme-dependent pixel coordinates.
    pub(super) fn focus_family(&self) -> Result<(), NcStatus> {
        let session = self.session.as_ref().expect("font dialog must be open");
        session.window.focus_widget(session.family_rows.identity.as_com_ref())
    }

    /// Handles only current modal and selector identities.
    pub(super) fn handle(&mut self, ui: &Ui, message: &EventMessage) -> Result<bool, NcStatus> {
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
            EventOrigin::Widget(origin) if origin.is_alive() && session.completion.is_none() => {
                if origin.same_object(session.search.as_interface()) {
                    if let Some(event) = message.query::<ITextChangedEventAbi>()? {
                        session.search(ui, &event.text()?.to_string()?)?;
                    }
                } else if origin.same_object(session.size.as_interface()) {
                    if let Some(event) = message.query::<ITextChangedEventAbi>()? {
                        session.points = parse_size(&event.text()?.to_string()?);
                        session.size_rows.select(session.points.and_then(size_index))?;
                        session.refresh()?;
                    } else if message.query::<ITextSubmittedEventAbi>()?.is_some() {
                        session.accept();
                    }
                } else if origin.same_object(session.ok.as_interface()) {
                    if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept();
                    }
                } else if origin.same_object(session.cancel.as_interface()) {
                    if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.completion = Some(Completion::Cancelled);
                    }
                } else if origin.same_object(&session.family_rows.identity) {
                    if let Some(index) = changed_row(message)? {
                        session.family_rows.select(Some(index))?;
                        session.select_family(ui, session.filtered.get(index).copied())?;
                    } else if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept();
                    }
                } else if origin.same_object(&session.style_rows.identity) {
                    if let Some(index) = changed_row(message)? {
                        session.style = index;
                        session.style_rows.select(Some(index))?;
                        session.refresh()?;
                    } else if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept();
                    }
                } else if origin.same_object(&session.size_rows.identity) {
                    if let Some(index) = changed_row(message)? {
                        if let Some(&size) = SIZES.get(index) {
                            session.size.set_text(&size.to_string())?;
                            session.points = Some(size);
                            session.size_rows.select(Some(index))?;
                            session.refresh()?;
                        }
                    } else if message.query::<IActivatedEventAbi>()?.is_some() {
                        session.accept();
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
    fn accept(&mut self) {
        if let Some(choice) = self.choice() {
            self.completion.get_or_insert(Completion::Accepted(choice));
        }
    }

    /// Resolves the current face and size from authoritative catalog indices.
    fn choice(&self) -> Option<FontChoice> {
        let family = self.families.get(self.family?)?;
        Some(FontChoice {
            face: *family.faces.get(self.style)?,
            points: self.points?,
        })
    }

    /// Filters metadata and replaces one leaf, invalidating events from the old result set.
    fn search(&mut self, ui: &Ui, query: &str) -> Result<(), NcStatus> {
        let query = query.trim().to_lowercase();
        let filtered = self.families.iter().enumerate()
            .filter(|(_, family)| family.name.to_lowercase().contains(&query))
            .map(|(index, _)| index).collect::<Vec<_>>();
        if filtered == self.filtered {
            return Ok(());
        }
        let selected = self.family.and_then(|selected| filtered.iter().position(|&index| index == selected));
        self.family_rows.replace(ui, &self.queue, filtered.iter().map(|&index| self.families[index].name.clone()).collect(), selected)?;
        self.filtered = filtered;
        if selected.is_none() {
            self.select_family(ui, None)?;
        }
        Ok(())
    }

    /// Selects a family's default face and updates the actual style rows.
    fn select_family(&mut self, ui: &Ui, family: Option<usize>) -> Result<(), NcStatus> {
        if family != self.family {
            let labels = family.map_or_else(Vec::new, |index| self.families[index].styles());
            let regular = labels.iter().position(|style| style.as_ref() == "Regular").unwrap_or(0);
            self.style_rows.replace(ui, &self.queue, labels, family.map(|_| regular))?;
            self.family = family;
            self.style = regular;
        }
        self.refresh()
    }

    /// Synchronizes selection readouts and disables acceptance of an incomplete draft.
    fn refresh(&mut self) -> Result<(), NcStatus> {
        let style = self.family.and_then(|index| self.families[index].faces.get(self.style));
        self.style_value.set_text(style.map_or("", |face| face.labels().1))?;
        if let Some(choice) = self.choice() {
            self.ok.clear_flags(WidgetOptions::NO_INTERACT)?;
            self.preview.set_text(&choice.description())
        } else {
            self.ok.set_flags(WidgetOptions::NO_INTERACT)?;
            self.preview.set_text("Select a family and enter a size from 1 to 512 pt")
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
fn changed_row(message: &EventMessage) -> Result<Option<usize>, NcStatus> {
    let Some(event) = message.query::<IChoiceChangedEventAbi>()? else { return Ok(None) };
    Ok(match event.selection()? {
        ChoiceSelection::Selected(index) => usize::try_from(index).ok(),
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
