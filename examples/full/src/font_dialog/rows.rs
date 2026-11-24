//! Fixed-height, data-backed selector rows inside the ordinary ScrollArea.
use std::{cell::Cell, rc::Rc, sync::Arc};

use neocogi_com_sdk::{ComPtr, ComRef, NC_E_NOT_FOUND, NcStatus, WeakComBox};
use neocogi_ui_contracts::{
    events::{IEventReceiverAbi, activated, choice_changed},
    gfx::{
        AssetTables,
        abi::{ControlRole, SurfaceRole},
    },
    *,
};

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
    pub(super) preview_ink: u32,
}

impl RowTheme {
    /// Resolves the body font and both item colors once for this dialog.
    pub(super) fn read(ui: &Ui) -> Result<Self, NcStatus> {
        let assets = ui.assets()?;
        let tables = AssetTables::read(assets.as_com_ref())?;
        let (index, body) = tables
            .fonts
            .iter()
            .enumerate()
            .find(|(_, font)| tables.name(font.name) == Ok("body"))
            .ok_or(NC_E_NOT_FOUND)?;
        let selected = &tables.controls[ControlRole::Item.raw() as usize].focused.normal;
        let ink = tables.surfaces[SurfaceRole::Window.raw() as usize].normal.content_color;
        let preview_ink = tables.controls[ControlRole::TextInput.raw() as usize].enabled.normal.content_color;
        Ok(Self {
            font: PaintFont { index: index as u32 },
            line_height: body.line_size,
            ink,
            selected_ink: selected.content_color,
            preview_ink,
        })
    }
}

/// A new visible dataset, adopted before the next input or layout.
struct Replacement {
    labels: Vec<Arc<str>>,
    generation: u32,
}

/// The leaf owns the row text. The application publishes a complete replacement through its mailbox.
struct Rows {
    labels: Vec<Arc<str>>,
    generation: u32,
    pending: Rc<Cell<Option<Replacement>>>,
    selected: Rc<Cell<Option<usize>>>,
    theme: Rc<Cell<RowTheme>>,
    host: ComPtr<IWidgetHostAbi>,
    events: ComPtr<IEventReceiverAbi>,
}

impl LeafContent for Rows {
    // Participate in focus and keyboard traversal. Pointer wheel routing belongs to ScrollArea.
    const KEYBOARD: u16 = 1 | 2;

    fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size {
            width: 1,
            height: (self.labels.len() as i32).saturating_mul(ROW_HEIGHT),
        })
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
                }
                .and_then(|index| count.checked_sub(1).map(|last| index.min(last)))
            }
            _ => None,
        };
        if let Some(index) = index.filter(|&index| index < count) {
            let row = (u64::from(self.generation) << 32) | index as u64;
            self.host
                .post_event(self.events.as_com_ref(), choice_changed(ChoiceSelection::Selected(row))?)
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
            let origin = Point {
                x: 4,
                y: row.y + (height - theme.line_height) / 2,
            };
            painter.text_run(theme.font, origin, ink, &self.labels[index])?;
        }
        if state.focused {
            painter.frame_center(rect(0, state.clip.y, 2, state.clip.height), WidgetFrame::Item, WidgetVisualState::Focused)?;
        }
        Ok(())
    }
}

impl DispatchingLeafContent for Rows {
    /// Commits a new dataset without replacing the focusable widget.
    fn dispatch_next(&mut self, context: &mut LeafDispatchContext<'_>) -> Result<bool, NcStatus> {
        let Some(replacement) = self.pending.take() else { return Ok(false) };
        self.labels = replacement.labels;
        self.generation = replacement.generation;
        context.geometry_changed();
        Ok(true)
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
    pending: Rc<Cell<Option<Replacement>>>,
    generation: u32,
    reveal_after_layout: bool,
}

impl Selector {
    /// Creates a single leaf and transfers it into an ordinary framed scroll area.
    pub(super) fn attach(
        ui: &Ui,
        events: &ComPtr<IEventReceiverAbi>,
        theme: Rc<Cell<RowTheme>>,
        labels: Vec<Arc<str>>,
        selected: Option<usize>,
    ) -> Result<(Self, OwnedWidget<ScrollAreaAbi>), NcStatus> {
        let selected = Rc::new(Cell::new(selected));
        let pending = Rc::new(Cell::new(None));
        let rows = Rows {
            labels,
            generation: 0,
            pending: pending.clone(),
            selected: selected.clone(),
            theme,
            host: ui.widgets().host()?,
            events: events.clone(),
        };
        let leaf = ui.widgets().dispatching_leaf(rows, WidgetOptions::NONE)?;
        let identity = leaf.node_interface()?;
        let owner = ui.widgets().scroll_area(leaf, true).map_err(|(status, _)| status)?;
        let scroll = owner.handle();
        Ok((
            Self {
                scroll,
                identity,
                selected,
                pending,
                generation: 0,
                reveal_after_layout: false,
            },
            owner,
        ))
    }

    /// Updates row data while preserving the scroll area and keyboard focus.
    pub(super) fn replace(&mut self, labels: Vec<Arc<str>>, selected: Option<usize>) -> Result<(), NcStatus> {
        let generation = self.generation.checked_add(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        self.scroll.set_offset(Point { x: 0, y: 0 })?;
        self.pending.set(Some(Replacement { labels, generation }));
        self.generation = generation;
        self.selected.set(selected);
        self.reveal_after_layout = selected.is_some();
        Ok(())
    }

    /// Requests reveal after the dispatcher has adopted and measured the replacement rows.
    pub(super) fn reveal_replacement(&mut self) -> Result<bool, NcStatus> {
        if !self.reveal_after_layout {
            return Ok(false);
        }
        self.select(self.selected.get())?;
        self.reveal_after_layout = false;
        Ok(true)
    }

    /// Ignores a choice from a previous dataset even when it made it into the shared queue.
    pub(super) fn decode(&self, row: u64) -> Option<usize> {
        ((row >> 32) == u64::from(self.generation)).then_some(row as u32 as usize)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn scroll_observation(&self) -> Result<(ScrollInfo, Option<i32>), NcStatus> {
        Ok((self.scroll.info()?, self.selected.get().map(|row| row as i32 * ROW_HEIGHT)))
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
