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

//! Input target selection and transient pointer-target lifecycle within one surface tree.

use super::*;

/// Per-tree state machine that turns normalized raw input into one node-local delivery.
///
/// `WindowManager` chooses which retained root may receive an input event and owns the runtime's
/// sole keyboard focus target. `InputRouter` owns intra-tree pointer hit testing, ancestor
/// bubbling, hover, pointer capture, Tab-stop enumeration, and staging the sole [`UiInputEvent`]
/// consumed by the subsequent widget update traversal. It never invokes application subscribers
/// or handles semantic [`crate::runtime::WidgetEvent`] payloads; those belong to the application's
/// standard message channel.
///
/// The router stores node identities rather than widget borrows. This lets routing finish before
/// `UiRuntime` begins its full mutable update traversal and lets layout or topology changes validate
/// stale targets without re-entering widget code.
pub(super) struct InputRouter {
    /// Deepest topmost node under the pointer for the current committed geometry.
    hover: Option<RuntimeNodeId>,
    /// Current owner and buttons admitted by its press.
    /// Mutated only when the target widget actually consumes its staged event in `update_node_ref`.
    capture: Option<PointerCapture>,
    /// Evicted capture owner awaiting targeted `CaptureLost` delivery.
    pending_capture_lost: Option<RuntimeNodeId>,
    /// Focus target requested by the most recent accepted pointer press in this tree.
    requested_focus: Option<RuntimeNodeId>,
    /// Buttons awaiting one-way handoff after invalidation inside this tree.
    revoked: MouseButton,
    /// Whether this root is eligible for pointer routing during the current raw event.
    pointer_input_enabled: bool,
    /// Node receiving the one-update `clicked` transition from the current pointer press.
    clicked: Option<RuntimeNodeId>,
    /// Sole localized raw event and its route classification waiting for its selected node's update.
    routed_event: Option<(RuntimeNodeId, UiInputEvent, RouteResult)>,
    /// Allocation-reusing retained-order workspace for sequential keyboard traversal.
    tab_stops: Vec<RuntimeNodeId>,
}

impl Default for InputRouter {
    /// Creates an idle router with no transient targets or pending delivery.
    fn default() -> Self {
        Self {
            hover: None,
            capture: None,
            pending_capture_lost: None,
            requested_focus: None,
            revoked: MouseButton::NONE,
            pointer_input_enabled: false,
            clicked: None,
            routed_event: None,
            tab_stops: Vec::new(),
        }
    }
}

/// Live capture of one pointer gesture within the retained tree.
#[derive(Clone, Copy)]
struct PointerCapture {
    /// The node selected by the accepted press.
    target: RuntimeNodeId,
    /// Buttons still owned by this gesture.
    buttons: MouseButton,
}

/// Router-internal result of delivering one input event to an already-selected node.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum RouteResult {
    /// The selected node declined the event, allowing ancestor-only bubbling.
    Ignored,
    /// The selected node consumed the event without acquiring pointer capture.
    Consumed,
    /// The selected node consumed the event and requests router-owned pointer capture.
    Captured,
}

impl RouteResult {
    /// Returns whether routing and ancestor bubbling should stop.
    pub(crate) fn is_consumed(self) -> bool {
        matches!(self, Self::Consumed | Self::Captured)
    }
}

/// Atomic interaction state and optional routed event delivered to one node during update.
pub(super) struct NodeUpdateInput {
    pub(super) hovered: bool,
    pub(super) focused: bool,
    pub(super) clicked: bool,
    pub(super) active: bool,
    pub(super) event: Option<UiInputEvent>,
}

impl InputRouter {
    /// Discards any staged routed event, revoking its button bits if it was a captured MouseDown.
    fn drop_routed_event(&mut self, held_buttons: Option<MouseButton>) {
        if let Some((_, UiInputEvent::MouseDown { button, .. }, RouteResult::Captured)) = self.routed_event.take() {
            self.revoked |= held_buttons.map_or(button, |held| button & held);
        }
    }

    /// Clears event-local state before a new explicit UI update begins.
    ///
    /// Pointer capture intentionally survives this boundary because it describes interaction
    /// spanning several raw events. A routed event and click marker belong to exactly one update
    /// transaction and must never leak into a later call.
    pub(super) fn begin_update(&mut self, mouse_buttons: MouseButton) -> MouseButton {
        self.drop_routed_event(Some(mouse_buttons));
        self.clicked = None;
        self.requested_focus = None;
        // If any held button in `self.capture` is no longer physically held (e.g. an earlier
        // sibling failed during a single- or multi-button MouseUp), invalidate capture and
        // queue CaptureLost so any recovery cycle notifies the owner cleanly.
        if self.capture.is_some_and(|capture| !mouse_buttons.contains(capture.buttons)) {
            self.invalidate_pointer_capture();
        }
        std::mem::replace(&mut self.revoked, MouseButton::NONE)
    }

    /// Establishes routing policy and event-local flags for one normalized raw input event.
    pub(super) fn begin_input_event(&mut self, pointer_input_enabled: bool, event: &UiInputEvent) {
        // The previous event must have been consumed during the full-tree update before another
        // normalized event can become authoritative for this root.
        debug_assert!(self.routed_event.is_none(), "the previous routed event was not consumed by update");
        self.pointer_input_enabled = pointer_input_enabled;
        self.clicked = None;
        self.requested_focus = None;
        if event.is_pointer() || matches!(event, UiInputEvent::PointerLeft) {
            // Pointer routing recomputes hover from current committed geometry for every event.
            self.hover = None;
        }
        // The accepted press below records any requested keyboard focus for WindowManager.
    }

    /// Clears pointer-derived targets and queues CaptureLost if a committed capture was evicted.
    pub(super) fn clear_pointer_targets(&mut self) -> MouseButton {
        self.hover = None;
        self.drop_routed_event(None);
        self.clicked = None;
        self.requested_focus = None;
        self.invalidate_pointer_capture();
        std::mem::replace(&mut self.revoked, MouseButton::NONE)
    }

    /// Returns the capture owner awaiting targeted `CaptureLost` delivery, if any.
    pub(super) const fn pending_capture_lost(&self) -> Option<RuntimeNodeId> {
        self.pending_capture_lost
    }

    /// Returns whether `id` currently owns active left-button pointer capture.
    pub(super) fn is_left_captured(&self, id: RuntimeNodeId, mouse_buttons: MouseButton) -> bool {
        self.is_left_captured_target(id) && mouse_buttons.intersects(MouseButton::LEFT)
    }

    /// Returns whether `id` is the current left-button pointer capture owner (for paint).
    pub(super) fn is_left_captured_target(&self, id: RuntimeNodeId) -> bool {
        self.capture
            .is_some_and(|capture| capture.target == id && capture.buttons.intersects(MouseButton::LEFT))
    }

    /// Clears the pending `CaptureLost` marker after delivery completes.
    pub(super) fn clear_pending_capture_lost(&mut self) {
        self.pending_capture_lost = None;
    }

    /// Takes the focus target requested by the most recent accepted pointer press.
    pub(super) fn take_requested_focus(&mut self) -> Option<RuntimeNodeId> {
        self.requested_focus.take()
    }

    /// Reports live capture and any receipt still awaiting transfer to the surface manager.
    pub(super) fn pointer_gesture_buttons(&self) -> MouseButton {
        self.capture.map_or(self.revoked, |capture| capture.buttons | self.revoked)
    }

    /// Resolves topology changes before the manager filters and routes a continuation.
    pub(super) fn take_revoked_pointer_buttons(&mut self, roots: &mut [Node], root_transform: Transform) -> MouseButton {
        self.sanitize_transient_targets(roots, root_transform);
        std::mem::replace(&mut self.revoked, MouseButton::NONE)
    }

    /// Returns whether the cross-root policy admits pointer routing for the current event.
    pub(super) const fn accepts_pointer_input(&self) -> bool {
        self.pointer_input_enabled
    }

    /// Records one routed event and its route classification for consumption by its target node during update.
    pub(super) fn push_routed_event(&mut self, node: RuntimeNodeId, event: UiInputEvent, result: RouteResult) {
        // Multiple recipients would make delivery depend on update order and would violate the
        // target-first rule that prevents ignored hits from exposing covered siblings.
        debug_assert!(self.routed_event.is_none(), "one input event was routed to more than one recipient");
        self.routed_event = Some((node, event, result));
    }

    /// Records an accepted pointer press and conditionally requests keyboard focus from WindowManager.
    fn claim_pointer_press(&mut self, node: RuntimeNodeId, button: MouseButton, takes_keyboard_focus: bool) {
        if takes_keyboard_focus {
            self.requested_focus = Some(node);
        }
        // The clicked transition describes pointer targeting and is independent from focusability.
        if button.intersects(MouseButton::LEFT) {
            self.clicked = Some(node);
        }
    }

    /// Returns whether `id` received the current one-update click transition.
    pub(super) fn is_clicked(&self, id: RuntimeNodeId) -> bool {
        self.clicked == Some(id)
    }

    /// Retires released pointer buttons from any live capture without recording a revoked tail.
    fn retire_released_capture_buttons(&mut self, mouse_buttons: MouseButton) {
        if let Some(capture) = self.capture.as_mut() {
            capture.buttons &= mouse_buttons;
            if capture.buttons.is_empty() {
                self.capture = None;
            }
        }
    }

    /// Atomically consumes any staged routed event for `id`, commits its pointer-capture
    /// transition, and returns the consistent interaction snapshot and event for this update.
    pub(super) fn prepare_node_update(
        &mut self,
        id: RuntimeNodeId,
        focused_node: Option<RuntimeNodeId>,
        input: InputSnapshot,
        opt: WidgetOption,
    ) -> NodeUpdateInput {
        let routed = self.routed_event.take_if(|(recipient, _, _)| *recipient == id);

        // A node whose resolved update policy carries NO_INTERACT observes a neutral snapshot and
        // never acquires new capture or receives fresh routed input. Mounted COM widgets refresh
        // their copied policy after update / at layout, so peer flag mutations take effect on teardown.
        if opt.intersects(WidgetOption::NO_INTERACT) {
            let mut event = None;
            if let Some((_, raw, result)) = routed {
                match raw {
                    UiInputEvent::MouseDown { button, .. } if result == RouteResult::Captured => {
                        self.revoked |= button & input.mouse_buttons;
                    }
                    UiInputEvent::MouseUp { .. } if self.capture.is_some_and(|c| c.target == id) => {
                        self.retire_released_capture_buttons(input.mouse_buttons);
                        event = Some(raw);
                    }
                    _ => {}
                }
            }
            return NodeUpdateInput {
                hovered: false,
                focused: false,
                clicked: false,
                active: false,
                event,
            };
        }

        let event = routed.map(|(_, raw, result)| {
            if let UiInputEvent::MouseDown { button, .. } = raw
                && result == RouteResult::Captured
                && !button.is_empty()
            {
                if let Some(capture) = self.capture.as_mut().filter(|capture| capture.target == id) {
                    capture.buttons |= button;
                } else {
                    self.invalidate_pointer_capture();
                    self.capture = Some(PointerCapture { target: id, buttons: button });
                }
            }
            self.retire_released_capture_buttons(input.mouse_buttons);
            raw
        });

        NodeUpdateInput {
            hovered: self.hover == Some(id),
            focused: focused_node == Some(id),
            clicked: self.clicked == Some(id),
            active: self.is_left_captured(id, input.mouse_buttons),
            event,
        }
    }

    /// Returns the geometric hit before the event may bubble to an ancestor.
    pub(super) const fn hover_target(&self) -> Option<RuntimeNodeId> {
        self.hover
    }

    /// Returns whether generic widget options admit one event kind.
    fn options_accept_event(opt: WidgetOption, event: &UiInputEvent) -> bool {
        // This is stateless router policy, so it is an associated function rather than a
        // method borrowing runtime state. Wheel input requires an explicit grab and a delta that
        // can represent movement; every other event kind is governed by target geometry, focus,
        // capture, and the NO_INTERACT check in route_widget_input.
        match event {
            UiInputEvent::Scroll { delta, .. } => opt.intersects(WidgetOption::GRAB_SCROLL) && (delta.x != 0 || delta.y != 0),
            _ => true,
        }
    }

    /// Delivers one already-targeted event through common router interaction rules.
    fn route_widget_input(
        &mut self,
        state: &NodeRuntime,
        rect: Recti,
        clip: Recti,
        opt: WidgetOption,
        keyboard: KeyboardBehavior,
        accepts_event: bool,
        event: &UiInputEvent,
    ) -> RouteResult {
        let id = state.id();
        let captured = self.capture.is_some_and(|capture| capture.target == id);
        // Target selection may reach a geometrically matching node whose dynamic options or
        // surface policy declines this event. Such a node remains available for ancestor-only
        // bubbling.
        if opt.intersects(WidgetOption::NO_INTERACT) || !Self::options_accept_event(opt, event) || !accepts_event {
            return RouteResult::Ignored;
        }

        if event.is_focus_input() {
            // Keyboard/text events are delivered directly to the WindowManager-selected focus node.
            self.push_routed_event(id, event.clone(), RouteResult::Consumed);
            return RouteResult::Consumed;
        }

        // Capture lets drag/release escape the original rectangle; all other pointer events still
        // need to hit both the node allocation and its effective clip.
        let event_hits_rect = event.position().is_some_and(|pos| rect.contains_point(pos) && clip.contains_point(pos));
        match event {
            UiInputEvent::MouseDown { button, .. } if event_hits_rect => {
                // The option affects only keyboard focus assignment for this accepted press.
                // Returning Captured independently establishes pointer ownership when update runs.
                let takes_keyboard_focus = keyboard.is_focusable() && !opt.intersects(WidgetOption::NO_POINTER_FOCUS);
                self.claim_pointer_press(id, *button, takes_keyboard_focus);
                self.push_routed_event(id, event.clone(), RouteResult::Captured);
                RouteResult::Captured
            }
            UiInputEvent::MouseDrag { .. } if captured || event_hits_rect => {
                // An uncaptured drag can be consumed under the pointer but does not create capture.
                let result = if captured { RouteResult::Captured } else { RouteResult::Consumed };
                self.push_routed_event(id, event.clone(), result);
                result
            }
            UiInputEvent::MouseUp { .. } if captured || event_hits_rect => {
                // Routing releases capture when the recipient observes this event during update.
                self.push_routed_event(id, event.clone(), RouteResult::Consumed);
                RouteResult::Consumed
            }
            UiInputEvent::MouseMove { .. } | UiInputEvent::Scroll { .. } if event_hits_rect => {
                // Hover and wheel delivery are hit-based and never acquire capture.
                self.push_routed_event(id, event.clone(), RouteResult::Consumed);
                RouteResult::Consumed
            }
            _ => RouteResult::Ignored,
        }
    }

    /// Clears interaction state that points at a removed or container-gated descendant.
    ///
    /// Sanitization runs at layout/update boundaries and before direct target delivery, when no
    /// container state borrow is active. A replacement node cannot inherit a stale target because
    /// every owning node has a fresh ID.
    pub(super) fn sanitize_transient_targets(&mut self, roots: &mut [Node], root_transform: Transform) {
        // The transform remains owned by UiRuntime's committed layout. Passing it in keeps the
        // router independent of measurement, placement, and paint state.
        self.hover = self.hover.filter(|id| contains_active_node_in(roots, *id, root_transform));
        if self
            .routed_event
            .as_ref()
            .is_some_and(|(id, _, _)| !contains_active_node_in(roots, *id, root_transform))
        {
            self.drop_routed_event(None);
        }

        let capture_valid = self.capture.is_none_or(|capture| contains_active_node_in(roots, capture.target, root_transform));
        if !capture_valid {
            self.invalidate_pointer_capture();
        }

        debug_assert!(self.hover.is_none_or(|id| contains_active_node_in(roots, id, root_transform)));
        debug_assert!(
            self.routed_event
                .as_ref()
                .is_none_or(|(id, _, _)| contains_active_node_in(roots, *id, root_transform))
        );
        debug_assert!(self.capture.is_none() || capture_valid);
    }

    /// Invalidates current capture after its retained target becomes externally ineligible.
    pub(super) fn invalidate_pointer_capture(&mut self) {
        // Because `self.capture` is mutated only when the target runs `update_node_ref`,
        // any live capture is guaranteed to have been observed by its owner and owes CaptureLost.
        if let Some(capture) = self.capture.take() {
            self.revoked |= capture.buttons;
            self.pending_capture_lost = Some(capture.target);
        }
    }

    /// Returns whether `id` currently exists as an interactive, focusable node in this tree.
    pub(super) fn is_focusable_node(roots: &[Node], id: RuntimeNodeId, root_transform: Transform) -> bool {
        contains_focusable_node_in(roots, id, root_transform)
    }

    /// Routes one keyboard/text event directly to the WindowManager-owned focus target.
    pub(super) fn route_focus_input_event(&mut self, roots: &mut [Node], focus: RuntimeNodeId, root_transform: Transform, style: &Skin, event: &UiInputEvent) -> bool {
        self.sanitize_transient_targets(roots, root_transform);
        if !contains_focusable_node_in(roots, focus, root_transform) {
            return false;
        }
        self.route_input_event_to_target(roots, focus, root_transform, style, event).is_consumed()
    }

    /// Selects the next or previous eligible Tab stop in retained tree order.
    pub(super) fn next_tab_stop(&mut self, roots: &mut [Node], root_transform: Transform, current: Option<RuntimeNodeId>, reverse: bool) -> Option<RuntimeNodeId> {
        self.sanitize_transient_targets(roots, root_transform);
        self.tab_stops.clear();
        for root in roots.iter() {
            collect_tab_stops(root, root_transform, &mut self.tab_stops);
        }
        if self.tab_stops.is_empty() {
            return None;
        }

        // A missing current identity starts at the direction-appropriate edge. Otherwise move one
        // position with explicit wrap so behavior does not depend on numeric node identities.
        let current = current.and_then(|focus| self.tab_stops.iter().position(|candidate| *candidate == focus));
        let next = match (current, reverse) {
            (Some(0), true) | (None, true) => self.tab_stops.len() - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) if index + 1 == self.tab_stops.len() => 0,
            (Some(index), false) => index + 1,
            (None, false) => 0,
        };
        Some(self.tab_stops[next])
    }

    /// Routes one pointer event to the capturing node, returning whether a live capture claimed it.
    pub(super) fn route_captured_pointer_input_event(
        &mut self,
        roots: &mut [Node],
        root_transform: Transform,
        style: &Skin,
        event: &UiInputEvent,
    ) -> bool {
        let Some(capture) = self.capture.map(|capture| capture.target) else {
            return false;
        };
        // Direct delivery will recompute hover from the captured node's clipped allocation.
        self.hover = None;
        let result = self.route_input_event_to_target(roots, capture, root_transform, style, event);
        if !result.is_consumed() {
            // The captured node could not receive its continuation; invalidate and queue CaptureLost.
            self.invalidate_pointer_capture();
        }
        true
    }

    /// Routes one topmost ordinary hit and bubbles an ignored event only through its ancestors.
    pub(super) fn route_input_event_to_node_ref(
        &mut self,
        node: &mut Node,
        parent_transform: Transform,
        style: &Skin,
        event: &UiInputEvent,
    ) -> Option<(RuntimeNodeId, RouteResult)> {
        let pos = event.position()?;
        // Select exactly one target before any handler runs so ignored events cannot reveal a
        // covered sibling.
        let target = self.hit_test_pointer_node_ref(node, parent_transform, pos)?;
        self.hover = Some(target);
        self.route_input_event_to_target_path_from(node, target, parent_transform, style, event)
    }

    /// Selects the deepest topmost node whose clipped allocation contains the pointer.
    pub(super) fn hit_test_pointer_node_ref(&self, node: &Node, parent_transform: Transform, pos: Vec2i) -> Option<RuntimeNodeId> {
        // Layout eligibility filters the whole branch before any geometry or widget policy is
        // considered. The router, not layout, remains responsible for target selection.
        if !node_accepts_input(node) {
            return None;
        }
        let child_transform = parent_transform.push(node.state.layout);
        // Children paint after their ordinary parent surface, so inspect them in reverse paint
        // order before considering the current node.
        if node_children_visible(node)
            && let Some(target) = node.with_children(|children| {
                children
                    .iter()
                    .rev()
                    .filter(|child| child.intersects_clip(child_transform))
                    .find_map(|child| self.hit_test_pointer_node_ref(child, child_transform, pos))
            })
        {
            return Some(target);
        }

        self.pointer_hits_node(node, parent_transform, pos).then(|| node.id())
    }

    /// Tests one node's own allocation using only router-owned geometry and options.
    fn pointer_hits_node(&self, node: &Node, parent_transform: Transform, pos: Vec2i) -> bool {
        // NO_INTERACT makes only this node's own surface transparent; eligible descendants were
        // already considered by the caller.
        if node.data.policy().0.intersects(WidgetOption::NO_INTERACT) {
            return false;
        }

        // Allocations are parent-local while the inherited clip is already in screen space.
        let screen_rect = parent_transform.resolve(node.state.layout.allocation);
        parent_transform.clip.contains_point(pos) && screen_rect.contains_point(pos)
    }

    /// Routes to one selected target, then bubbles an ignored result through ancestors only.
    fn route_input_event_to_target_path_from(
        &mut self,
        current: &mut Node,
        target: RuntimeNodeId,
        parent_transform: Transform,
        style: &Skin,
        event: &UiInputEvent,
    ) -> Option<(RuntimeNodeId, RouteResult)> {
        if current.id() == target {
            // The target was already selected geometrically; its result only controls handling.
            let result = self.route_input_event_to_node_only_ref(current, parent_transform, style, event);
            return Some((target, result));
        }

        // Follow the unique target path without revisiting sibling hit testing.
        let child_transform = parent_transform.push(current.state.layout);
        let (owner, result) = current.with_children_mut(|children| {
            children
                .iter_mut()
                .filter(|child| child.intersects_clip(child_transform))
                .find_map(|child| self.route_input_event_to_target_path_from(child, target, child_transform, style, event))
        })??;
        if result.is_consumed() {
            return Some((owner, result));
        }

        // Ignored delivery bubbles to the structural parent regardless of the parent's own hit.
        let parent_result = self.route_input_event_to_node_only_ref(current, parent_transform, style, event);
        Some(if parent_result.is_consumed() {
            (current.id(), parent_result)
        } else {
            (owner, result)
        })
    }

    /// Routes directly to one target during a single transform-carrying tree traversal.
    fn route_input_event_to_target(
        &mut self,
        roots: &mut [Node],
        target: RuntimeNodeId,
        root_transform: Transform,
        style: &Skin,
        event: &UiInputEvent,
    ) -> RouteResult {
        // Roots are independent transform origins; stop as soon as the unique target is found.
        for root in roots {
            if let Some(result) = self.route_input_event_to_target_from(root, target, root_transform, style, event) {
                return result;
            }
        }
        RouteResult::Ignored
    }

    /// Descends toward one target while carrying the exact parent transform for each level.
    ///
    /// This replaces recursive parent lookup and transform reconstruction with one forward walk.
    fn route_input_event_to_target_from(
        &mut self,
        current: &mut Node,
        target: RuntimeNodeId,
        parent_transform: Transform,
        style: &Skin,
        event: &UiInputEvent,
    ) -> Option<RouteResult> {
        if current.id() == target {
            // Direct focus/capture delivery stops at the target and never bubbles.
            return Some(self.route_input_event_to_node_only_ref(current, parent_transform, style, event));
        }
        // Children share the transform produced by their current parent layout.
        let child_parent = parent_transform.push(current.state.layout);
        current.with_children_mut(|children| {
            children
                .iter_mut()
                .filter(|child| child.intersects_clip(child_parent))
                .find_map(|child| self.route_input_event_to_target_from(child, target, child_parent, style, event))
        })?
    }

    /// Routes an event to exactly one borrowed node without traversing descendants.
    fn route_input_event_to_node_only_ref(&mut self, node: &mut Node, parent_transform: Transform, style: &Skin, event: &UiInputEvent) -> RouteResult {
        // Resolve the same frame/content geometry used by update and paint before localizing the
        // selected event for the concrete widget or container handler.
        let frame_role = node_frame_role(node);
        let screen_rect = parent_transform.resolve(node.state.layout.allocation);
        let screen_origin = Vec2i::new(screen_rect.x, screen_rect.y);
        let local_rect = Recti::new(0, 0, screen_rect.width, screen_rect.height);
        let content_rect = crate::runtime::ui_node::frame::frame_geometry(local_rect, frame_role, style).content_or_empty();
        let screen_clip = parent_transform.clip.positive_intersection(screen_rect).unwrap_or_default();
        let local_clip = screen_clip.relative_to(screen_origin);
        let content_clip = local_clip
            .positive_intersection(content_rect)
            .unwrap_or_else(|| Recti::new(content_rect.x, content_rect.y, 0, 0));
        let local_event = super::widget_context::localize_event(screen_origin, event.clone());
        let captured = self.capture.is_some_and(|capture| capture.target == node.id());

        if captured && let Some(pos) = event.position() {
            // Capture changes delivery only. Hover still follows the same allocation predicate as
            // ordinary target selection and therefore clears when a drag leaves the owner.
            self.hover = self.pointer_hits_node(node, parent_transform, pos).then(|| node.id());
        }

        let (options, keyboard, _) = node.data.policy();
        // Once captured, drag/release delivery cannot be vetoed by changing branch policy.
        // Localize into content-local space so accepts_event agrees with update and paint.
        let captured_continuation = captured && matches!(&local_event, UiInputEvent::MouseDrag { .. } | UiInputEvent::MouseUp { .. });
        let accepts_event = captured_continuation || {
            let content_event = super::widget_context::localize_event(Vec2i::new(content_rect.x, content_rect.y), local_event.clone());
            node.data.accepts_event(&content_event)
        };
        let (rect, clip) = if node.is_container() {
            (content_rect, content_clip)
        } else {
            (local_rect, local_clip)
        };
        self.route_widget_input(&node.state, rect, clip, options, keyboard, accepts_event, &local_event)
    }
}

/// Collects eligible Tab stops in stable parent-first retained order.
fn collect_tab_stops(node: &Node, parent_transform: Transform, output: &mut Vec<RuntimeNodeId>) {
    // Participation and clipping are the same gates used by pointer and focused-key routing. The
    // MVP deliberately skips fully clipped descendants until scroll-to-focus policy is introduced.
    if !node_accepts_input(node) || !node.intersects_clip(parent_transform) {
        return;
    }
    let (opt, keyboard) = node_interaction_config(node);
    if !opt.intersects(WidgetOption::NO_INTERACT) && keyboard.is_tab_stop() {
        output.push(node.id());
    }
    if !node_children_visible(node) {
        return;
    }
    let child_transform = parent_transform.push(node.state.layout);
    node.with_children(|children| {
        for child in children.iter() {
            collect_tab_stops(child, child_transform, output);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(mouse_buttons: MouseButton) -> InputSnapshot {
        InputSnapshot {
            mouse_pos: Vec2i::new(5, 5),
            mouse_buttons,
            modifiers: crate::runtime::Modifiers::NONE,
        }
    }

    #[test]
    fn prepare_node_update_skips_capture_and_delivery_when_node_is_no_interact_on_mouse_down() {
        let mut router = InputRouter::default();
        let id = RuntimeNodeId::allocate();
        let down = UiInputEvent::MouseDown {
            pos: Vec2i::new(5, 5),
            button: MouseButton::LEFT,
        };
        router.push_routed_event(id, down, RouteResult::Captured);

        let update = router.prepare_node_update(id, Some(id), snapshot(MouseButton::LEFT), WidgetOption::NO_INTERACT);
        assert!(!update.hovered);
        assert!(!update.focused);
        assert!(!update.clicked);
        assert!(!update.active);
        assert!(update.event.is_none());
        assert!(!router.is_left_captured_target(id));
        assert!(router.pending_capture_lost().is_none());
        assert_eq!(router.begin_update(MouseButton::LEFT).bits(), MouseButton::LEFT.bits());
    }

    #[test]
    fn prepare_node_update_retires_live_capture_without_capture_lost_when_no_interact_on_mouse_up() {
        let mut router = InputRouter::default();
        let id = RuntimeNodeId::allocate();
        let down = UiInputEvent::MouseDown {
            pos: Vec2i::new(5, 5),
            button: MouseButton::LEFT,
        };
        router.push_routed_event(id, down, RouteResult::Captured);
        let first = router.prepare_node_update(id, None, snapshot(MouseButton::LEFT), WidgetOption::NONE);
        assert!(first.active);
        assert!(router.is_left_captured_target(id));

        let up = UiInputEvent::MouseUp {
            pos: Vec2i::new(5, 5),
            button: MouseButton::LEFT,
        };
        router.push_routed_event(id, up, RouteResult::Consumed);
        let second = router.prepare_node_update(id, None, snapshot(MouseButton::NONE), WidgetOption::NO_INTERACT);
        assert!(!second.active);
        assert!(matches!(second.event, Some(UiInputEvent::MouseUp { .. })));
        assert!(!router.is_left_captured_target(id));
        assert!(router.pending_capture_lost().is_none());
    }

    #[test]
    fn clear_and_sanitize_revoke_staged_captured_mouse_down_buttons() {
        let mut router = InputRouter::default();
        let id = RuntimeNodeId::allocate();
        let down = UiInputEvent::MouseDown {
            pos: Vec2i::new(5, 5),
            button: MouseButton::LEFT,
        };
        router.push_routed_event(id, down.clone(), RouteResult::Captured);
        assert_eq!(router.clear_pointer_targets().bits(), MouseButton::LEFT.bits());
        assert!(router.pending_capture_lost().is_none());

        router.push_routed_event(id, down, RouteResult::Captured);
        router.sanitize_transient_targets(&mut [], Transform::root(Recti::default()));
        assert_eq!(router.begin_update(MouseButton::LEFT).bits(), MouseButton::LEFT.bits());
        assert!(router.pending_capture_lost().is_none());
    }
}
