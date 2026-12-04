//! A focusable scrolling editor that owns its document, text layout and input.

mod layout;
#[path = "rich_text_area/fonts.rs"]
pub(super) mod fonts;

use std::rc::Rc;

use neocogi_com_sdk::{ComBox, ComPtr, ComRef, INcStringAbi, NC_E_INVALID_ARG, NcCopyFromBufferOffset, NcOutputWriter, NcStatus, NcString};
use neocogi_ui::abi::core::{GeometryChange, IChildrenEditorAbi, IEvent, IEventAbi, IEventReceiverAbi, ITextureAbi, IWidgetHostAbi, TextWrapping};
use neocogi_ui::abi::nodes::{
    IRichTextArea, IRichTextAreaAbi, IRichTextChangedEvent, IRichTextFontAbi, IRichTextSnapshot, IRichTextSnapshotAbi, ParagraphAlignment, TextBackground, TextForeground,
    TextFontMetrics, TextSelection, TextStyle, TextStyleChange, TextStyleSpan,
};
use neocogi_ui::gfx::abi::AssetGlyph;

use crate::nodes::widget_object::{
    HostedWidget, SharedAssets, WidgetAlgorithm, WidgetRuntime, direct_container_layout_impl, direct_scrolling_impl, direct_widget_phase_impl,
};
use crate::nodes::{
    AtlasHandle, Change, Color, Constraints, ContainerLayoutCtx, ContainerWidget, ControlRole, ControlState, Dimensioni, Key, KeyEvent, KeyboardBehavior,
    MeasureCtx, Modifiers, MouseButton, PointerState, Recti, ScrollModel, Skin, SliceInsets, SurfaceRole, SurfaceState, TextWrap, UiInputEvent, Vec2i, Widget, WidgetOption,
    WidgetPaintCtx, WidgetUpdateCtx,
};

use crate::support::{math::RectExt, render::contract_color, theme::text_input::{fallback_backdrop, over_opaque}};

use self::fonts::{FontSheet, FontTable};
use self::layout::{Layout, LayoutFont, Line};
use super::clipboard::{self, Operation, Pending};
use super::rich_text_edit::{Document, Editor, HistoryDirection, StyleOutcome, byte_offset, collapsed, selected};
use super::text_edit::{move_left, move_right, normalize_multiline_text};

/// One mounted control and focus identity, with normal independently targetable scrollbar children.
#[neocogi_com_sdk::com_object(interfaces(neocogi_ui::abi::nodes::IRichTextArea), ownership = exclusive)]
pub struct RichTextArea {
    /// Owns the horizontal (0) and vertical (1) scrollbar children.
    editor: ComBox<IChildrenEditorAbi>,
    /// Shared axis values and committed viewport geometry.
    model: Rc<ScrollModel>,
    /// Current text version, directed selection, typing style and wrap affinity.
    edit: Editor,
    /// Layout in the currently placed viewport, discarded when text or styles change.
    layout: Option<Layout>,
    /// Candidate rows and reveal consumption share the managed scroll outcome.
    placement: Option<RichPlacement>,
    /// Intrinsic size at the parent width, which can differ from the scrollbar viewport.
    intrinsic: Option<IntrinsicSize>,
    /// Current policy for breaking display lines.
    wrap: TextWrap,
    /// Desired document-local x during consecutive Up and Down movements.
    preferred_x: Option<i32>,
    /// Reveal once, after the final wrap width and scrollbar presence have been resolved.
    reveal_caret: bool,
    /// Identifies the reveal request observed by a candidate, even if a successor also needs reveal.
    reveal_revision: u64,
    /// Tracks a primary selection gesture that started inside the viewport.
    selecting: bool,
    /// One external clipboard request tied to the live editor's focus tenure and selection.
    pending: Option<Pending>,
    /// Common widget state and host-bound assets.
    runtime: WidgetRuntime,
}

/// Layout-derived state that can publish only with the chosen ranges and viewport.
struct RichPlacement {
    /// Exact owning geometry outcome.
    outcome: crate::runtime::placement::PlacementOutcome,
    /// Replacement rows if the viewport changed their layout inputs.
    rows: Option<Layout>,
    /// Revision used by this attempt when deciding whether to consume a caret reveal.
    reveal_revision: u64,
    /// A usable computed viewport fulfilled the captured reveal.
    reveal_completed: bool,
}

/// Measures at the parent constraint without retaining a second positioned layout.
#[derive(Clone, Copy)]
struct IntrinsicSize {
    /// Width constraint before any scrollbar occupies space.
    width: Option<i32>,
    /// Theme revision supplying baked font metrics.
    skin: crate::support::theme::SkinRevision,
    /// Intrinsic text extent at this width, excluding widget padding.
    size: Dimensioni,
}

impl RichTextArea {
    /// Validates the complete document before creating or attaching any structural children.
    pub(crate) fn create_com(
        host: ComPtr<IWidgetHostAbi>,
        resources: SharedAssets,
        text: NcCopyFromBufferOffset<'_, u8>,
        spans: NcCopyFromBufferOffset<'_, TextStyleSpan>,
        alignments: NcCopyFromBufferOffset<'_, ParagraphAlignment>,
        wrapping: TextWrapping,
        scrolling: bool,
        queue: Option<ComPtr<IEventReceiverAbi>>,
    ) -> Result<ComBox<IRichTextAreaAbi>, NcStatus> {
        let document = read_document(text, spans, alignments, FontTable::default())?;
        let wrap = crate::nodes::widget_object::local_wrap(wrapping)?;
        let (model, [horizontal, vertical]) = ScrollModel::create_bars(&host, scrolling, Some(&resources))?;
        let editor = host.create_children()?;
        editor.insert(0, horizontal).map_err(|(error, _)| error)?;
        editor.insert(1, vertical).map_err(|(error, _)| error)?;
        let mut runtime = WidgetRuntime::from_shared(host, WidgetOption::FRAME, resources)?;
        runtime.state = runtime.state.with_events(queue);
        Self::into_box(Self {
            editor,
            model,
            edit: Editor::new(document),
            layout: None,
            placement: None,
            intrinsic: None,
            wrap,
            preferred_x: None,
            reveal_caret: true,
            reveal_revision: 0,
            selecting: false,
            pending: None,
            runtime,
        })
        .query()
        .map_err(|(error, _)| error)
    }

    /// Keeps programmatic and routed geometry changes sticky through event delivery.
    fn request_reveal(&mut self) {
        self.reveal_revision = self.reveal_revision.checked_add(1).expect("rich editor reveal revision exhausted");
        self.reveal_caret = true;
        self.runtime.state.record_change(GeometryChange::Changed);
    }

    /// Starts fresh placement after changing document versions.
    fn document_changed(&mut self) {
        self.layout = None;
        self.placement = None;
        self.intrinsic = None;
        self.preferred_x = None;
        self.pending = None;
        self.request_reveal();
    }

    /// Routes a history step through the model and refreshes committed geometry on success.
    fn restore_history(&mut self, direction: HistoryDirection) -> Result<bool, NcStatus> {
        let restored = self.edit.restore(direction)?;
        if restored {
            self.document_changed();
        }
        Ok(restored)
    }

    /// Replaces selected bytes or a single caret-adjacent scalar with uniformly styled text.
    fn replace(&mut self, range: std::ops::Range<usize>, text: &str) -> Result<(), NcStatus> {
        if range.is_empty() && text.is_empty() {
            return Ok(());
        }
        let end = range.start + text.len();
        // A rejected routed insertion leaves the selection and the history available for retry.
        match self.edit.replace(range, text) {
            Ok(true) => self.document_changed(),
            Ok(false) => self.set_caret(end, false, false, None),
            Err(error) if error == neocogi_com_sdk::NC_E_OUT_OF_RANGE => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }

    /// Moves the caret while retaining the fixed end when extending a selection.
    fn set_caret(&mut self, caret: usize, extend: bool, earlier: bool, preferred_x: Option<i32>) {
        let mut selection = collapsed(caret as u64);
        if extend {
            selection.anchor_byte = self.edit.cursor.selection.anchor_byte;
        }
        self.move_selection(selection, earlier, preferred_x);
    }

    /// An explicit typing style follows the same caret across focus, re-clicks and boundary keys.
    fn move_selection(&mut self, selection: TextSelection, earlier: bool, preferred_x: Option<i32>) {
        self.pending = None;
        if self.edit.cursor.selection != selection {
            self.edit.cursor.typing_style = None;
        }
        self.edit.cursor.selection = selection;
        self.edit.cursor.end_of_wrapped_line = earlier;
        self.preferred_x = preferred_x;
        self.request_reveal();
    }

    /// Accepts one still-current clipboard receipt through the same styled replacement as typing.
    fn receive_clipboard(&mut self) -> Result<(), NcStatus> {
        // Clipboard rejection cancels this receipt, leaving normal editing available.
        let Ok(Some((operation, text))) = Pending::poll(&mut self.pending) else {
            return Ok(());
        };
        match operation {
            Operation::Copy => Ok(()),
            Operation::Cut => self.replace(selected(self.edit.cursor.selection), ""),
            Operation::Paste => {
                let text = normalize_multiline_text(text);
                if text.is_empty() {
                    return Ok(());
                }
                self.replace(selected(self.edit.cursor.selection), &text)
            }
        }
    }

    /// Applies ready receipts and admits a shortcut while this editor owns keyboard focus.
    fn advance_clipboard(&mut self, ctx: &WidgetUpdateCtx<'_>, key: Option<KeyEvent>) -> Result<(), NcStatus> {
        if !ctx.focused() {
            self.pending = None;
            return Ok(());
        }
        self.receive_clipboard()?;
        if let Some(operation) = clipboard::shortcut(key)
            && self.pending.is_none()
        {
            let range = selected(self.edit.cursor.selection);
            if matches!(operation, Operation::Paste) || !range.is_empty() {
                let text = if matches!(operation, Operation::Paste) {
                    ""
                } else {
                    &self.edit.document.text[range]
                };
                self.pending = Pending::request(self.runtime.state.host(), operation, text).unwrap_or_default();
                // Native providers can complete synchronously while keeping browser completions deferred.
                self.receive_clipboard()?;
            }
        }
        Ok(())
    }

    /// Applies one pressed keyboard event using scalar or cached visual-line navigation.
    fn key(&mut self, ctx: &WidgetUpdateCtx<'_>, event: KeyEvent) -> Result<(), NcStatus> {
        let extend = event.modifiers.intersects(Modifiers::SHIFT);
        let command = event.modifiers.intersects(Modifiers::CTRL | Modifiers::SUPER) && !event.modifiers.intersects(Modifiers::ALT);
        let text = &self.edit.document.text;
        let caret = self.edit.cursor.selection.caret_byte as usize;
        let range = selected(self.edit.cursor.selection);
        if command {
            match event.key {
                Key::Character('a' | 'A') => {
                    self.move_selection(TextSelection { anchor_byte: 0, caret_byte: text.len() as u64 }, false, None);
                    return Ok(());
                }
                Key::Character('z' | 'Z' | 'y' | 'Y') => {
                    let direction = if extend || matches!(event.key, Key::Character('y' | 'Y')) {
                        HistoryDirection::Redo
                    } else {
                        HistoryDirection::Undo
                    };
                    self.restore_history(direction)?;
                    return Ok(());
                }
                _ => {}
            }
        }
        match event.key {
            Key::Enter => self.replace(range, "\n")?,
            Key::Backspace => {
                let range = if range.is_empty() { move_left(text, caret)..caret } else { range };
                self.replace(range, "")?;
            }
            Key::Delete => {
                let range = if range.is_empty() { caret..move_right(text, caret) } else { range };
                self.replace(range, "")?;
            }
            Key::ArrowLeft => self.set_caret(
                if !extend && !range.is_empty() { range.start } else { move_left(text, caret) },
                extend,
                false,
                None,
            ),
            Key::ArrowRight => self.set_caret(
                if !extend && !range.is_empty() { range.end } else { move_right(text, caret) },
                extend,
                true,
                None,
            ),
            Key::Home | Key::End | Key::ArrowUp | Key::ArrowDown => {
                let (viewport, _) = self.model.committed_view();
                self.ensure_layout(ctx.skin(), ctx.atlas(), Some(viewport.width));
                let layout = self.layout.as_ref().expect("ensured layout");
                let row = layout.line_for_byte(caret, self.edit.cursor.end_of_wrapped_line);
                let (target_row, byte, x) = match event.key {
                    Key::Home => (row, layout.lines[row].bytes.start, None),
                    Key::End => (row, layout.lines[row].bytes.end, None),
                    key => {
                        let target = if key == Key::ArrowUp {
                            row.saturating_sub(1)
                        } else {
                            (row + 1).min(layout.lines.len() - 1)
                        };
                        let x = self.preferred_x.unwrap_or_else(|| layout.x_for_byte(row, caret));
                        let byte = if row == target { caret } else { layout.byte_at_x(target, x) };
                        (target, byte, Some(x))
                    }
                };
                let earlier = layout.lines[target_row].bytes.end == byte;
                self.set_caret(byte, extend, earlier, x);
            }
            _ => {}
        }
        Ok(())
    }

    /// Selects from a content-local pointer location using the same viewport used by paint.
    fn point(&mut self, ctx: &WidgetUpdateCtx<'_>, pos: Vec2i, extend: bool) {
        let (view, offset) = self.model.committed_view();
        self.ensure_layout(ctx.skin(), ctx.atlas(), Some(view.width));
        let layout = self.layout.as_ref().expect("ensured layout");
        let x = pos.x.saturating_sub(view.x).saturating_add(offset.x);
        let y = pos.y.saturating_sub(view.y).saturating_add(offset.y);
        let row = layout.line_at_y(y);
        let byte = layout.byte_at_x(row, x);
        self.set_caret(byte, extend, layout.lines[row].bytes.end == byte, None);
    }

    /// Applies focused editor input after clipboard processing for the same runtime update.
    fn edit_input(&mut self, ctx: &WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>, key: Option<KeyEvent>) -> Result<Change, NcStatus> {
        if matches!(input, Some(UiInputEvent::FocusLost)) {
            self.selecting = false;
            self.pending = None;
            return Ok(Change::NoChange);
        }
        if matches!(input, Some(UiInputEvent::CaptureLost)) {
            self.selecting = false;
            return Ok(Change::NoChange);
        }
        self.advance_clipboard(ctx, key)?;
        if !ctx.focused() {
            self.selecting = false;
            return Ok(Change::NoChange);
        }
        let (view, _) = self.model.committed_view();
        match input {
            Some(UiInputEvent::Text { text }) if !text.is_empty() => {
                let range = selected(self.edit.cursor.selection);
                self.replace(range, &normalize_multiline_text(text.as_str()))?;
            }
            Some(UiInputEvent::MouseDown { pos, button }) if button.intersects(MouseButton::LEFT) => {
                self.selecting = ctx.mouse_over(view, *pos);
                if self.selecting {
                    self.point(ctx, *pos, ctx.modifiers().intersects(Modifiers::SHIFT));
                }
            }
            Some(UiInputEvent::MouseDrag { pos, buttons, .. }) if self.selecting && ctx.active() && buttons.intersects(MouseButton::LEFT) => {
                self.point(ctx, *pos, true);
            }
            Some(UiInputEvent::MouseUp { button, .. }) if button.intersects(MouseButton::LEFT) => self.selecting = false,
            _ => {}
        }
        if let Some(key) = key {
            self.key(ctx, key)?;
        }
        Ok(Change::from(self.reveal_caret))
    }

    /// Reuses placed geometry or builds it from one document and one exact width.
    fn ensure_layout(&mut self, skin: &Skin, atlas: &AtlasHandle, width: Option<i32>) {
        if !self.layout_matches(skin, width) {
            self.preferred_x = None;
            self.layout = Some(Layout::new(&self.edit.document, skin, atlas, self.wrap, width));
        }
    }

    /// Edits and wrap changes clear the cache; check the two remaining inputs.
    fn layout_matches(&self, skin: &Skin, width: Option<i32>) -> bool {
        self.layout
            .as_ref()
            .is_some_and(|layout| layout.skin == skin.revision() && layout.width == width)
    }

    /// Installs settled editor state before the next mutable operation.
    fn finish_placement(&mut self) {
        if let Some(committed) = self.placement.as_ref().and_then(|placement| placement.outcome.resolved()) {
            let placement = self.placement.take().expect("a settled placement remains available");
            if committed {
                self.commit_placement(placement.rows, placement.reveal_revision, placement.reveal_completed);
            }
        }
    }

    /// Installs replacement rows and consumes only the reveal actually fulfilled.
    fn commit_placement(&mut self, rows: Option<Layout>, reveal_revision: u64, reveal_completed: bool) {
        if let Some(rows) = rows {
            self.layout = Some(rows);
            self.preferred_x = None;
        }
        if reveal_completed && self.reveal_revision == reveal_revision {
            self.reveal_caret = false;
        }
    }

    /// Paint can consult a committed candidate before the next mutable editor call.
    fn placed_rows(&self) -> Option<&Layout> {
        self.placement.as_ref()
            .filter(|placement| placement.outcome.resolved() == Some(true))
            .and_then(|placement| placement.rows.as_ref())
            .or(self.layout.as_ref())
    }

    /// Captures one immutable snapshot without cloning text or formatting.
    fn capture(&self) -> ComPtr<IRichTextSnapshotAbi> {
        Snapshot::from_value(Snapshot {
            document: self.edit.document.clone(),
            selection: self.edit.cursor.selection,
        })
        .query()
        .expect("the snapshot declares this interface")
    }
}

impl Widget for RichTextArea {
    /// The root is the only focus and committed text input owner.
    fn keyboard_behavior(&self) -> KeyboardBehavior {
        KeyboardBehavior::TAB_STOP | KeyboardBehavior::TEXT_INPUT
    }

    /// Geometry from a bar drag or scroll API is sticky even when this root skips update.
    fn take_shared_change(&self) -> bool {
        self.model.take_change()
    }

    /// Posts the final input-produced change under this widget's own runtime identity.
    fn update(&mut self, ctx: &mut WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>) -> Result<Change, NcStatus> {
        self.finish_placement();
        if input.is_none() && self.pending.is_none() && !self.selecting {
            return Ok(Change::NoChange);
        }
        let before = self.edit.revision();
        let key = match input {
            Some(UiInputEvent::Key { event }) if event.is_pressed() => Some(*event),
            _ => None,
        };
        let scroll = match input {
            Some(UiInputEvent::Scroll { delta, .. }) => self.model.scroll_by(*delta),
            _ => false,
        };
        let result = self.edit_input(ctx, input, key);
        if before != self.edit.revision() {
            // Capture and report the edit even if a later action in this update failed.
            let event = Changed::into_box(Changed { snapshot: self.capture() })
                .query::<IEventAbi>()
                .map_err(|(error, _)| error)?;
            self.runtime.state.post(event)?;
            return Ok(Change::Changed);
        }
        Ok(if scroll { Change::Changed } else { result? })
    }

    /// Draws the text viewport without translating its scrollbar children.
    fn paint(&self, ctx: &mut WidgetPaintCtx<'_>) {
        self.model.paint_panel(ctx);
        let Some(layout) = self.placed_rows() else { return };
        let (view, offset) = self.model.committed_view();
        let shift = Vec2i::new(view.x.saturating_sub(offset.x), view.y.saturating_sub(offset.y));
        // Focus alone leaves the document colors intact.
        let document_state = if ctx.enabled() { ControlState::Enabled(PointerState::Normal) } else { ControlState::Disabled };
        ctx.draw_control_center_state(ControlRole::TextInput, document_state, view);
        let color = ctx.skin().control(ControlRole::TextInput, document_state).content_color;
        let ordinary_ink = RowInk::Document(color);
        ctx.with_clip(view, |ctx| {
            let clip = ctx.local_clip();
            if clip.width <= 0 || clip.height <= 0 {
                return;
            }
            let first = layout
                .lines
                .partition_point(|line| line.top.saturating_add(line.height) <= clip.y.saturating_sub(shift.y));
            let bottom = clip.y.saturating_add(clip.height).saturating_sub(shift.y);
            let range = selected(self.edit.cursor.selection);
            let document = &self.edit.document;
            let edge = view.x.saturating_add(view.width);
            let selection_colors = (!range.is_empty()).then(|| {
                let state = SurfaceState::from_enabled(ctx.enabled());
                let visual = ctx.skin().surface(SurfaceRole::TextSelection, state);
                SelectionColors {
                    theme_ink: color,
                    backdrop: ctx.skin().text_input_backdrop(ctx.enabled()).unwrap_or_else(|| fallback_backdrop(color)),
                    theme_selection: visual.patch.center_visible.then_some((state, visual.content_color)),
                }
            });
            let mut caret = ctx.focused().then(|| {
                let mut bounds = layout.caret(self.edit.cursor.selection.caret_byte as usize, self.edit.cursor.end_of_wrapped_line);
                let at_document_edge = bounds.x == layout.size.width || bounds.width == 0;
                bounds.width = 1;
                bounds.x = bounds.x.saturating_add(shift.x);
                // A caret at the exclusive right edge stays visible on the final pixel.
                if at_document_edge && bounds.x == edge {
                    bounds.x -= 1;
                }
                bounds.y = bounds.y.saturating_add(shift.y);
                Caret { bounds, ink: color }
            });
            for (row, line) in layout.lines.iter().enumerate().skip(first).take_while(|(_, line)| line.top < bottom) {
                let row_y = shift.y.saturating_add(line.top);
                let right_edge_lf = line.newline_width > 0
                    && range.contains(&line.bytes.end)
                    && shift.x.saturating_add(layout.x_for_byte(row, line.bytes.end)) == edge;
                let newline = usize::from(line.newline_width > 0 && !right_edge_lf);
                let start = range.start.max(line.bytes.start);
                let end = range.end.min(line.bytes.end + newline);
                let highlight = (start < end).then(|| {
                    let left = layout.x_for_byte(row, start);
                    let right = layout.x_for_byte(row, end.min(line.bytes.end))
                        .saturating_add(if end > line.bytes.end { line.newline_width } else { 0 });
                    Recti::new(shift.x.saturating_add(left), row_y, right.saturating_sub(left).max(1), line.height)
                });
                let selected_clip = highlight.and_then(|rect| rect.positive_intersection(clip));
                // A selection extending to the edge already colors the final pixel. An LF-only
                // marker stays behind any overhanging ink and does not select that ink.
                let edge_marker = (right_edge_lf && selected_clip.is_none())
                    .then(|| Recti::new(edge.saturating_sub(1), row_y, 1, line.height))
                    .and_then(|rect| rect.positive_intersection(clip));
                if layout.has_background {
                    paint_backgrounds(ctx, layout, row, shift, selected_clip.or(edge_marker));
                }
                if let (Some(marker), Some(colors)) = (edge_marker, selection_colors) {
                    colors.paint_cells(ctx, marker, newline_style(document, line), &mut caret);
                }
                if let (Some(selected_clip), Some(colors)) = (selected_clip, selection_colors) {
                    let mut x = selected_clip.x;
                    let right = x.saturating_add(selected_clip.width);
                    // Partition the same clipped selection used by the glyph pass. The last
                    // span takes the remaining pixel when the selection has no advance.
                    for positioned in &layout.text[line.text.clone()] {
                        if positioned.bytes.end <= start {
                            continue;
                        }
                        if positioned.bytes.start >= end || x == right {
                            break;
                        }
                        let next = if positioned.bytes.end >= end {
                            right
                        } else {
                            shift.x.saturating_add(layout.x_for_byte(row, positioned.bytes.end)).clamp(x, right)
                        };
                        if next > x {
                            colors.paint_cells(ctx, Recti::new(x, selected_clip.y, next - x, selected_clip.height), positioned.style, &mut caret);
                            x = next;
                        }
                    }
                    if end > line.bytes.end && x < right {
                        colors.paint_cells(ctx, Recti::new(x, selected_clip.y, right - x, selected_clip.height), newline_style(document, line), &mut caret);
                    }
                    for ordinary in outside_horizontal(clip, selected_clip) {
                        if ordinary.has_positive_area() {
                            ctx.with_clip(ordinary, |ctx| paint_line(ctx, layout, line, document, shift, ordinary_ink));
                        }
                    }
                    ctx.with_clip(selected_clip, |ctx| paint_line(ctx, layout, line, document, shift, RowInk::Selection(colors)));
                } else {
                    paint_line(ctx, layout, line, document, shift, ordinary_ink);
                }
            }
            if let Some(caret) = caret {
                ctx.draw_rect(caret.bounds, caret.ink);
            }
        });
    }
}

/// Retains both horizontal portions of a rectangle outside a selection cut.
fn outside_horizontal(rect: Recti, cut: Recti) -> [Recti; 2] {
    let right = rect.x.saturating_add(rect.width);
    let left_end = cut.x.clamp(rect.x, right);
    let right_start = cut.x.saturating_add(cut.width).clamp(rect.x, right);
    [
        Recti::new(rect.x, rect.y, left_end - rect.x, rect.height),
        Recti::new(right_start, rect.y, right - right_start, rect.height),
    ]
}

/// Fills visible styled cells, using caret extents rather than signed glyph pen positions.
fn paint_backgrounds(ctx: &mut WidgetPaintCtx<'_>, layout: &Layout, row: usize, shift: Vec2i, selection: Option<Recti>) {
    let line = &layout.lines[row];
    for positioned in &layout.text[line.text.clone()] {
        let TextBackground::Rgba(rgba) = positioned.style.background else { continue };
        if rgba >> 24 == 0 {
            continue;
        }
        let left = layout.x_for_byte(row, positioned.bytes.start);
        let right = layout.x_for_byte(row, positioned.bytes.end);
        let cells = Recti::new(shift.x.saturating_add(left), shift.y.saturating_add(line.top), right.saturating_sub(left), line.height);
        let Some(cells) = cells.positive_intersection(ctx.local_clip()) else { continue };
        let color = contract_color(rgba);
        if let Some(selection) = selection {
            for ordinary in outside_horizontal(cells, selection) {
                if ordinary.has_positive_area() {
                    ctx.draw_rect(ordinary, color);
                }
            }
        } else {
            ctx.draw_rect(cells, color);
        }
    }
}

/// Reads the style of the selected LF itself, including on empty lines.
fn newline_style(document: &Document, line: &Line) -> TextStyle {
    document.spans[document.spans.partition_point(|span| span.end_byte <= line.bytes.end as u64)].style
}

/// The focused caret and the ink readable against its final cell.
struct Caret {
    /// The one-pixel caret after scrolling and right-edge adjustment.
    bounds: Recti,
    /// Theme ink outside selected cells and reversed ink inside them.
    ink: Color,
}

/// Colors for selected spans, including any theme override for default text colors.
#[derive(Clone, Copy)]
struct SelectionColors {
    /// Theme foreground for spans without an explicit color.
    theme_ink: Color,
    /// Representative opaque editor fill beneath inline backgrounds.
    backdrop: Color,
    /// Optional selection surface and its matching ink for text in default colors.
    theme_selection: Option<(SurfaceState, Color)>,
}

impl SelectionColors {
    /// Selects the authored theme appearance only when the span uses default colors.
    fn theme_selection(self, style: TextStyle) -> Option<(SurfaceState, Color)> {
        let selection = self.theme_selection?;
        let default_background = match style.background {
            TextBackground::None => true,
            TextBackground::Rgba(rgba) => rgba >> 24 == 0,
        };
        (style.foreground == TextForeground::Theme && default_background).then_some(selection)
    }

    /// Uses the theme override or swaps the original background into the glyphs and underline.
    fn ink(self, style: TextStyle) -> Color {
        self.theme_selection(style).map_or_else(|| self.reversed_ink(style), |(_, ink)| ink)
    }

    /// The original composited background becomes the selected ink for reversed spans.
    fn reversed_ink(self, style: TextStyle) -> Color {
        match style.background {
            TextBackground::None => self.backdrop,
            TextBackground::Rgba(rgba) => over_opaque(contract_color(rgba), self.backdrop),
        }
    }

    /// Paints the themed selection or swaps the original text ink into the cell fill.
    fn paint_cells(self, ctx: &mut WidgetPaintCtx<'_>, cells: Recti, style: TextStyle, caret: &mut Option<Caret>) {
        let ink = if let Some((state, ink)) = self.theme_selection(style) {
            ctx.draw_surface_center_state(SurfaceRole::TextSelection, state, cells);
            ink
        } else {
            let ink = self.reversed_ink(style);
            ctx.draw_rect(cells, over_opaque(foreground(style.foreground, self.theme_ink), ink));
            ink
        };
        if let Some(cursor) = caret
            && cells.positive_intersection(cursor.bounds).is_some()
        {
            if cells.width == 1 {
                // An overlapping caret would cover the only visible pixel of this selection.
                *caret = None;
            } else {
                cursor.ink = ink;
            }
        }
    }
}

/// Resolves the document's foreground without changing authored RGBA.
fn foreground(foreground: TextForeground, theme: Color) -> Color {
    match foreground {
        TextForeground::Theme => theme,
        TextForeground::Rgba(rgba) => contract_color(rgba),
    }
}

/// Ink policy for one clip of the row.
#[derive(Clone, Copy)]
enum RowInk {
    /// Original foreground for ordinary document ink.
    Document(Color),
    /// Selection foreground for the selection clip.
    Selection(SelectionColors),
}

/// Draws a row with the existing atlas painter and applies the same ink to its underline.
fn paint_line(ctx: &mut WidgetPaintCtx<'_>, layout: &Layout, line: &Line, document: &Document, shift: Vec2i, ink: RowInk) {
    let origin = i64::from(line.origin_x) + i64::from(shift.x);
    for positioned in &layout.text[line.text.clone()] {
        let (Ok(x), Ok(y)) = (
            i32::try_from(positioned.x + origin),
            i32::try_from(line.baseline - i64::from(positioned.font_baseline) + i64::from(shift.y)),
        ) else {
            continue;
        };
        let color = match ink {
            RowInk::Document(theme) => foreground(positioned.style.foreground, theme),
            RowInk::Selection(colors) => colors.ink(positioned.style),
        };
        let text = &document.text[positioned.bytes.clone()];
        match positioned.font {
            LayoutFont::Theme(font) => ctx.draw_text(font, text, Vec2i::new(x, y), color),
            LayoutFont::Custom(key) => {
                let font = fonts::sheet(&document.fonts, key).expect("laid out custom font");
                paint_custom(ctx, font, text, x, line.baseline + i64::from(shift.y), color);
            }
        }
        if positioned.style.underline {
            let stops = &layout.stops[line.stops.clone()];
            let end = stops.partition_point(|stop| stop.byte < positioned.bytes.end);
            let width = i32::try_from(i64::from(stops[end].x) - positioned.x).unwrap_or(i32::MAX).max(1);
            if let Ok(y) = i32::try_from((line.baseline + 1).min(i64::from(line.top) + i64::from(line.height) - 1) + i64::from(shift.y)) {
                ctx.draw_rect(Recti::new(x, y, width, 1), color);
            }
        }
    }
}

/// Draws only the custom glyphs intersecting the current viewport and selection clip.
fn paint_custom(ctx: &mut WidgetPaintCtx<'_>, font: &FontSheet, text: &str, x: i32, baseline: i64, color: Color) {
    let clip = ctx.local_clip();
    let mut pen = i64::from(x);
    for scalar in text.chars() {
        let glyph = font.glyph(scalar);
        let (x, y) = (pen + i64::from(glyph.offset_x), baseline - i64::from(glyph.offset_y) - i64::from(glyph.rect.height));
        pen += i64::from(glyph.advance_x);
        let (Ok(x), Ok(y)) = (i32::try_from(x), i32::try_from(y)) else { continue };
        let bounds = Recti::new(x, y, glyph.rect.width, glyph.rect.height);
        if bounds.positive_intersection(clip).is_some() {
            ctx.draw_texture_region(bounds, font.region(glyph), color, font.texture.clone());
        }
    }
}

impl ContainerWidget for RichTextArea {
    /// Measures its own text under the intrinsic width contract.
    fn measure(&mut self, ctx: &mut MeasureCtx<'_>, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
        self.finish_placement();
        let padding = ctx.skin().metrics().padding.max(0).saturating_mul(2);
        let width = constraints.width.shrink(padding).bound();
        let skin = ctx.skin().revision();
        let size = if let Some(cached) = self.intrinsic.filter(|cached| cached.width == width && cached.skin == skin) {
            cached.size
        } else {
            let size = if self.layout_matches(ctx.skin(), width) {
                self.layout.as_ref().expect("matching layout").size
            } else {
                Layout::new(&self.edit.document, ctx.skin(), ctx.atlas(), self.wrap, width).size
            };
            self.intrinsic = Some(IntrinsicSize { width, skin, size });
            size
        };
        Ok(Dimensioni::new(size.width.saturating_add(padding), size.height.saturating_add(padding)))
    }

    /// Resolves wrap width, then reveals the caret and lays out fixed-position bar children.
    fn place(&mut self, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti) -> Result<(), NcStatus> {
        self.finish_placement();
        let outcome = ctx.placement_outcome(self.editor.as_com_ref())?;
        let skin = ctx.skin();
        let atlas = ctx.atlas();
        let mut request = self.model.placement_request();
        let mut candidate = None;
        let (geometry, extent) = self.model.measure_viewport(
            rect,
            SliceInsets::uniform(skin.metrics().padding.max(0)),
            skin.metrics().scrollbar_size.max(0),
            false,
            |width| {
                if self.layout_matches(skin, Some(width)) {
                    return Ok(self.layout.as_ref().expect("matching layout").size);
                }
                let next = Layout::new(&self.edit.document, skin, atlas, self.wrap, Some(width));
                let size = next.size;
                candidate = Some(next);
                Ok(size)
            },
        )?;
        let width = Some(geometry.viewport.width);
        let rows = (!self.layout_matches(skin, width)).then(|| {
            candidate.filter(|layout| layout.width == width)
                .unwrap_or_else(|| Layout::new(&self.edit.document, skin, atlas, self.wrap, width))
        });
        let reveal_completed = geometry.viewport.width > 0 && geometry.viewport.height > 0;
        let reveal_revision = self.reveal_revision;
        if self.reveal_caret && self.model.enabled() && reveal_completed {
            let caret = rows.as_ref().or(self.layout.as_ref())
                .expect("placed layout")
                .caret(self.edit.cursor.selection.caret_byte as usize, self.edit.cursor.end_of_wrapped_line);
            request.offset = self.model.offset_for_reveal(geometry.viewport, caret);
        }
        let placement = ScrollModel::prepare_placement(geometry, extent, request);
        ScrollModel::place_bars(ctx, [0, 1], &placement)?;
        self.model.stage_placement(outcome.as_ref(), placement);
        if let Some(outcome) = outcome {
            self.placement = Some(RichPlacement { outcome, rows, reveal_revision, reveal_completed });
        } else {
            self.commit_placement(rows, reveal_revision, reveal_completed);
        }
        ctx.set_children_viewport(rect, Vec2i::default());
        ctx.set_content_size(Dimensioni::new(rect.width, rect.height));
        ctx.set_child_overflow_propagation(false);
        Ok(())
    }

    /// Bubbles wheel input when this root cannot move, and admits ordinary editor events.
    fn accepts_event(&self, event: &UiInputEvent) -> bool {
        match event {
            UiInputEvent::Scroll { delta, .. } => self.model.accepts_delta(*delta),
            _ => true,
        }
    }
}

/// Decodes the COM buffer shape before handing values to the editor.
fn read_document(
    text: NcCopyFromBufferOffset<'_, u8>,
    spans: NcCopyFromBufferOffset<'_, TextStyleSpan>,
    alignments: NcCopyFromBufferOffset<'_, ParagraphAlignment>,
    fonts: FontTable,
) -> Result<Document, NcStatus> {
    if text.offset() != 0 || spans.offset() != 0 || alignments.offset() != 0 {
        return Err(NC_E_INVALID_ARG);
    }
    Document::read_with_fonts(text.as_slice(), spans.as_slice(), alignments.as_slice(), fonts)
}

impl WidgetAlgorithm for RichTextArea {
    /// Adds wheel routing only when scrolling is enabled. Editing remains focusable either way.
    fn effective_options(&self, options: WidgetOption) -> WidgetOption {
        options
            | if self.model.enabled() {
                WidgetOption::GRAB_SCROLL
            } else {
                WidgetOption::NONE
            }
    }
}

impl HostedWidget for RichTextArea {
    fn runtime(&self) -> &WidgetRuntime {
        &self.runtime
    }
    fn runtime_mut(&mut self) -> &mut WidgetRuntime {
        &mut self.runtime
    }
}

direct_widget_phase_impl!(RichTextArea);
direct_container_layout_impl!(RichTextArea);
direct_scrolling_impl!(RichTextArea);

impl IRichTextArea for RichTextArea {
    fn snapshot(&self) -> Result<ComPtr<IRichTextSnapshotAbi>, NcStatus> {
        self.runtime.state.readable()?;
        Ok(self.capture())
    }

    fn replace_document(
        &mut self,
        text: NcCopyFromBufferOffset<'_, u8>,
        style_spans: NcCopyFromBufferOffset<'_, TextStyleSpan>,
        paragraph_alignments: NcCopyFromBufferOffset<'_, ParagraphAlignment>,
    ) -> Result<(), NcStatus> {
        self.runtime.state.writable()?;
        self.edit.reset(read_document(text, style_spans, paragraph_alignments, self.edit.document.fonts.clone())?)?;
        self.document_changed();
        Ok(())
    }

    fn selection(&self) -> Result<TextSelection, NcStatus> {
        self.runtime.state.readable()?;
        Ok(self.edit.cursor.selection)
    }

    fn set_selection(&mut self, selection: TextSelection) -> Result<(), NcStatus> {
        self.runtime.state.writable()?;
        byte_offset(&self.edit.document.text, selection.anchor_byte)?;
        byte_offset(&self.edit.document.text, selection.caret_byte)?;
        if selection != self.edit.cursor.selection {
            self.move_selection(selection, false, None);
        }
        Ok(())
    }

    fn apply_style_change(&mut self, change: TextStyleChange) -> Result<(), NcStatus> {
        self.runtime.state.writable()?;
        match self.edit.format(change)? {
            StyleOutcome::Unchanged => {}
            StyleOutcome::Typing => self.pending = None,
            StyleOutcome::Document => self.document_changed(),
        }
        Ok(())
    }

    fn apply_custom_font(&mut self, texture: ComRef<'_, ITextureAbi>, metrics: TextFontMetrics, glyphs: NcCopyFromBufferOffset<'_, AssetGlyph>) -> Result<u64, NcStatus> {
        self.runtime.state.writable()?;
        let current = self.edit.document.fonts.clone();
        let sheet = FontSheet::read(&current, texture, metrics, glyphs)?;
        // Calling the texture provider may have changed host authority.
        self.runtime.state.writable()?;
        let key = fonts::allocate_key()?;
        Rc::make_mut(&mut self.edit.document.fonts).push((key, Rc::new(sheet)));
        if let Err(error) = self.apply_style_change(TextStyleChange::SetCustomFont(key)) {
            self.edit.document.fonts = current;
            return Err(error);
        }
        Ok(key)
    }

    fn set_paragraph_alignment(&mut self, alignment: ParagraphAlignment) -> Result<(), NcStatus> {
        self.runtime.state.writable()?;
        if self.edit.align(alignment)? {
            self.document_changed();
        }
        Ok(())
    }

    fn undo(&mut self) -> Result<bool, NcStatus> {
        self.runtime.state.writable()?;
        self.restore_history(HistoryDirection::Undo)
    }

    fn redo(&mut self) -> Result<bool, NcStatus> {
        self.runtime.state.writable()?;
        self.restore_history(HistoryDirection::Redo)
    }

    fn wrapping(&self) -> Result<TextWrapping, NcStatus> {
        self.runtime.state.readable()?;
        Ok(match self.wrap {
            TextWrap::None => TextWrapping::None,
            TextWrap::Word => TextWrapping::Word,
            TextWrap::WordOrCharacter => TextWrapping::WordOrCharacter,
        })
    }

    fn set_wrapping(&mut self, wrapping: TextWrapping) -> Result<(), NcStatus> {
        self.runtime.state.writable()?;
        let wrap = crate::nodes::widget_object::local_wrap(wrapping)?;
        if self.wrap != wrap {
            self.wrap = wrap;
            self.layout = None;
            self.placement = None;
            self.intrinsic = None;
            self.preferred_x = None;
            self.request_reveal();
        }
        Ok(())
    }
}

/// Shared immutable snapshot with no references to the editor, host or traversal.
#[neocogi_com_sdk::com_object(interfaces(neocogi_ui::abi::nodes::IRichTextSnapshot))]
struct Snapshot {
    /// The exact version retained by this snapshot.
    document: Document,
    /// Direction and position of the selection at capture.
    selection: TextSelection,
}

impl IRichTextSnapshot for Snapshot {
    fn text(&self) -> Result<ComPtr<INcStringAbi>, NcStatus> {
        Ok(NcString::from_utf8_str(&self.document.text))
    }

    fn style_span_count(&self) -> Result<u32, NcStatus> {
        Ok(self.document.spans.len() as u32)
    }

    fn style_spans(&self, mut output: NcOutputWriter<'_, TextStyleSpan>) -> Result<(), NcStatus> {
        if output.offset() != 0 || output.capacity() != self.document.spans.len() {
            return Err(NC_E_INVALID_ARG);
        }
        for &span in self.document.spans.iter() {
            output.push(span)?;
        }
        Ok(())
    }

    fn paragraph_alignment_count(&self) -> Result<u32, NcStatus> {
        Ok(self.document.alignments.len() as u32)
    }

    fn paragraph_alignments(&self, mut output: NcOutputWriter<'_, ParagraphAlignment>) -> Result<(), NcStatus> {
        if output.offset() != 0 || output.capacity() != self.document.alignments.len() {
            return Err(NC_E_INVALID_ARG);
        }
        for &alignment in self.document.alignments.iter() {
            output.push(alignment)?;
        }
        Ok(())
    }

    fn selection(&self) -> Result<TextSelection, NcStatus> {
        Ok(self.selection)
    }

    fn custom_font(&self, key: u64) -> Result<ComPtr<IRichTextFontAbi>, NcStatus> {
        fonts::observe(&self.document.fonts, key)
    }
}

/// Exclusive event owner containing a shareable immutable capture.
#[neocogi_com_sdk::com_object(interfaces(neocogi_ui::abi::nodes::IRichTextChangedEvent), ownership = exclusive)]
struct Changed {
    /// The final document and selection in the update that produced this event.
    snapshot: ComPtr<IRichTextSnapshotAbi>,
}

impl IEvent for Changed {}
impl IRichTextChangedEvent for Changed {
    fn snapshot(&self) -> Result<ComPtr<IRichTextSnapshotAbi>, NcStatus> {
        Ok(self.snapshot.clone())
    }
}
