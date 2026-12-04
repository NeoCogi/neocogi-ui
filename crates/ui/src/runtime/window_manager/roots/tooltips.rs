//! Delayed, paint-only help attached to a window's currently eligible widget.

use super::*;
use crate::support::render::Painter;
use crate::support::text_layout::{TextLine, TextWrap, build_display_text_lines, text_block_size};
use crate::support::{FontId, FontRole, SurfaceRole, SurfaceState, Visual};
use neocogi_com_sdk::{ComStringExt, NcStatus, WeakComBox};
use neocogi_ui::abi::core::{ITooltipAbi, PopupSide};
use std::time::Duration;

/// Delay for both pointer hover and keyboard navigation.
const SHOW_DELAY: Duration = Duration::from_millis(500);
/// Bounds the display copy from a potentially independent widget provider.
const MAX_TEXT_BYTES: usize = 4096;

/// Identifies the selected widget and how it became eligible.
#[derive(Clone, Copy)]
struct Trigger {
    /// Owning logical window, including its clipping and stacking boundary.
    surface: SurfaceKey,
    /// The exact mounted widget, before any event bubbles to an ancestor.
    widget: RuntimeNodeId,
    /// Pointer location or uninterrupted effective keyboard focus.
    source: Source,
}

/// The reason a target is eligible and the evidence used to revalidate it.
#[derive(Clone, Copy)]
enum Source {
    /// Last point over the anchor, even while the pointer crosses onto the tip.
    Pointer(Vec2i),
    /// Keyboard focus owned by `WindowManager::focused`.
    Keyboard,
}

/// Owns the exact input and geometry used for a provider read in the current update.
#[derive(Clone, Copy, PartialEq)]
struct TooltipObservation {
    /// Mounted identity and the owning stacking boundary.
    target: (SurfaceKey, RuntimeNodeId),
    /// Anchor and containing clip where the help can paint.
    geometry: (neocogi_ui::Rect, neocogi_ui::Rect),
    /// Pointer trigger anchor and current pointer, or absence for keyboard help.
    pointer: Option<((i32, i32), (i32, i32))>,
    /// Active theme affects measurements and the tooltip patch.
    skin: crate::support::theme::SkinRevision,
    /// A provider can replace the sampled content without changing its placement.
    provider_revision: u64,
}

impl Trigger {
    /// Moving within the same pointer target preserves the deadline.
    fn same_target(self, other: Self) -> bool {
        self.surface == other.surface
            && self.widget == other.widget
            && matches!(
                (self.source, other.source),
                (Source::Pointer(_), Source::Pointer(_)) | (Source::Keyboard, Source::Keyboard)
            )
    }
}

/// One trigger at a time. Only a visible tip retains a widget capability.
#[derive(Default)]
enum Phase {
    /// No eligible trigger has been observed.
    #[default]
    Idle,
    /// A qualifying target has been observed and the delay is running.
    Waiting(Trigger, Duration),
    /// Latest committed presentation and its sole provider observer.
    Visible(Trigger, WeakComBox<ITooltipAbi>, TooltipPaint),
    /// The provider had no usable content at the last observed revision and placement.
    Unavailable(Trigger, TooltipObservation),
    /// The trigger was dismissed by input or cannot expose a tooltip capability.
    Dismissed(Trigger),
}

impl Phase {
    /// Borrows the active or dismissed trigger for ordered input updates.
    fn trigger_mut(&mut self) -> Option<&mut Trigger> {
        match self {
            Self::Idle => None,
            Self::Waiting(trigger, _) | Self::Visible(trigger, _, _) | Self::Unavailable(trigger, _) | Self::Dismissed(trigger) => Some(trigger),
        }
    }
}

/// Per-manager tooltip state, with an on-demand clock sample for each update.
#[derive(Default)]
pub(crate) struct Tooltips {
    /// Input transition and committed presentation state.
    phase: Phase,
    /// Shared by any trigger changes and the final commit within this update.
    now: Option<Duration>,
    /// A successful late lifecycle callback need not read an unchanged tooltip again.
    observed: Option<TooltipObservation>,
    /// Deterministic clock sample for the next update in integration tests.
    #[cfg(all(test, feature = "test-support"))]
    test_now: Option<Duration>,
}

impl Tooltips {
    /// Clears the clock sample without reading the clock on idle frames.
    pub(super) fn begin_update(&mut self) {
        self.now = None;
        self.observed = None;
        #[cfg(all(test, feature = "test-support"))]
        {
            self.now = self.test_now.take();
        }
    }

    /// Returns the timestamp shared by this update's tooltip work.
    fn now(&mut self) -> Duration {
        *self.now.get_or_insert_with(monotonic_time)
    }

    /// Tracks ordered input, retaining the deadline for the same trigger.
    fn consider(&mut self, trigger: Trigger) {
        if let Some(current) = self.phase.trigger_mut()
            && current.same_target(trigger)
        {
            *current = trigger;
            return;
        }
        self.phase = Phase::Waiting(trigger, self.now() + SHOW_DELAY);
    }

    /// Clears both trigger sources without discarding this update's clock sample.
    pub(super) fn clear(&mut self) {
        self.phase = Phase::Idle;
    }

    /// Leaves a dismissed trigger dormant until the target changes.
    pub(super) fn dismiss(&mut self) {
        if let Some(trigger) = self.phase.trigger_mut().copied() {
            self.phase = Phase::Dismissed(trigger);
        }
    }

    /// Clears pointer-derived help without affecting a keyboard tooltip.
    pub(super) fn leave_pointer(&mut self) {
        if self.phase.trigger_mut().is_some_and(|trigger| matches!(trigger.source, Source::Pointer(_))) {
            self.phase = Phase::Idle;
        }
    }

    /// Clears keyboard-derived help without affecting a pointer tooltip.
    pub(super) fn clear_keyboard(&mut self) {
        if self.phase.trigger_mut().is_some_and(|trigger| matches!(trigger.source, Source::Keyboard)) {
            self.phase = Phase::Idle;
        }
    }

    /// Revalidates waiting, visible, and previously sampled unavailable content.
    pub(super) fn needs_update(&self) -> bool {
        matches!(self.phase, Phase::Waiting(..) | Phase::Visible(..) | Phase::Unavailable(..))
    }

    /// Paints the committed overlay in the owner's existing window pass.
    pub(super) fn paint(&self, owner: SurfaceKey, list: &mut DisplayList) -> Result<(), NcStatus> {
        if let Phase::Visible(trigger, _, tip) = &self.phase
            && trigger.surface == owner
        {
            tip.paint(list)?;
        }
        Ok(())
    }
}

/// Complete paint data from the latest successful layout and text read.
struct TooltipPaint {
    /// Fitted box and opaque input-pass-through region.
    bounds: Recti,
    /// Clipped inner text rectangle.
    text_bounds: Recti,
    /// Exact string corresponding to every line's byte offsets.
    text: String,
    /// Measured display lines in reading order.
    lines: Vec<TextLine>,
    /// Body font and spacing from the same committed theme.
    font: FontId,
    /// Vertical distance between consecutive display lines.
    line_height: i32,
    /// Theme-authored background, border, and foreground.
    visual: Visual,
}

impl TooltipPaint {
    /// Lays out plain text and fits it above or below the complete visible anchor.
    fn fit(text: String, anchor: Recti, clip: Recti, style: &Skin, atlas: &crate::runtime::AtlasHandle) -> Option<Self> {
        let visual = style.surface(SurfaceRole::Tooltip, SurfaceState::Normal);
        let font = style.resolve_font_role(atlas, FontRole::Body);
        let line_height = i32::try_from(atlas.get_font_height(font)).ok()?;
        let insets = visual.patch.insets.normalized();
        let padding = style.metrics().padding.max(0);
        let left = insets.left.saturating_add(padding);
        let right = insets.right.saturating_add(padding);
        let top = insets.top.saturating_add(padding);
        let bottom = insets.bottom.saturating_add(padding);
        let horizontal = left.saturating_add(right);
        let vertical = top.saturating_add(bottom);
        let width = clip.width.saturating_sub(horizontal);
        if width <= 0 || line_height <= 0 {
            return None;
        }
        let lines = build_display_text_lines(&text, TextWrap::WordOrCharacter, width, font, atlas);
        let measured = text_block_size(&lines, line_height);
        let preferred = Dimensioni::new(measured.width.saturating_add(horizontal), measured.height.saturating_add(vertical));
        let request = PopupPlacement::Anchored {
            anchor,
            side: PopupSide::Below,
            preferred,
            pointer: false,
        };
        let (bounds, _) = interaction::fit_popup_rect(request, clip, preferred, 0, preferred.height);
        if bounds.width < preferred.width || bounds.height < preferred.height || bounds.positive_intersection(anchor).is_some() {
            return None;
        }
        let text_bounds = Recti::new(bounds.x.saturating_add(left), bounds.y.saturating_add(top), measured.width, measured.height);
        Some(Self {
            bounds,
            text_bounds,
            text,
            lines,
            font,
            line_height,
            visual,
        })
    }

    /// Records the theme patch and measured text in the common display list.
    fn paint(&self, list: &mut DisplayList) -> Result<(), NcStatus> {
        Painter::screen_space(list, self.bounds).nine_patch(self.bounds, self.visual.patch)?;
        let mut painter = Painter::screen_space(list, self.text_bounds);
        let mut y = self.text_bounds.y;
        for line in &self.lines {
            painter.text(
                self.font,
                &self.text[line.start..line.end],
                Vec2i::new(self.text_bounds.x, y),
                self.visual.content_color,
            )?;
            y = y.saturating_add(self.line_height);
        }
        Ok(())
    }
}

/// Reads the native or browser monotonic clock only while a tooltip is waiting.
#[cfg(not(target_arch = "wasm32"))]
fn monotonic_time() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// Browser time comes from the same time origin as its animation frame scheduler.
#[cfg(target_arch = "wasm32")]
fn monotonic_time() -> Duration {
    web_sys::window()
        .and_then(|window| window.performance())
        .and_then(|clock| Duration::try_from_secs_f64(clock.now() / 1000.0).ok())
        .unwrap_or_default()
}

impl WindowManager {
    /// Advances a hover trigger from the ordinary route, preserving a visible tip
    /// while its visible pixels are crossed. The input route itself always runs.
    pub(super) fn observe_tooltip_hover(&mut self, surface: Option<SurfaceKey>, widget: Option<RuntimeNodeId>, point: Vec2i) {
        if let Phase::Visible(trigger, _, tip) = &self.tooltips.phase
            && tip.bounds.contains_point(point)
            && self.tooltip_surface_covers_point(trigger.surface, surface)
        {
            return;
        }
        if let Some((surface, widget)) = surface.zip(widget) {
            self.tooltips.consider(Trigger {
                surface,
                widget,
                source: Source::Pointer(point),
            });
        } else {
            self.tooltips.leave_pointer();
        }
    }

    /// Starts keyboard help only after routing actually moves focus.
    pub(super) fn observe_tooltip_focus(&mut self) {
        if let Some(target) = self.focused {
            self.tooltips.consider(Trigger {
                surface: target.surface,
                widget: target.node,
                source: Source::Keyboard,
            });
        }
    }

    /// Skips foreign reads and geometry traversal when no tooltip is pending.
    pub(crate) fn tooltip_needs_update(&self) -> bool {
        self.tooltips.needs_update()
    }

    /// Revalidates one trigger after layout and publishes only owned paint data.
    pub(crate) fn commit_tooltip(&mut self, provider_revision: u64) -> Result<(), NcStatus> {
        let (trigger, deadline) = match &self.tooltips.phase {
            Phase::Waiting(trigger, deadline) => (*trigger, Some(*deadline)),
            Phase::Visible(trigger, _, _) | Phase::Unavailable(trigger, _) => (*trigger, None),
            _ => return Ok(()),
        };
        let Some((anchor, clip)) = self.tooltip_geometry(trigger)? else {
            self.tooltips.clear();
            return Ok(());
        };
        if let Some(deadline) = deadline
            && self.tooltips.now() < deadline
        {
            return Ok(());
        }
        let rect = |rect: Recti| neocogi_ui::Rect { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
        let pointer = match trigger.source {
            Source::Pointer(point) => {
                let current = self.input.snapshot().mouse_pos;
                Some(((point.x, point.y), (current.x, current.y)))
            }
            Source::Keyboard => None,
        };
        let observation = TooltipObservation {
            target: (trigger.surface, trigger.widget),
            geometry: (rect(anchor), rect(clip)),
            pointer,
            skin: self.bundle.skin().revision(),
            provider_revision,
        };
        if self.tooltips.observed == Some(observation) {
            if let Phase::Visible(_, _, tip) = &self.tooltips.phase
                && !self.tooltip_visible_at(trigger, anchor, tip.bounds)?
            {
                self.tooltips.phase = Phase::Dismissed(trigger);
            }
            return Ok(());
        }
        if matches!(&self.tooltips.phase, Phase::Unavailable(_, previous) if *previous == observation) {
            return Ok(());
        }
        self.tooltips.observed = Some(observation);
        let capability = match &self.tooltips.phase {
            Phase::Visible(_, capability, _) => Some(capability.clone()),
            _ => self.inspect_tooltip_anchor(trigger, |node, _| node.tooltip_capability())?.flatten(),
        };
        let Some(capability) = capability else {
            self.tooltips.phase = Phase::Dismissed(trigger);
            return Ok(());
        };
        let presentation = (|| {
            let text = capability.read_tooltip_text().ok()?.to_string_bounded(MAX_TEXT_BYTES).ok()?;
            if text.is_empty() {
                return None;
            }
            TooltipPaint::fit(text, anchor, clip, self.bundle.skin(), self.bundle.atlas())
        })();
        self.tooltips.phase = match presentation {
            Some(tip) if self.tooltip_visible_at(trigger, anchor, tip.bounds)? => Phase::Visible(trigger, capability, tip),
            Some(_) => Phase::Dismissed(trigger),
            None => Phase::Unavailable(trigger, observation),
        };
        Ok(())
    }

    /// Rechecks coverage even when the provider sample can be reused.
    fn tooltip_visible_at(&self, trigger: Trigger, anchor: Recti, tooltip: Recti) -> Result<bool, NcStatus> {
        let Source::Pointer(anchor_point) = trigger.source else {
            return Ok(true);
        };
        let pointer = self.input.snapshot().mouse_pos;
        Ok((pointer.x, pointer.y) == (anchor_point.x, anchor_point.y)
            || (anchor.contains_point(pointer) && self.pointer_hits_tooltip_anchor(trigger, pointer)?)
            || (tooltip.contains_point(pointer) && self.tooltip_surface_covers_point(trigger.surface, self.input_surface_at(pointer))))
    }

    /// Validates the authoritative widget, its owner, and its current clip.
    fn tooltip_geometry(&self, trigger: Trigger) -> Result<Option<(Recti, Recti)>, NcStatus> {
        if self.active_popup_owner().is_some() || self.active_menu_root().is_some() {
            return Ok(None);
        }
        let modal = self.surfaces.active_modal_root();
        if !self.surface_is_eligible(trigger.surface, modal) || !self.surface_accepts_input(trigger.surface) {
            return Ok(None);
        }
        let Some(node) = self.surfaces.node(trigger.surface) else { return Ok(None) };
        match trigger.source {
            Source::Pointer(point) if !self.pointer_hits_tooltip_anchor(trigger, point)? => return Ok(None),
            Source::Keyboard => {
                if self.effective_widget_surface() != Some(trigger.surface)
                    || self.focused != Some(FocusTarget { surface: trigger.surface, node: trigger.widget })
                {
                    return Ok(None);
                }
            }
            Source::Pointer(_) => {}
        }
        let Some(clip) = node.surface.rect.positive_intersection(node.surface.clip) else { return Ok(None) };
        let anchor = self.inspect_tooltip_anchor(trigger, |_, bounds| bounds)?;
        Ok(anchor.and_then(|bounds| bounds.positive_intersection(clip)).map(|anchor| (anchor, clip)))
    }

    /// Rechecks the real hover without accepting a point covered by a sibling or chrome.
    fn pointer_hits_tooltip_anchor(&self, trigger: Trigger, point: Vec2i) -> Result<bool, NcStatus> {
        if self.input_surface_at(point) != Some(trigger.surface) {
            return Ok(false);
        }
        let Some(node) = self.surfaces.node(trigger.surface) else { return Ok(false) };
        if node.overlay_contains(point) {
            return Ok(false);
        }
        let SurfaceBody::Widgets { runtime, root, .. } = &node.surface.body else {
            return Ok(false);
        };
        Ok(runtime.hit_test(root, point)? == Some(trigger.widget))
    }

    /// Copies geometry or a weak capability while the selected tree is borrowed.
    fn inspect_tooltip_anchor<T>(&self, trigger: Trigger, inspect: impl Fn(&Node, Recti) -> T) -> Result<Option<T>, NcStatus> {
        let Some(SurfaceBody::Widgets { runtime, root, .. }) = self.surfaces.surface(trigger.surface).map(|surface| &surface.body) else {
            return Ok(None);
        };
        runtime.inspect_tooltip_anchor(root, trigger.widget, inspect)
    }

    /// A tooltip paints over its own child surfaces, but beneath front siblings and ancestor chrome.
    fn tooltip_surface_covers_point(&self, owner: SurfaceKey, mut front: Option<SurfaceKey>) -> bool {
        while let Some(key) = front {
            if key == owner {
                return true;
            }
            front = self.surfaces.node(key).and_then(|node| node.parent);
        }
        false
    }

    /// Schedules an elapsed time for the pending tooltip's next ordinary update.
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn test_tooltip_time(&mut self, elapsed: Duration) {
        let Phase::Waiting(_, deadline) = self.tooltips.phase else {
            panic!("expected a waiting tooltip");
        };
        self.tooltips.test_now = Some(deadline - SHOW_DELAY + elapsed);
    }
}
