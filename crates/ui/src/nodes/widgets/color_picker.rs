//! Mounted HSV picker. The composite owns all color state and the ordered draft inbox.

mod selection;
mod paint;
#[allow(dead_code, unused_imports)]
mod bindings {
    include!(env!("IDL_NEOCOGI_UI_NODES_INTERNAL"));
}

use std::sync::mpsc::Receiver;

use crate::nodes::math::RectExt;

use neocogi_com_sdk::{ComBox, ComPtr, ComStringExt, NcCopyFromBufferOffset, NcStatus, WeakComBox, com_object};
use neocogi_ui::abi::core::*;
use neocogi_ui::abi::nodes::{ColorPicker, ColorPickerAbi, ColorPickerValue, ColorPickerVtblFor, TextboxAbi};
use neocogi_ui::events::{EventMessage, channel};

use crate::nodes::widget_object::{HostedWidget, SharedAssets, WidgetAlgorithm, WidgetRuntime, direct_container_layout_impl, direct_leaf_layout_impl, direct_widget_phase_impl};
use crate::nodes::{Change, Constraints, ContainerLayoutCtx, ContainerWidget, Dimensioni, Key, KeyboardBehavior, LeafWidget, MeasureCtx, Modifiers, MouseButton, Recti, Skin, UiInputEvent, Vec2i, Widget, WidgetOption, WidgetPaintCtx, WidgetUpdateCtx};
use super::Textbox;
use self::bindings::{IPickerIntentEvent, IPickerIntentEventAbi, IPickerIntentEventVtblFor, PickerCoordinates, PickerIntent, PickerPart};
use self::selection::{Draft, parse_hex};

/// Preferred HSV square extent in logical UI pixels.
const SIDE: i32 = 192;
/// Width reserved for the hue strip in the preferred geometry.
const HUE: i32 = 18;
/// Fixed spacing between adjacent control groups.
const GAP: i32 = 6;
/// The fourth fixed child is the real editable hexadecimal field.
const HEX: usize = 3;

/// All input/paint rectangles in the picker's last committed local content space.
#[derive(Default)]
struct PickerGeometry {
    /// Plane, hue and opacity, in keyboard traversal order.
    tracks: [Recti; 3],
    /// Actual Textbox footprint. Its surrounding labels belong to parent paint.
    hex: Recti,
    /// Checker-backed view of the current selected color.
    preview: Recti,
    /// Baseline space reserved for validation feedback.
    status_y: i32,
}

/// A read/write draft with a fixed child set rather than a general-purpose editable container.
#[com_object(interfaces(ColorPicker, IWidget, IContainerLayout, IWidgetDispatcher), ownership = exclusive)]
pub(crate) struct Picker {
    /// Shared phase and lifetime machinery for the public allocation.
    runtime: WidgetRuntime,
    /// Host-issued writer for the four fixed children.
    editor: ComBox<IChildrenEditorAbi>,
    /// One FIFO for private selector intent and numeric text edits.
    inbox: Receiver<EventMessage>,
    /// Updates the same textbox used for copy/paste and keyboard entry.
    hex: WeakComBox<TextboxAbi>,
    /// Canonical bytes, cursor coordinates and text validation.
    draft: Draft,
    /// Placement used by both paint and the input-only leaves.
    geometry: PickerGeometry,
    /// Public change facts are allocated only when the consumer requested them.
    observed: bool,
}

impl Picker {
    /// Creates all child owners and chooses private/public delivery before publishing the root.
    pub(crate) fn create(host: ComPtr<IWidgetHostAbi>, resources: SharedAssets, rgba: u32, queue: Option<ComPtr<IEventReceiverAbi>>) -> Result<ComBox<ColorPickerAbi>, NcStatus> {
        let (sender, inbox) = channel();
        let editor = host.create_children()?;
        for (index, part) in [PickerPart::Plane, PickerPart::Hue, PickerPart::Opacity].into_iter().enumerate() {
            let mut runtime = WidgetRuntime::from_shared(host.clone(), WidgetOption::NONE, resources.clone())?;
            runtime.state = runtime.state.with_events(Some(sender.clone()));
            let child = GradientControl::into_box(GradientControl { runtime, part }).query::<IWidgetAbi>().map_err(|(error, _)| error)?;
            editor.insert(index as u32, child).map_err(|(error, _)| error)?;
        }
        let draft = Draft::new(rgba);
        let text = draft.hex();
        let textbox = Textbox::create_com(host.clone(), resources.clone(), NcCopyFromBufferOffset::new(0, text.as_bytes()), Some(sender))?;
        let hex = textbox.downgrade();
        editor.insert(HEX as u32, textbox.query::<IWidgetAbi>().map_err(|(error, _)| error)?).map_err(|(error, _)| error)?;
        let mut runtime = WidgetRuntime::from_shared(host, WidgetOption::NONE, resources)?;
        let observed = queue.is_some();
        runtime.state = runtime.state.with_events(queue);
        Self::into_box(Self { runtime, editor, inbox, hex, draft, geometry: PickerGeometry::default(), observed }).query().map_err(|(error, _)| error)
    }

    /// Installs a visual edit, rewriting the textbox only when its explicit draft is superseded.
    fn set_visual(&mut self, draft: Draft) -> Result<(), NcStatus> {
        if !self.draft.valid_hex || self.draft.rgba != draft.rgba {
            self.write_hex(draft)?;
        }
        self.draft = draft;
        Ok(())
    }

    /// Uses the stock textbox's silent semantic setter for non-text edits.
    fn write_hex(&mut self, draft: Draft) -> Result<(), NcStatus> {
        let text = draft.hex();
        self.hex.set_text(NcCopyFromBufferOffset::new(0, text.as_bytes()))
    }

    /// Applies the captured private event before routing the next public input boundary.
    fn consume(&mut self, event: EventMessage) -> Result<(), NcStatus> {
        let before = self.draft.rgba;
        if let Some(intent) = event.query::<IPickerIntentEventAbi>()? {
            let (coordinates, relative) = match intent.intent()? {
                PickerIntent::Point(point) => (point, false),
                PickerIntent::Nudge(delta) => (delta, true),
            };
            let mut draft = self.draft;
            let component = |current: f32, change: f32| (if relative { current + change } else { change }).clamp(0.0_f32, 1.0);
            match coordinates.part {
                PickerPart::Plane => {
                    draft.saturation = component(draft.saturation, coordinates.x);
                    draft.value = component(draft.value, if relative { -coordinates.y } else { 1. - coordinates.y });
                    draft.recolor();
                }
                PickerPart::Hue => {
                    draft.hue = component(draft.hue, coordinates.y);
                    draft.recolor();
                }
                PickerPart::Opacity => {
                    draft.rgba[3] = (component(f32::from(draft.rgba[3]) / 255., coordinates.x) * 255.).round() as u8;
                    draft.valid_hex = true;
                }
                _ => return Err(neocogi_com_sdk::NC_E_INVALID_ARG),
            }
            self.set_visual(draft)?;
        } else if let Some(text) = event.query::<ITextChangedEventAbi>()? {
            let value = match text.text()?.to_string_bounded(9) {
                Ok(value) => parse_hex(&value),
                Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE) => None,
                Err(error) => return Err(error),
            };
            if let Some(rgba) = value {
                self.draft.seed(rgba);
            } else {
                self.draft.valid_hex = false;
            }
        }
        if self.observed && before != self.draft.rgba {
            let event = Changed::into_box(Changed { rgba: u32::from_le_bytes(self.draft.rgba) }).query().map_err(|(error, _)| error)?;
            self.runtime.state.post(event)?;
        }
        Ok(())
    }
}

impl ColorPicker for Picker {
    /// Separates invalid editable content from runtime lifetime or phase errors.
    fn value(&self) -> Result<ColorPickerValue, NcStatus> {
        self.runtime.state.readable()?;
        Ok(if self.draft.valid_hex { ColorPickerValue::Rgba(u32::from_le_bytes(self.draft.rgba)) } else { ColorPickerValue::InvalidHex })
    }

    /// Replaces the full draft and retires already captured input from a failed earlier update.
    fn set_rgba(&mut self, rgba: u32) -> Result<(), NcStatus> {
        self.runtime.state.writable()?;
        let mut draft = self.draft;
        draft.seed(rgba);
        self.write_hex(draft)?;
        self.draft = draft;
        while self.inbox.try_recv().is_ok() {}
        Ok(())
    }
}

impl IWidgetDispatcher for Picker {
    /// Consumes exactly one private fact so shared dispatch bounds remain authoritative.
    fn dispatch_next(&mut self) -> Result<bool, NcStatus> {
        self.runtime.state.writable()?;
        let Ok(event) = self.inbox.try_recv() else { return Ok(false) };
        self.consume(event)?;
        Ok(true)
    }
}

/// Gets a stable row height from the theme's body type and ordinary gap.
fn row_height(skin: &Skin, atlas: &crate::nodes::AtlasHandle) -> i32 {
    let font = skin.resolve_font_role(atlas, crate::nodes::FontRole::Body);
    (atlas.get_font_height(font).min(64) as i32 + 10).max(24)
}

impl ContainerWidget for Picker {
    /// Reserves the hex and opacity rows before the rectangular gradient under finite height.
    fn measure(&mut self, ctx: &mut MeasureCtx<'_>, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
        let row = row_height(ctx.skin(), ctx.atlas());
        let width = constraints.width.bound().unwrap_or(SIDE + HUE + GAP).min(SIDE + HUE + GAP);
        let fixed = 3 * row - 8 + 2 * GAP;
        let side = (width - HUE - GAP).clamp(0, SIDE);
        let height = constraints.height.bound().unwrap_or(fixed + side).min(fixed + side);
        Ok(Dimensioni::new(width, height))
    }

    /// Uses the same rectangular layout for gradient paint and interactive child placement.
    fn place(&mut self, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti) -> Result<(), NcStatus> {
        let skin = ctx.skin();
        let atlas = ctx.atlas();
        let row = row_height(skin, atlas);
        let width = rect.width.min(SIDE + HUE + GAP);
        let font = skin.resolve_font_role(atlas, crate::nodes::FontRole::Body);
        let caption = |text| atlas.get_text_size(font, text).width.max(0);
        let side = (width - HUE - GAP).min(rect.height - (3 * row - 8 + 2 * GAP)).clamp(0, SIDE);
        let y = side + GAP;
        let hex_y = y + row + GAP;
        let opacity_left = caption("Opacity").saturating_add(GAP).min(width);
        let opacity_right = width.saturating_sub(caption("100%").saturating_add(GAP)).max(opacity_left);
        let hex_left = caption("Hex").saturating_add(GAP).min(width);
        let preview_right = width.saturating_sub(caption("Preview").saturating_add(GAP)).max(hex_left);
        let preview_left = preview_right.saturating_sub(26).max(hex_left);
        let geometry = PickerGeometry {
            tracks: [
                Recti::new(0, 0, side, side),
                Recti::new(side + GAP, 0, HUE.min(width.saturating_sub(side + GAP).max(0)), side),
                Recti::new(opacity_left, y + 4, opacity_right - opacity_left, row - 8),
            ],
            hex: Recti::new(hex_left, hex_y, (preview_left - hex_left - GAP).max(0), row),
            preview: Recti::new(preview_left, hex_y + 4, preview_right - preview_left, row - 8),
            status_y: hex_y + row + 2,
        };
        let origin = Vec2i::new(rect.x, rect.y);
        for (index, bounds) in geometry.tracks.into_iter().chain([geometry.hex]).enumerate() {
            ctx.layout_child(index, bounds.translated(origin))?;
        }
        ctx.set_content_size(Dimensioni::new(rect.width, rect.height));
        ctx.set_child_overflow_propagation(false);
        self.geometry = geometry;
        Ok(())
    }
}

impl Widget for Picker {
    /// Paints from one committed model and geometry for all parts of the selector.
    fn paint(&self, ctx: &mut WidgetPaintCtx<'_>) {
        paint::picker(ctx, &self.geometry, self.draft);
    }
}
impl WidgetAlgorithm for Picker {}
impl HostedWidget for Picker {
    fn runtime(&self) -> &WidgetRuntime { &self.runtime }
    fn runtime_mut(&mut self) -> &mut WidgetRuntime { &mut self.runtime }
}
direct_widget_phase_impl!(Picker);
direct_container_layout_impl!(Picker);

/// Input-only child. The shared router supplies capture and the parent supplies color and geometry.
#[com_object(interfaces(IWidget, ILeafLayout), ownership = exclusive)]
struct GradientControl {
    /// Standard routing and the privately bound destination.
    runtime: WidgetRuntime,
    /// Determines which pointer axes and adjustment keys have meaning.
    part: PickerPart,
}

impl GradientControl {
    /// Maps the first and last usable screen pixels to exact selector endpoints.
    fn point(&self, ctx: &WidgetUpdateCtx<'_>, point: Vec2i) -> PickerIntent {
        let bounds = ctx.local_rect();
        let fraction = |value: i32, origin: i32, extent: i32| {
            let last = (extent - 1).max(1);
            value.saturating_sub(origin).clamp(0, last) as f32 / last as f32
        };
        PickerIntent::Point(PickerCoordinates {
            part: self.part,
            x: fraction(point.x, bounds.x, bounds.width),
            y: fraction(point.y, bounds.y, bounds.height),
        })
    }

    /// Routes explicit arrow identities so the plane can distinguish its two axes.
    fn arrow(&self, key: Key, modifiers: Modifiers) -> Option<PickerIntent> {
        let scale = if modifiers.intersects(Modifiers::SHIFT) { 10. } else { 1. };
        let (x, y) = match (self.part, key) {
            (PickerPart::Plane, Key::ArrowLeft) => (-0.01, 0.),
            (PickerPart::Plane, Key::ArrowRight) => (0.01, 0.),
            (PickerPart::Plane, Key::ArrowUp) => (0., -0.01),
            (PickerPart::Plane, Key::ArrowDown) => (0., 0.01),
            (PickerPart::Hue, Key::ArrowUp) => (0., -1. / 360.),
            (PickerPart::Hue, Key::ArrowDown) => (0., 1. / 360.),
            (PickerPart::Opacity, Key::ArrowLeft) => (-1. / 255., 0.),
            (PickerPart::Opacity, Key::ArrowRight) => (1. / 255., 0.),
            _ => return None,
        };
        Some(PickerIntent::Nudge(PickerCoordinates { part: self.part, x: x * scale, y: y * scale }))
    }
}

impl Widget for GradientControl {
    /// Emits one typed intent for an owned primary gesture or focused adjustment.
    fn update(&mut self, ctx: &mut WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>) -> Result<Change, NcStatus> {
        let bounds = ctx.local_rect();
        let usable = match self.part {
            PickerPart::Plane => bounds.width > 1 && bounds.height > 1,
            PickerPart::Hue => bounds.height > 1,
            _ => bounds.width > 1,
        };
        if !usable { return Ok(Change::NoChange) }
        let intent = match input {
            Some(UiInputEvent::MouseDown { pos, button }) if button.intersects(MouseButton::LEFT) => Some(self.point(ctx, *pos)),
            Some(UiInputEvent::MouseDrag { pos, buttons, .. }) if ctx.active() && buttons.intersects(MouseButton::LEFT) => Some(self.point(ctx, *pos)),
            Some(UiInputEvent::Key { event }) if event.is_pressed() && ctx.focused() => self.arrow(event.key, event.modifiers),
            _ => None,
        };
        if let Some(intent) = intent {
            let event = Intent::into_box(Intent { intent }).query().map_err(|(error, _)| error)?;
            self.runtime.state.post(event)?;
        }
        Ok(Change::NoChange)
    }

    /// Focus outline sits above the parent-painted gradient.
    fn paint(&self, ctx: &mut WidgetPaintCtx<'_>) { paint::focus(ctx); }
    fn keyboard_behavior(&self) -> KeyboardBehavior {
        KeyboardBehavior::TAB_STOP | KeyboardBehavior::ADJUST_HORIZONTAL | KeyboardBehavior::ADJUST_VERTICAL
    }
}
impl LeafWidget for GradientControl {
    /// Actual allocation is supplied by the composite's rectangular layout.
    fn measure(&self, _: &Skin, _: &crate::nodes::AtlasHandle, _: Constraints) -> Dimensioni { Dimensioni::new(0, 0) }
}
impl WidgetAlgorithm for GradientControl {}
impl HostedWidget for GradientControl {
    fn runtime(&self) -> &WidgetRuntime { &self.runtime }
    fn runtime_mut(&mut self) -> &mut WidgetRuntime { &mut self.runtime }
}
direct_widget_phase_impl!(GradientControl);
direct_leaf_layout_impl!(GradientControl);

/// Immutable child intent in the same queue as Textbox facts.
#[com_object(interfaces(IPickerIntentEvent), ownership = exclusive)]
struct Intent { intent: PickerIntent }
impl IEvent for Intent {}
impl IPickerIntentEvent for Intent {
    fn intent(&self) -> Result<PickerIntent, NcStatus> { Ok(self.intent) }
}

/// Immutable public notification sourced under the mounted picker identity.
#[com_object(interfaces(IColorChangedEvent), ownership = exclusive)]
struct Changed { rgba: u32 }
impl IEvent for Changed {}
impl IColorChangedEvent for Changed {
    fn rgba(&self) -> Result<u32, NcStatus> { Ok(self.rgba) }
}
