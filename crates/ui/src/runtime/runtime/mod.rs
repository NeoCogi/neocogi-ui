//! Dynamically linked runtime ownership over the authoritative retained traversal.

use crate::runtime::boundary::{local_rect, text};
use crate::runtime::ui_node::{HostState, Observation, WidgetHost};
use neocogi_ui::abi::core::*;
use neocogi_com_sdk::{ComPtr, ComRef, IUnknown, NcCopyFromBufferOffset, NcStatus, NC_E_INVALID_ARG, NC_E_INVALID_TAG, com_object};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use crate::runtime::ui_node::paint_service::{Metrics, PaintService};
use crate::runtime::{Dimensioni, UiInputEvent, runtime_context::RuntimeContext};
pub(crate) mod choices;
mod dispatch_widgets;
mod menus;
use dispatch_widgets::DispatchWidgets;
mod windows;
use windows::NativeSurface;

/// Imports immutable resources and creates a private GFX compositor before publishing a UI.
///
/// The factory can be shared across runtimes, but each successful call must return a fresh
/// compositor initialized from `source`. Keeping that mutable capability inside the runtime
/// prevents another UI or caller from replacing its resources or interfering with a frame.
/// The UI depends only on the GFX contract in shared, monolithic, and WebAssembly deployments.
pub fn create_runtime_from_assets(
    source: ComRef<'_, IAssetBundleAbi>,
    gfx: ComRef<'_, neocogi_ui_contracts::gfx::abi::GfxPluginFactoryAbi>,
) -> Result<ComPtr<UiRuntimeAbi>, NcStatus> {
    let runtime = create_runtime_value(source, gfx)?;
    Ok(Runtime::from_value(runtime).query().expect("runtime interface"))
}

/// Prepares the actual runtime value before publishing any COM projection.
fn create_runtime_value(
    source: ComRef<'_, IAssetBundleAbi>,
    gfx: ComRef<'_, neocogi_ui_contracts::gfx::abi::GfxPluginFactoryAbi>,
) -> Result<Runtime, NcStatus> {
    // Reject invalid UI metadata before asking GFX to allocate any mutable frame state.
    let assets = crate::runtime::assets::ImportedAssets::read(source, None)?;
    // GFX imports the same immutable source during construction. Do not reinstall it into
    // a caller-provided compositor: that object could already belong to another runtime.
    // A factory error drops the local import without publishing a partially initialized UI.
    let compositor = gfx.create_compositor(source)?;
    let runtime = Runtime {
        storage: create_storage(assets, compositor),
    };
    Ok(runtime)
}

/// Moves the runtime's private compositor into shared UI storage without exposing its capability.
/// GFX owns graphics execution; only this runtime selects its resource revisions and frames.
pub(crate) fn create_storage(
    assets: crate::runtime::assets::ImportedAssets,
    compositor: ComPtr<neocogi_ui_contracts::gfx::abi::GfxCompositorAbi>,
) -> Rc<RuntimeStorage> {
    let bundle = assets.bundle().clone();
    let state = Rc::new(HostState::default());
    state.changes_pending.set(true);
    let host: ComPtr<IWidgetHostAbi> = WidgetHost::from_value(WidgetHost { state: state.clone() }).query().expect("host interface");
    let resources = Rc::new(RefCell::new(Rc::new(assets)));
    let metrics = Metrics::from_value(Metrics { resources: resources.clone() })
        .query()
        .expect("metrics interface");
    let factory = Rc::new(crate::runtime::ui_node::node_factory::NodeFactory {
        layout: crate::runtime::ui_node::layout_service::LayoutService::new(resources.clone(), state.clone()),
        topology_busy: Cell::new(false),
        state: state.clone(),
        host,
        metrics,
        resources: resources.clone(),
        painter: PaintService::new(resources.clone()),
        children: RefCell::default(),
    });
    *state.factory.borrow_mut() = Rc::downgrade(&factory);
    let construction: ComPtr<IConstructionHostAbi> = ConstructionHost::from_value(ConstructionHost { host: factory.host.clone() })
        .query()
        .expect("construction host declares its callable contract");
    Rc::new(RuntimeStorage {
        context: RefCell::new(Some(crate::runtime::runtime_context::RuntimeContext::new(compositor, bundle))),
        mounts: RefCell::new(Vec::new()),
        factory,
        construction,
        dimensions: Cell::new(Size::default()),
        pending: Cell::new(true),
        updating: Cell::new(false),
        menus: RefCell::new(Vec::new()),
        dispatch_widgets: RefCell::new(DispatchWidgets::default()),
    })
}

#[com_object(interfaces(IConstructionHost))]
/// Runtime-owned construction projection containing no concrete node implementation.
struct ConstructionHost {
    /// Canonical non-owning widget authority returned to independently deployed node providers.
    host: ComPtr<IWidgetHostAbi>,
}

impl IConstructionHost for ConstructionHost {
    /// Returns the exact host identity used by root attachment and child collection validation.
    fn host(&self) -> Result<ComPtr<IWidgetHostAbi>, NcStatus> {
        self.host.check_open()?;
        Ok(self.host.clone())
    }
}

#[com_object(interfaces(UiRuntime, IModalWindows))]
/// One identity owns retained traversal, core construction authority and window-management policy.
pub struct Runtime {
    /// Window handles use Weak references so retaining them cannot form a tree cycle.
    pub(crate) storage: Rc<RuntimeStorage>,
}

/// All authoritative runtime state is private to the UI plugin.
pub(crate) struct RuntimeStorage {
    /// Idle engine slot; transactions take ownership so no RefCell borrow spans a COM call.
    /// Terminal shutdown consumes the context and leaves this slot permanently empty;
    /// public entry points check the runtime's closed state before requesting it.
    context: RefCell<Option<RuntimeContext>>,
    /// Surface capabilities authenticate parents; the forest alone owns widget nodes.
    mounts: RefCell<Vec<SurfaceMount>>,
    /// Shared construction services retain no root forest or owning runtime.
    factory: Rc<crate::runtime::ui_node::node_factory::NodeFactory>,
    /// Core-only construction endpoint queried by independent node provider plugins.
    construction: ComPtr<IConstructionHostAbi>,
    /// Last successfully synchronized drawable dimensions.
    dimensions: Cell<Size>,
    /// Structural/setter changes require update before rendering.
    pending: Cell<bool>,
    /// Spans the full input transaction while individual phases return the context for callback mutations.
    updating: Cell<bool>,
    /// Weak declaration authentication retains no unused menu tree or application state.
    menus: RefCell<Vec<(usize, std::rc::Weak<menus::Declaration>)>>,
    /// Reusable weak dispatch storage, checked out while an update executes.
    /// The shared runtime needs interior mutability only for checkout/return;
    /// scheduling uses a local collection and &mut access, without a callback-spanning borrow.
    dispatch_widgets: RefCell<DispatchWidgets>,
}

/// Temporary association between an actual COM widget and an existing retained root.
struct SurfaceMount {
    /// Native identity remains in the manager; this record carries no duplicate parent edges.
    surface: NativeSurface,
    /// Manager-owned COM surface identity authenticates parent capabilities without exposing IDs.
    identity: ComPtr<IUnknown>,
}

impl RuntimeStorage {
    /// Rebuilds this update's delivery order after topology changes, reusing scratch capacity.
    fn refresh_dispatch_widgets(&self, widgets: &mut DispatchWidgets) -> Result<(), NcStatus> {
        let mut context = self.context()?;
        if context.window_manager.take_dispatch_order_changed() {
            self.factory.state.dispatch_order_changed.set(true);
        }
        if self.factory.state.dispatcher_count.get() == 0 {
            widgets.clear();
            self.factory.state.dispatch_order_changed.set(false);
            return Ok(());
        }
        if self.factory.state.dispatch_order_changed.get() {
            widgets.rebuild(&context.window_manager)?;
            self.factory.state.dispatch_order_changed.set(false);
        }
        Ok(())
    }

    /// Rejects all operations after logical closure.
    fn open(&self) -> Result<(), NcStatus> {
        if self.factory.state.closed.get() { Err(UI_E_CLOSED) } else { Ok(()) }
    }
    /// Takes exclusive engine ownership while allowing foreign calls to reenter safely.
    fn context(&self) -> Result<ContextTransaction<'_>, NcStatus> {
        self.factory.check_tree_idle()?;
        let value = self.context.try_borrow_mut().map_err(|_| UI_E_BUSY)?.take().ok_or(UI_E_BUSY)?;
        Ok(ContextTransaction { slot: &self.context, value: Some(value) })
    }

    /// Removes surface projections whose authoritative forest entries were destroyed.
    fn prune_mounts(&self, manager: &crate::runtime::window_manager::WindowManager) {
        self.mounts.borrow_mut().retain(|mount| mount.surface.is_alive(manager));
    }

    /// Retires expired managed modals only when traversal and callback borrows have returned.
    fn retire_expired_modals(&self, context: &mut RuntimeContext) -> Result<bool, NcStatus> {
        let manager = &mut context.window_manager;
        let mut abandoned = manager.abandoned_dialogs();
        if abandoned.is_empty() {
            return Ok(false);
        }
        // Retirements have their own observable lifecycle. Settle any earlier failure
        // before starting another edit, so teardown cannot replace its status.
        self.phase_result()?;
        let settled = (|| {
            while !abandoned.is_empty() {
                for dialog in abandoned {
                    // Destruction also retires owned popups and restores ordinary input scope.
                    // If a subtree is busy its weak binding remains in the forest for retry.
                    let destroyed = manager.destroy_window(&dialog);
                    if matches!(destroyed, Ok(()) | Err(crate::runtime::window_manager::SurfaceMutationError::Notification(_))) {
                        self.pending.set(true);
                    }
                    let phase = self.phase_result();
                    destroyed.map_err(windows::status).and(phase)?;
                }
                // A destructor can release another controller, while the checked-out context
                // prevents attaching more dialogs. Reach quiescence before routing another input.
                abandoned = manager.abandoned_dialogs();
            }
            Ok(true)
        })();
        self.prune_mounts(manager);
        settled
    }

    /// Drains setter changes throughout the forest, including hidden subtrees.
    fn collect_changes(&self, context: &mut RuntimeContext) -> Result<(), NcStatus> {
        if !self.factory.state.changes_pending.replace(false) {
            return Ok(());
        }
        self.prune_mounts(&context.window_manager);
        let _phase = Observation::begin(&self.factory.state);
        self.factory.state.error.set(None);
        match context.window_manager.collect_widget_changes() {
            Ok(true) => self.pending.set(true),
            Ok(false) => {}
            Err(error) => {
                self.factory.state.changes_pending.set(true);
                self.pending.set(true);
                return Err(error);
            }
        }
        if let Some(error) = self.factory.state.error.take() {
            self.factory.state.changes_pending.set(true);
            self.pending.set(true);
            return Err(error);
        }
        Ok(())
    }
}

impl Drop for RuntimeStorage {
    /// Final release silently drops the context even without explicit application shutdown.
    /// An earlier close already consumed that owner; no lifecycle posting or second teardown runs.
    fn drop(&mut self) {
        self.factory.state.closed.set(true);
        // Runtime release must occur outside its widgets' active calls. Dropping
        // the forest synchronously destroys root owners and their complete trees.
        drop(self.context.get_mut().take());
        self.dispatch_widgets.get_mut().clear();
        // Weak snapshots and requested window identities own no widget values.
    }
}

impl IInputSink for Runtime {
    /// Validates before enqueueing and owns the copied text after this synchronous call.
    fn input(&self, event: UiInput, text: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
        let storage = &self.storage;
        storage.open()?;
        let mut context = storage.context()?;
        crate::runtime::ui_node::input_contract::enqueue(&mut context.window_manager, event, text)?;
        storage.pending.set(true);
        Ok(())
    }
}

impl IChoiceMenus for Runtime {
    /// Creates a reusable core-owned choice popup without constructing a concrete header widget.
    fn create_choice_menu(
        &self,
        parent: ComRef<'_, IWindowAbi>,
        menu_text: NcCopyFromBufferOffset<'_, u8>,
        entries: NcCopyFromBufferOffset<'_, ChoiceMenuEntry>,
        selection: ChoiceSelection,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::abi::core::EventBinding>,
    ) -> Result<ComPtr<IChoiceMenuAbi>, NcStatus> {
        choices::create_choice_menu(&self.storage, parent, menu_text, entries, selection, events)
    }
}

impl UiRuntime for Runtime {
    /// Publish private compositor authority and client recording only after both candidates are owned.
    fn set_render_host_result(
        &mut self,
        host: ComRef<'_, IRenderHostAbi>,
        surface: ComRef<'_, IRenderSurfaceAbi>,
    ) -> Result<ComPtr<IRenderOutcomeAbi>, NcStatus> {
        let result = (|| -> Result<(), RenderError> {
            self.storage.open()?;
            let mut context = self.storage.context()?;
            self.storage.factory.painter.can_install_broker()?;
            let broker = host.recording_broker()?;
            context.bind_render_host(host, surface)?;
            self.storage.factory.painter.install_broker(broker);
            Ok(())
        })();
        Ok(operation_result(result))
    }

    /// Publishes a platform service only through the runtime's exclusive mutation boundary.
    fn set_clipboard(&mut self, clipboard: ComRef<'_, neocogi_ui::abi::core::ITextClipboardAbi>) -> Result<(), NcStatus> {
        self.storage.factory.host.check_mutation()?;
        self.storage.factory.check_tree_idle()?;
        let clipboard = Rc::new(clipboard.try_add_ref()?);
        let _context = self.storage.context()?;
        let previous = self.storage.factory.state.clipboard.replace(Some(clipboard));
        // Foreign destruction cannot run while a shared service slot is borrowed.
        drop(previous);
        Ok(())
    }

    /// Returns the cached core authority used to authenticate independently bound node factories.
    fn construction_host(&self) -> Result<ComPtr<IConstructionHostAbi>, NcStatus> {
        self.storage.open()?;
        Ok(self.storage.construction.clone())
    }
    /// Exposes an owned immutable revision without borrowing mutable tree state.
    fn assets(&self) -> Result<ComPtr<IAssetBundleAbi>, NcStatus> {
        self.storage.open()?;
        let revision = self.storage.factory.resources.borrow().clone();
        revision.source().try_add_ref()
    }
    /// Uses exclusive runtime access to prepare CPU state and the GPU upload before publication.
    fn install_assets_result(&mut self, source: ComRef<'_, IAssetBundleAbi>) -> Result<ComPtr<IRenderOutcomeAbi>, NcStatus> {
        let result = (|| -> Result<(), RenderError> {
            let storage = &self.storage;
            storage.factory.host.check_mutation()?;
            // Dispatch returns the context specifically to permit application edits. The active
            // observation phase and exclusive context slot still reject layout/paint/upload reentry.
            let mut context = storage.context()?;
            let _phase = Observation::begin(&storage.factory.state);
            let previous = storage.factory.resources.borrow().clone();
            if previous.source().as_raw().object == source.as_raw().object {
                return Ok(()); // No metadata or GPU resource changed; preserve committed geometry.
            }
            let basis = previous.catalog();
            drop(previous);
            // Keep only an owned immutable catalog basis across provider callbacks.
            let next = Rc::new(crate::runtime::assets::ImportedAssets::read(source, Some(&basis))?);
            let bundle = next.bundle().clone();
            context.install_compositor_assets(next.source())?;
            // Both local projections are prepared and publish without foreign calls. Provider
            // destruction can reenter after the complete revision and update requirement are visible.
            context.window_manager.set_skin_bundle(bundle);
            let retired = storage.factory.resources.replace(next);
            storage.pending.set(true);
            drop(retired);
            Ok(())
        })();
        Ok(operation_result(result))
    }
    /// Exposes only committed geometry; pending setters or input hide stale IME placement.
    fn text_input_area(&self) -> Result<TextInputArea, NcStatus> {
        self.storage.open()?;
        let mut context = self.storage.context()?;
        self.storage.collect_changes(&mut context)?;
        let area = if self.storage.pending.get() { None } else { context.text_input_area() };
        Ok(match area {
            Some(area) => TextInputArea::Area(Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: area.height,
            }),
            None => TextInputArea::None,
        })
    }

    /// Polling and eventful updates execute the same concrete phase sequence.
    fn update(&self, size: Size) -> Result<(), NcStatus> {
        self.update_cycle(size, None)
    }
    /// Lends the dispatcher only after returning owned UI context storage to its idle slot.
    fn update_with_events(&self, size: Size, dispatcher: ComRef<'_, IApplicationDispatcherAbi>) -> Result<(), NcStatus> {
        self.update_cycle(size, Some(dispatcher))
    }
    /// Keeps the renderer reference and stream authority within one synchronous submission.
    fn render_result(&self, size: Size, renderer: ComRef<'_, IRendererAbi>) -> Result<ComPtr<IRenderOutcomeAbi>, NcStatus> {
        let result = (|| -> Result<(), RenderError> {
            let storage = &self.storage;
            storage.open()?;
            if storage.updating.get() {
                return Err(UI_E_BUSY.into());
            }
            let mut context = storage.context()?;
            storage.collect_changes(&mut context)?;
            if storage.pending.get() || storage.dimensions.get() != size {
                return Err(UI_E_UPDATE_REQUIRED.into());
            }
            // The complete submission is observational, including calls into the native renderer.
            let _phase = Observation::begin(&storage.factory.state);
            storage.factory.state.error.set(None);
            context.maintain_render_host()?;
            let gpu_frame = storage.factory.painter.begin_frame()?;
            let painted = context.paint(size);
            let boundary_error = storage.factory.state.error.take();
            if let Err(error) = painted.and_then(|()| boundary_error.map_or(Ok(()), Err)) {
                // A foreign widget can fail after recording commands. Discard those owned commands
                // before entering GFX so a failed observational phase cannot publish a partial frame.
                context.discard_paint();
                return Err(error.into());
            }
            if let Err(error) = gpu_frame.finish() {
                context.discard_paint();
                return Err(error.into());
            }
            // Only a successful paint phase crosses the GFX boundary. Its outcome retains
            // the exact lowering/native failure, independently of later renderer operations.
            context.submit(size, 0xff302820, renderer)
        })();
        Ok(operation_result(result))
    }
    /// Ends this UI context without publishing individual surface lifecycle events.
    /// Busy preflight preserves the live context. Once accepted, ordinary Drop releases
    /// its complete forest and private resources; already queued application facts remain owned
    /// by the application. Repeated shutdown succeeds without running destruction again.
    fn close(&self) -> Result<(), NcStatus> {
        let storage = &self.storage;
        if storage.factory.state.closed.get() {
            return Ok(());
        }
        let context = storage.context()?;
        context.window_manager.ensure_widgets_idle()?;
        storage.factory.ensure_child_transactions_idle()?;
        // All fallible validation precedes the terminal commit. Mark services closed before
        // foreign destructors can reenter, then consume the context instead of replaying
        // ordinary window/popup removal (which would post lifecycle notifications).
        storage.factory.state.closed.set(true);
        let clipboard = storage.factory.state.clipboard.take();
        drop(context.into_inner());
        storage.mounts.borrow_mut().clear();
        storage.menus.borrow_mut().clear();
        storage.dispatch_widgets.borrow_mut().clear();
        storage.factory.state.error.set(None);
        drop(clipboard);
        Ok(())
    }
}

/// Owns one synchronous transaction instead of lending runtime storage across COM.
struct ContextTransaction<'a> {
    /// Empty while calls are active; reentry sees BUSY instead of a borrow panic.
    slot: &'a RefCell<Option<RuntimeContext>>,
    /// Owned engine restored on ordinary return or error unwinding. Explicit terminal
    /// extraction leaves None, so the consumed context cannot be restored accidentally.
    value: Option<RuntimeContext>,
}

impl ContextTransaction<'_> {
    /// Transfers the context out and leaves its storage slot empty when this guard drops.
    /// Shutdown calls this only after idle preflight and publishing the terminal runtime state.
    /// Every ordinary operation instead lets Drop restore the still-owned context.
    fn into_inner(mut self) -> RuntimeContext {
        self.value.take().expect("live transaction owns its context")
    }
}

impl core::ops::Deref for ContextTransaction<'_> {
    type Target = RuntimeContext;
    /// Borrows the engine owned by this transaction, never its empty storage slot.
    fn deref(&self) -> &Self::Target {
        self.value.as_ref().expect("live transaction owns its context")
    }
}

impl core::ops::DerefMut for ContextTransaction<'_> {
    /// Allows local algorithms to mutate the owned engine without a RefCell guard.
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.value.as_mut().expect("live transaction owns its context")
    }
}

impl Drop for ContextTransaction<'_> {
    /// Reentry never receives the slot, so it is empty and unborrowed here.
    /// Terminal extraction leaves no engine to restore.
    fn drop(&mut self) {
        *self.slot.borrow_mut() = self.value.take();
    }
}

/// Owns the entire input-cycle exclusion without owning or borrowing the context during application callbacks.
struct UpdateGuard<'a>(
    /// Reset on success, plugin failure, callback failure or explicit runtime closure.
    &'a Cell<bool>,
);
impl Drop for UpdateGuard<'_> {
    /// A recoverable failure never leaves future runtime updates permanently blocked.
    fn drop(&mut self) {
        self.0.set(false);
    }
}
impl Runtime {
    /// Executes owned phases so callback edits use ordinary COM window/topology APIs with no borrowed runtime wrapper.
    fn update_cycle(&self, size: Size, dispatcher: Option<ComRef<'_, IApplicationDispatcherAbi>>) -> Result<(), NcStatus> {
        let storage = &self.storage;
        storage.open()?;
        if size.width <= 0 || size.height <= 0 {
            return Err(NC_E_INVALID_ARG);
        }
        neocogi_ui::geometry::integer(size.width)?;
        neocogi_ui::geometry::integer(size.height)?;
        // Reject incomplete structural edits before consuming update scratch or input.
        // Preflight the context itself as well: paint and other engine calls can
        // reenter update without setting its recursion flag.
        drop(storage.context()?);
        if storage.updating.replace(true) {
            return Err(UI_E_BUSY);
        }
        let _guard = UpdateGuard(&storage.updating);
        let mut widgets = storage.dispatch_widgets.take();
        let result = self.run_update_cycle(size, dispatcher, &mut widgets);
        // Restore scratch capacity on success and every returned failure. No `?`
        // can bypass this cleanup after checkout, and no cache borrow spans a callback.
        widgets.clear();
        storage.dispatch_widgets.replace(widgets);
        storage.factory.state.dispatch_order_changed.set(true);
        result
    }

    /// Performs one guarded update; the outer operation releases weak dispatch snapshots.
    fn run_update_cycle(&self, size: Size, dispatcher: Option<ComRef<'_, IApplicationDispatcherAbi>>, widgets: &mut DispatchWidgets) -> Result<(), NcStatus> {
        let storage = &self.storage;
        let dimensions = Dimensioni::new(size.width, size.height);
        {
            let mut context = storage.context()?;
            storage.factory.state.error.set(None);
            // A rejected call during paint/another context transaction must not
            // invalidate the caller's already committed frame.
            storage.pending.set(true);
            storage.retire_expired_modals(&mut context)?;
            storage.collect_changes(&mut context)?;
            context.window_manager.begin_update_cycle(dimensions)?;
            storage.phase_result()?;
            // Deliver any pending FocusLost/CaptureLost teardown (from a prior failed Cancel
            // or from COM setters between updates) before application dispatch or queued input.
            let flushed = context.window_manager.flush_revoked_targets()?;
            if flushed {
                storage.phase_result()?;
            }
        }
        // All retained traversal ownership is back in storage before entering the
        // application. A handler can remove/create windows or edit ordinary topology.
        let mut remaining = EVENT_DISPATCH_LIMIT;
        self.dispatch_boundary(dispatcher, dimensions, &mut remaining, widgets)?;
        // The recovery pass above belongs to the interrupted cancellation. The new cycle
        // still needs its ordinary update after dispatch may have mounted or changed widgets.
        let mut first = true;
        loop {
            if remaining == 0 {
                return Err(UI_E_EVENT_LIMIT);
            }
            let input = storage.context()?.window_manager.next_input_event();
            // The event owns its text while context is back in storage. A bookkeeping
            // callback never overlaps a traversal borrow, and queued event owners can
            // preserve these markers when a later handler aborts the update.
            let attempted = (|| -> Result<bool, NcStatus> {
                let begin = if let (Some(input), Some(mut owner)) = (&input, dispatcher) {
                    let (event, _) = crate::runtime::ui_node::input_contract::event(Some(input));
                    owner.input_boundary(InputBoundary::Begin { event })
                } else {
                    Ok(())
                };
                let cancelling = matches!(input, Some(UiInputEvent::Cancel));
                let updated = {
                    let mut context = storage
                        .open()
                        .and_then(|()| storage.context())
                        .map_err(|status| begin.err().unwrap_or(status))?;
                    // Begin can make a managed modal expire after dispatch already settled.
                    let ready = begin.and_then(|()| storage.layout_after_modal_retirement(&mut context, dimensions).map(|_| ()));
                    let cancelled = if cancelling {
                        // Dequeue cleared the held input. The retained scope must also end
                        // even if Begin or pre-route modal retirement has already failed.
                        context.window_manager.cancel_input_scope().and(storage.phase_result())
                    } else {
                        Ok(())
                    };
                    ready.and(cancelled).inspect_err(|_| {
                        if let Some(event) = input.as_ref() {
                            context.window_manager.abandon_pointer_press(event);
                        }
                    })?;
                    let updated = context.window_manager.update_cycle_step(input.as_ref(), first)?;
                    storage.phase_result()?;
                    updated
                };
                if updated {
                    self.dispatch_boundary(dispatcher, dimensions, &mut remaining, widgets)?;
                }
                // An input scope invokes foreign callbacks even if it posts no messages.
                // Charge it so bookkeeping cannot keep an eventful update alive indefinitely.
                if input.is_some() && dispatcher.is_some() {
                    spend_dispatch_budget(&mut remaining)?;
                }
                Ok(updated)
            })();
            let ended = match (&input, dispatcher) {
                (Some(_), Some(mut owner)) => owner.input_boundary(InputBoundary::End),
                _ => Ok(()),
            };
            // Always attempt End; an earlier failure remains the authoritative cause.
            let updated = attempted?;
            ended?;
            storage.open()?;
            storage.phase_result()?;
            if updated {
                let retired_after_end = {
                    let mut context = storage.context()?;
                    storage.layout_after_modal_retirement(&mut context, dimensions)?
                };
                if retired_after_end {
                    self.dispatch_boundary(dispatcher, dimensions, &mut remaining, widgets)?;
                }
            }
            first = false;
            if !updated {
                break;
            }
        }
        let final_work = {
            let mut context = storage.context()?;
            if context.window_manager.tooltip_needs_update() {
                // Read the selected foreign provider under the same phase rules as other observations.
                let _observation = crate::runtime::ui_node::Observation::begin(&storage.factory.state);
                context.window_manager.commit_tooltip();
                storage.phase_result()?;
            }
            // A final input End or tooltip provider may release the controller before frame commit.
            let retired = storage.layout_after_modal_retirement(&mut context, dimensions)?;
            let flushed = context.window_manager.flush_revoked_targets()?;
            if flushed {
                storage.phase_result()?;
            }
            retired || flushed
        };
        if final_work {
            self.dispatch_boundary(dispatcher, dimensions, &mut remaining, widgets)?;
        }
        storage.context()?.window_manager.finish_update_cycle(dimensions);
        storage.dimensions.set(size);
        storage.pending.set(false);
        Ok(())
    }

    /// Settles descendants and layout before consuming one application message.
    /// Every topology change invalidates the snapshot before another widget can be dispatched.
    fn dispatch_boundary(
        &self,
        dispatcher: Option<ComRef<'_, IApplicationDispatcherAbi>>,
        dimensions: Dimensioni,
        remaining: &mut u32,
        widgets: &mut DispatchWidgets,
    ) -> Result<(), NcStatus> {
        loop {
            // Exhaustion stops before another dequeue. Reaching the exact ceiling also
            // returns LIMIT: proving quiescence would require inspecting foreign queues.
            if *remaining == 0 {
                return Err(UI_E_EVENT_LIMIT);
            }
            self.storage.layout_boundary(dimensions)?;
            let flushed = {
                let mut context = self.storage.context()?;
                let flushed = context.window_manager.flush_revoked_targets()?;
                if flushed {
                    self.storage.phase_result()?;
                }
                flushed
            };
            if flushed {
                // Re-run layout before choice-menu reconciliation or widget dispatchers so any
                // geometry change from FocusLost/CaptureLost (e.g. a committed numeric edit) is settled.
                spend_dispatch_budget(remaining)?;
                continue;
            }
            let reconciled = {
                let mut context = self.storage.context()?;
                let reconciled = context.sync_choice_menus()?;
                if reconciled {
                    self.storage.phase_result()?;
                }
                reconciled
            };
            if reconciled {
                // Re-run layout and lifecycle flush so any popup-induced FocusLost/CaptureLost
                // settles before building or visiting widget dispatchers.
                spend_dispatch_budget(remaining)?;
                continue;
            }
            self.storage.refresh_dispatch_widgets(widgets)?;
            let mut progressed = false;
            for mut widget in widgets.iter() {
                // Selection checks the actual receiver's liveness. Every error
                // from its behavior propagates, including errors from dependencies.
                let origin = neocogi_ui::abi::core::EventOrigin::Widget(widget.clone().into_unknown());
                let handled = self.storage.factory.state.event_origins.with_origin(origin, || widget.dispatch_next())??;
                self.storage.open()?;
                let mut context = self.storage.context()?;
                let retired = self.storage.retire_expired_modals(&mut context)?;
                if context.window_manager.take_dispatch_order_changed() {
                    self.storage.factory.state.dispatch_order_changed.set(true);
                }
                if handled
                    || retired
                    || self.storage.factory.state.changes_pending.get()
                    || self.storage.factory.state.dispatch_order_changed.get()
                    || context.window_manager.has_pending_revoked_targets()
                {
                    progressed = true;
                    // Topology-changing or lifecycle-revoking callbacks must also count when they
                    // report no message, so later dispatchers never run before layout/focus-loss settles.
                    spend_dispatch_budget(remaining)?;
                    // Reconsider descendants after every delivered message.
                    // No later cached widget may run against outdated topology.
                    break;
                }
                self.storage.open()?;
            }
            self.storage.phase_result()?;
            if progressed {
                continue;
            }
            // One app message may create child work. Settle it before the next
            // application visit; callbacks never retain a traversal borrow.
            let delivered = match dispatcher {
                Some(mut dispatcher) => dispatcher.dispatch_next(),
                None => Ok(ApplicationDispatch::Idle),
            };
            let delivered = delivered?;
            self.storage.open()?;
            self.storage.phase_result()?;
            match delivered {
                ApplicationDispatch::MessageHandled | ApplicationDispatch::PendingChangesApplied => spend_dispatch_budget(remaining)?,
                ApplicationDispatch::Idle => {
                    // An empty-inbox callback may publish deferred geometry or revoke focus/capture.
                    // Reconcile and flush it before routing later input or committing the frame.
                    let mut context = self.storage.context()?;
                    let retired = self.storage.retire_expired_modals(&mut context)?;
                    let surface_changed = context.window_manager.take_dispatch_order_changed();
                    if surface_changed {
                        self.storage.factory.state.dispatch_order_changed.set(true);
                    }
                    if retired
                        || surface_changed
                        || self.storage.factory.state.changes_pending.get()
                        || self.storage.factory.state.dispatch_order_changed.get()
                        || context.window_manager.has_pending_revoked_targets()
                    {
                        spend_dispatch_budget(remaining)?;
                    } else {
                        return Ok(());
                    }
                }
                // Raw enum constructors admit unknown values; match the generated ABI's
                // invalid-tag rejection rather than authorizing continued input.
                _ => return Err(NC_E_INVALID_TAG),
            }
        }
    }
}

/// Charges one completed unit of work without dequeuing or probing the next one.
/// The ceiling is conservative: even an exactly exhausted, now-empty update must retry.
fn spend_dispatch_budget(remaining: &mut u32) -> Result<(), NcStatus> {
    *remaining -= 1;
    match *remaining {
        0 => Err(UI_E_EVENT_LIMIT),
        _ => Ok(()),
    }
}
impl RuntimeStorage {
    /// Returns the first component failure before any subsequent collection can clear the phase latch.
    fn phase_result(&self) -> Result<(), NcStatus> {
        self.factory.state.error.take().map_or(Ok(()), Err)
    }

    /// Collects callback edits and publishes layout before any subsequent input can be routed.
    fn layout_boundary(&self, dimensions: Dimensioni) -> Result<(), NcStatus> {
        self.open()?;
        let mut context = self.context()?;
        self.retire_expired_modals(&mut context)?;
        self.layout_context(&mut context, dimensions)
    }

    /// Rebuilds geometry if an input bookkeeping callback expired a modal outside ordinary dispatch.
    fn layout_after_modal_retirement(&self, context: &mut RuntimeContext, dimensions: Dimensioni) -> Result<bool, NcStatus> {
        let mut retired = false;
        while self.retire_expired_modals(context)? {
            retired = true;
            self.layout_context(context, dimensions)?;
        }
        Ok(retired)
    }

    /// Collects pending geometry with the same checked-out context that will use its layout.
    fn layout_context(&self, context: &mut RuntimeContext, dimensions: Dimensioni) -> Result<(), NcStatus> {
        self.collect_changes(context)?;
        context.window_manager.layout_update_cycle(dimensions)?;
        self.phase_result()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;

/// Native owner support for algorithm tests that deliberately bypass retained traversal.
/// This feature is never enabled by a production widget or exposed over COM.
#[cfg(feature = "test-support")]
pub mod testing {
    use super::*;

    /// Runtime-side authority retained only by a direct algorithm test dispatcher.
    pub struct OriginDriver {
        /// Same host state used by the real COM posting method, with no duplicate stack.
        state: Rc<HostState>,
    }
    impl OriginDriver {
        /// Enters the synchronous owner boundary omitted by a direct algorithm call.
        pub fn with_origin<R>(&self, origin: neocogi_ui::abi::core::EventOrigin, call: impl FnOnce() -> R) -> Result<R, NcStatus> {
            self.state.event_origins.with_origin(origin, call)
        }
    }
    /// Creates the production runtime and its native test dispatcher authority together.
    pub fn create_runtime(
        source: ComRef<'_, IAssetBundleAbi>,
        gfx: ComRef<'_, neocogi_ui_contracts::gfx::abi::GfxPluginFactoryAbi>,
    ) -> Result<(ComPtr<UiRuntimeAbi>, OriginDriver), NcStatus> {
        let runtime = create_runtime_value(source, gfx)?;
        let driver = OriginDriver {
            state: runtime.storage.factory.state.clone(),
        };
        Ok((Runtime::from_value(runtime).query()?, driver))
    }
}
