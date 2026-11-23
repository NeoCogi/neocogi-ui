//! Fixed-height, data-backed selector rows inside the ordinary ScrollArea.
use std::{cell::Cell, rc::Rc};

use neocogi_com_sdk::{ComPtr, ComRef, NC_E_NOT_FOUND, NcStatus, WeakComBox};
use neocogi_ui_contracts::{events::{IEventReceiverAbi, activated, choice_changed}, gfx::{AssetTables, abi::{ControlRole, SurfaceRole}}, *};

use crate::app::rect;

/// Every selector uses the same row pitch across scroll and theme changes.
pub(super) const ROW_HEIGHT: i32 = 24;

/// Theme values from the bundle already installed when the modal opens.
#[derive(Clone, Copy)]
pub(super) struct RowTheme {
    font: PaintFont,
    line_height: i32,
    ink: u32,
    selected_ink: u32,
}

impl RowTheme {
    /// Resolves the body font and both item colors once for this dialog.
    pub(super) fn read(ui: &Ui) -> Result<Self, NcStatus> {
        let assets = ui.assets()?;
        let tables = AssetTables::read(assets.as_com_ref())?;
        let (index, body) = tables.fonts.iter().enumerate()
            .find(|(_, font)| tables.name(font.name) == Ok("body"))
            .ok_or(NC_E_NOT_FOUND)?;
        let selected = &tables.controls[ControlRole::Item.raw() as usize].focused.normal;
        let ink = tables.surfaces[SurfaceRole::Window.raw() as usize].normal.content_color;
        Ok(Self {
            font: PaintFont { index: index as u32 },
            line_height: body.line_size,
            ink,
            selected_ink: selected.content_color,
        })
    }
}

/// The application edits only the selected index. The leaf owns the immutable row text.
struct Rows {
    labels: Vec<Rc<str>>,
    selected: Rc<Cell<Option<usize>>>,
    theme: Rc<Cell<RowTheme>>,
    host: ComPtr<IWidgetHostAbi>,
    events: ComPtr<IEventReceiverAbi>,
}

impl LeafContent for Rows {
    // Participate in focus and keyboard traversal. Pointer wheel routing belongs to ScrollArea.
    const KEYBOARD: u16 = 1 | 2;

    fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size { width: 1, height: (self.labels.len() as i32).saturating_mul(ROW_HEIGHT) })
    }

    fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
        let count = self.labels.len();
        let selected = self.selected.get();
        let index = match event {
            WidgetEvent::Down { position, buttons } if buttons & 1 != 0 && state.clicked => {
                usize::try_from(position.y / ROW_HEIGHT).ok().filter(|_| position.y >= 0)
            }
            WidgetEvent::Key(stroke) if state.focused && matches!(stroke.action, KeyAction::Pressed { .. }) => {
                let page = (state.clip.height / ROW_HEIGHT).max(1) as usize;
                match stroke.key {
                    KeyCode::ArrowUp => Some(selected.map_or(0, |index| index.saturating_sub(1))),
                    KeyCode::ArrowDown => Some(selected.map_or(0, |index| index.saturating_add(1))),
                    KeyCode::Home => Some(0),
                    KeyCode::End => count.checked_sub(1),
                    KeyCode::PageUp => Some(selected.map_or(0, |index| index.saturating_sub(page))),
                    KeyCode::PageDown => Some(selected.map_or(0, |index| index.saturating_add(page))),
                    KeyCode::Enter if matches!(stroke.action, KeyAction::Pressed { repeat: false }) => {
                        self.host.post_event(self.events.as_com_ref(), activated()?).map_err(|(status, _)| status)?;
                        None
                    }
                    _ => None,
                }.and_then(|index| count.checked_sub(1).map(|last| index.min(last)))
            }
            _ => None,
        };
        if let Some(index) = index.filter(|&index| index < count) {
            self.host.post_event(self.events.as_com_ref(), choice_changed(ChoiceSelection::Selected(index as u64))?)
                .map_err(|(status, _)| status)?;
        }
        Ok(GeometryChange::NoChange)
    }

    fn paint(&mut self, state: WidgetPaint, painter: &mut Painter<'_>) -> Result<(), NcStatus> {
        let selected = self.selected.get();
        let theme = self.theme.get();
        let height = ROW_HEIGHT;
        for index in visible_rows(state.clip.y, state.clip.height, height, self.labels.len()) {
            let row = rect(0, index as i32 * height, state.rect.width, height);
            let mut painter = painter.clipped(row)?;
            let ink = if selected == Some(index) {
                painter.frame_center(row, WidgetFrame::Item, WidgetVisualState::Focused)?;
                theme.selected_ink
            } else {
                theme.ink
            };
            let origin = Point { x: 4, y: row.y + (height - theme.line_height) / 2 };
            painter.text_run(theme.font, origin, ink, &self.labels[index])?;
        }
        if state.focused {
            painter.frame_center(rect(0, state.clip.y, 2, state.clip.height), WidgetFrame::Item, WidgetVisualState::Focused)?;
        }
        Ok(())
    }
}

/// Returns exactly the intersecting rows, including partially visible end rows.
fn visible_rows(top: i32, clipped: i32, height: i32, count: usize) -> std::ops::Range<usize> {
    if clipped <= 0 {
        return 0..0;
    }
    let top = i64::from(top);
    let height = i64::from(height);
    let start = (top.max(0) / height) as usize;
    let end = ((top + i64::from(clipped)).max(0) + height - 1) / height;
    start.min(count)..(end as usize).min(count)
}

/// A mounted selector has one event identity, one selection snapshot and ordinary scrollbar state.
pub(super) struct Selector {
    scroll: ScrollAreaWidget,
    pub(super) identity: WeakComBox<IWidgetAbi>,
    selected: Rc<Cell<Option<usize>>>,
    theme: Rc<Cell<RowTheme>>,
}

impl Selector {
    /// Creates a single leaf and transfers it into an ordinary framed scroll area.
    pub(super) fn attach(
        ui: &Ui,
        events: &ComPtr<IEventReceiverAbi>,
        theme: Rc<Cell<RowTheme>>,
        labels: Vec<Rc<str>>,
        selected: Option<usize>,
    ) -> Result<(Self, OwnedWidget<ScrollAreaAbi>), NcStatus> {
        let selected = Rc::new(Cell::new(selected));
        let rows = Rows { labels, selected: selected.clone(), theme: theme.clone(), host: ui.widgets().host()?, events: events.clone() };
        let leaf = ui.widgets().leaf(rows, WidgetOptions::NONE)?;
        let identity = leaf.node_interface()?;
        let owner = ui.widgets().scroll_area(leaf, true).map_err(|(status, _)| status)?;
        let scroll = owner.handle();
        Ok((Self { scroll, identity, selected, theme }, owner))
    }

    /// Replaces the one content leaf when its dataset changes. Stale events keep the old identity.
    pub(super) fn replace(
        &mut self,
        ui: &Ui,
        events: &ComPtr<IEventReceiverAbi>,
        labels: Vec<Rc<str>>,
        selected: Option<usize>,
    ) -> Result<(), NcStatus> {
        let selection = Rc::new(Cell::new(selected));
        let rows = Rows { labels, selected: selection.clone(), theme: self.theme.clone(), host: ui.widgets().host()?, events: events.clone() };
        let leaf = ui.widgets().leaf(rows, WidgetOptions::NONE)?;
        let identity = leaf.node_interface()?;
        self.scroll.replace_content(leaf).map_err(|(status, _)| status)?;
        self.identity = identity;
        self.selected = selection;
        self.scroll.set_offset(Point { x: 0, y: 0 })?;
        self.select(selected)
    }

    /// Publishes a selected row for paint and ensures the keyboard-selected row is visible.
    pub(super) fn select(&mut self, index: Option<usize>) -> Result<(), NcStatus> {
        self.selected.set(index);
        if let Some(index) = index {
            self.scroll.reveal(rect(0, (index as i32).saturating_mul(ROW_HEIGHT), 1, ROW_HEIGHT))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::visible_rows;

    #[test]
    fn computes_only_clipped_rows_even_far_down_the_list() {
        assert_eq!(visible_rows(48_007, 47, 24, 10_000), 2_000..2_003);
        assert_eq!(visible_rows(72, 24, 24, 4), 3..4);
        assert_eq!(visible_rows(96, 24, 24, 4), 4..4);
        assert_eq!(visible_rows(0, 0, 24, 4), 0..0);
    }
}
