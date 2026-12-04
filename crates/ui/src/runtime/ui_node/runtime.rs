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

//! Authoritative retained-tree phase orchestration around an independent raw-input router.

use super::*;

mod input_router;
mod layout_traversal;
pub(crate) use layout_traversal::LayoutTraversal;
mod paint;
mod update;

use input_router::InputRouter;
pub(crate) use input_router::TargetCleanup;
use super::placement::{PlacementBatch, PlacementState};

use crate::runtime::input::InputSnapshot;
use crate::runtime::math::RectExt;
// Re-exported into the private paint implementation and runtime tests through `super::*`.
use crate::runtime::render::DisplayList;
use crate::runtime::{Constraints, Dimensioni, MouseButton, Recti, Skin, UNCLIPPED_RECT, Vec2i};

/// Coordinates retained measurement, layout, update, and paint for one root tree.
///
/// Raw-input state is intentionally delegated to [`InputRouter`]. `UiRuntime` supplies the router
/// with the authoritative tree and committed transform at explicit routing boundaries, then runs
/// the complete update traversal that consumes the router's one staged node-local event.
pub(crate) struct UiRuntime {
    /// Transform from root body coordinates into screen coordinates.
    root_transform: PlacementState<Transform>,
    /// Independent state machine for raw-input targeting and transient interaction ownership.
    input_router: InputRouter,
}

impl Default for UiRuntime {
    fn default() -> Self {
        Self {
            root_transform: PlacementState::new(Transform::root(UNCLIPPED_RECT)),
            input_router: InputRouter::default(),
        }
    }
}

impl UiRuntime {
    /// Returns the deepest hit selected by the last routed pointer event.
    pub(crate) fn hover_target(&self) -> Option<RuntimeNodeId> {
        self.input_router.hover_target()
    }

    /// Reuses ordinary pointer hit testing after layout without staging a widget update.
    pub(crate) fn hit_test(&self, root: &Node, point: Vec2i) -> Result<Option<RuntimeNodeId>, neocogi_com_sdk::NcStatus> {
        self.input_router.hit_test_pointer_node_ref(root, self.root_transform.working(), point)
    }

    /// Observes one eligible anchor while its child store is borrowed. The caller can
    /// copy geometry or acquire a weak projection, then invoke its methods outside the walk.
    pub(crate) fn inspect_tooltip_anchor<T>(&self, root: &Node, id: RuntimeNodeId, inspect: impl Fn(&Node, Recti) -> T) -> Result<Option<T>, neocogi_com_sdk::NcStatus> {
        inspect_placed_widget(root, self.root_transform.working(), &|node| node.id() == id, &|node, _, clipped| inspect(node, clipped))
    }

    /// Reads the complete outer bounds of a visible interactive widget in this tree.
    pub(crate) fn widget_anchor(&self, root: &Node, widget: neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::IWidgetAbi>) -> Result<Option<Recti>, neocogi_com_sdk::NcStatus> {
        inspect_placed_widget(root, self.root_transform.working(), &|node| node.data.widget.as_com_ref().same_object(widget), &|_, outer, _| outer)
    }

    /// Resolves one eligible focusable widget identity without mutating focus ownership directly.
    pub(crate) fn resolve_focus_widget(&self, root: &Node, widget: neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::IWidgetAbi>) -> Result<Option<RuntimeNodeId>, neocogi_com_sdk::NcStatus> {
        inspect_placed_widget(
            root,
            self.root_transform.working(),
            &|node| node.data.widget.as_com_ref().same_object(widget) && node_interaction_config(node).1.is_focusable(),
            &|node, _, _| node.id(),
        )
    }

    /// Returns whether `id` remains an interactive, focusable node in this tree's latest layout.
    pub(crate) fn is_focusable(&self, root: &Node, id: RuntimeNodeId) -> Result<bool, neocogi_com_sdk::NcStatus> {
        contains_focusable_node_in(std::slice::from_ref(root), id, self.root_transform.working())
    }

    /// Reports whether the given focused node owns a nested keyboard scope.
    pub(crate) fn delegates_keyboard(&self, root: &Node, target: RuntimeNodeId) -> Result<bool, neocogi_com_sdk::NcStatus> {
        contains_input_node_in(std::slice::from_ref(root), target, self.root_transform.working(), |node| {
            let (options, keyboard) = node_interaction_config(node);
            !options.intersects(WidgetOption::NO_INTERACT) && keyboard.contains(KeyboardBehavior::KEYBOARD_SCOPE)
        })
    }

    /// Projects editable focus through the same transforms and eligibility gates as routing.
    pub(crate) fn text_input_area(&self, root: &Node, target: RuntimeNodeId) -> Result<Option<Recti>, neocogi_com_sdk::NcStatus> {
        Self::text_input_area_from(root, target, self.root_transform.working())
    }

    /// Finds the focused editor's clipped committed content rectangle.
    fn text_input_area_from(node: &Node, target: RuntimeNodeId, parent: Transform) -> Result<Option<Recti>, neocogi_com_sdk::NcStatus> {
        if !node_accepts_input(node) || !node.intersects_clip(parent) {
            return Ok(None);
        }
        if node.id() == target {
            let (options, keyboard) = node_interaction_config(node);
            if options.intersects(WidgetOption::NO_INTERACT) || !keyboard.contains(KeyboardBehavior::TEXT_INPUT) {
                return Ok(None);
            }
            let outer = parent.resolve(node.state.layout().allocation);
            return Ok(node.state.layout().content.translated(Vec2i::new(outer.x, outer.y)).positive_intersection(parent.clip));
        }
        let child_parent = parent.push(node.state.layout());
        if child_parent.clip.has_positive_area() && let Some(children) = node.data.try_children()? {
            for child in children.iter() {
                if let Some(area) = Self::text_input_area_from(child, target, child_parent)? {
                    return Ok(Some(area));
                }
            }
        }
        Ok(None)
    }

    /// Creates an empty runtime.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Clears event-local routing state before the initial synchronization layout.
    pub(crate) fn begin_update(&mut self, mouse_buttons: MouseButton) -> MouseButton {
        // InputRouter clears event-local delivery while preserving live pointer capture.
        self.input_router.begin_update(mouse_buttons)
    }

    /// Starts input routing for one normalized raw event in this retained tree.
    pub(crate) fn begin_input_event(&mut self, pointer_input_enabled: bool, event: &UiInputEvent) {
        // WindowManager has already decided whether this root is pointer-eligible. The router owns
        // all remaining per-node policy and stages at most one event for the update traversal.
        self.input_router.begin_input_event(pointer_input_enabled, event);
    }

    /// Revokes every pointer-derived target and queues CaptureLost if capture was active.
    pub(crate) fn clear_pointer_targets(&mut self) -> MouseButton {
        self.input_router.clear_pointer_targets()
    }

    /// Reports whether this surface has an unflushed CaptureLost delivery.
    pub(crate) const fn has_pending_capture_lost(&self) -> bool {
        self.input_router.pending_capture_lost().is_some()
    }

    /// Delivers a targeted `CaptureLost` event if this surface has an evicted capture owner.
    pub(crate) fn flush_capture_lost(
        &mut self,
        root: &mut Node,
        focused_node: Option<RuntimeNodeId>,
        style: &Skin,
        atlas: &crate::runtime::AtlasHandle,
        input: InputSnapshot,
    ) -> Result<bool, neocogi_com_sdk::NcStatus> {
        let Some(id) = self.input_router.pending_capture_lost() else {
            return Ok(false);
        };
        let delivered = self.deliver_lifecycle_event(root, self.root_transform.working(), id, focused_node, style, atlas, input, UiInputEvent::CaptureLost)?;
        self.input_router.clear_pending_capture_lost();
        Ok(delivered)
    }

    /// Delivers one targeted `FocusLost` event directly to `id` in this surface's tree.
    pub(crate) fn deliver_focus_lost(
        &mut self,
        root: &mut Node,
        id: RuntimeNodeId,
        style: &Skin,
        atlas: &crate::runtime::AtlasHandle,
        input: InputSnapshot,
    ) -> Result<bool, neocogi_com_sdk::NcStatus> {
        self.deliver_lifecycle_event(root, self.root_transform.working(), id, None, style, atlas, input, UiInputEvent::FocusLost)
    }

    /// Measures one persistent root node for auto-size without introducing a parallel projection.
    ///
    /// Root chrome owns the conversion from application constraints to the final outer extent.
    pub(crate) fn measure_tree_root(
        &mut self,
        root: &mut Node,
        style: &Skin,
        atlas: &crate::runtime::AtlasHandle,
        constraints: Constraints,
    ) -> Result<Dimensioni, neocogi_com_sdk::NcStatus> {
        root.measure(style, atlas, constraints)
    }

    /// Stages root geometry and prepares any transient targets the placement will revoke.
    pub(crate) fn layout_tree_root(
        &mut self,
        root: &mut Node,
        style: &Skin,
        atlas: crate::runtime::AtlasHandle,
        outer: Recti,
        viewport: Recti,
        batch: &PlacementBatch,
    ) -> Result<Option<TargetCleanup>, neocogi_com_sdk::NcStatus> {
        let transform = Transform::root(viewport);
        let previous = self.root_transform.working().clip;
        if (previous.x, previous.y, previous.width, previous.height) != (viewport.x, viewport.y, viewport.width, viewport.height) {
            self.root_transform.stage(Some(&batch.outcome()), transform);
        }
        LayoutTraversal { batch: batch.clone() }.layout_node_ref(root, style, &atlas, outer)?;
        self.input_router.target_cleanup(std::slice::from_ref(root), transform)
    }

    /// Applies only targets selected by the successful geometry segment.
    pub(crate) fn apply_target_cleanup(&mut self, cleanup: TargetCleanup) {
        self.input_router.apply_target_cleanup(cleanup);
    }

    /// Updates the eligible tree and sets `*observed_focus = true` as soon as `focused_node` observes `focused == true`.
    pub(crate) fn update_tree_root(
        &mut self,
        root: &mut Node,
        style: &Skin,
        atlas: crate::runtime::AtlasHandle,
        input: InputSnapshot,
        focused_node: Option<RuntimeNodeId>,
        observed_focus: &mut bool,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        // Update is parent-first and consumes at most one event previously routed to one identity.
        self.update_node_ref(root, self.root_transform.working(), style, atlas, input, focused_node, observed_focus)?;
        self.input_router.sanitize_transient_targets(std::slice::from_ref(root), self.root_transform.working())?;
        Ok(())
    }

    /// Takes the focus target requested by the most recent accepted pointer press in this tree.
    pub(crate) fn take_requested_focus(&mut self) -> Option<RuntimeNodeId> {
        self.input_router.take_requested_focus()
    }

    /// Returns whether this runtime accepts pointer hit routing for the current event.
    pub(crate) fn accepts_pointer_input(&self) -> bool {
        self.input_router.accepts_pointer_input()
    }

    /// Reports a live capture or a revoked capture whose remaining gesture must be consumed.
    pub(crate) fn pointer_gesture_buttons(&self) -> MouseButton {
        self.input_router.pointer_gesture_buttons()
    }

    /// Hands the manager locally invalidated buttons before routing the next continuation.
    pub(crate) fn take_revoked_pointer_buttons(&mut self, root: &Node) -> Result<MouseButton, neocogi_com_sdk::NcStatus> {
        self.input_router.take_revoked_pointer_buttons(std::slice::from_ref(root), self.root_transform.working())
    }

    /// Routes drag/release continuation to the current capture owner, when one remains valid.
    pub(crate) fn route_captured_pointer_input_event(&mut self, roots: &mut [Node], event: &UiInputEvent) -> Result<bool, neocogi_com_sdk::NcStatus> {
        // Supply committed layout state explicitly; InputRouter owns no measurement or transform.
        self.input_router
            .route_captured_pointer_input_event(roots, self.root_transform.working(), event)
    }

    /// Routes keyboard or text input directly to the WindowManager-owned focus node.
    pub(crate) fn route_focus_input_event(&mut self, roots: &mut [Node], focus: RuntimeNodeId, event: &UiInputEvent) -> Result<bool, neocogi_com_sdk::NcStatus> {
        self.input_router.route_focus_input_event(roots, focus, self.root_transform.working(), event)
    }

    /// Selects the next or previous eligible Tab stop in retained tree order.
    pub(crate) fn next_tab_stop(&mut self, roots: &mut [Node], current: Option<RuntimeNodeId>, reverse: bool) -> Result<Option<RuntimeNodeId>, neocogi_com_sdk::NcStatus> {
        self.input_router.next_tab_stop(roots, self.root_transform.working(), current, reverse)
    }

    /// Reads the first candidate popup tab stop without changing any pointer ownership.
    pub(crate) fn first_tab_stop(&mut self, root: &Node) -> Result<Option<RuntimeNodeId>, neocogi_com_sdk::NcStatus> {
        self.input_router.find_tab_stop(std::slice::from_ref(root), self.root_transform.working(), None, false)
    }

    /// Routes one ordinary pointer hit to the deepest topmost application node.
    pub(crate) fn route_input_event_to_node_ref(
        &mut self,
        node: &mut Node,
        event: &UiInputEvent,
    ) -> Result<Option<(RuntimeNodeId, input_router::RouteResult)>, neocogi_com_sdk::NcStatus> {
        self.input_router.route_input_event_to_node_ref(node, self.root_transform.working(), event)
    }
}

/// Resolves one visible placement, copying complete and clipped bounds under the same tree borrow.
fn inspect_placed_widget<T>(
    node: &Node,
    parent: Transform,
    matches: &impl Fn(&Node) -> bool,
    inspect: &impl Fn(&Node, Recti, Recti) -> T,
) -> Result<Option<T>, neocogi_com_sdk::NcStatus> {
    if !node_accepts_input(node) || !node.intersects_clip(parent) {
        return Ok(None);
    }
    if matches(node) {
        if node.data.policy().0.intersects(WidgetOption::NO_INTERACT) {
            return Ok(None);
        }
        let outer = parent.resolve(node.state.layout().allocation);
        return Ok(parent.visible(node.state.layout().allocation).map(|clip| inspect(node, outer, clip)));
    }
    let transform = parent.push(node.state.layout());
    if transform.clip.has_positive_area() && let Some(children) = node.data.try_children()? {
        for child in children.iter() {
            if let Some(value) = inspect_placed_widget(child, transform, matches, inspect)? {
                return Ok(Some(value));
            }
        }
    }
    Ok(None)
}

/// Checks that a transient pointer identity remains in the active tree.
fn contains_active_node_in(roots: &[Node], id: RuntimeNodeId, root_transform: Transform) -> Result<bool, neocogi_com_sdk::NcStatus> {
    contains_input_node_in(roots, id, root_transform, |node| !node.data.policy().0.intersects(WidgetOption::NO_INTERACT))
}

/// Checks that a retained identity can still own keyboard focus.
fn contains_focusable_node_in(roots: &[Node], id: RuntimeNodeId, root_transform: Transform) -> Result<bool, neocogi_com_sdk::NcStatus> {
    contains_input_node_in(roots, id, root_transform, |node| {
        let (options, keyboard) = node_interaction_config(node);
        !options.intersects(WidgetOption::NO_INTERACT) && keyboard.is_focusable()
    })
}

/// Searches the eligible tree, preserving a failed child checkout as a routing error.
fn contains_input_node_in<'a>(
    roots: impl IntoIterator<Item = &'a Node>,
    id: RuntimeNodeId,
    parent: Transform,
    admissible: impl Fn(&Node) -> bool + Copy,
) -> Result<bool, neocogi_com_sdk::NcStatus> {
    for node in roots {
        if !node_accepts_input(node) || !node.intersects_clip(parent) {
            continue;
        }
        if node.id() == id {
            return Ok(admissible(node));
        }
        let child_transform = parent.push(node.state.layout());
        if child_transform.clip.has_positive_area()
            && let Some(children) = node.data.try_children()?
            && contains_input_node_in(children.iter(), id, child_transform, admissible)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns whether parent layout allows update and paint traversal through this node.
fn node_is_visible(node: &Node) -> bool {
    matches!(
        node.state.participation(),
        crate::runtime::ChildParticipation::Active | crate::runtime::ChildParticipation::Disabled
    )
}

/// Returns whether parent layout allows the input router to enter this node's subtree.
fn node_accepts_input(node: &Node) -> bool {
    matches!(node.state.participation(), crate::runtime::ChildParticipation::Active)
}

/// Resolves the semantic role used by a node's optional shared frame geometry.
fn node_frame_role(node: &Node) -> Option<crate::runtime::FrameRole> {
    node.frame_role()
}

/// Resolves effective pointer options and keyboard behavior for the current update pass.
fn node_interaction_config(node: &Node) -> (WidgetOption, KeyboardBehavior) {
    let (mut opt, keyboard, _) = node.data.policy();
    if !node_accepts_input(node) {
        // Keep layout eligibility authoritative without mutating the concrete widget's options.
        opt |= WidgetOption::NO_INTERACT;
    }
    (opt, keyboard)
}
