//
// Copyright 2023-Present (c) Raja Lehtihet & Wael El Oraiby
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
// this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
// this list of conditions and the following disclaimer in the documentation
// and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
// may be used to endorse or promote products derived from this software without
// specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
// AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
// LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
// CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
// SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
// INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
// CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
// ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.
//

use crate::nodes::{SurfaceRole};

use std::rc::Rc;

use bitflags::bitflags;

use crate::nodes::widgets::{ScrollValues, Scrollbar, ScrollbarAxis, ScrollbarParameters};
use crate::runtime::placement::{PlacementOutcome, PlacementState};
use crate::nodes::{
    ChildParticipation, ContainerWidget, Dimensioni, FrameRole, MeasureCtx, Recti, UiInputEvent, Vec2i, Widget, WidgetOption, WidgetPaintCtx, WidgetUpdateCtx,
};

use super::{ContainerLayoutCtx};

/// The complete finite candidate space for responsive scrollbar presence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum BarPresence {
    /// Neither axis consumes viewport space.
    None = 0,
    /// Only the horizontal track consumes space.
    Horizontal = 1,
    /// Only the vertical track consumes space.
    Vertical = 2,
    /// Both tracks consume space.
    Both = 3,
}
impl BarPresence {
    /// Converts two independently admitted overflow decisions into a finite state.
    fn axes(horizontal: bool, vertical: bool) -> Self {
        match (horizontal, vertical) {
            (false, false) => Self::None,
            (true, false) => Self::Horizontal,
            (false, true) => Self::Vertical,
            (true, true) => Self::Both,
        }
    }
    /// Reads horizontal occupancy without relying on a mutable layout summary.
    fn horizontal(self) -> bool {
        matches!(self, Self::Horizontal | Self::Both)
    }
    /// Reads vertical occupancy without relying on a mutable layout summary.
    fn vertical(self) -> bool {
        matches!(self, Self::Vertical | Self::Both)
    }
    /// Keeps every axis required by members of an actual repeated cycle.
    fn union(self, other: Self) -> Self {
        Self::axes(self.horizontal() || other.horizontal(), self.vertical() || other.vertical())
    }
}

/// Candidate geometry is observational data, never a speculative child placement.
#[derive(Clone, Copy)]
struct BarLayout {
    /// Surface after subtracting occupied scrollbar tracks.
    body: Recti,
    /// Skin-padded viewport offered to the scrolling surface.
    view: Recti,
    /// Filled preferred content extent associated with exactly this viewport.
    extent: Dimensioni,
}

/// Follow the retained start to a fixed point or commit the union of the actual
/// repeated cycle. Four states bound distinct measurements; a new cycle union is
/// necessarily Both and consumes one of those four slots. No monotonicity is assumed.
fn resolve_bars(
    initial: BarPresence,
    mut measure: impl FnMut(BarPresence) -> Result<(BarPresence, BarLayout), NcStatus>,
) -> Result<(BarPresence, BarLayout), NcStatus> {
    let mut state = initial;
    let mut path = [initial; 4];
    let mut length = 0;
    let mut measured = [None; 4];
    loop {
        let (next, layout) = measure(state)?;
        measured[state as usize] = Some(layout);
        // Each continuation adds a previously unseen state. A repeat returns below,
        // so length cannot exceed the four variants before indexing this array.
        path[length] = state;
        length += 1;
        if next == state {
            return Ok((state, layout));
        }
        if let Some(cycle_start) = path[..length].iter().position(|candidate| *candidate == next) {
            let union = path[cycle_start..length].iter().copied().fold(BarPresence::None, BarPresence::union);
            let final_layout = match measured[union as usize] {
                Some(layout) => layout,
                None => measure(union)?.1,
            };
            // The cycle policy is terminal, even if responsive content would remove a bar.
            return Ok((union, final_layout));
        }
        state = next;
    }
}

/// Returns the child allocation for one scrollbar adjacent to the resolved content body.
fn scrollbar_track(axis: ScrollbarAxis, body: Recti, scrollbar_size: i32) -> Recti {
    // Start with the body so the track preserves its cross-axis origin and extent.
    let mut track = body;
    match axis {
        ScrollbarAxis::Vertical => {
            // vertical_track_x = body_x + body_width.
            track.x = body.x.saturating_add(body.width);
            track.width = scrollbar_size;
        }
        ScrollbarAxis::Horizontal => {
            // horizontal_track_y = body_y + body_height.
            track.y = body.y.saturating_add(body.height);
            track.height = scrollbar_size;
        }
    }
    track
}

/// Places both axis tracks and their shared corner after responsive bar presence is settled.
/// A window-filling area leaves the grow-box corner free even when only one axis needs a bar.
fn scrollbar_tracks(body: Recti, vertical_width: i32, horizontal_height: i32, window_corner: bool) -> (Recti, Recti, Option<Recti>) {
    let mut vertical = scrollbar_track(ScrollbarAxis::Vertical, body, vertical_width);
    let mut horizontal = scrollbar_track(ScrollbarAxis::Horizontal, body, horizontal_height);
    let vertical_present = vertical_width > 0 && vertical.height > 0;
    let horizontal_present = horizontal_height > 0 && horizontal.width > 0;
    let reserve_below = if window_corner && vertical_present && !horizontal_present {
        vertical_width.min(vertical.height)
    } else {
        0
    };
    let reserve_right = if window_corner && horizontal_present && !vertical_present {
        horizontal_height.min(horizontal.width)
    } else {
        0
    };
    vertical.height = vertical.height.saturating_sub(reserve_below);
    horizontal.width = horizontal.width.saturating_sub(reserve_right);
    let corner = ((vertical_present && horizontal_present) || reserve_below > 0 || reserve_right > 0).then(|| {
        Recti::new(
            if vertical_present {
                vertical.x
            } else {
                horizontal.x.saturating_add(horizontal.width)
            },
            if horizontal_present {
                horizontal.y
            } else {
                vertical.y.saturating_add(vertical.height)
            },
            if vertical_present { vertical_width } else { reserve_right },
            if horizontal_present { horizontal_height } else { reserve_below },
        )
    });
    (vertical, horizontal, corner)
}

bitflags! {
    #[derive(Copy, Clone)]
    /// Options fixed when a retained scroll area is constructed.
    pub struct ScrollAreaOption : u32 {
        /// Gives the scroll area a Skin-owned outer border and inset content area.
        const FRAME = 1024;
        /// Enables scrolling and scrollbars initially.
        const ENABLE_SCROLL = 32;
        /// No special options.
        const NONE = 0;
    }
}

/// Geometry retained only to describe the latest committed scroll surface.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct ScrollAreaGeometry {
    /// Complete widget-local surface, excluding an optional generic frame.
    surface: Recti,
    /// Clamped content translation represented as positive scroll coordinates.
    offset: Vec2i,
    /// Widget-local text or child viewport, used for clipping and scroll reveal.
    pub(crate) viewport: Recti,
    /// Parent-local allocation of the vertical scrollbar child.
    vertical: Option<Recti>,
    /// Parent-local allocation of the horizontal scrollbar child.
    horizontal: Option<Recti>,
    /// Non-interactive gap between two visible scrollbar children.
    corner: Option<Recti>,
}

/// Converged viewport and the exact two managed ranges it was computed with.
pub(crate) struct ScrollPlacement {
    /// Complete local geometry and clamped translation.
    geometry: ScrollAreaGeometry,
    /// Horizontal range and applied offset for the candidate track.
    horizontal: ScrollValues,
    /// Vertical range and applied offset for the candidate track.
    vertical: ScrollValues,
}

/// Exact independent requests observed before calculating a placement.
pub(crate) struct ScrollPlacementRequest {
    /// Requested translation. The rich editor can change the candidate to reveal a caret.
    pub(crate) offset: Vec2i,
    /// Axis revisions seen alongside those requests.
    horizontal: Option<u64>,
    vertical: Option<u64>,
}

impl ScrollPlacement {
    /// Calculates ranges and clamped offsets without changing any reader's view.
    fn new(mut geometry: ScrollAreaGeometry, extent: Dimensioni, requested: Vec2i) -> Self {
        let horizontal = geometry.horizontal.map_or(ScrollValues::default(), |_| ScrollValues::new(geometry.viewport.width, extent.width, requested.x));
        let vertical = geometry.vertical.map_or(ScrollValues::default(), |_| ScrollValues::new(geometry.viewport.height, extent.height, requested.y));
        geometry.offset = Vec2i::new(horizontal.offset, vertical.offset);
        Self { geometry, horizontal, vertical }
    }
}

/// Supplies a provisional translation only to the paired synchronous ScrollSurface.
struct SurfaceOffset<'a> {
    /// Private projection inaccessible to public scrolling observers.
    slot: &'a std::cell::Cell<Option<Vec2i>>,
    /// Suspended translation for a possible nested call.
    previous: Option<Vec2i>,
}

/// Paired widths used by a composed editor before and after virtual expansion.
#[derive(Clone, Copy)]
struct ScrollContentWidth {
    /// Width constraint offered by the nested surface before allocating wide content.
    measured: i32,
    /// Outer width allocated to the same child for update and paint.
    allocated: i32,
}

impl Drop for SurfaceOffset<'_> {
    fn drop(&mut self) {
        self.slot.set(self.previous);
    }
}

/// Returns the nearest non-negative offset that reveals one interval inside a viewport.
fn offset_to_reveal_interval(offset: i32, viewport_len: i32, interval_start: i32, interval_len: i32) -> i32 {
    // A zero-size viewport cannot reveal content. Preserve the existing request so a later layout
    // with usable geometry remains authoritative.
    if viewport_len <= 0 {
        return offset.max(0);
    }

    // Normalize the requested interval before comparing it with the currently visible range.
    let start = interval_start.max(0);
    let end = start.saturating_add(interval_len.max(0));
    let visible_start = offset.max(0);
    let visible_end = visible_start.saturating_add(viewport_len);

    if start < visible_start {
        // Reveal content before the viewport by aligning its leading edge.
        start
    } else if end > visible_end {
        // Reveal content after the viewport by aligning its trailing edge. Do not clamp against the
        // last committed content range because an editor may have expanded before the next layout.
        end.saturating_sub(viewport_len).max(0)
    } else {
        // Keep the current offset when the complete requested interval is already visible.
        visible_start
    }
}

/// Shared scrolling data contains no widget/parent references and never owns a child collection.
/// Actual scrollbar widgets and the transform/editor composition share these exact scalar values.
pub(crate) struct ScrollModel {
    /// The horizontal scrollbar's one authoritative range and requested offset.
    horizontal: Rc<crate::nodes::widgets::ScrollAxisState>,
    /// The vertical scrollbar's one authoritative range and requested offset.
    vertical: Rc<crate::nodes::widgets::ScrollAxisState>,
    /// Parent-controlled enablement determines wheel routing and structural participation.
    enabled: std::cell::Cell<bool>,
    /// One copied committed geometry summary, shared with caret reveal requests.
    geometry: PlacementState<ScrollAreaGeometry>,
    /// Width passed to application content before the scroll surface expands its virtual allocation.
    content_measure_width: PlacementState<Option<ScrollContentWidth>>,
    /// Scoped translation passed only to the paired native scroll surface.
    surface_offset: std::cell::Cell<Option<Vec2i>>,
    /// Enablement changes persist independently of ordinary update participation.
    dirty: std::cell::Cell<bool>,
}
impl ScrollModel {
    /// Composes existing scrollbar state without creating another authority for either offset.
    pub(crate) fn new(horizontal: Rc<crate::nodes::widgets::ScrollAxisState>, vertical: Rc<crate::nodes::widgets::ScrollAxisState>, enabled: bool) -> Rc<Self> {
        Rc::new(Self {
            horizontal,
            vertical,
            enabled: std::cell::Cell::new(enabled),
            geometry: PlacementState::default(),
            content_measure_width: PlacementState::default(),
            surface_offset: std::cell::Cell::new(None),
            dirty: std::cell::Cell::new(false),
        })
    }
    /// Constructs the actual scrollbar widgets and their shared axis model.
    pub(crate) fn create_bars(
        host: &ComPtr<IWidgetHostAbi>,
        enabled: bool,
        resources: Option<&crate::nodes::widget_object::SharedAssets>,
    ) -> Result<(Rc<Self>, [neocogi_com_sdk::ComBox<IWidgetAbi>; 2]), NcStatus> {
        let horizontal_parameters = ScrollbarParameters::new(ScrollbarAxis::Horizontal);
        let horizontal_options = horizontal_parameters.opt;
        let horizontal_runtime = WidgetRuntime::for_resources(host.clone(), horizontal_options, resources)?;
        let horizontal = Scrollbar::managed(horizontal_runtime, horizontal_parameters);
        let vertical_parameters = ScrollbarParameters::new(ScrollbarAxis::Vertical);
        let vertical_options = vertical_parameters.opt;
        let vertical_runtime = WidgetRuntime::for_resources(host.clone(), vertical_options, resources)?;
        let vertical = Scrollbar::managed(vertical_runtime, vertical_parameters);
        let model = ScrollModel::new(horizontal.axis_state.clone(), vertical.axis_state.clone(), enabled);
        let horizontal = horizontal.into_com().query::<IWidgetAbi>().map_err(|(status, _unpublished)| status)?;
        let vertical = vertical.into_com().query::<IWidgetAbi>().map_err(|(status, _unpublished)| status)?;
        Ok((model, [horizontal, vertical]))
    }
    /// Returns the viewport and translation from the same successful placement.
    pub(crate) fn committed_view(&self) -> (Recti, Vec2i) {
        let geometry = self.geometry.published();
        (geometry.viewport, geometry.offset)
    }

    /// Projects the committed measurement width through the same frame as the child's content.
    pub(crate) fn content_wrap_width(&self, content_width: i32) -> Option<i32> {
        self.content_measure_width.published().map(|widths| {
            let frame = widths.allocated.saturating_sub(content_width).max(0);
            widths.measured.saturating_sub(frame).max(0)
        })
    }

    /// Whether the widget may offer wheel scrolling.
    pub(crate) fn enabled(&self) -> bool {
        self.enabled.get()
    }

    /// Reads the actual axis requests, not a cached copy of their last placement.
    pub(crate) fn offset(&self) -> Vec2i {
        Vec2i::new(self.horizontal.offset(), self.vertical.offset())
    }
    /// Copies a coherent ABI snapshot from the actual axis requests and committed viewport.
    pub(crate) fn com_info(&self) -> neocogi_ui::abi::core::ScrollInfo {
        let requested = self.offset();
        let maximum = self.maximum();
        let geometry = self.geometry.published();
        let viewport = geometry.viewport;
        neocogi_ui::abi::core::ScrollInfo {
            requested: neocogi_ui::abi::core::Point { x: requested.x, y: requested.y },
            maximum: neocogi_ui::abi::core::Point { x: maximum.x, y: maximum.y },
            viewport: neocogi_ui::abi::core::Size {
                width: viewport.width,
                height: viewport.height,
            },
            visible_scrollbars: match (geometry.horizontal.is_some(), geometry.vertical.is_some()) {
                (false, false) => neocogi_ui::abi::core::ScrollbarPresence::None,
                (true, false) => neocogi_ui::abi::core::ScrollbarPresence::Horizontal,
                (false, true) => neocogi_ui::abi::core::ScrollbarPresence::Vertical,
                (true, true) => neocogi_ui::abi::core::ScrollbarPresence::Both,
            },
            enabled: self.enabled.get(),
        }
    }
    /// Requests offsets that the next placement clamps against newly measured content.
    pub(crate) fn set_offset(&self, offset: Vec2i) {
        let offset = if self.enabled.get() { offset } else { Vec2i::default() };
        self.horizontal.request_offset(offset.x);
        self.vertical.request_offset(offset.y);
    }
    /// Requests the newly measured vertical end, preserving the current horizontal position.
    pub(crate) fn scroll_to_end(&self) {
        if self.enabled.get() {
            self.vertical.request_offset(i32::MAX);
        }
    }
    /// Reveals a content-local interval using the single committed viewport and actual axis requests.
    pub(crate) fn reveal(&self, rect: Recti) {
        if !self.enabled.get() {
            return;
        }
        self.set_offset(self.offset_for_reveal(self.geometry.published().viewport, rect));
    }

    /// Resolves a caret against the candidate viewport before placing its scrollbars.
    pub(crate) fn offset_for_reveal(&self, viewport: Recti, rect: Recti) -> Vec2i {
        let offset = self.offset();
        Vec2i::new(
            offset_to_reveal_interval(offset.x, viewport.width, rect.x, rect.width),
            offset_to_reveal_interval(offset.y, viewport.height, rect.y, rect.height),
        )
    }
    /// Changes responsive policy and synchronously clears disabled interaction requests.
    pub(crate) fn set_enabled(&self, enabled: bool) {
        if self.enabled.replace(enabled) != enabled {
            self.dirty.set(true);
        }
        if !enabled {
            self.horizontal.deactivate();
            self.vertical.deactivate();
            self.geometry.replace(ScrollAreaGeometry {
                surface: self.geometry.published().surface,
                ..ScrollAreaGeometry::default()
            });
        }
    }
    /// Derives each maximum from the exact range used by its scrollbar.
    fn maximum(&self) -> Vec2i {
        Vec2i::new(self.horizontal.maximum(), self.vertical.maximum())
    }
    /// Accepts a wheel delta only if it can move at least one axis, allowing ancestor bubbling at boundaries.
    pub(crate) fn accepts_delta(&self, delta: Vec2i) -> bool {
        if !self.enabled.get() {
            return false;
        }
        let offset = self.offset();
        let maximum = self.maximum();
        let next = Vec2i::new(
            offset.x.saturating_add(delta.x).clamp(0, maximum.x),
            offset.y.saturating_add(delta.y).clamp(0, maximum.y),
        );
        next.x != offset.x || next.y != offset.y
    }
    /// Applies an accepted two-axis wheel movement against one coherent committed range.
    pub(crate) fn scroll_by(&self, delta: Vec2i) -> bool {
        if !self.accepts_delta(delta) {
            return false;
        }
        let offset = self.offset();
        let maximum = self.maximum();
        self.set_offset(Vec2i::new(
            offset.x.saturating_add(delta.x).clamp(0, maximum.x),
            offset.y.saturating_add(delta.y).clamp(0, maximum.y),
        ));
        true
    }
    /// Paints the scroll panel and its noninteractive corner under both bars.
    pub(crate) fn paint_panel(&self, ctx: &mut WidgetPaintCtx<'_>) {
        let fallback = ctx.local_rect();
        let geometry = self.geometry.published();
        // Before first placement the summary is empty; direct widget tests use the supplied local
        // rectangle while ordinary traversal always paints committed geometry.
        let surface = if geometry.surface.width > 0 || geometry.surface.height > 0 {
            geometry.surface
        } else {
            fallback
        };
        ctx.draw_surface_center_state(SurfaceRole::Panel, crate::nodes::SurfaceState::Normal, surface);
        if let Some(corner) = geometry.corner {
            ctx.draw_surface_center_state(SurfaceRole::Panel, crate::nodes::SurfaceState::Normal, corner);
        }
    }

    /// Resolves the actual viewport by measuring content at each candidate width.
    /// Candidate measurements must leave child placement and axis requests untouched.
    pub(crate) fn measure_viewport(
        &self,
        rect: Recti,
        padding: crate::nodes::SliceInsets,
        bar_size: i32,
        reserve_corner: bool,
        mut measure: impl FnMut(i32) -> Result<Dimensioni, NcStatus>,
    ) -> Result<(ScrollAreaGeometry, Dimensioni), NcStatus> {
        // All committed summary geometry is content-local; child scrollbar geometry passed to each
        // widget is normalized to that child's own local track by configure_bar.
        let surface = Recti::new(0, 0, rect.width.max(0), rect.height.max(0));
        let enabled = self.enabled.get();
        let bars_usable = enabled && bar_size > 0 && surface.width > 0 && surface.height > 0;
        let initial = BarPresence::axes(
            bars_usable && self.geometry.published().horizontal.is_some(),
            bars_usable && self.geometry.published().vertical.is_some(),
        );
        // Measurement preserves the runtime's exact-key cache and has no placement effects.
        let (presence, BarLayout { body, view, extent }) = resolve_bars(initial, |presence| {
            let vertical_width = if presence.vertical() { bar_size.min(surface.width) } else { 0 };
            let horizontal_height = if presence.horizontal() { bar_size.min(surface.height) } else { 0 };
            let body = Recti::new(
                0,
                0,
                surface.width.saturating_sub(vertical_width).max(0),
                surface.height.saturating_sub(horizontal_height).max(0),
            );
            let view = crate::support::frame::content_layout(Dimensioni::new(body.width, body.height), padding);
            let preferred = measure(view.width)?;
            let extent = Dimensioni::new(view.width.max(preferred.width).max(0), view.height.max(preferred.height).max(0));
            let required = BarPresence::axes(bars_usable && extent.width > view.width, bars_usable && extent.height > view.height);
            Ok((required, BarLayout { body, view, extent }))
        })?;
        let has_horizontal = presence.horizontal();
        let has_vertical = presence.vertical();
        let vertical_width = if has_vertical { bar_size.min(surface.width) } else { 0 };
        let horizontal_height = if has_horizontal { bar_size.min(surface.height) } else { 0 };
        let (vertical_track, horizontal_track, corner) = scrollbar_tracks(body, vertical_width, horizontal_height, reserve_corner);
        let vertical_visible = has_vertical && vertical_track.width > 0 && vertical_track.height > 0;
        let horizontal_visible = has_horizontal && horizontal_track.width > 0 && horizontal_track.height > 0;

        Ok((
            ScrollAreaGeometry {
                surface,
                offset: Vec2i::default(),
                viewport: view,
                vertical: vertical_visible.then_some(vertical_track),
                horizontal: horizontal_visible.then_some(horizontal_track),
                corner,
            },
            extent,
        ))
    }

    /// Places each structural track using the eligibility of its candidate range.
    pub(crate) fn place_bars(
        ctx: &mut ContainerLayoutCtx<'_>,
        [horizontal_index, vertical_index]: [usize; 2],
        placement: &ScrollPlacement,
    ) -> Result<(), NcStatus> {
        for (index, track, range) in [
            (vertical_index, placement.geometry.vertical, placement.vertical),
            (horizontal_index, placement.geometry.horizontal, placement.horizontal),
        ] {
            if let Some(track) = track {
                ctx.set_child_participation(index, managed_bar_participation(range.maximum()))?;
                ctx.layout_child(index, track)?;
            } else {
                ctx.set_child_participation(index, ChildParticipation::Hidden)?;
            }
        }
        Ok(())
    }

    /// Takes one request snapshot before the parent enters foreign measurement callbacks.
    pub(crate) fn placement_request(&self) -> ScrollPlacementRequest {
        let (x, horizontal) = self.horizontal.placement_request();
        let (y, vertical) = self.vertical.placement_request();
        ScrollPlacementRequest { offset: Vec2i::new(x, y), horizontal, vertical }
    }

    /// Prepares ranges and remembers which independent requests this attempt will settle.
    pub(crate) fn prepare_placement(geometry: ScrollAreaGeometry, extent: Dimensioni, request: ScrollPlacementRequest) -> ScrollPlacement {
        let mut placement = ScrollPlacement::new(geometry, extent, request.offset);
        placement.horizontal.request_revision = request.horizontal;
        placement.vertical.request_revision = request.vertical;
        placement
    }

    /// Stages the two axes and viewport together after the owner has placed all children.
    pub(crate) fn stage_placement(&self, outcome: Option<&PlacementOutcome>, placement: ScrollPlacement) {
        self.horizontal.stage(outcome, placement.horizontal);
        self.vertical.stage(outcome, placement.vertical);
        self.geometry.stage(outcome, placement.geometry);
    }

    /// Exposes the proposed translation only while the nested surface is executing placement.
    fn place_surface_offset(&self, offset: Vec2i) -> SurfaceOffset<'_> {
        SurfaceOffset { slot: &self.surface_offset, previous: self.surface_offset.replace(Some(offset)) }
    }

    /// Drains every shared semantic marker; layout range installation does not create a new request.
    pub(crate) fn take_change(&self) -> bool {
        self.dirty.replace(false) | self.horizontal.take_change() | self.vertical.take_change()
    }
}

/// A retained track can remain visible at zero range to settle responsive layout cycles.
fn managed_bar_participation(maximum: i32) -> ChildParticipation {
    if maximum > 0 { ChildParticipation::Active } else { ChildParticipation::Disabled }
}

/// Concrete three-child scroll composite; its model owns data but no widget or tree backpointer.
#[neocogi_com_sdk::com_object(neocogi_ui::abi::nodes::ScrollArea, ownership = exclusive)]
pub struct ScrollArea {
    /// Non-semantic COM lifecycle and host-backed phase resources.
    runtime: crate::nodes::widget_object::WidgetRuntime,
    /// Exactly three owned structural children: surface and both scrollbar objects.
    editor: neocogi_com_sdk::ComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
    /// Private writer for the surface's single replaceable application child.
    content: neocogi_com_sdk::WeakComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
    /// Same scrolling values used by the actual bars, transform surface and optional text editor.
    model: Rc<ScrollModel>,
}
impl ScrollArea {
    /// Combines the fixed structural tree and shared scroll model with one concrete runtime.
    fn from_runtime(
        runtime: crate::nodes::widget_object::WidgetRuntime,
        editor: neocogi_com_sdk::ComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
        content: neocogi_com_sdk::WeakComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
        model: Rc<ScrollModel>,
    ) -> Self {
        Self { runtime, editor, content, model }
    }

    /// Requests nonnegative offsets; placement clamps against freshly measured content.
    pub fn set_offset(&mut self, offset: Vec2i) {
        self.model.set_offset(offset);
    }
    /// Requests the end of the next measured vertical range.
    pub fn scroll_to_end(&mut self) {
        self.model.scroll_to_end();
    }
    /// Requests the nearest offsets that reveal a content-local rectangle.
    pub fn scroll_rect_into_view(&mut self, rect: Recti) {
        self.model.reveal(rect);
    }
    /// Enables or disables scrolling and its two actual scrollbar children.
    pub fn set_scrolling_enabled(&mut self, enabled: bool) {
        self.model.set_enabled(enabled);
    }
}

impl Widget for ScrollArea {
    /// Shared offset/caret/enablement requests remain observable even if update skipped this subtree.
    fn take_shared_change(&self) -> bool {
        self.take_scroll_change()
    }

    fn frame_appearance_role(&self) -> FrameRole {
        self.scroll_frame_role()
    }

    /// Reports scrolling because child placement reads the scrollbar-owned offsets.
    fn update(&mut self, _ctx: &mut WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>) -> Result<crate::nodes::Change, neocogi_com_sdk::NcStatus> {
        Ok(self.update_scroll(input))
    }

    fn paint(&self, ctx: &mut WidgetPaintCtx<'_>) {
        self.paint_scroll(ctx);
    }
}

impl ScrollComposition for ScrollArea {
    /// Supplies the exact model used by ScrollArea's input, paint, and public scrolling methods.
    fn scroll_model(&self) -> &ScrollModel {
        &self.model
    }

    fn scroll_editor(&self) -> neocogi_com_sdk::ComRef<'_, IChildrenEditorAbi> {
        self.editor.as_com_ref()
    }
}

/// The transform boundary between the viewport and its ordinary content node.
#[neocogi_com_sdk::com_object(interfaces(neocogi_ui::abi::core::IWidget, neocogi_ui::abi::core::IContainerLayout), ownership = exclusive)]
struct ScrollSurface {
    /// Non-semantic COM lifecycle and host-backed phase resources.
    runtime: crate::nodes::widget_object::WidgetRuntime,
    /// Sole writer for the one application content child mounted through COM.
    editor: neocogi_com_sdk::ComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
    /// Shares actual axis requests without a reference to the owning parent widget.
    model: Rc<ScrollModel>,
}

impl ScrollSurface {
    /// Combines one fixed content writer with the shared scroll scalar model.
    fn from_runtime(
        runtime: crate::nodes::widget_object::WidgetRuntime,
        editor: neocogi_com_sdk::ComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
        model: Rc<ScrollModel>,
    ) -> Self {
        Self { runtime, editor, model }
    }
}

impl ContainerWidget for ScrollSurface {
    /// Measures the ordinary content with bounded width and unbounded height.
    fn measure(&mut self, ctx: &mut MeasureCtx<'_>, constraints: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
        // Forward the width contract so wrapping content resolves against its eventual viewport;
        // height remains intrinsic so the owning ScrollArea can detect vertical overflow.
        ctx.measure_child(0, crate::nodes::Constraints::new(constraints.width, crate::nodes::AvailableSpace::Unbounded))
    }

    /// Places content at least as large as the viewport and applies the scrollbar translation.
    fn place(&mut self, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti) -> Result<(), NcStatus> {
        // Re-measure with the exact viewport width selected after scrollbar convergence so wrapped
        // content and the final allocation use the same horizontal constraint.
        let outcome = ctx.placement_outcome(self.editor.as_com_ref())?;
        let preferred = ctx.measure_child(
            0,
            crate::nodes::Constraints::new(crate::nodes::AvailableSpace::bounded(rect.width), crate::nodes::AvailableSpace::Unbounded),
        )?;
        // Fill both viewport axes so an interactive child owns blank trailing space. Desired extents
        // still win when larger, preserving overflow and its associated scrollbar range.
        let content_rect = Recti::new(0, 0, rect.width.max(preferred.width).max(0), rect.height.max(preferred.height).max(0));
        ctx.layout_child(0, content_rect)?;
        self.model.content_measure_width.stage(outcome.as_ref(), Some(ScrollContentWidth {
            measured: rect.width,
            allocated: content_rect.width,
        }));
        // Translation for the paired native surface is provisional until the enclosing pass settles.
        let offset = self.model.surface_offset.get().unwrap_or_else(|| self.model.committed_view().1);
        ctx.set_children_viewport(rect, Vec2i::new(-offset.x, -offset.y));
        ctx.set_content_size(Dimensioni::new(content_rect.width, content_rect.height));
        ctx.set_child_overflow_propagation(false);
        Ok(())
    }
}

impl Widget for ScrollSurface {
    /// Emits no paint operations because clipping and translation are traversal geometry.
    fn paint(&self, _ctx: &mut WidgetPaintCtx<'_>) {}
}

/// Statically shares fixed scroll-composition layout without storing another widget value.
pub(crate) trait ScrollComposition: Widget {
    /// Transform surface containing the application-provided content node.
    const SURFACE: usize = 0;
    /// Independently targetable horizontal scrollbar widget.
    const HORIZONTAL: usize = 1;
    /// Independently targetable vertical scrollbar widget.
    const VERTICAL: usize = 2;

    /// Borrows the scalar model already shared with the surface and both scrollbar children.
    fn scroll_model(&self) -> &ScrollModel;

    /// Authenticates this composition as the scoped layout receiver.
    fn scroll_editor(&self) -> neocogi_com_sdk::ComRef<'_, IChildrenEditorAbi>;

    /// Ordinary scrolling widgets keep control padding inside their own frame.
    fn viewport_insets(&self, skin: &crate::nodes::Skin) -> crate::nodes::SliceInsets {
        crate::nodes::SliceInsets::uniform(skin.metrics().padding.max(0))
    }

    /// A specialized composition may leave a corner free even with a single visible bar.
    fn reserve_corner(&self) -> bool {
        false
    }

    /// Drains requests emitted by the parent, editor, or either actual scrollbar child.
    fn take_scroll_change(&self) -> bool {
        self.scroll_model().take_change()
    }

    /// Returns the common panel appearance used by every fixed scrolling composition.
    fn scroll_frame_role(&self) -> FrameRole {
        FrameRole::Surface(SurfaceRole::Panel)
    }

    /// Applies wheel input to the shared model and reports whether placement must run again.
    fn update_scroll(&self, input: Option<&UiInputEvent>) -> crate::nodes::Change {
        match input {
            Some(UiInputEvent::Scroll { delta, .. }) => crate::nodes::Change::from(self.scroll_model().scroll_by(*delta)),
            _ => crate::nodes::Change::NoChange,
        }
    }

    /// Paints the noninteractive panel and any corner left between visible scrollbar children.
    fn paint_scroll(&self, ctx: &mut WidgetPaintCtx<'_>) {
        self.scroll_model().paint_panel(ctx);
    }

    /// Adds dynamic wheel routing without duplicating the caller-authored common options.
    fn scroll_options(&self, options: WidgetOption) -> WidgetOption {
        if self.scroll_model().enabled.get() {
            options | WidgetOption::GRAB_SCROLL
        } else {
            options | WidgetOption::NO_INTERACT
        }
    }
}

impl<T: ScrollComposition> ContainerWidget for T {
    /// Measures content through the surface and includes Skin-owned viewport padding.
    fn measure(&mut self, ctx: &mut MeasureCtx<'_>, constraints: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
        // Scrollbars are responsive affordances and do not inflate intrinsic composite size.
        let padding = self.viewport_insets(ctx.skin());
        let horizontal = padding.left.saturating_add(padding.right);
        let vertical = padding.top.saturating_add(padding.bottom);
        let content_width = constraints.width.shrink(horizontal);
        let content = ctx.measure_child(
            Self::SURFACE,
            crate::nodes::Constraints::new(content_width, crate::nodes::AvailableSpace::Unbounded),
        )?;
        // preferred_extent = content_extent + leading_padding + trailing_padding.
        Ok(Dimensioni::new(
            content.width.saturating_add(horizontal),
            content.height.saturating_add(vertical),
        ))
    }

    /// Places Skin-padded content and any required scrollbars inside the local surface.
    fn place(&mut self, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti) -> Result<(), NcStatus> {
        let model = self.scroll_model();
        let outcome = ctx.placement_outcome(self.scroll_editor())?;
        let padding = self.viewport_insets(ctx.skin());
        let bar_size = ctx.skin().metrics().scrollbar_size.max(0);
        let request = model.placement_request();
        let (geometry, extent) = model.measure_viewport(rect, padding, bar_size, self.reserve_corner(), |width| {
            ctx.measure_child(
                Self::SURFACE,
                crate::nodes::Constraints::new(crate::nodes::AvailableSpace::bounded(width), crate::nodes::AvailableSpace::Unbounded),
            )
        })?;
        let placement = ScrollModel::prepare_placement(geometry, extent, request);
        ScrollModel::place_bars(ctx, [Self::HORIZONTAL, Self::VERTICAL], &placement)?;

        let offset = placement.geometry.offset;
        let committed = model.committed_view().1;
        if offset.x != committed.x || offset.y != committed.y {
            ctx.child_placement_changed(Self::SURFACE)?;
        }
        {
            let _translation = model.place_surface_offset(offset);
            ctx.layout_child(Self::SURFACE, geometry.viewport)?;
        }
        model.stage_placement(outcome.as_ref(), placement);
        // The parent clips the three structural children to its surface. Scrolling translation is
        // owned exclusively by the nested scroll surface.
        ctx.set_children_viewport(rect, Vec2i::default());
        ctx.set_content_size(Dimensioni::new(geometry.surface.width, geometry.surface.height));
        ctx.set_child_overflow_propagation(false);
        Ok(())
    }

    fn accepts_event(&self, event: &UiInputEvent) -> bool {
        let UiInputEvent::Scroll { delta, .. } = event else { return false };
        self.scroll_model().accepts_delta(*delta)
    }
}

impl crate::nodes::widget_object::WidgetAlgorithm for ScrollArea {
    fn effective_options(&self, options: WidgetOption) -> WidgetOption {
        self.scroll_options(options)
    }
}

impl crate::nodes::widget_object::HostedWidget for ScrollArea {
    /// Borrows common phase state stored directly beside ScrollArea's model and child writers.
    fn runtime(&self) -> &crate::nodes::widget_object::WidgetRuntime {
        &self.runtime
    }

    /// Exclusively borrows common phase state for mutation or resource refresh.
    fn runtime_mut(&mut self) -> &mut crate::nodes::widget_object::WidgetRuntime {
        &mut self.runtime
    }
}
impl crate::nodes::widget_object::WidgetAlgorithm for ScrollSurface {}

impl crate::nodes::widget_object::HostedWidget for ScrollSurface {
    /// Borrows common phase state stored directly beside the transform model.
    fn runtime(&self) -> &crate::nodes::widget_object::WidgetRuntime {
        &self.runtime
    }

    /// Exclusively borrows common phase state for mutation or resource refresh.
    fn runtime_mut(&mut self) -> &mut crate::nodes::widget_object::WidgetRuntime {
        &mut self.runtime
    }
}

use crate::nodes::widget_object::{HostedWidget, WidgetRuntime, direct_container_layout_impl, direct_scrolling_impl, direct_widget_phase_impl};
use neocogi_ui::abi::core::{IChildrenEditorAbi, IWidgetAbi, IWidgetHostAbi};
use neocogi_ui::abi::nodes::ScrollAreaAbi;
use neocogi_com_sdk::{ComPtr, NcStatus};

direct_widget_phase_impl!(ScrollSurface);
direct_container_layout_impl!(ScrollSurface);
direct_widget_phase_impl!(ScrollArea);
direct_container_layout_impl!(ScrollArea);
direct_scrolling_impl!(ScrollArea);

/// Prepared fixed scroll topology shared by ScrollArea and TextArea construction.
///
/// This value is consumed into one final object; it never becomes a second widget or live owner.
pub(crate) struct ScrollParts {
    /// Fixed surface and actual scrollbar topology.
    pub(crate) editor: neocogi_com_sdk::ComBox<IChildrenEditorAbi>,
    /// Private insertion authority for the surface's single content child.
    pub(crate) content: neocogi_com_sdk::WeakComBox<IChildrenEditorAbi>,
    /// Scalar model supplied to editable content before attachment.
    pub(crate) model: Rc<ScrollModel>,
}

impl ScrollParts {
    /// Prepares the shared engine and every structural child before consuming application content.
    pub(crate) fn build(
        host: ComPtr<IWidgetHostAbi>,
        content: neocogi_com_sdk::ComBox<IWidgetAbi>,
        enabled: bool,
        resources: Option<&crate::nodes::widget_object::SharedAssets>,
    ) -> Result<(WidgetRuntime, Self), (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)> {
        // Build every fallible structural component before taking application content.
        let prepared = (|| {
            let parts = ScrollParts::prepare(host.clone(), enabled, resources)?;
            let runtime = WidgetRuntime::for_resources(host, crate::nodes::WidgetOption::FRAME, resources)?;
            Ok((parts, runtime))
        })();
        let (parts, runtime) = match prepared {
            Ok(prepared) => prepared,
            Err(status) => return Err((status, content)),
        };
        parts.content.insert(0, content)?;
        Ok((runtime, parts))
    }

    /// Builds every structural role before attaching application or editor content.
    pub(crate) fn prepare(
        host: ComPtr<IWidgetHostAbi>,
        enabled: bool,
        resources: Option<&crate::nodes::widget_object::SharedAssets>,
    ) -> Result<Self, NcStatus> {
        host.check_mutation()?;
        let (model, [horizontal, vertical]) = ScrollModel::create_bars(&host, enabled, resources)?;
        let content = host.create_children()?;
        let surface_runtime = WidgetRuntime::for_resources(host.clone(), crate::nodes::WidgetOption::NO_INTERACT, resources)?;
        let content_view = content.downgrade();
        let surface = ScrollSurface::from_runtime(surface_runtime, content, model.clone());
        let surface: neocogi_com_sdk::ComBox<IWidgetAbi> = ScrollSurface::into_box(surface)
            .query()
            .expect("ScrollSurface declares its widget and container-layout capabilities");
        let editor = host.create_children()?;
        editor.insert(0, surface).map_err(|(status, _unpublished)| status)?;
        editor.insert(1, horizontal).map_err(|(status, _unpublished)| status)?;
        editor.insert(2, vertical).map_err(|(status, _unpublished)| status)?;
        Ok(Self { editor, content: content_view, model })
    }
}

impl ScrollArea {
    /// Constructs the class for the host-bound factory through the registry's typed contract.
    pub(crate) fn create_com(
        host: ComPtr<IWidgetHostAbi>,
        resources: crate::nodes::widget_object::SharedAssets,
        content: neocogi_com_sdk::ComBox<IWidgetAbi>,
        enabled: bool,
    ) -> Result<neocogi_com_sdk::ComBox<ScrollAreaAbi>, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)> {
        let value = Self::build(host, content, enabled, Some(&resources))?;
        Ok(Self::into_box(value).query().expect("ScrollArea declares its callable class contract"))
    }

    /// Builds the fixed scroll composition with either direct or runtime-shared resources.
    fn build(
        host: ComPtr<IWidgetHostAbi>,
        content: neocogi_com_sdk::ComBox<IWidgetAbi>,
        enabled: bool,
        resources: Option<&crate::nodes::widget_object::SharedAssets>,
    ) -> Result<Self, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)> {
        let (runtime, parts) = ScrollParts::build(host, content, enabled, resources)?;
        Ok(Self::from_runtime(runtime, parts.editor, parts.content, parts.model))
    }
}

impl neocogi_ui::abi::nodes::ScrollArea for ScrollArea {
    /// Reads the actual content identity through the fixed one-child surface writer.
    fn content(&self) -> Result<neocogi_com_sdk::WeakComBox<IWidgetAbi>, NcStatus> {
        self.runtime().state.readable()?;
        self.content.view()?.child(0)
    }

    /// Replaces only application content while preserving every fixed structural role.
    fn replace_content(&mut self, content: neocogi_com_sdk::ComBox<IWidgetAbi>) -> Result<(), (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)> {
        if let Err(status) = self.runtime().state.writable() {
            return Err((status, content));
        }
        self.content.replace(0, content)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod resolution_tests {
    use super::*;

    /// A request issued after candidate preparation cannot discard an axis of a successful layout.
    #[test]
    fn request_between_placement_and_settlement_preserves_the_committed_range() {
        let model = ScrollModel::new(Rc::default(), Rc::default(), true);
        let batch = crate::runtime::placement::PlacementBatch::default();
        let geometry = |height| ScrollAreaGeometry {
            viewport: Recti::new(0, 0, 88, height),
            vertical: Some(Recti::new(88, 0, 12, height)),
            ..ScrollAreaGeometry::default()
        };
        let extent = Dimensioni::new(40, 300);
        model.stage_placement(None, ScrollModel::prepare_placement(geometry(100), extent, model.placement_request()));
        model.set_offset(Vec2i::new(0, 120));

        let pass = batch.begin();
        model.stage_placement(Some(&batch.outcome()), ScrollModel::prepare_placement(geometry(250), extent, model.placement_request()));
        model.set_offset(Vec2i::new(0, 180));
        model.set_offset(Vec2i::new(0, 120));
        pass.commit_segment();
        drop(pass);

        let failed_followup = batch.begin();
        model.stage_placement(Some(&batch.outcome()), ScrollModel::prepare_placement(geometry(280), extent, model.placement_request()));
        drop(failed_followup);
        let info = model.com_info();
        assert_eq!((info.viewport.height, info.maximum.y, info.requested.y), (250, 50, 120));
        assert_eq!(model.committed_view().1.y, 50);
    }

    /// Distinguishable candidate records detect accidentally reusing the last probe's geometry.
    fn geometry(state: BarPresence) -> BarLayout {
        BarLayout {
            body: Recti::new(0, 0, state as i32, 0),
            view: Recti::default(),
            extent: Dimensioni::new(0, 0),
        }
    }

    /// Exhaust every valid finite transition function and retained initial state.
    #[test]
    fn all_responsive_maps_terminate_with_a_covering_mask_and_at_most_four_probes() {
        let states = [BarPresence::None, BarPresence::Horizontal, BarPresence::Vertical, BarPresence::Both];
        for encoded in 0..256 {
            let mapping = std::array::from_fn::<_, 4, _>(|index| states[(encoded >> (index * 2)) & 3]);
            for initial in states {
                let mut probes = [0; 4];
                let (chosen, layout) = resolve_bars(initial, |state| {
                    probes[state as usize] += 1;
                    Ok((mapping[state as usize], geometry(state)))
                })
                .unwrap();
                assert!(probes.iter().all(|count| *count <= 1));
                assert!(probes.iter().sum::<usize>() <= 4);
                assert_eq!(chosen.union(mapping[chosen as usize]), chosen, "a required axis was omitted");
                assert_eq!(layout.body.width, chosen as i32);
                if mapping[initial as usize] == initial {
                    assert_eq!(chosen, initial);
                }
            }
        }
    }

    /// A transient H does not belong to the smaller V/none cycle's union.
    #[test]
    fn cycle_resolution_excludes_transient_prefix_and_propagates_measure_errors() {
        let (chosen, _) = resolve_bars(BarPresence::Horizontal, |state| {
            Ok((
                match state {
                    BarPresence::Horizontal | BarPresence::None => BarPresence::Vertical,
                    BarPresence::Vertical => BarPresence::None,
                    BarPresence::Both => BarPresence::Both,
                },
                geometry(state),
            ))
        })
        .unwrap();
        assert_eq!(chosen, BarPresence::Vertical);
        let error = resolve_bars(BarPresence::None, |_| Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
        assert_eq!(error.err(), Some(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
    }

    /// A window scroll area reserves exactly one scrollbar-sized grow-box corner.
    #[test]
    fn window_scrollbar_tracks_stop_before_the_grow_box_on_either_axis() {
        let bounds = |rect: Recti| (rect.x, rect.y, rect.width, rect.height);
        let body = Recti::new(5, 7, 84, 64);
        let (vertical, horizontal, corner) = scrollbar_tracks(body, 16, 0, true);
        assert_eq!(bounds(vertical), (89, 7, 16, 48));
        assert_eq!(bounds(horizontal), (5, 71, 84, 0));
        assert_eq!(corner.map(bounds), Some((89, 55, 16, 16)));

        let (vertical, horizontal, corner) = scrollbar_tracks(body, 0, 16, true);
        assert_eq!(bounds(vertical), (89, 7, 0, 64));
        assert_eq!(bounds(horizontal), (5, 71, 68, 16));
        assert_eq!(corner.map(bounds), Some((73, 71, 16, 16)));

        let (vertical, horizontal, corner) = scrollbar_tracks(body, 16, 16, true);
        assert_eq!(bounds(vertical), (89, 7, 16, 64));
        assert_eq!(bounds(horizontal), (5, 71, 84, 16));
        assert_eq!(corner.map(bounds), Some((89, 71, 16, 16)));

        let (vertical, horizontal, corner) = scrollbar_tracks(body, 16, 0, false);
        assert_eq!(bounds(vertical), (89, 7, 16, 64));
        assert_eq!(bounds(horizontal), (5, 71, 84, 0));
        assert!(corner.is_none());
    }
}
