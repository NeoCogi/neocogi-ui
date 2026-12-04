//
// Copyright 2022-Present (c) Raja Lehtihet & Wael El Oraiby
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
// -----------------------------------------------------------------------------
// Ported to rust from https://github.com/rxi/microui/ and the original license
//
// Copyright (c) 2020 rxi
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to
// deal in the Software without restriction, including without limitation the
// rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
// sell copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
// FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
// IN THE SOFTWARE.
//
//! Standalone retained one-axis scrollbar widget and its shared thumb geometry.
//!
//! The widget owns range state, input, events, and paint while its parent remains responsible for
//! allocating the track. Shared geometry keeps paint, dragging, and track clicks consistent.
use crate::nodes::math::clamp_i64_to_i32;
use crate::runtime::placement::{PlacementOutcome, PlacementState};
use crate::nodes::{Dimensioni, MouseButton, Recti, UiInputEvent, Widget, WidgetOption, WidgetPaintCtx, WidgetUpdateCtx};
#[cfg(all(test, feature = "test-support"))]
use crate::nodes::Vec2i;

pub use neocogi_ui::support::scroll::ScrollbarAxis;
use neocogi_ui::support::scroll::{ScrollbarGeometry, ScrollbarPart, ScrollbarStyle, paint_scrollbar};

/// Returns the bounded node scrollbar's largest valid offset.
pub(crate) fn scrollbar_max_scroll(content_len: i32, view_len: i32) -> i32 {
    clamp_i64_to_i32(neocogi_ui::support::scroll::scrollbar_max_scroll(i64::from(content_len), i64::from(view_len)))
}

/// One-shot construction input for a standalone [`Scrollbar`].
pub struct ScrollbarParameters {
    /// Axis along which the scrollbar changes its content offset.
    pub axis: ScrollbarAxis,
    /// Initial visible content length represented by the complete track.
    pub viewport_len: i32,
    /// Initial total content length represented by the track and thumb.
    pub content_len: i32,
    /// Initial content offset, clamped to the configured range.
    pub offset: i32,
    /// Base widget options applied in addition to focus-preserving pointer interaction.
    pub opt: WidgetOption,
}

impl ScrollbarParameters {
    /// Creates an empty scrollbar on `axis`; callers or a containing layout can install lengths later.
    pub fn new(axis: ScrollbarAxis) -> Self {
        // An empty range keeps a newly mounted standalone scrollbar inert until its owner provides
        // meaningful viewport and content lengths.
        Self {
            axis,
            viewport_len: 0,
            content_len: 0,
            offset: 0,
            opt: WidgetOption::NONE,
        }
    }

    /// Replaces the initial viewport length, content length, and requested offset.
    pub const fn range(mut self, viewport_len: i32, content_len: i32, offset: i32) -> Self {
        // Preserve the caller's raw request here; Scrollbar construction performs one authoritative
        // normalization and clamp after all parameters have been assembled.
        self.viewport_len = viewport_len;
        self.content_len = content_len;
        self.offset = offset;
        self
    }
}

#[neocogi_com_sdk::com_object(neocogi_ui::abi::nodes::Scrollbar, ownership = exclusive)]
/// Standalone one-axis scrollbar and dynamically constructible COM object.
pub struct Scrollbar {
    /// Non-semantic COM lifecycle and host-backed phase resources.
    runtime: crate::nodes::widget_object::WidgetRuntime,
    /// Immutable axis used to project pointer and layout coordinates.
    axis: ScrollbarAxis,
    /// One authoritative range/offset allocation, also shared by composed scroll layout when present.
    pub(crate) axis_state: std::rc::Rc<ScrollAxisState>,
    /// A containing layout controls eligibility with child participation when this is true.
    managed: bool,
    /// Physical thumb lease; track and arrow presses never become drags.
    gesture: ScrollbarGesture,
}

/// The only gesture that converts captured pointer movement into a scroll offset.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum ScrollbarGesture {
    /// No thumb drag is active.
    #[default]
    None,
    /// A left press began on the movable scroll box.
    Thumb,
    /// A left press began on the minimum-offset arrow.
    StartButton,
    /// A left press began on the maximum-offset arrow.
    EndButton,
}

/// Coherent copied values shared by a real scrollbar and its co-packaged scroll layout.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ScrollValues {
    /// Nonnegative length visible through the viewport.
    viewport: i32,
    /// Nonnegative full content extent.
    content: i32,
    /// Nonnegative requested offset, clamped when a new authoritative range installs.
    pub(crate) offset: i32,
    /// Explicit request examined by this particular placement, when one exists.
    pub(crate) request_revision: Option<u64>,
}

/// Distinguishes an accepted request from a newer request for the same offset.
#[derive(Clone, Copy, Eq, PartialEq)]
struct ScrollRequest {
    /// Never reused within this axis, including after a synchronous disable.
    revision: u64,
    /// Nonnegative authored offset before placement normalization.
    offset: i32,
}

impl ScrollValues {
    /// Normalizes one range and its applied offset independently of publication.
    pub(crate) fn new(viewport: i32, content: i32, requested: i32) -> Self {
        let viewport = viewport.max(0);
        let content = content.max(0);
        let offset = requested.clamp(0, scrollbar_max_scroll(content, viewport));
        Self { viewport, content, offset, request_revision: None }
    }

    /// Derives maximum from the same pair that determines thumb geometry.
    pub(crate) fn maximum(self) -> i32 {
        scrollbar_max_scroll(self.content, self.viewport)
    }
}

/// Concrete scalar model has no widget, parent, runtime or child-collection references.
/// Sharing this data within the UI plugin permits derived range installation during layout
/// without invoking a semantic COM setter or creating a widget ownership cycle.
#[derive(Default)]
pub(crate) struct ScrollAxisState {
    /// The complete range publishes in one copied assignment.
    values: PlacementState<ScrollValues>,
    /// Independently authored offset, potentially beyond the previous committed range.
    request: std::cell::Cell<Option<ScrollRequest>>,
    /// Most recent request generation, retained even when the request settles.
    request_revision: std::cell::Cell<u64>,
    /// Semantic requests persist until the containing scroll layout collects them.
    dirty: std::cell::Cell<bool>,
}
impl ScrollAxisState {
    /// Settles a normalized result and consumes only the request it actually examined.
    fn values(&self) -> ScrollValues {
        let (values, committed) = self.values.publish();
        if committed && self.request.get().map(|request| request.revision) == values.request_revision {
            self.request.set(None);
        }
        values
    }

    /// Captures the exact semantic offset and its revision before entering providers.
    pub(crate) fn placement_request(&self) -> (i32, Option<u64>) {
        let values = self.values();
        self.request.get().map_or((values.offset, None), |request| (request.offset, Some(request.revision)))
    }

    /// Returns the current request; layout may still clamp it against newly measured content.
    pub(crate) fn offset(&self) -> i32 {
        self.placement_request().0
    }
    /// Derives the maximum instead of retaining a second copy of the range.
    pub(crate) fn maximum(&self) -> i32 {
        self.values().maximum()
    }
    /// Records an ordinary semantic request, including requests above an old range.
    pub(crate) fn request_offset(&self, offset: i32) {
        let offset = offset.max(0);
        if self.offset() != offset {
            let revision = self.request_revision.get().checked_add(1).expect("scroll request revision exhausted");
            self.request_revision.set(revision);
            self.request.set(Some(ScrollRequest { revision, offset }));
            self.dirty.set(true);
        }
    }
    /// Installs a synchronous explicit range without creating another request from its own output.
    pub(crate) fn install(&self, viewport: i32, content: i32, requested: i32) {
        self.request.set(None);
        self.values.replace(ScrollValues::new(viewport, content, requested));
    }

    /// Adopts its parent's range at the same outcome as the enclosing scroll viewport.
    pub(crate) fn stage(&self, outcome: Option<&PlacementOutcome>, values: ScrollValues) {
        self.values();
        self.values.stage(outcome, values);
        if outcome.is_none() && self.request.get().map(|request| request.revision) == values.request_revision {
            self.request.set(None);
        }
    }
    /// Clears a hidden structural bar's derived range and interaction offset.
    pub(crate) fn deactivate(&self) {
        self.install(0, 0, 0);
    }
    /// Drains semantic shared-state invalidation independently of ordinary widget update participation.
    pub(crate) fn take_change(&self) -> bool {
        self.dirty.replace(false)
    }
}

impl Scrollbar {
    /// Normalizes a complete range and combines it with one already bound common runtime.
    pub(crate) fn from_runtime(runtime: crate::nodes::widget_object::WidgetRuntime, parameters: ScrollbarParameters) -> Self {
        // Normalize all range inputs before mounting so the first measure, update, and paint phases
        // observe one coherent range and offset.
        let viewport_len = parameters.viewport_len.max(0);
        let content_len = parameters.content_len.max(0);
        let axis_state = std::rc::Rc::new(ScrollAxisState::default());
        axis_state.install(viewport_len, content_len, parameters.offset);
        Self {
            runtime,
            axis: parameters.axis,
            axis_state,
            managed: false,
            gesture: ScrollbarGesture::None,
        }
    }

    /// Builds a structural track whose parent publishes its placement and interaction eligibility.
    pub(crate) fn managed(runtime: crate::nodes::widget_object::WidgetRuntime, parameters: ScrollbarParameters) -> Self {
        let mut bar = Self::from_runtime(runtime, parameters);
        bar.managed = true;
        bar
    }
}

#[cfg(all(test, feature = "test-support"))]
impl From<ScrollbarParameters> for crate::nodes::test_support::algorithm::Algorithm<Scrollbar> {
    /// Builds the same concrete scrollbar against a valid native test host.
    fn from(parameters: ScrollbarParameters) -> Self {
        Self::new(parameters.opt, |runtime| Scrollbar::from_runtime(runtime, parameters))
    }
}

impl Scrollbar {
    /// Returns the axis configured when this scrollbar was constructed.
    pub const fn axis(&self) -> ScrollbarAxis {
        // Axis is immutable semantic configuration, so returning it never depends on layout state.
        self.axis
    }

    /// Installs non-negative viewport and content lengths and clamps the previous offset.
    pub fn set_lengths(&mut self, viewport_len: i32, content_len: i32) {
        // Normalize both external lengths together before deriving a maximum. This prevents paint
        // and pointer input from observing a partially updated range.
        let previous = self.axis_state.values();
        let requested = self.axis_state.offset();
        self.axis_state.install(viewport_len, content_len, requested);
        let next = self.axis_state.values();
        if (next.viewport, next.content, next.offset) != (previous.viewport, previous.content, requested) {
            self.axis_state.dirty.set(true);
        }
    }

    /// Returns the current clamped content offset on this axis.
    pub fn offset(&self) -> i32 {
        // Offset is clamped by construction, range updates, and user interaction.
        self.axis_state.offset()
    }

    /// Requests a non-negative offset that the next range update can clamp further.
    pub fn set_offset(&mut self, offset: i32) {
        // Preserve an above-range request so a containing layout can set an offset before installing
        // newly measured lengths. The next set_lengths call performs the authoritative upper clamp.
        self.axis_state.request_offset(offset);
    }

    /// Returns the largest offset supported by the current viewport and content lengths.
    pub fn max_offset(&self) -> i32 {
        // Derive the maximum instead of retaining a second range value that could become stale.
        self.axis_state.maximum()
    }

    /// Resolves track and thumb geometry from the current allocation and style-owned minimum.
    fn geometry(&self, track: Recti, style: ScrollbarStyle) -> ScrollbarGeometry {
        // The retained node allocation is the standalone widget's authoritative track. Range and
        // offset remain semantic state, so no containing layout must write widget-local rectangles.
        let values = self.axis_state.values();
        let offset = if self.managed { values.offset } else { self.axis_state.offset() };
        ScrollbarGeometry::new(self.axis, track, values.viewport, values.content, offset, style)
    }
}

impl Widget for Scrollbar {
    /// Applies track clicks and captured thumb dragging to the current offset.
    fn update(&mut self, ctx: &mut WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>) -> Result<crate::nodes::Change, neocogi_com_sdk::NcStatus> {
        // Resolve one geometry snapshot from this widget's local allocation so hit testing and drag
        // conversion use the exact same track and thumb for the complete event.
        let geometry = self.geometry(ctx.local_rect(), ScrollbarStyle::from_metrics(ctx.skin().metrics()));
        let previous = self.offset();
        match input {
            Some(UiInputEvent::MouseDown { pos, button }) if button.intersects(MouseButton::LEFT) => {
                self.gesture = ScrollbarGesture::None;
                if let Some(part) = geometry.part_at(*pos) {
                    match part {
                        ScrollbarPart::Thumb => self.gesture = ScrollbarGesture::Thumb,
                        ScrollbarPart::StartButton | ScrollbarPart::EndButton => {
                            self.gesture = if part == ScrollbarPart::StartButton {
                                ScrollbarGesture::StartButton
                            } else {
                                ScrollbarGesture::EndButton
                            };
                            let step = i64::from(ctx.skin().metrics().scrollbar_size.max(1));
                            self.axis_state
                                .request_offset(clamp_i64_to_i32(geometry.arrow_offset(part, i64::from(previous), step)));
                        }
                        ScrollbarPart::TrackBefore | ScrollbarPart::TrackAfter => {
                            self.axis_state
                                .request_offset(clamp_i64_to_i32(geometry.track_offset(part, *pos, i64::from(previous))));
                        }
                    }
                }
            }
            Some(UiInputEvent::MouseDrag { delta, .. }) if ctx.active() && self.gesture == ScrollbarGesture::Thumb => {
                // Only the router-owned capture recipient is active. This continues beyond
                // the track rectangle without retaining a second widget-local capture flag.
                // offset = clamp(previous_offset + drag_delta, 0, maximum_offset).
                self.axis_state.request_offset(
                    self.offset()
                        .saturating_add(clamp_i64_to_i32(geometry.drag_delta(*delta)))
                        .clamp(0, self.max_offset()),
                );
            }
            Some(UiInputEvent::MouseUp { button, .. }) if button.intersects(MouseButton::LEFT) => self.gesture = ScrollbarGesture::None,
            Some(UiInputEvent::Cancel | UiInputEvent::CaptureLost) => self.gesture = ScrollbarGesture::None,
            _ => {}
        }
        if self.offset() != previous {
            // Publish only user-originated movement. Programmatic setters intentionally remain
            // silent so owners can synchronize range and offset without recursive notifications.
            // Preserve committed measurement/placement changes even if posting fails.
            self.runtime.state.record_change(neocogi_ui::abi::core::GeometryChange::Changed);
            let event = neocogi_ui::abi::nodes::events::scrollbar_changed(self.offset())?;
            self.runtime.state.post(event)?;
        }

        // A containing ScrollArea reads this offset when placing its content.
        Ok(crate::nodes::Change::from(self.offset() != previous))
    }

    /// Paints the themed shaft, scroll box, and optional end arrows inside the local allocation.
    fn paint(&self, ctx: &mut WidgetPaintCtx<'_>) {
        // Rebuild geometry from the paint allocation and the same semantic range used by update.
        // Hidden composite children never reach this phase, while mounted zero-range bars display a
        // shaft-filling thumb that communicates the absence of overflow.
        let geometry = self.geometry(ctx.local_rect(), ScrollbarStyle::from_metrics(ctx.skin().metrics()));
        let pressed = match self.gesture {
            ScrollbarGesture::None => None,
            ScrollbarGesture::Thumb => Some(ScrollbarPart::Thumb),
            ScrollbarGesture::StartButton => Some(ScrollbarPart::StartButton),
            ScrollbarGesture::EndButton => Some(ScrollbarPart::EndButton),
        };
        paint_scrollbar(ctx, geometry, pressed);
    }
}

impl crate::nodes::LeafWidget for Scrollbar {
    /// Reports zero length along the scroll axis and style-owned thickness across it.
    fn measure(&self, style: &crate::nodes::Skin, _atlas: &crate::nodes::AtlasHandle, _constraints: crate::nodes::Constraints) -> Dimensioni {
        // A containing layout supplies track length explicitly; intrinsic measurement contributes
        // only the cross-axis thickness required by standalone layout composition.
        let thickness = style.metrics().scrollbar_size.max(0);
        match self.axis {
            ScrollbarAxis::Horizontal => Dimensioni::new(0, thickness),
            ScrollbarAxis::Vertical => Dimensioni::new(thickness, 0),
        }
    }
}

impl crate::nodes::widget_object::WidgetAlgorithm for Scrollbar {
    /// Only standalone bars derive ordinary eligibility here. A structural bar cannot make a
    /// previous range cached by the runtime override its parent's current participation.
    fn effective_options(&self, options: WidgetOption) -> WidgetOption {
        if self.managed || self.max_offset() > 0 {
            options
        } else {
            options | WidgetOption::NO_INTERACT
        }
    }
}

impl crate::nodes::widget_object::HostedWidget for Scrollbar {
    /// Borrows common lifecycle and resource state without a second scrollbar representation.
    fn runtime(&self) -> &crate::nodes::widget_object::WidgetRuntime {
        &self.runtime
    }

    /// Exclusively borrows common lifecycle and resource state for a COM mutation or phase.
    fn runtime_mut(&mut self) -> &mut crate::nodes::widget_object::WidgetRuntime {
        &mut self.runtime
    }
}

impl Scrollbar {
    /// Copies range metadata without introducing a second source of scrollbar truth.
    pub(crate) fn com_lengths(&self) -> (i32, i32) {
        let values = self.axis_state.values();
        (values.viewport, values.content)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    #[test]
    fn minimum_thumb_drag_uses_the_same_inverse_range_as_paint() {
        let track = Recti::new(10, 20, 8, 100);
        let geometry = ScrollbarGeometry::new(
            ScrollbarAxis::Vertical,
            track,
            20,
            200,
            90,
            ScrollbarStyle::new(40, neocogi_ui::abi::core::ScrollbarMode::Plain),
        );

        let thumb = geometry.thumb();
        assert_eq!((thumb.x, thumb.y, thumb.width, thumb.height), (10, 50, 8, 40));
        assert_eq!(geometry.drag_delta(Vec2i::new(0, 30)), 90);

        let moved = ScrollbarGeometry::new(
            ScrollbarAxis::Vertical,
            track,
            20,
            200,
            180,
            ScrollbarStyle::new(40, neocogi_ui::abi::core::ScrollbarMode::Plain),
        );
        assert_eq!(moved.thumb().y, geometry.thumb().y + 30);
    }

    #[test]
    fn centered_track_click_clamps_to_both_ends() {
        let track = Recti::new(4, 6, 100, 8);
        let geometry = ScrollbarGeometry::new(
            ScrollbarAxis::Horizontal,
            track,
            25,
            100,
            0,
            ScrollbarStyle::new(20, neocogi_ui::abi::core::ScrollbarMode::Plain),
        );

        assert_eq!(geometry.centered_offset(Vec2i::new(-100, 8)), 0);
        assert_eq!(geometry.centered_offset(Vec2i::new(104, 8)), 75);
    }

    /// Verifies large content ranges retain their proportional thumb position and inverse drag
    /// mapping instead of saturating the multiplication before division.
    #[test]
    fn extreme_content_range_preserves_scroll_ratios() {
        let track = Recti::new(10, 20, 300, 8);
        let view_len = 300;
        let content_len = i32::MAX;
        let max_offset = scrollbar_max_scroll(content_len, view_len);
        let offset = max_offset / 2;
        let geometry = ScrollbarGeometry::new(
            ScrollbarAxis::Horizontal,
            track,
            view_len,
            content_len,
            offset,
            ScrollbarStyle::new(8, neocogi_ui::abi::core::ScrollbarMode::Plain),
        );
        let thumb = geometry.thumb();

        assert_eq!(thumb.width, 8);
        assert!(
            (i64::from(thumb.x) - i64::from(10 + 146)).abs() <= 1,
            "integer division may place the half-range thumb one pixel before the exact midpoint"
        );
        let inverse = geometry.drag_delta(Vec2i::new(146, 0));
        assert!(
            (inverse - i64::from(offset)).abs() <= 1,
            "half-track drag must map back to half the content range"
        );
        assert!((geometry.centered_offset(Vec2i::new(10 + 146 + 4, 20)) - i64::from(offset)).abs() <= 1);
    }
}

use crate::nodes::widget_object::{HostedWidget, direct_leaf_layout_impl, direct_widget_phase_impl};
use neocogi_ui::abi::core::{IWidgetHostAbi};
use neocogi_ui::abi::nodes::{ScrollAxis, ScrollRange, ScrollbarAbi};
use neocogi_com_sdk::*;

direct_widget_phase_impl!(Scrollbar);
direct_leaf_layout_impl!(Scrollbar);

impl Scrollbar {
    /// Converts an already host-bound structural scrollbar into its public COM capability.
    pub(crate) fn into_com(self) -> neocogi_com_sdk::ComBox<ScrollbarAbi> {
        Self::into_box(self).query().expect("Scrollbar declares its callable class contract")
    }

    /// Constructs the class for the host-bound factory through the same typed contract used by the registry.
    pub(crate) fn create_com(
        host: ComPtr<IWidgetHostAbi>,
        resources: crate::nodes::widget_object::SharedAssets,
        range: ScrollRange,
        queue: Option<ComPtr<neocogi_ui::events::IEventReceiverAbi>>,
    ) -> Result<neocogi_com_sdk::ComBox<ScrollbarAbi>, NcStatus> {
        let mut value = Self::build(host, range, Some(&resources))?;
        // Fix the sole destination before publishing the completed widget.
        value.runtime.state = value.runtime.state.with_events(queue);
        Self::into_box(value).query().map_err(|(status, _unpublished)| status)
    }

    /// Builds one scrollbar with either directly imported or runtime-shared resources.
    fn build(host: ComPtr<IWidgetHostAbi>, range: ScrollRange, resources: Option<&crate::nodes::widget_object::SharedAssets>) -> Result<Self, NcStatus> {
        let axis = match range.axis {
            ScrollAxis::Horizontal => crate::nodes::ScrollbarAxis::Horizontal,
            ScrollAxis::Vertical => crate::nodes::ScrollbarAxis::Vertical,
            _ => return Err(NC_E_INVALID_ARG),
        };
        if range.viewport < 0 || range.content < 0 {
            return Err(NC_E_INVALID_ARG);
        }
        let parameters = crate::nodes::ScrollbarParameters::new(axis).range(range.viewport, range.content, range.offset);
        let runtime = crate::nodes::widget_object::WidgetRuntime::for_resources(host, parameters.opt, resources)?;
        Ok(Self::from_runtime(runtime, parameters))
    }
}

impl neocogi_ui::abi::nodes::Scrollbar for Scrollbar {
    /// Reads all range fields from one consistent semantic snapshot.
    fn range(&self) -> Result<ScrollRange, NcStatus> {
        self.runtime().state.readable()?;
        let values = self.axis_state.values();
        let axis = match self.axis() {
            crate::nodes::ScrollbarAxis::Horizontal => ScrollAxis::Horizontal,
            crate::nodes::ScrollbarAxis::Vertical => ScrollAxis::Vertical,
        };
        Ok(ScrollRange {
            axis,
            viewport: values.viewport,
            content: values.content,
            offset: if self.managed { values.offset } else { self.offset() },
        })
    }
    /// Validates both lengths before clamping the existing offset in one commit.
    fn set_lengths(&mut self, viewport: i32, content: i32) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        if viewport < 0 || content < 0 {
            return Err(NC_E_INVALID_ARG);
        }
        if self.managed {
            return Err(neocogi_ui::abi::core::UI_E_POLICY);
        }
        let previous = (self.com_lengths(), self.offset());
        self.set_lengths(viewport, content);
        if (self.com_lengths(), self.offset()) != previous {
            self.runtime_mut().state.record_change(neocogi_ui::abi::core::GeometryChange::Changed);
        }
        Ok(())
    }
    /// Offset affects thumb paint only; the control's preferred size is fixed by its axis.
    fn set_offset(&mut self, offset: i32) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        let offset = offset.clamp(0, self.max_offset());
        if self.offset() != offset {
            self.set_offset(offset);
            let _ = self.runtime().state.host().mark_geometry_changed();
        }
        Ok(())
    }
}
