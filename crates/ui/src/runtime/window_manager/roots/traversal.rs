//! Committed layout, eligible updates, clipping and painter traversal.
use super::*;

/// Tooltip observations from completed routing. Ordinary widget update consumes staged input.
struct RoutedInput {
    /// Topmost surface under the pointer before routing changes visibility.
    hover_surface: Option<SurfaceKey>,
    /// Geometric widget hover target on that surface, if application content handled the hit.
    hover_widget: Option<RuntimeNodeId>,
    /// Whether the tab command changed the remembered keyboard target.
    focus_changed: bool,
}

/// Checked focus projection, ready to publish without another tree walk.
struct FocusValidation {
    /// Eligible selected or restored target.
    target: Option<FocusTarget>,
    /// Surface whose restore hint was proven ineligible.
    forget: Option<SurfaceKey>,
}

/// One-shot placement work for a newly shown widget popup.
pub(super) enum PopupFocus {
    /// This surface has no initialization pending.
    Unchanged,
    /// A successful placement consumes the request, including an empty popup.
    Initialize(Option<RuntimeNodeId>),
}

/// Saved manager-owned geometry and pending consequences for one visited surface.
pub(in crate::runtime::window_manager) struct SurfacePlacement {
    /// Stable retained record throughout this geometry segment.
    key: SurfaceKey,
    /// Window rectangle, inherited clip, and chrome as of the start of this segment.
    rect: Recti,
    clip: Recti,
    chrome: RootChromeGeometry,
    /// If present, the attached menu's viewport, offset and capture at the same boundary.
    menu: Option<crate::runtime::menu::MenuPlacement>,
    /// Owned gestures that may be revoked only after the candidate commits.
    previous_buttons: MouseButton,
    /// Widget revocations fully checked against the proposed geometry.
    cleanup: Option<TargetCleanup>,
    /// A one-shot popup initialization to consume only with successful placement.
    focus: PopupFocus,
}

impl SurfacePlacement {
    /// Saves only concrete projections, without retaining new widget owners or menus.
    fn save(node: &SurfaceNode) -> Self {
        let menu = node.root().and_then(|root| root.menu_bar.as_deref()).or_else(|| node.surface.body.menu());
        Self {
            key: node.key,
            rect: node.surface.rect,
            clip: node.surface.clip,
            chrome: node.surface.geometry,
            menu: menu.map(MenuSurface::placement),
            previous_buttons: node.pointer_gesture_buttons(),
            cleanup: None,
            focus: PopupFocus::Unchanged,
        }
    }

    /// Reinstalls prior placed values after failure. Preferred-size caches stay reusable.
    fn restore(self, node: &mut SurfaceNode) {
        node.surface.rect = self.rect;
        node.surface.clip = self.clip;
        node.surface.geometry = self.chrome;
        if let Some(menu) = self.menu {
            let target = match &mut node.kind {
                SurfaceKind::Root(root) => root.menu_bar.as_deref_mut(),
                SurfaceKind::Popup(_) => node.surface.body.menu_mut(),
            };
            target.expect("geometry segment retains its menus").restore_placement(menu);
        }
    }
}

impl WindowManager {
    /// Begins one cycle and lays out every visible tree before either callbacks or input routing.
    pub(crate) fn begin_update_cycle(&mut self, dimensions: Dimensioni) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.ui_commit = None;
        self.tooltips.begin_update();
        let mouse_buttons = self.input.snapshot().mouse_buttons;
        for node in &mut self.surfaces.nodes {
            // Hidden surfaces retain coherent staged state without receiving ordinary updates.
            self.revoked_pointer_buttons |= node.surface.body.begin_update(mouse_buttons);
        }
        self.layout_update_cycle(dimensions)
    }

    /// Transfers one normalized input to the update owner before it invokes an application scope.
    /// Held state advances with this dequeue; no manager/traversal borrow spans that notification.
    pub(crate) fn next_input_event(&mut self) -> Option<UiInputEvent> {
        self.input.pop_event()
    }

    /// Suppresses continuation of a consumed press that never entered widget delivery.
    pub(crate) fn abandon_pointer_press(&mut self, event: &UiInputEvent) {
        if let UiInputEvent::MouseDown { button, .. } = event {
            self.revoked_pointer_buttons |= *button;
        }
    }

    /// Revokes retained focus and gestures after the raw input queue consumes Cancel.
    /// Scope teardown may post popup dismissal events before End sees the committed state.
    pub(crate) fn cancel_input_scope(&mut self) -> Result<(), neocogi_com_sdk::NcStatus> {
        let dismissed = self.commit_menu_close();
        self.tooltips.clear();
        self.window_cycle_key_down = false;
        self.set_focus(None);
        for node in &mut self.surfaces.nodes {
            self.revoked_pointer_buttons |= node.clear_transient_targets();
        }
        self.post_popup_dismissed(dismissed)
    }

    /// Delivers pending targeted `FocusLost` and `CaptureLost` lifecycle events across all
    /// retained surfaces—including surfaces currently behind a modal or hidden.
    /// Keeps the pending marker set on error so the next cycle retries before new input.
    pub(crate) fn flush_revoked_targets(&mut self) -> Result<bool, neocogi_com_sdk::NcStatus> {
        let mut flushed = false;
        let style = self.bundle.skin().clone();
        let atlas = self.bundle.atlas().clone();
        let input = self.input.snapshot();
        if let Some(target) = self.pending_focus_lost {
            if let Some(surface) = self.surfaces.surface_mut(target.surface) {
                flushed |= surface.body.deliver_focus_lost(target.node, &style, &atlas, input)?;
            }
            self.pending_focus_lost = None;
        }
        for node in &mut self.surfaces.nodes {
            let surface_focus = self.committed_focus.filter(|target| target.surface == node.key).map(|target| target.node);
            flushed |= node.surface.body.flush_capture_lost(surface_focus, &style, &atlas, input)?;
        }
        Ok(flushed)
    }

    /// Reports whether any surface still has an unflushed `FocusLost` or `CaptureLost` target.
    pub(crate) fn has_pending_revoked_targets(&self) -> bool {
        self.pending_focus_lost.is_some() || self.surfaces.nodes.iter().any(|node| node.surface.body.has_pending_capture_lost())
    }

    /// Applies the owned input, or exactly one initial eventless update when no raw event is pending.
    /// Returning releases all traversal borrows before the caller dispatches application events.
    pub(crate) fn update_cycle_step(&mut self, event: Option<&UiInputEvent>, first: bool) -> Result<bool, neocogi_com_sdk::NcStatus> {
        if let Some(event) = event {
            if matches!(event, UiInputEvent::Cancel) {
                self.flush_revoked_targets()?;
            } else {
                let atlas = self.bundle.atlas().clone();
                self.update_for_event(&atlas, event, self.input.snapshot())?;
            }
            Ok(true)
        } else if first {
            let atlas = self.bundle.atlas().clone();
            let input = self.input.snapshot();
            self.flush_revoked_targets()?;
            self.update_eligible_widget_trees(&atlas, input)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Reuses the current bundle after callbacks, so a resource replacement cannot leave an old atlas paired with new skin.
    pub(crate) fn layout_update_cycle(&mut self, dimensions: Dimensioni) -> Result<(), neocogi_com_sdk::NcStatus> {
        let atlas = self.bundle.atlas().clone();
        self.layout(Recti::new(0, 0, dimensions.width, dimensions.height), &atlas)
    }

    /// Publishes a renderable commit only after every input/callback/layout boundary has completed successfully.
    pub(crate) fn finish_update_cycle(&mut self, dimensions: Dimensioni) {
        debug_assert!(self.pending_focus_lost.is_none(), "pending FocusLost must be flushed before frame commit");
        debug_assert!(
            self.surfaces.nodes.iter().all(|node| !node.surface.body.has_pending_capture_lost()),
            "pending CaptureLost must be flushed before frame commit"
        );
        self.ui_commit = Some(dimensions);
    }

    /// Runs one ordinary update with no routed event across every currently eligible widget tree.
    pub(super) fn update_eligible_widget_trees(
        &mut self,
        atlas: &crate::runtime::AtlasHandle,
        input: crate::runtime::input::InputSnapshot,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reconcile_active_surface();
        self.validate_focus()?;
        self.flush_revoked_targets()?;
        let focused = self.focused;
        // Copy the resolved skin once, matching event-driven traversal, then use the forest's
        // shared visible order so modal scope and popup ownership have one eligibility policy.
        let style = self.bundle.skin().clone();
        let modal = self.surfaces.active_modal_root();
        for index in 0..self.surfaces.visible_order.len() {
            let key = self.surfaces.visible_order[index];
            if self.surface_is_eligible(key, modal) {
                let surface_focus = focused.filter(|target| target.surface == key).map(|target| target.node);
                let mut observed = false;
                let result = self
                    .surfaces
                    .surface_mut(key)
                    .expect("visible update surface must remain retained")
                    .body
                    .update(&style, atlas.clone(), input, surface_focus, &mut observed);
                // Latch committed_focus before propagating any later sibling/surface error,
                // matching capture commit semantics and the non-rollback error contract.
                if observed {
                    self.committed_focus = focused;
                }
                result?;
            }
        }
        self.reconcile_active_surface();
        self.validate_focus()
    }

    /// Resolves the effective screen-space clip for one visible surface during parent-first layout.
    pub(super) fn resolved_surface_clip(&self, key: SurfaceKey, viewport: Recti) -> Recti {
        match key {
            SurfaceKey::Root(root) => {
                let node = self.surfaces.root_node(root).expect("visible root must remain retained");
                let state = node.root().expect("root key must retain root policy");
                if state.mode != RootMode::Child {
                    return viewport;
                }

                // A child inherits the complete boundary already committed by its direct parent.
                // Content clipping narrows that inherited rectangle once at this edge; deeper
                // children naturally accumulate every clipping ancestor through the same rule.
                let parent = match node.parent {
                    Some(SurfaceKey::Root(parent)) => parent,
                    Some(SurfaceKey::Popup(_)) | None => unreachable!("a child window must retain one root parent"),
                };
                let parent = self.surfaces.root_node(parent).expect("visible child parent must remain retained");
                let inherited = parent.surface.clip;
                match parent.root().expect("child parent must retain root policy").child_window_clip {
                    ChildWindowClip::None => inherited,
                    ChildWindowClip::Content => inherited.positive_intersection(parent.surface.geometry.body).unwrap_or_else(|| {
                        Recti::new(
                            inherited.x.max(parent.surface.geometry.body.x),
                            inherited.y.max(parent.surface.geometry.body.y),
                            0,
                            0,
                        )
                    }),
                }
            }
            SurfaceKey::Popup(_) => {
                // Popups inherit their owning window's surface boundary rather than its child-body
                // boundary. A parent's own menu can therefore overlay its children, while a popup
                // owned by a clipped child remains confined by that child's ancestors.
                let owner = self.surfaces.owning_root(key).expect("visible popup must retain a root owner");
                self.surfaces.root_node(owner).expect("visible popup owner must remain retained").surface.clip
            }
        }
    }

    /// Lays out visible surfaces and settles candidate projections at selected manager boundaries.
    pub(super) fn layout(&mut self, viewport: Recti, atlas: &crate::runtime::AtlasHandle) -> Result<(), neocogi_com_sdk::NcStatus> {
        let batch = self.placement.clone();
        let placement = batch.begin();
        let mut projections = std::mem::take(&mut self.surface_placements);
        let result = self.layout_segments(viewport, atlas, &batch, &placement, &mut projections);
        // A rejecting manager action can follow an already committed segment. Its topology and
        // notifications survive; only the uncommitted tail still has saved projections.
        for entry in projections.drain(..).rev() {
            let node = self.surfaces.node_mut(entry.key).expect("uncommitted geometry retains its surface");
            entry.restore(node);
        }
        self.surface_placements = projections;
        result
    }

    /// Walks visible surfaces in dependency order, keeping placement work outside notification calls.
    fn layout_segments(
        &mut self,
        viewport: Recti,
        atlas: &crate::runtime::AtlasHandle,
        batch: &PlacementBatch,
        placement: &crate::runtime::placement::PlacementPass,
        projections: &mut Vec<SurfacePlacement>,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.sync_menu_presentation();
        let style = self.bundle.skin().clone();
        let modal = self.surfaces.active_modal_root();
        for index in 0..self.surfaces.nodes.len() {
            let key = self.surfaces.nodes[index].key;
            if !self.surfaces.is_displayed(key) {
                let node = &mut self.surfaces.nodes[index];
                let revoked = node.clear_transient_targets();
                self.revoked_pointer_buttons |= revoked;
            } else if !self.surface_is_eligible(key, modal) || !self.surface_accepts_input(key) {
                let revoked = self.surfaces.nodes[index].clear_pointer_targets();
                self.revoked_pointer_buttons |= revoked;
            }
        }

        // Suffix dismissal may shorten visible_order while walking it; never retain its old length.
        let mut index = 0;
        while index < self.surfaces.visible_order.len() {
            let key = self.surfaces.visible_order[index];
            let clip = self.resolved_surface_clip(key, viewport);
            let popup_placement = if let SurfaceKey::Popup(popup) = key {
                let Some(request) = self.resolved_popup_placement(key) else {
                    self.commit_geometry_segment(placement, projections);
                    let keep = self.surfaces.popup_depth(popup).expect("visible popup has an active depth");
                    let dismissed = self.commit_popup_suffix(keep);
                    self.sync_menu_presentation();
                    self.settle_popup_dismissal(dismissed)?;
                    continue;
                };
                Some(request)
            } else {
                None
            };
            let node = self.surfaces.node_mut(key).expect("visible surface must remain retained");
            projections.try_reserve(1).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
            projections.push(SurfacePlacement::save(node));
            let entry = projections.last_mut().expect("just saved the current surface");
            if let Some((request, allow_overlap)) = popup_placement {
                node.surface.fit_popup(request, allow_overlap, clip, &style, atlas)?;
            }
            entry.cleanup = node.layout(&style, atlas, clip, batch)?;
            entry.focus = node.prepare_popup_focus_request()?;
            index += 1;
        }
        let active = self.effective_widget_surface();
        let initial_focus = projections.iter().any(|entry| Some(entry.key) == active && matches!(entry.focus, PopupFocus::Initialize(Some(_))));
        let focus = (!initial_focus).then(|| self.prepare_focus_validation()).transpose()?;
        self.commit_geometry_segment(placement, projections);
        if let Some(focus) = focus {
            self.apply_focus_validation(focus);
        }
        Ok(())
    }

    /// Publishes checked geometry, then consumes only the revocations and focus it selected.
    fn commit_geometry_segment(
        &mut self,
        placement: &crate::runtime::placement::PlacementPass,
        projections: &mut Vec<SurfacePlacement>,
    ) {
        placement.commit_segment();
        for entry in projections.drain(..) {
            let node = self.surfaces.node_mut(entry.key).expect("geometry segment retains its surface");
            if let Some(cleanup) = entry.cleanup {
                node.surface.body.apply_layout_cleanup(cleanup);
            }
            self.revoked_pointer_buttons |= entry.previous_buttons - node.pointer_gesture_buttons();
            if let PopupFocus::Initialize(target) = entry.focus {
                node.consume_popup_focus_request(target);
                if let Some(target) = target && self.effective_widget_surface() == Some(entry.key) {
                    self.set_focus(Some(FocusTarget { surface: entry.key, node: target }));
                }
            }
        }
    }

    /// Test-only observation of committed popup allocations after real public runtime updates.
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn test_popup_rects(&self) -> Vec<Recti> {
        self.surfaces
            .visible_order
            .iter()
            .filter_map(|key| match key {
                SurfaceKey::Popup(_) => self.surfaces.surface(*key).map(|surface| surface.rect),
                SurfaceKey::Root(_) => None,
            })
            .collect()
    }

    /// Observes whether the active menu retained its gesture after a rejected geometry attempt.
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn test_active_popup_gesture(&self) -> MouseButton {
        self.surfaces.active_popup
            .and_then(|popup| self.surfaces.popup_node(popup))
            .map_or(MouseButton::NONE, SurfaceNode::pointer_gesture_buttons)
    }

    /// Reads the initial-focus request without creating or selecting a widget.
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn test_popup_focus_pending(&self) -> bool {
        self.surfaces.active_popup
            .and_then(|popup| self.surfaces.popup_node(popup))
            .is_some_and(|node| matches!(node.popup(), Some(PopupState::Application { focus_on_layout: true, .. })))
    }

    /// Returns whether the active menu's selected keyboard row is inside its viewport.
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn test_popup_selected_row_visible(&self) -> bool {
        self.active_menu_surface()
            .and_then(|key| self.menu_surface(key))
            .is_some_and(|menu| menu.keyboard_slot().and_then(|slot| menu.slot_rect(slot)).is_some())
    }

    /// Routes and applies one normalized event across every eligible surface.
    pub(super) fn update_for_event(
        &mut self,
        atlas: &crate::runtime::AtlasHandle,
        event: &UiInputEvent,
        input: crate::runtime::input::InputSnapshot,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        // Flush any FocusLost/CaptureLost queued by prior COM setters before routing new input.
        self.flush_revoked_targets().inspect_err(|_| self.abandon_pointer_press(event))?;
        if matches!(event, UiInputEvent::PointerLeft) {
            self.tooltips.leave_pointer();
            self.clear_menu_pointer_hover();
            self.update_chrome_hover(None, input.mouse_pos);
            for node in &mut self.surfaces.nodes {
                // Refresh hover snapshots with no recipient and preserve each capture owner.
                node.surface.body.begin_input_event(false, event);
            }
            self.update_eligible_widget_trees(atlas, input)?;
            return Ok(());
        }
        let routed = self.route_input(event, input).inspect_err(|_| self.abandon_pointer_press(event))?;
        // Reconcile transient state for surfaces excluded by the routed event, then update every
        // eligible body in the shared visible order using the same immutable input snapshot.
        let modal = self.surfaces.active_modal_root();
        for index in 0..self.surfaces.nodes.len() {
            let key = self.surfaces.nodes[index].key;
            let visible = self.surfaces.is_displayed(key);
            if !visible {
                self.revoked_pointer_buttons |= self.surfaces.nodes[index].clear_transient_targets();
            } else if !self.surface_is_eligible(key, modal) || !self.surface_accepts_input(key) {
                self.revoked_pointer_buttons |= self.surfaces.nodes[index].clear_pointer_targets();
            }
        }
        self.update_eligible_widget_trees(atlas, input)?;
        if self.active_popup_owner().is_some() || self.active_menu_root().is_some() {
            self.tooltips.dismiss();
        } else {
            if matches!(event, UiInputEvent::MouseMove { .. }) {
                self.observe_tooltip_hover(routed.hover_surface, routed.hover_widget, input.mouse_pos);
            }
            if routed.focus_changed && input.mouse_buttons.is_empty() {
                self.observe_tooltip_focus();
            }
        }
        Ok(())
    }

    /// Settles manager actions and selects one recipient before ordinary traversal can deliver it.
    fn route_input(
        &mut self,
        event: &UiInputEvent,
        input: crate::runtime::input::InputSnapshot,
    ) -> Result<RoutedInput, neocogi_com_sdk::NcStatus> {
        match event {
            UiInputEvent::MouseDown { .. } | UiInputEvent::MouseDrag { .. } | UiInputEvent::Scroll { .. } => self.tooltips.dismiss(),
            UiInputEvent::Key { event } if event.key == crate::runtime::Key::Escape && event.is_pressed() => self.tooltips.dismiss(),
            _ => {}
        }
        // Resolve event-wide dismissal and menu-toggle context before selecting a recipient. An
        // outside press may change the visible forest and must do so before hit testing below.
        let style = self.bundle.skin().clone();
        let delegated_keyboard = self.delegates_keyboard()?;
        let (popup_keyboard_handled, menu_keyboard_handled, window_keyboard_handled) = match delegated_keyboard {
            true => {
                // Focus can enter a nested scope between a manager-owned press and
                // its release (for example Ctrl+F6 activates a remembered pane).
                // The inner owner receives later keys, so revoke outer chord tails
                // now rather than swallowing the first command after focus returns.
                self.pending_menu_alt = false;
                self.window_cycle_key_down = false;
                (false, false, false)
            }
            false => {
                let popup = self.route_application_popup_keyboard(event)?;
                let menu = !popup && self.route_menu_keyboard(event)?;
                let window = !popup && !menu && self.route_window_keyboard(event)?;
                (popup, menu, window)
            }
        };
        let captured = matches!(event, UiInputEvent::MouseUp { .. } | UiInputEvent::MouseDrag { .. })
            .then(|| self.captured_input_surface())
            .flatten();
        if let Some(surface) = captured.and_then(|key| self.surfaces.surface_mut(key))
        {
            // The former target might have been removed inside a still-live surface.
            self.revoked_pointer_buttons |= surface.body.take_revoked_pointer_buttons()?;
        }
        let filtered = self.filter_revoked_pointer_event(event);
        let discard_pointer = filtered.is_none();
        let event = filtered.as_deref().unwrap_or(event);
        let menu_press = matches!(event, UiInputEvent::MouseDown { button, .. } if button.intersects(MouseButton::LEFT));
        let previous_top = menu_press.then(|| self.surfaces.active_top_popup()).flatten();
        if matches!(event, UiInputEvent::MouseDown { .. }) {
            // Dismiss before target resolution so a successful outside press reaches the revealed surface.
            self.dismiss_outside_popup(input.mouse_pos)?;
        }

        // Select and activate the topmost eligible pointer surface from the newly visible order.
        let stale_scroll = matches!(event, UiInputEvent::Scroll { .. }) && self.input.pointer_has_left();
        let hover = (event.is_pointer() && !discard_pointer && !stale_scroll)
            .then(|| self.input_surface_at(input.mouse_pos))
            .flatten();
        // Disabled surfaces remain in hit testing so they occlude lower windows, but they are not
        // routable targets. Keeping both facts prevents click-through without a second stacking
        // model or a special disabled-window event path.
        let interactive_hover = hover.filter(|surface| self.surface_accepts_input(*surface));
        let active_window_before_press = self
            .active_menu_root()
            .or_else(|| self.keyboard_input_surface().and_then(|surface| self.surfaces.owning_root(surface)));
        let pointer_owner_was_active = interactive_hover
            .and_then(|surface| self.surfaces.owning_root(surface))
            .is_some_and(|owner| active_window_before_press == Some(owner));
        if event.is_pointer() {
            // Hover is exclusive paint state even when no button is pressed or the selected chrome
            // region ultimately lets the event fall through to application content. Persistent menu
            // bars need an explicit reset because their root may instead route this event to a widget.
            self.clear_menu_pointer_hover();
            self.update_chrome_hover(interactive_hover, input.mouse_pos);
        }
        if matches!(event, UiInputEvent::MouseDown { .. })
            && self.active_menu_surface().is_some()
            && !hover.is_some_and(|surface| self.menu_contains(surface, input.mouse_pos))
        {
            // The outside press already truncated the popup path above. Release only menu keyboard
            // selection here so the same click can continue into application content.
            self.clear_menu_selection();
            self.validate_focus()?;
        }
        if matches!(event, UiInputEvent::MouseDown { .. })
            && let Some(surface) = interactive_hover
        {
            self.activate_pointer_surface(surface);
            let owner = self.surfaces.owning_root(surface).expect("visible surface must retain a root ancestor");
            self.bring_window_to_front_id(owner).map_err(SurfaceMutationError::status)?;
            // A fresh gesture preempts every competing pointer capture but never any scope's
            // remembered keyboard focus. The selected focusable body target may replace its own
            // focus during routing below.
            self.revoke_pointer_captures();
        }
        if let UiInputEvent::MouseDown { button, .. } = event {
            // Dismissal and preemption above have transferred old ownership. The fresh
            // press rearms only its own buttons, even while other revoked bits remain down.
            self.revoked_pointer_buttons.remove(*button);
        }

        let continued_buttons = match event {
            UiInputEvent::MouseUp { button, .. } => *button,
            UiInputEvent::MouseDrag { buttons, .. } => *buttons,
            _ => MouseButton::NONE,
        };
        let captured = captured.filter(|key| {
            self.surfaces.node(*key).is_some_and(|node| node.pointer_gesture_buttons().intersects(continued_buttons))
        });
        let pointer = match event {
            UiInputEvent::MouseDrag { .. } if !discard_pointer => captured.or_else(|| self.front_input_surface()),
            _ => interactive_hover,
        };
        let keyboard = event.is_focus_input().then(|| self.effective_widget_surface()).flatten();
        let tab_navigation = matches!(
            event,
            UiInputEvent::Key { event }
                if event.key == crate::runtime::Key::Tab
                    && match delegated_keyboard {
                        false => !event.modifiers.intersects(crate::runtime::Modifiers::ALT | crate::runtime::Modifiers::CTRL | crate::runtime::Modifiers::SUPER),
                        true => event.modifiers.intersects(crate::runtime::Modifiers::CTRL)
                            && !event.modifiers.intersects(crate::runtime::Modifiers::ALT | crate::runtime::Modifiers::SUPER),
                    }
        );
        let focus_traversal = tab_navigation
            .then(|| match event {
                UiInputEvent::Key { event } if event.is_pressed() => Some(event.modifiers.intersects(crate::runtime::Modifiers::SHIFT)),
                _ => None,
            })
            .flatten();
        let modal = self.surfaces.active_modal_root();

        // Stage pointer eligibility in every participating widget runtime before routing one target.
        for index in 0..self.surfaces.visible_order.len() {
            let key = self.surfaces.visible_order[index];
            if self.surface_is_eligible(key, modal) {
                let widget_pointer = self.surface_accepts_input(key) && pointer == Some(key) && !self.menu_contains(key, input.mouse_pos);
                self.surfaces
                    .surface_mut(key)
                    .expect("visible input surface must remain retained")
                    .body
                    .begin_input_event(widget_pointer, event);
            }
        }

        // Captured gestures take priority; otherwise route exactly one pointer hit or keyboard
        // target. Menu policy is staged until its concrete surface borrow has been released.
        let mut staged_menu_action = None;
        let mut tooltip_hover = None;
        let mut tooltip_focus_changed = false;
        if event.is_pointer() && !discard_pointer {
            let mut handled = false;
            if let Some(surface) = captured {
                if self.menu_surface(surface).is_some_and(MenuSurface::has_capture) {
                    let route = self.route_menu_pointer(surface, event).expect("captured menu surface must remain retained");
                    staged_menu_action = route.action.map(|action| (surface, action));
                    handled = route.handled;
                } else {
                    handled = match surface {
                        SurfaceKey::Root(root) => {
                            // Chrome receives continuation only when it owns the window's capture. A
                            // captured application widget must keep drag and release even over chrome.
                            let chrome_captured = self
                                .root_node(root)
                                .ok()
                                .and_then(SurfaceNode::root)
                                .is_some_and(|state| state.interaction != RootInteraction::None);
                            if chrome_captured {
                                // Continuation belongs to an already-visible caption or another
                                // chrome capture, so activation-time first-press filtering no longer applies.
                                self.route_chrome_event(root, event, true, style.window_chrome().minimized_content_height)?
                            } else {
                                self.surfaces
                                    .surface_mut(surface)
                                    .expect("captured window must remain retained")
                                    .body
                                    .route_captured_pointer(event)?
                            }
                        }
                        SurfaceKey::Popup(_) => self
                            .surfaces
                            .surface_mut(surface)
                            .expect("captured popup must remain retained")
                            .body
                            .route_captured_pointer(event)?,
                    };
                }
            }
            if !handled && let Some(surface) = pointer {
                handled = match surface {
                    SurfaceKey::Root(root) => {
                        let caption_controls_visible = pointer_owner_was_active || style.window_chrome().show_without_activation == 1;
                        self.route_chrome_event(root, event, caption_controls_visible, style.window_chrome().minimized_content_height)?
                    }
                    SurfaceKey::Popup(_) => false,
                };
                if !handled && self.menu_contains(surface, input.mouse_pos) {
                    let route = self.route_menu_pointer(surface, event).expect("hit menu surface must remain retained");
                    staged_menu_action = route.action.map(|action| (surface, action));
                    handled = route.handled;
                }
                if !handled {
                    let body = &mut self.surfaces.surface_mut(surface).expect("pointer surface must remain retained").body;
                    if body.accepts_pointer_input() {
                        let requested_focus = body.route_pointer(event)?.and_then(|(_, req)| req);
                        if matches!(event, UiInputEvent::MouseMove { .. }) {
                            tooltip_hover = body.hover_target();
                        }
                        if let Some(node) = requested_focus {
                            self.set_focus(Some(FocusTarget { surface, node }));
                        }
                    }
                }
            }
        } else if popup_keyboard_handled || menu_keyboard_handled || window_keyboard_handled {
            // Manager keyboard routing mutated only scope and compact-surface state.
            // Focus validation below will revoke any displaced widget's focus cleanly.
        } else if tab_navigation {
            // Both transitions belong to the scope command, so neither Tab press nor release leaks
            // into a newly focused widget. Only the press advances; a held key may still advance
            // through ordinary repeated press events supplied by the platform.
            if let (Some(surface), Some(reverse)) = (keyboard, focus_traversal) {
                let current = self.focused.filter(|target| target.surface == surface).map(|target| target.node);
                let next = self
                    .surfaces
                    .surface_mut(surface)
                    .expect("keyboard surface must remain retained")
                    .body
                    .next_tab_stop(current, reverse)?;
                let next_target = next.map(|node| FocusTarget { surface, node });
                tooltip_focus_changed = self.set_focus(next_target);
            }
        } else if event.is_focus_input()
            && let Some(surface) = keyboard
            && let Some(target) = self.focused
            && target.surface == surface
        {
            self.surfaces
                .surface_mut(surface)
                .expect("keyboard surface must remain retained")
                .body
                .route_focus(target.node, event)?;
        }

        if let Some((surface, action)) = staged_menu_action {
            // The menu borrow has ended. Finish the selected action before any widget callback.
            self.apply_menu_action(surface, action, previous_top)?;
            self.validate_focus()?;
        }

        Ok(RoutedInput { hover_surface: hover, hover_widget: tooltip_hover, focus_changed: tooltip_focus_changed })
    }

    /// Records one ordinary root family with each parent's application content below its children.
    pub(super) fn paint_root_tree(
        &mut self,
        root: RootId,
        style: &Skin,
        atlas: &crate::runtime::AtlasHandle,
        focused: Option<FocusTarget>,
        active_window: Option<RootId>,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        {
            // A short node borrow records the base before recursion. Releasing it here lets direct
            // child calls borrow arbitrary later forest entries without unsafe aliasing or mirrors.
            let window_enabled = self.surfaces.root_is_effectively_enabled(root);
            let node_index = self.surfaces.node_index(SurfaceKey::Root(root)).expect("visible root must remain retained");
            let node = &mut self.surfaces.nodes[node_index];
            let window_active = window_enabled && active_window == Some(root);
            let frame_kind = if node.root().is_some_and(|state| state.mode == RootMode::Modal) {
                RootFrameKind::Dialog
            } else {
                RootFrameKind::Window
            };
            record_root_background(
                &mut self.display_list,
                node.surface.clip,
                node.surface.rect,
                node.surface.options,
                style,
                frame_kind,
                window_active,
                window_enabled,
            )?;
            let focused_node = window_enabled
                .then(|| focused.filter(|target| target.surface == SurfaceKey::Root(root)).map(|target| target.node))
                .flatten();
            node.surface.body.paint(
                &mut self.display_list,
                style,
                atlas,
                focused_node,
                window_active,
                window_enabled,
            )?;
        }

        // Derived adjacency retains sibling chronology while visiting only this family's edges.
        let key = SurfaceKey::Root(root);
        let count = self.surfaces.index[&key].children.len();
        for index in 0..count {
            let child = self.surfaces.index[&key].children[index];
            if let SurfaceKey::Root(child_root) = child
                && self
                    .surfaces
                    .node(child)
                    .is_some_and(|node| node.root().is_some_and(|state| state.mode == RootMode::Child && state.visible))
            {
                self.paint_root_tree(child_root, style, atlas, focused, active_window)?;
            }
        }

        {
            // Parent-owned presentation is deliberately delayed until every child body and child
            // overlay has recorded. The inverse input recursion below uses the same relationship.
            let window_enabled = self.surfaces.root_is_effectively_enabled(root);
            let node_index = self.surfaces.node_index(SurfaceKey::Root(root)).expect("visible root must remain retained");
            let node = &mut self.surfaces.nodes[node_index];
            if let Some(root_state) = node.root_mut()
                && let Some(bar) = root_state.menu_bar.as_mut()
            {
                bar.paint(
                    &mut self.display_list,
                    style,
                    atlas,
                    window_enabled && active_window == Some(root),
                    window_enabled,
                )?;
            }
            let root_state = node.root().expect("root overlay must retain root policy");
            let frame_kind = if root_state.mode == RootMode::Modal {
                RootFrameKind::Dialog
            } else {
                RootFrameKind::Window
            };
            let mut visual = root_state.chrome_visual_state();
            visual.corner = node
                .surface
                .body
                .corner_style(style, window_enabled && active_window == Some(root), window_enabled)?;
            record_root_overlay(
                &mut self.display_list,
                node.surface.clip,
                node.surface.rect,
                node.surface.options,
                &node.surface.name,
                node.surface.geometry,
                style,
                atlas,
                frame_kind,
                window_enabled && active_window == Some(root),
                window_enabled,
                visual,
            )?;
        }
        self.tooltips.paint(SurfaceKey::Root(root), &mut self.display_list)?;
        Ok(())
    }

    /// Records the sole active popup path in parent-to-child order at its inherited transient tier.
    pub(super) fn paint_active_popup_path(
        &mut self,
        style: &Skin,
        atlas: &crate::runtime::AtlasHandle,
        focused: Option<FocusTarget>,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        // `visible_order` materializes only the active popup ancestry. Filtering it reuses that
        // allocation and preserves the existing parent-first popup paint contract.
        for index in 0..self.surfaces.visible_order.len() {
            let key = self.surfaces.visible_order[index];
            if !matches!(key, SurfaceKey::Popup(_)) {
                continue;
            }
            let popup_enabled = self.surface_accepts_input(key);
            let node_index = self.surfaces.node_index(key).expect("active popup must remain retained");
            let node = &mut self.surfaces.nodes[node_index];
            let widget_popup = matches!(&node.surface.body, SurfaceBody::Widgets { .. });
            // Widget popups need their manager-owned panel beneath retained content. Compact
            // menu/choice surfaces paint their own complete semantic shell, so adding a command
            // popup fill here would leak command-menu colors through a transparent choice patch.
            if widget_popup {
                record_root_background(
                    &mut self.display_list,
                    node.surface.clip,
                    node.surface.rect,
                    node.surface.options,
                    style,
                    RootFrameKind::Popup,
                    false,
                    popup_enabled,
                )?;
            }
            let focused_node = popup_enabled
                .then(|| focused.filter(|target| target.surface == key).map(|target| target.node))
                .flatten();
            node.surface.body.paint(
                &mut self.display_list,
                style,
                atlas,
                focused_node,
                true,
                popup_enabled,
            )?;
            if widget_popup {
                // Record border cells last so application content cannot cover the popup's black
                // outline. Popup options exclude title and resizing, making the shared recorder a
                // single semantic frame pass with no hidden window behavior.
                record_root_overlay(
                    &mut self.display_list,
                    node.surface.clip,
                    node.surface.rect,
                    node.surface.options,
                    &node.surface.name,
                    node.surface.geometry,
                    style,
                    atlas,
                    RootFrameKind::Popup,
                    false,
                    popup_enabled,
                    RootChromeVisualState::idle(),
                )?;
                if let Some(PopupState::Application { placement: PopupPlacement::Anchored { anchor, side, pointer: true, .. }, .. }) = node.popup() {
                    super::super::root_chrome::record_popup_pointer(&mut self.display_list, node.surface.clip, node.surface.rect, *anchor, *side, style, popup_enabled)?;
                }
            }
        }
        Ok(())
    }

    /// Paints fixed window families, their transient tier, and then the manager-owned modal tier.
    pub(crate) fn paint(&mut self, _dimensions: Dimensioni) -> Result<(), neocogi_com_sdk::NcStatus> {
        // Frame validation has already matched `_dimensions` to the latest UI commit. Painting uses
        // the committed per-surface clips from that transaction so no traversal can accidentally
        // widen a structurally clipped child back to the full drawable viewport.
        // Resolve both projections from one bundle before mutating display-list and surface state.
        let atlas = self.bundle.atlas().clone();
        self.display_list.clear();
        let style = self.bundle.skin().clone();
        let active_mode = self.active_popup_owner().and_then(|owner| self.surfaces.stacking_mode(owner));
        // A menu owns keyboard presentation without discarding application focus. Otherwise the
        // same surface selected by routing is the only runtime allowed to paint remembered focus.
        let menu_root = self.active_menu_root();
        let focused = if menu_root.is_some() { None } else { self.focused };
        let focus_surface = if menu_root.is_some() { None } else { self.keyboard_input_surface() };
        // Window activation follows the current modal/menu/keyboard scope and is independent from
        // fixed-layer stacking. Popup focus projects to its sole owning window for chrome paint.
        let active_window = menu_root.or_else(|| focus_surface.and_then(|surface| self.surfaces.owning_root(surface)));

        // Only parentless Normal roots enter global layer scans. Each recursive call paints one
        // structurally atomic family while still sandwiching children between parent content and
        // parent-owned overlays.
        for layer in MIN_LAYER..=MAX_LAYER {
            let node_count = self.surfaces.nodes.len();
            for index in 0..node_count {
                let root = {
                    let node = &self.surfaces.nodes[index];
                    match (node.key, node.root()) {
                        (SurfaceKey::Root(root), Some(state))
                            if state.mode == (RootMode::Normal { layer }) && self.surfaces.root_is_effectively_visible(root) =>
                        {
                            Some(root)
                        }
                        _ => None,
                    }
                };
                if let Some(root) = root {
                    self.paint_root_tree(root, &style, &atlas, focused, active_window)?;
                }
            }
            if active_mode == Some(RootMode::Normal { layer }) {
                self.paint_active_popup_path(&style, &atlas, focused)?;
            }
        }

        let node_count = self.surfaces.nodes.len();
        for index in 0..node_count {
            let modal = {
                let node = &self.surfaces.nodes[index];
                match (node.key, node.root()) {
                    (SurfaceKey::Root(root), Some(state)) if state.mode == RootMode::Modal && self.surfaces.root_is_effectively_visible(root) => Some(root),
                    _ => None,
                }
            };
            if let Some(modal) = modal {
                self.paint_root_tree(modal, &style, &atlas, focused, active_window)?;
            }
        }
        if active_mode == Some(RootMode::Modal) {
            self.paint_active_popup_path(&style, &atlas, focused)?;
        }
        Ok(())
    }

    /// Truncates an active popup branch according to one outside press.
    pub(super) fn dismiss_outside_popup(&mut self, mouse: Vec2i) -> Result<(), neocogi_com_sdk::NcStatus> {
        if self.surfaces.active_popup.is_none() {
            return Ok(());
        }
        // Use the same front-surface resolution as pointer routing. Raw popup rectangles may be
        // occluded by a window in a higher layer and therefore cannot alone keep a popup open.
        let keep = match self.input_surface_at(mouse) {
            Some(SurfaceKey::Popup(popup)) if self.surfaces.popup_is_active(popup) => {
                self.surfaces.popup_depth(popup).map_or(0, |depth| depth.saturating_add(1))
            }
            _ => 0,
        };
        self.truncate_active_popup_path(keep)
    }

    /// Records the exact keyboard surface selected by one pointer press.
    pub(super) fn activate_pointer_surface(&mut self, surface: SurfaceKey) {
        if self.surfaces.node(surface).is_some() && self.surface_accepts_input(surface) {
            // A popup is not collapsed to its owner: its independent widget runtime must receive
            // subsequent Tab, key, and text transitions until focus leaves that surface.
            self.active_surface = Some(surface);
        }
    }

    /// Returns whether one retained window is visible.
    pub(super) fn root_is_visible(&self, root: RootId) -> bool {
        // Keyboard activation and owner eligibility require the complete structural ancestry, not
        // merely the local visibility bit retained for restoration after a parent is shown again.
        self.surfaces.root_is_effectively_visible(root)
    }

    /// Tests the active popup path front-to-back and returns its first clipped surface hit.
    pub(super) fn input_popup_at(&self, point: Vec2i) -> Option<SurfaceKey> {
        // Popup path order is parent-first for paint, so reverse traversal tests the deepest submenu
        // first. The sole active branch makes any additional ownership filtering unnecessary.
        self.surfaces
            .visible_order
            .iter()
            .rev()
            .copied()
            .filter(|key| matches!(key, SurfaceKey::Popup(_)))
            .find(|key| self.surfaces.surface(*key).is_some_and(|surface| surface.contains(point)))
    }

    /// Resolves one ordinary root family using the inverse of recursive paint order.
    pub(super) fn input_root_tree_at(&self, root: RootId, point: Vec2i) -> Option<SurfaceKey> {
        let node = self.surfaces.root_node(root)?;
        if node.overlay_contains(point) {
            // Parent menus and actionable chrome paint after the complete descendant family and
            // therefore receive uncaptured input before any overlapping child surface.
            return Some(SurfaceKey::Root(root));
        }

        // Later sibling records paint in front. Recurse before testing the parent base so children
        // sit above application content while remaining below parent-owned overlays.
        for &key in self.surfaces.index[&SurfaceKey::Root(root)].children.iter().rev() {
            let child_node = self.surfaces.node(key).expect("indexed child must remain retained");
            if let (SurfaceKey::Root(child), Some(state)) = (key, child_node.root())
                && state.mode == RootMode::Child
                && state.visible
                && let Some(target) = self.input_root_tree_at(child, point)
            {
                return Some(target);
            }
        }

        node.surface.contains(point).then_some(SurfaceKey::Root(root))
    }

    /// Returns the front eligible surface containing one pointer point.
    pub(super) fn input_surface_at(&self, point: Vec2i) -> Option<SurfaceKey> {
        if let Some(modal) = self.surfaces.active_modal_root() {
            // The active modal and its popup path remain the sole eligible input group. Popup
            // surfaces occupy the transient tier above the modal root itself.
            if self.active_popup_owner() == Some(modal)
                && let Some(target) = self.input_popup_at(point)
            {
                return Some(target);
            }
            return self.input_root_tree_at(modal, point);
        }

        let active_owner = self.active_popup_owner();
        let active_mode = active_owner.and_then(|owner| self.surfaces.stacking_mode(owner));
        for layer in (MIN_LAYER..=MAX_LAYER).rev() {
            // A fixed band's popup path remains above every ordinary family in that same band but
            // below all higher fixed bands, preserving the established transient-tier policy.
            if active_mode == Some(RootMode::Normal { layer })
                && let Some(target) = self.input_popup_at(point)
            {
                return Some(target);
            }
            for node in self.surfaces.nodes.iter().rev() {
                let (SurfaceKey::Root(root), Some(state)) = (node.key, node.root()) else {
                    continue;
                };
                if state.mode == (RootMode::Normal { layer })
                    && self.surfaces.root_is_effectively_visible(root)
                    && let Some(target) = self.input_root_tree_at(root, point)
                {
                    return Some(target);
                }
            }
        }
        None
    }

    /// Returns the front visible surface in the current modal group.
    pub(super) fn front_input_surface(&self) -> Option<SurfaceKey> {
        let modal = self.surfaces.active_modal_root();
        self.surfaces
            .visible_order
            .iter()
            .rev()
            .copied()
            .find(|key| self.surface_is_eligible(*key, modal) && self.surface_accepts_input(*key))
    }

    /// Returns the eligible surface that currently owns pointer capture.
    pub(super) fn captured_input_surface(&self) -> Option<SurfaceKey> {
        let modal = self.surfaces.active_modal_root();
        self.surfaces.visible_order.iter().rev().copied().find(|key| {
            self.surface_is_eligible(*key, modal) && self.surface_accepts_input(*key)
                && self.surfaces.node(*key).is_some_and(|node| !node.pointer_gesture_buttons().is_empty())
        })
    }

    /// Returns the sole surface receiving keyboard and text input.
    pub(super) fn keyboard_input_surface(&self) -> Option<SurfaceKey> {
        let modal = self.surfaces.active_modal_root();
        self.active_surface
            .filter(|surface| self.surface_can_receive_input(*surface))
            .or_else(|| self.captured_input_surface())
            .or_else(|| modal.map(SurfaceKey::Root).filter(|surface| self.surface_accepts_input(*surface)))
            .or_else(|| self.front_input_surface())
    }

    /// Returns the surface eligible for widget keyboard routing, excluding active command menus.
    pub(super) fn effective_widget_surface(&self) -> Option<SurfaceKey> {
        if self.active_menu_root().is_some() {
            None
        } else {
            self.keyboard_input_surface()
        }
    }

    /// Single funnel for all keyboard focus transitions. Records `pending_focus_lost` whenever
    /// an already-committed widget loses focus, and updates the surface's passive restore hint.
    pub(super) fn set_focus(&mut self, next: Option<FocusTarget>) -> bool {
        if self.focused == next {
            return false;
        }
        if let Some(committed) = self.committed_focus.take() {
            self.pending_focus_lost = Some(committed);
        }
        if let Some(target) = next
            && let Some(node) = self.surfaces.node_mut(target.surface)
        {
            node.restore_focus = Some(target.node);
        }
        self.focused = next;
        self.tooltips.clear_keyboard();
        true
    }

    /// Clears keyboard focus if it currently belongs to `surface`.
    pub(super) fn clear_surface_focus(&mut self, surface: SurfaceKey) {
        if self.focused.is_some_and(|target| target.surface == surface) {
            self.set_focus(None);
        }
    }

    /// Revokes focus that belongs to an ineligible surface without consulting any widget tree.
    pub(super) fn clear_focus_outside_active_surface(&mut self) {
        if self.focused.is_some_and(|target| Some(target.surface) != self.effective_widget_surface()) {
            self.set_focus(None);
        }
    }

    /// Validates the current focus and restore hint against the authoritative eligible tree.
    /// Failed checkout leaves surviving hints intact so the owning operation can retry restoration.
    pub(super) fn validate_focus(&mut self) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.clear_focus_outside_active_surface();
        let validation = self.prepare_focus_validation()?;
        self.apply_focus_validation(validation);
        Ok(())
    }

    /// Resolves focus without releasing any retained provider capabilities.
    fn prepare_focus_validation(&self) -> Result<FocusValidation, neocogi_com_sdk::NcStatus> {
        let Some(surface) = self.effective_widget_surface() else {
            return Ok(FocusValidation { target: None, forget: None });
        };
        let node = self.surfaces.node(surface).expect("eligible surface remains retained");
        let current = self.focused.filter(|target| target.surface == surface);
        if let Some(target) = current && node.surface.body.is_focusable(target.node)? {
            return Ok(FocusValidation { target: Some(target), forget: None });
        }
        let restore_candidate = node.restore_focus;
        let restored = match restore_candidate {
            Some(id) if current.is_none_or(|target| target.node != id) && node.surface.body.is_focusable(id)? => {
                Some(FocusTarget { surface, node: id })
            }
            _ => None,
        };
        Ok(FocusValidation { target: restored, forget: (restore_candidate.is_some() && restored.is_none()).then_some(surface) })
    }

    /// Applies the checked selection after settling any geometry it used.
    fn apply_focus_validation(&mut self, decision: FocusValidation) {
        if let Some(surface) = decision.forget
            && let Some(node) = self.surfaces.node_mut(surface)
        {
            node.restore_focus = None;
        }
        self.set_focus(decision.target);
    }

    /// Resolves native text input from committed editable focus, excluding active menu commands.
    pub(crate) fn text_input_area(&self) -> Result<Option<Recti>, neocogi_com_sdk::NcStatus> {
        let Some(target) = self.ui_commit.and(self.focused) else { return Ok(None) };
        if self.effective_widget_surface() != Some(target.surface) {
            return Ok(None);
        }
        let Some(surface) = self.surfaces.surface(target.surface) else { return Ok(None) };
        match &surface.body {
            SurfaceBody::Widgets { root, runtime, .. } => runtime.text_input_area(root, target.node),
            SurfaceBody::Menu(_) => Ok(None),
        }
    }

    /// Delegates scope commands only when no outer menu or modal owns the focused surface.
    pub(super) fn delegates_keyboard(&self) -> Result<bool, neocogi_com_sdk::NcStatus> {
        let Some(target) = self.focused else {
            return Ok(false);
        };
        if self.effective_widget_surface() != Some(target.surface) {
            return Ok(false);
        }
        let Some(surface) = self.surfaces.surface(target.surface) else {
            return Ok(false);
        };
        match &surface.body {
            SurfaceBody::Widgets { root, runtime, .. } => runtime.delegates_keyboard(root, target.node),
            SurfaceBody::Menu(_) => Ok(false),
        }
    }

    /// Returns the popup options installed for new definitions.
    pub(super) const fn default_popup_options() -> WindowOption {
        WindowOption::FRAME
            .union(WindowOption::AUTO_SIZE)
            .union(WindowOption::NO_RESIZE)
            .union(WindowOption::NO_TITLE)
    }
}
