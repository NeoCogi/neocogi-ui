//! Shared one-axis scrollbar mapping, independent of retained nodes and popup ownership.
//!
//! Screen tracks use i32 rectangles; full content and offsets use i64. Translation
//! into a visible viewport must precede narrowing cumulative menu coordinates.

use crate::support::{AssetMetrics, ControlRole, ControlState, PointerState, Recti, Vec2i, WidgetPaintCtx};
use crate::support::math::RectExt;
use crate::abi::core::ScrollbarMode;

/// Immutable scrollbar sizing policy copied from one validated theme revision.
#[derive(Copy, Clone, Debug)]
pub struct ScrollbarStyle {
    /// Smallest (or fixed) scroll-box length along the movement axis.
    min_thumb_len: i32,
    /// Closed theme layout controlling button presence and scroll-box sizing.
    mode: ScrollbarMode,
}

impl Default for ScrollbarStyle {
    /// Keeps custom and empty styles on the uninterrupted proportional shaft.
    fn default() -> Self {
        Self {
            min_thumb_len: 0,
            mode: ScrollbarMode::Plain,
        }
    }
}

impl ScrollbarStyle {
    /// Captures the three layout inputs that must agree during measurement, hit testing, and paint.
    pub fn from_metrics(metrics: &AssetMetrics) -> Self {
        Self {
            min_thumb_len: metrics.thumb_size.max(0),
            mode: metrics.scrollbar_mode,
        }
    }

    /// Creates an explicit style for isolated scrollbar geometry callers.
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) const fn new(min_thumb_len: i32, mode: ScrollbarMode) -> Self {
        Self { min_thumb_len, mode }
    }
}

/// Mutually exclusive hit regions returned by shared scrollbar geometry.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ScrollbarPart {
    /// The arrow toward the minimum content offset.
    StartButton,
    /// The arrow toward the maximum content offset.
    EndButton,
    /// The movable scroll box.
    Thumb,
    /// Track portion before the scroll box.
    TrackBefore,
    /// Track portion after the scroll box.
    TrackAfter,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
/// Axis selector used by shared scrollbar geometry helpers.
pub enum ScrollbarAxis {
    /// Vertical scrollbar operating on y offsets.
    Vertical,
    /// Horizontal scrollbar operating on x offsets.
    Horizontal,
}

impl ScrollbarAxis {
    /// Returns the rectangle extent along this scrollbar's movement axis.
    fn rect_len(self, rect: Recti) -> i32 {
        match self {
            Self::Vertical => rect.height,
            Self::Horizontal => rect.width,
        }
    }

    /// Returns one point component along this scrollbar's movement axis.
    fn point(self, point: Vec2i) -> i32 {
        match self {
            Self::Vertical => point.y,
            Self::Horizontal => point.x,
        }
    }

    /// Returns the rectangle origin along this scrollbar's movement axis.
    fn origin(self, rect: Recti) -> i32 {
        match self {
            Self::Vertical => rect.y,
            Self::Horizontal => rect.x,
        }
    }

    /// Replaces the rectangle extent along this scrollbar's movement axis.
    fn with_len(self, mut rect: Recti, len: i32) -> Recti {
        match self {
            Self::Vertical => rect.height = len,
            Self::Horizontal => rect.width = len,
        }
        rect
    }

    /// Translates the rectangle origin along this scrollbar's movement axis.
    fn translate(self, mut rect: Recti, amount: i32) -> Recti {
        // translated_axis_origin = rectangle_axis_origin + amount.
        match self {
            Self::Vertical => rect.y = rect.y.saturating_add(amount),
            Self::Horizontal => rect.x = rect.x.saturating_add(amount),
        }
        rect
    }
}

/// Complete mapping between one scrollbar allocation and one content axis.
///
/// `thumb`, [`Self::drag_delta`], and [`Self::centered_offset`] all use the same scroll range and
/// thumb travel. Keeping those values together is important when the minimum thumb length is
/// larger than the proportional thumb.
#[derive(Copy, Clone, Debug)]
pub struct ScrollbarGeometry {
    /// Axis used to select rectangle and pointer components.
    axis: ScrollbarAxis,
    /// Complete local allocation, including optional arrow buttons.
    bounds: Recti,
    /// Scrollable shaft between optional arrow buttons.
    track: Recti,
    /// Optional arrow button toward the minimum offset.
    start_button: Option<Recti>,
    /// Optional arrow button toward the maximum offset.
    end_button: Option<Recti>,
    /// Proportional, minimum-bounded thumb rectangle inside `track`.
    thumb: Recti,
    /// Largest valid content offset.
    max_offset: i64,
    /// Number of pixels through which the thumb can move.
    thumb_travel: i32,
    /// Visible content length used for page clicks.
    view_len: i64,
    /// Whether a track click moves one page instead of centering the thumb.
    page_track: bool,
    /// Whether the paired trailing arrows use range-aware disabled states.
    smart_arrows: bool,
    /// Whether the minimum-offset arrow can move content.
    can_scroll_start: bool,
    /// Whether the maximum-offset arrow can move content.
    can_scroll_end: bool,
}

/// Multiplies before dividing in a wider domain and clamps the signed result to one coordinate.
fn scaled_ratio(value: i64, numerator: i64, denominator: i64) -> i64 {
    debug_assert!(numerator >= 0 && denominator > 0);
    // Full content may exceed screen coordinates. Even i64 content times an i32
    // pointer/track value remains exact in i128 before division and narrowing.
    (i128::from(value) * i128::from(numerator) / i128::from(denominator)).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

impl ScrollbarGeometry {
    /// Resolves one track and thumb for the supplied visible/content lengths and offset.
    pub fn new(
        axis: ScrollbarAxis,
        bounds: Recti,
        view_len: impl Into<i64>,
        content_len: impl Into<i64>,
        offset: impl Into<i64>,
        style: ScrollbarStyle,
    ) -> Self {
        // Normalize every external length once so later mapping functions operate on valid ranges.
        let bounds_len = axis.rect_len(bounds).max(0);
        // Short allocations keep both arrows equally sized and leave any remaining shaft beside them.
        let cross_len = match axis {
            ScrollbarAxis::Vertical => bounds.width,
            ScrollbarAxis::Horizontal => bounds.height,
        };
        let button_len = match style.mode {
            ScrollbarMode::Plain => 0,
            ScrollbarMode::EndButtonsFixed | ScrollbarMode::EndButtonsProportional | ScrollbarMode::TrailingButtonsProportional => {
                cross_len.max(0).min(bounds_len / 2)
            }
            _ => unreachable!("validated scrollbar mode"),
        };
        let trailing_pair = style.mode == ScrollbarMode::TrailingButtonsProportional;
        let start_button = (button_len > 0).then(|| {
            let start = if trailing_pair { bounds_len - 2 * button_len } else { 0 };
            axis.with_len(axis.translate(bounds, start), button_len)
        });
        let end_button = (button_len > 0).then(|| axis.with_len(axis.translate(bounds, bounds_len - button_len), button_len));
        let track = axis.with_len(axis.translate(bounds, if trailing_pair { 0 } else { button_len }), bounds_len - button_len * 2);
        let track_len = axis.rect_len(track);
        let view_len = view_len.into().max(0);
        let content_len = content_len.into().max(0);
        let offset = offset.into();
        let max_offset = scrollbar_max_scroll(content_len, view_len);
        let clamped_offset = offset.clamp(0, max_offset);

        // Proportional length represents the visible fraction; the style minimum preserves usability.
        let proportional = if content_len > 0 {
            // proportional_thumb_length = track_length * visible_length / content_length.
            scaled_ratio(i64::from(track_len), view_len, content_len).clamp(0, i64::from(track_len)) as i32
        } else {
            track_len
        };
        let thumb_len = if style.mode == ScrollbarMode::TrailingButtonsProportional && max_offset == 0 {
            // The Platinum inactive scroller keeps its pale shaft and dim arrows, without an
            // indicator that falsely suggests a draggable range.
            0
        } else if style.mode == ScrollbarMode::EndButtonsFixed && max_offset > 0 {
            style.min_thumb_len.max(0).min(track_len)
        } else {
            proportional.max(style.min_thumb_len.max(0)).min(track_len)
        };
        // thumb_travel = track_length - thumb_length.
        let thumb_travel = track_len.saturating_sub(thumb_len).max(0);
        // Map clamped content offset into thumb travel using the same integer ratio inverted by drag.
        let thumb_offset = if max_offset > 0 && thumb_travel > 0 {
            // thumb_offset = clamped_content_offset * thumb_travel / maximum_content_offset.
            scaled_ratio(clamped_offset, i64::from(thumb_travel), max_offset) as i32
        } else {
            0
        };
        let thumb = axis.translate(axis.with_len(track, thumb_len), thumb_offset);

        Self {
            axis,
            bounds,
            track,
            start_button,
            end_button,
            thumb,
            max_offset,
            thumb_travel,
            view_len,
            page_track: style.mode != ScrollbarMode::Plain,
            smart_arrows: trailing_pair,
            can_scroll_start: clamped_offset > 0,
            can_scroll_end: clamped_offset < max_offset,
        }
    }

    /// Returns the single committed upper bound in content units.
    pub fn max_offset(self) -> i64 {
        self.max_offset
    }

    /// Returns the shaft between any reserved arrow buttons.
    pub fn track(self) -> Recti {
        self.track
    }

    /// Returns the complete painted and hittable allocation.
    pub fn bounds(self) -> Recti {
        self.bounds
    }

    /// Returns the minimum-offset arrow button when this style reserves one.
    pub fn start_button(self) -> Option<Recti> {
        self.start_button
    }

    /// Returns the maximum-offset arrow button when this style reserves one.
    pub fn end_button(self) -> Option<Recti> {
        self.end_button
    }

    /// Returns the painted and hit-tested thumb rectangle.
    pub fn thumb(self) -> Recti {
        self.thumb
    }

    /// Resolves one arrow's range and interaction state without affecting the sibling arrow.
    fn arrow_state(self, base: ControlState, part: ScrollbarPart, pressed: bool) -> ControlState {
        let can_scroll = match part {
            ScrollbarPart::StartButton => self.can_scroll_start,
            ScrollbarPart::EndButton => self.can_scroll_end,
            ScrollbarPart::Thumb | ScrollbarPart::TrackBefore | ScrollbarPart::TrackAfter => unreachable!("only arrows request arrow state"),
        };
        let base = if self.smart_arrows && !can_scroll { ControlState::Disabled } else { base };
        child_state(base, pressed)
    }

    /// Classifies a pointer once so every consumer uses the same non-overlapping hit regions.
    pub fn part_at(self, pointer: Vec2i) -> Option<ScrollbarPart> {
        if !self.bounds.contains_point(pointer) {
            return None;
        }
        if self.start_button.is_some_and(|rect| rect.contains_point(pointer)) {
            return Some(ScrollbarPart::StartButton);
        }
        if self.end_button.is_some_and(|rect| rect.contains_point(pointer)) {
            return Some(ScrollbarPart::EndButton);
        }
        if self.thumb.contains_point(pointer) {
            return Some(ScrollbarPart::Thumb);
        }
        if self.track.contains_point(pointer) {
            return Some(if self.axis.point(pointer) < self.axis.origin(self.thumb) {
                ScrollbarPart::TrackBefore
            } else {
                ScrollbarPart::TrackAfter
            });
        }
        None
    }

    /// Resolves a single arrow click, clamping the caller's semantic step to the content range.
    pub fn arrow_offset(self, part: ScrollbarPart, current: i64, step: i64) -> i64 {
        let movement = match part {
            ScrollbarPart::StartButton => -step.max(1),
            ScrollbarPart::EndButton => step.max(1),
            ScrollbarPart::Thumb | ScrollbarPart::TrackBefore | ScrollbarPart::TrackAfter => 0,
        };
        current.saturating_add(movement).clamp(0, self.max_offset)
    }

    /// Applies the theme's shaft-click policy without letting arrows or the thumb act as track.
    pub fn track_offset(self, part: ScrollbarPart, pointer: Vec2i, current: i64) -> i64 {
        if !matches!(part, ScrollbarPart::TrackBefore | ScrollbarPart::TrackAfter) {
            return current.clamp(0, self.max_offset);
        }
        if !self.page_track {
            return self.centered_offset(pointer);
        }
        let page = self.view_len.max(1);
        match part {
            ScrollbarPart::TrackBefore => current.saturating_sub(page).clamp(0, self.max_offset),
            ScrollbarPart::TrackAfter => current.saturating_add(page).clamp(0, self.max_offset),
            ScrollbarPart::StartButton | ScrollbarPart::EndButton | ScrollbarPart::Thumb => unreachable!(),
        }
    }

    /// Converts pointer movement into the exactly inverse content-offset movement.
    pub fn drag_delta(self, delta: Vec2i) -> i64 {
        // A non-scrollable range or immobile thumb cannot produce a meaningful content delta.
        if self.thumb_travel <= 0 || self.max_offset <= 0 {
            return 0;
        }
        // content_delta = pointer_delta * maximum_content_offset / thumb_travel.
        scaled_ratio(i64::from(self.axis.point(delta)), self.max_offset, i64::from(self.thumb_travel))
    }

    /// Returns the offset that centers the thumb on `pointer`, clamped to the track.
    pub fn centered_offset(self, pointer: Vec2i) -> i64 {
        // Track clicks use the same travel/range mapping as dragging, centered on the thumb.
        if self.thumb_travel <= 0 || self.max_offset <= 0 {
            return 0;
        }
        let thumb_len = self.axis.rect_len(self.thumb);
        // track_pointer = pointer_axis_position - track_axis_origin.
        let track_pointer = self.axis.point(pointer).saturating_sub(self.axis.origin(self.track));
        // centered_thumb = clamp(track_pointer - thumb_length / 2, 0, thumb_travel).
        let centered = track_pointer.saturating_sub(thumb_len / 2).clamp(0, self.thumb_travel);
        // content_offset = centered_thumb * maximum_content_offset / thumb_travel.
        scaled_ratio(i64::from(centered), self.max_offset, i64::from(self.thumb_travel))
    }
}

/// Returns the largest scroll offset needed to reveal all content.
pub fn scrollbar_max_scroll(content_len: i64, view_len: i64) -> i64 {
    // maximum_scroll = max(content_length - visible_length, 0).
    content_len.max(0).saturating_sub(view_len.max(0)).max(0)
}

/// Paints the shared shaft, thumb, and optional arrow buttons in the caller's clip.
///
/// `pressed` belongs to the pointer owner, so only the physical part under that lease receives
/// pressed artwork. A menu-row capture must not depress every scrollbar child.
pub fn paint_scrollbar(ctx: &mut WidgetPaintCtx<'_>, geometry: ScrollbarGeometry, pressed: Option<ScrollbarPart>) {
    let base = ctx.control_state();
    let track_base = if geometry.smart_arrows && geometry.max_offset == 0 {
        ControlState::Disabled
    } else {
        base
    };
    let _ = ctx.draw_control_state(ControlRole::ScrollbarTrack, child_state(track_base, false), geometry.track());
    if geometry.thumb.width > 0 && geometry.thumb.height > 0 {
        let thumb_state = child_state(base, pressed == Some(ScrollbarPart::Thumb));
        let _ = ctx.draw_control_state(ControlRole::ScrollbarThumb, thumb_state, geometry.thumb());
        let grip_color = ctx.skin().control(ControlRole::ScrollbarThumb, thumb_state).content_color;
        if grip_color.a > 0 {
            if let Some(lines) = thumb_grip_rects(geometry.axis, geometry.thumb()) {
                for line in lines {
                    ctx.draw_rect(line, grip_color);
                }
            }
        }
    }
    if let Some(button) = geometry.start_button() {
        let state = geometry.arrow_state(base, ScrollbarPart::StartButton, pressed == Some(ScrollbarPart::StartButton));
        let content = ctx.draw_control_state(ControlRole::ScrollbarArrow, state, button).unwrap_or(button);
        paint_arrow(
            ctx,
            geometry.axis,
            content,
            true,
            ctx.skin().control(ControlRole::ScrollbarArrow, state).content_color,
        );
    }
    if let Some(button) = geometry.end_button() {
        let state = geometry.arrow_state(base, ScrollbarPart::EndButton, pressed == Some(ScrollbarPart::EndButton));
        let content = ctx.draw_control_state(ControlRole::ScrollbarArrow, state, button).unwrap_or(button);
        paint_arrow(
            ctx,
            geometry.axis,
            content,
            false,
            ctx.skin().control(ControlRole::ScrollbarArrow, state).content_color,
        );
    }
}

/// Returns three centered one-pixel grip lines perpendicular to thumb travel when they fit.
fn thumb_grip_rects(axis: ScrollbarAxis, thumb: Recti) -> Option<[Recti; 3]> {
    let cross = match axis {
        ScrollbarAxis::Vertical => thumb.width,
        ScrollbarAxis::Horizontal => thumb.height,
    };
    if axis.rect_len(thumb) < 10 || cross < 8 {
        return None;
    }
    let span = 6.min(cross - 2);
    Some(std::array::from_fn(|index| {
        let shift = i32::try_from(index).unwrap() * 2 - 2;
        match axis {
            ScrollbarAxis::Vertical => Recti::new(
                thumb.x.saturating_add((thumb.width - span) / 2),
                thumb.y.saturating_add(thumb.height / 2).saturating_add(shift),
                span,
                1,
            ),
            ScrollbarAxis::Horizontal => Recti::new(
                thumb.x.saturating_add(thumb.width / 2).saturating_add(shift),
                thumb.y.saturating_add((thumb.height - span) / 2),
                1,
                span,
            ),
        }
    }))
}

/// Preserves disabled and focus ownership while assigning pressed artwork to one child only.
fn child_state(base: ControlState, pressed: bool) -> ControlState {
    let pointer = if pressed {
        PointerState::Pressed
    } else {
        match base {
            ControlState::Enabled(PointerState::Hovered) | ControlState::Focused(PointerState::Hovered) => PointerState::Hovered,
            ControlState::Enabled(_) | ControlState::Focused(_) | ControlState::Disabled => PointerState::Normal,
        }
    };
    match base {
        ControlState::Disabled => ControlState::Disabled,
        ControlState::Enabled(_) => ControlState::Enabled(pointer),
        ControlState::Focused(_) => ControlState::Focused(pointer),
    }
}

/// Paints one centered four-row pixel arrow inside a themed button's content rectangle.
fn paint_arrow(ctx: &mut WidgetPaintCtx<'_>, axis: ScrollbarAxis, content: Recti, toward_start: bool, color: crate::support::Color) {
    let cross_len = match axis {
        ScrollbarAxis::Vertical => content.width,
        ScrollbarAxis::Horizontal => content.height,
    };
    let levels = 4.min(axis.rect_len(content).max(0)).min(cross_len.max(0).saturating_add(1) / 2);
    for index in 0..levels {
        let span = 2 * if toward_start { index } else { levels - index - 1 } + 1;
        let pixel = match axis {
            ScrollbarAxis::Vertical => Recti::new(
                content.x.saturating_add((content.width - span) / 2),
                content.y.saturating_add((content.height - levels) / 2).saturating_add(index),
                span,
                1,
            ),
            ScrollbarAxis::Horizontal => Recti::new(
                content.x.saturating_add((content.width - levels) / 2).saturating_add(index),
                content.y.saturating_add((content.height - span) / 2),
                1,
                span,
            ),
        };
        ctx.draw_rect(pixel, color);
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    /// Full menu ranges survive beyond i32 while both thumb endpoints stay exact.
    #[test]
    fn wide_content_endpoints_and_inverse() {
        let content = 65_536_i64 * 40_000;
        let track = Recti::new(10, 20, 12, 400);
        let start = ScrollbarGeometry::new(
            ScrollbarAxis::Vertical,
            track,
            400_000,
            content,
            0,
            ScrollbarStyle::new(16, ScrollbarMode::Plain),
        );
        assert_eq!(start.thumb().y, 20);
        assert_eq!(start.max_offset(), content - 400_000);
        let end = ScrollbarGeometry::new(
            ScrollbarAxis::Vertical,
            track,
            400_000,
            content,
            start.max_offset(),
            ScrollbarStyle::new(16, ScrollbarMode::Plain),
        );
        assert_eq!(end.thumb().y + end.thumb().height, 420);
        assert_eq!(end.centered_offset(Vec2i::new(10, 420)), end.max_offset());
        assert_eq!(end.drag_delta(Vec2i::new(0, 384)), end.max_offset());
        assert_eq!(end.centered_offset(Vec2i::new(10, -100)), 0);
    }

    /// The widest admitted content and pointer multiplication cannot overflow.
    #[test]
    fn wide_products_and_empty_tracks_are_total() {
        let full = ScrollbarGeometry::new(
            ScrollbarAxis::Horizontal,
            Recti::new(0, 0, 100, 8),
            10,
            i64::MAX,
            0,
            ScrollbarStyle::new(1, ScrollbarMode::Plain),
        );
        assert_eq!(full.drag_delta(Vec2i::new(i32::MAX, 0)), i64::MAX);
        for extent in [0, -1] {
            let empty = ScrollbarGeometry::new(
                ScrollbarAxis::Vertical,
                Recti::new(0, 0, 8, extent),
                0,
                i64::MAX,
                0,
                ScrollbarStyle::new(20, ScrollbarMode::Plain),
            );
            assert_eq!(empty.drag_delta(Vec2i::new(0, i32::MAX)), 0);
            assert_eq!(empty.centered_offset(Vec2i::new(0, i32::MAX)), 0);
        }
        assert_eq!(scrollbar_max_scroll(-1, 10), 0);
    }

    /// Content shorter than the viewport fills the track even at wide view lengths.
    #[test]
    fn oversized_viewport_has_a_full_inert_thumb() {
        let track = Recti::new(4, 6, 100, 8);
        let geometry = ScrollbarGeometry::new(ScrollbarAxis::Horizontal, track, i64::MAX, 1, 0, ScrollbarStyle::new(1, ScrollbarMode::Plain));
        let thumb = geometry.thumb();
        assert_eq!((thumb.x, thumb.y, thumb.width, thumb.height), (4, 6, 100, 8));
        assert_eq!(geometry.max_offset(), 0);
        assert_eq!(geometry.centered_offset(Vec2i::new(90, 6)), 0);
    }

    /// Both axis orientations reserve equal end buttons, a bounded shaft, and a movable square box.
    #[test]
    fn fixed_end_buttons_partition_both_axes_and_hit_without_overlap() {
        for (axis, bounds, start, end, before, after, delta) in [
            (
                ScrollbarAxis::Vertical,
                Recti::new(2, 4, 16, 100),
                Vec2i::new(10, 12),
                Vec2i::new(10, 96),
                Vec2i::new(10, 30),
                Vec2i::new(10, 72),
                Vec2i::new(0, 26),
            ),
            (
                ScrollbarAxis::Horizontal,
                Recti::new(4, 2, 100, 16),
                Vec2i::new(12, 10),
                Vec2i::new(96, 10),
                Vec2i::new(30, 10),
                Vec2i::new(72, 10),
                Vec2i::new(26, 0),
            ),
        ] {
            let bar = ScrollbarGeometry::new(axis, bounds, 20, 200, 90, ScrollbarStyle::new(16, ScrollbarMode::EndButtonsFixed));
            assert_eq!(bar.part_at(start), Some(ScrollbarPart::StartButton));
            assert_eq!(bar.part_at(end), Some(ScrollbarPart::EndButton));
            assert_eq!(bar.part_at(before), Some(ScrollbarPart::TrackBefore));
            assert_eq!(bar.part_at(after), Some(ScrollbarPart::TrackAfter));
            assert_eq!(axis.rect_len(bar.thumb()), 16);
            assert_eq!(axis.rect_len(bar.track()), 68);
            assert_eq!(bar.drag_delta(delta), 90);
            assert_eq!(bar.arrow_offset(ScrollbarPart::StartButton, 90, 20), 70);
            assert_eq!(bar.arrow_offset(ScrollbarPart::EndButton, 90, 20), 110);
            assert_eq!(bar.track_offset(ScrollbarPart::TrackBefore, before, 90), 70);
            assert_eq!(bar.track_offset(ScrollbarPart::TrackAfter, after, 90), 110);
            assert_eq!(bar.part_at(Vec2i::new(-1, -1)), None);
        }
    }

    /// The Windows 95 mode retains proportional sizing and plain custom themes retain old clicks.
    #[test]
    fn proportional_end_buttons_and_plain_track_have_distinct_policies() {
        let bounds = Recti::new(0, 0, 100, 16);
        let classic = ScrollbarGeometry::new(
            ScrollbarAxis::Horizontal,
            bounds,
            25,
            100,
            0,
            ScrollbarStyle::new(16, ScrollbarMode::EndButtonsProportional),
        );
        assert_eq!(classic.thumb().width, 17);
        assert_eq!(classic.start_button().unwrap().width, 16);
        assert_eq!(classic.end_button().unwrap().x, 84);
        let plain = ScrollbarGeometry::new(ScrollbarAxis::Horizontal, bounds, 25, 100, 0, ScrollbarStyle::new(16, ScrollbarMode::Plain));
        assert_eq!(plain.thumb().width, 25);
        assert!(plain.start_button().is_none());
        let pointer = Vec2i::new(80, 8);
        assert_eq!(plain.track_offset(ScrollbarPart::TrackAfter, pointer, 0), plain.centered_offset(pointer));
        assert_eq!(classic.track_offset(ScrollbarPart::TrackAfter, pointer, 0), 25);
    }

    /// Smart Scrolling places both arrows after the proportional shaft on either axis.
    #[test]
    fn trailing_buttons_partition_both_axes_and_route_each_part() {
        for axis in [ScrollbarAxis::Horizontal, ScrollbarAxis::Vertical] {
            let bounds = Recti::new(
                4,
                7,
                if axis == ScrollbarAxis::Horizontal { 100 } else { 16 },
                if axis == ScrollbarAxis::Vertical { 100 } else { 16 },
            );
            let bar = ScrollbarGeometry::new(axis, bounds, 25, 100, 25, ScrollbarStyle::new(16, ScrollbarMode::TrailingButtonsProportional));
            let start = bar.start_button().unwrap();
            let end = bar.end_button().unwrap();
            assert_eq!(axis.origin(bar.track()), axis.origin(bounds));
            assert_eq!(axis.rect_len(bar.track()), 68);
            assert_eq!(axis.origin(start), axis.origin(bounds) + 68);
            assert_eq!(axis.origin(end), axis.origin(bounds) + 84);
            assert_eq!(axis.rect_len(bar.thumb()), 17);
            let center = |rect: Recti| Vec2i::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
            assert_eq!(bar.part_at(center(start)), Some(ScrollbarPart::StartButton));
            assert_eq!(bar.part_at(center(end)), Some(ScrollbarPart::EndButton));
            assert_eq!(bar.arrow_offset(ScrollbarPart::StartButton, 25, 5), 20);
            assert_eq!(bar.arrow_offset(ScrollbarPart::EndButton, 25, 5), 30);
        }
    }

    /// Smart Scrolling omits a meaningless indicator and dims only arrows at their range limit.
    #[test]
    fn trailing_buttons_distinguish_empty_start_middle_and_end_states() {
        let bounds = Recti::new(4, 7, 16, 100);
        let style = ScrollbarStyle::new(16, ScrollbarMode::TrailingButtonsProportional);
        let base = ControlState::Enabled(PointerState::Normal);
        let empty = ScrollbarGeometry::new(ScrollbarAxis::Vertical, bounds, 100, 100, 0, style);
        assert_eq!(empty.thumb().height, 0);
        assert_eq!(empty.arrow_state(base, ScrollbarPart::StartButton, false), ControlState::Disabled);
        assert_eq!(empty.arrow_state(base, ScrollbarPart::EndButton, false), ControlState::Disabled);
        assert_eq!(empty.part_at(Vec2i::new(12, 20)), Some(ScrollbarPart::TrackAfter));

        let start = ScrollbarGeometry::new(ScrollbarAxis::Vertical, bounds, 25, 100, 0, style);
        assert_eq!(start.thumb().height, 17);
        assert_eq!(start.arrow_state(base, ScrollbarPart::StartButton, false), ControlState::Disabled);
        assert_eq!(
            start.arrow_state(base, ScrollbarPart::EndButton, true),
            ControlState::Enabled(PointerState::Pressed)
        );

        let middle = ScrollbarGeometry::new(ScrollbarAxis::Vertical, bounds, 25, 100, 25, style);
        assert_eq!(middle.arrow_state(base, ScrollbarPart::StartButton, false), base);
        assert_eq!(middle.arrow_state(base, ScrollbarPart::EndButton, false), base);

        let end = ScrollbarGeometry::new(ScrollbarAxis::Vertical, bounds, 25, 100, 75, style);
        assert_eq!(
            end.arrow_state(base, ScrollbarPart::StartButton, true),
            ControlState::Enabled(PointerState::Pressed)
        );
        assert_eq!(end.arrow_state(base, ScrollbarPart::EndButton, false), ControlState::Disabled);
    }

    /// An opt-in grip remains centered as the proportional thumb changes length or orientation.
    #[test]
    fn thumb_grip_lines_fit_and_follow_both_axes() {
        for length in [16, 31, 80] {
            let vertical = thumb_grip_rects(ScrollbarAxis::Vertical, Recti::new(4, 7, 16, length)).unwrap();
            assert_eq!(
                vertical.map(|line| (line.x, line.y, line.width, line.height)),
                [(9, 7 + length / 2 - 2, 6, 1), (9, 7 + length / 2, 6, 1), (9, 7 + length / 2 + 2, 6, 1),]
            );
            let horizontal = thumb_grip_rects(ScrollbarAxis::Horizontal, Recti::new(4, 7, length, 16)).unwrap();
            assert_eq!(
                horizontal.map(|line| (line.x, line.y, line.width, line.height)),
                [(4 + length / 2 - 2, 12, 1, 6), (4 + length / 2, 12, 1, 6), (4 + length / 2 + 2, 12, 1, 6),]
            );
        }
        assert!(thumb_grip_rects(ScrollbarAxis::Vertical, Recti::new(0, 0, 16, 0)).is_none());
        assert!(thumb_grip_rects(ScrollbarAxis::Horizontal, Recti::new(0, 0, 8, 16)).is_none());
        assert!(thumb_grip_rects(ScrollbarAxis::Vertical, Recti::new(i32::MAX - 4, i32::MAX - 4, 16, 80)).is_some());
    }

    /// Tiny allocations cannot overlap or overflow even when both buttons consume the full axis.
    #[test]
    fn short_classic_bar_has_two_bounded_buttons_and_no_drag_travel() {
        let bounds = Recti::new(3, 7, 16, 9);
        let bar = ScrollbarGeometry::new(
            ScrollbarAxis::Vertical,
            bounds,
            1,
            100,
            0,
            ScrollbarStyle::new(16, ScrollbarMode::EndButtonsFixed),
        );
        assert_eq!(bar.start_button().unwrap().height, 4);
        assert_eq!(bar.end_button().unwrap().y, 12);
        assert_eq!(bar.track().height, 1);
        assert_eq!(bar.drag_delta(Vec2i::new(0, 500)), 0);
        assert_eq!(bar.arrow_offset(ScrollbarPart::EndButton, 0, 5), 5);
    }

    /// A captured menu row or sibling button must not press every scrollbar part.
    #[test]
    fn child_visual_state_keeps_focus_and_isolates_the_pressed_part() {
        assert_eq!(
            child_state(ControlState::Enabled(PointerState::Pressed), false),
            ControlState::Enabled(PointerState::Normal)
        );
        assert_eq!(
            child_state(ControlState::Focused(PointerState::Pressed), true),
            ControlState::Focused(PointerState::Pressed)
        );
        assert_eq!(child_state(ControlState::Disabled, true), ControlState::Disabled);
    }
}

/// Selects complete corner layers from window availability and actual scrollbar occupancy.
/// Both window-owned scrolling content and ordinary window chrome use this single state rule.
pub(crate) fn window_corner_style(show_inactive: bool, active: bool, enabled: bool, scroll_corner: bool) -> crate::abi::core::WindowCornerStyle {
    use crate::abi::core::WindowCornerStyle;
    let grip = enabled && (active || show_inactive);
    match (scroll_corner, grip) {
        (false, false) => WindowCornerStyle::Hidden,
        (false, true) => WindowCornerStyle::ResizeGrip,
        (true, false) => WindowCornerStyle::ScrollCorner,
        (true, true) => WindowCornerStyle::ScrollCornerWithGrip,
    }
}
