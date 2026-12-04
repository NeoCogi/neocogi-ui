//! Shared construction authority, independent of any root forest or runtime transaction.
use super::HostState;
use neocogi_ui::abi::core::*;
use neocogi_com_sdk::{ComPtr, IUnknown, NcStatus, NC_E_INVALID_ARG};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use super::{SharedAssets, paint_service::PaintService};
use super::{
    child_store::ChildStore,
    mounted_node::{ComNode, NodeLayoutKind},
    layout_service::LayoutService,
};

/// Runtime-bound services shared by root attachment and owned child collections.
/// Nothing in this allocation retains a runtime, root tree or application handler.
pub(crate) struct NodeFactory {
    /// True while a structural edit or synchronous child destruction excludes public tree access.
    pub(crate) topology_busy: Cell<bool>,
    /// Weak authentication map for the read-only views issued by this exact host.
    pub(crate) children: RefCell<super::child_store::ChildRegistry>,
    /// Common phase, lifetime and first-error authority.
    pub(crate) state: Rc<HostState>,
    /// Canonical host identity used to reject objects from another UI instance.
    pub(crate) host: ComPtr<IWidgetHostAbi>,
    /// One current imported asset value observed by built-in state and layout services.
    pub(crate) resources: SharedAssets,
    /// Borrowed measurement service supplied to independent leaf implementations.
    pub(crate) metrics: ComPtr<ITextMetricsAbi>,
    /// Reusable scope-checked owned painter service.
    pub(crate) painter: PaintService,
    /// One owned nested layout service, with no pointer to the root forest.
    pub(crate) layout: LayoutService,
}

impl NodeFactory {
    /// Validates every fallible capability query before claiming the sole attachment.
    pub(crate) fn mount_node(
        self: &Rc<Self>,
        edit: &TopologyEdit<'_>,
        mount: neocogi_com_sdk::ComBox<IWidgetAbi>,
        parent: Option<&Rc<ChildStore>>,
    ) -> Result<crate::runtime::Node, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)> {
        debug_assert!(std::ptr::eq(edit.busy, &self.topology_busy));
        let prepared = (|| {
            let mut widget = mount.as_com_ref();
            let owner: ComPtr<IUnknown> = widget.host()?.query()?;
            if owner.as_raw().object != self.host.query::<IUnknown>()?.as_raw().object {
                return Err(UI_E_OWNER);
            }
            // Only NOINTERFACE means an absent capability. ABI mismatches and other
            // query failures must remain errors, never select a different layout path.
            // Mount already owns the allocation. Each successful capability
            // lookup retains only its final observer; absent capabilities need
            // no temporary weak token or matching release.
            let leaf = mount.query_weak::<ILeafLayoutAbi>();
            let branch = mount.query_weak::<IContainerLayoutAbi>();
            let layout = match (leaf, branch) {
                (Ok(leaf), Err(neocogi_com_sdk::NC_E_NOINTERFACE)) => NodeLayoutKind::Leaf(leaf),
                (Err(neocogi_com_sdk::NC_E_NOINTERFACE), Ok(policy)) => {
                    let view = policy.children()?;
                    let identity = view.query::<IUnknown>()?.as_raw().object as usize;
                    let children = self
                        .children
                        .try_borrow()
                        .map_err(|_| UI_E_BUSY)?
                        .get(&identity)
                        .and_then(std::rc::Weak::upgrade)
                        .ok_or(UI_E_OWNER)?;
                    children.validate_attachment(parent)?;
                    NodeLayoutKind::Branch { policy, _view: view, children }
                }
                (Ok(_), Ok(_)) => return Err(NC_E_INVALID_ARG),
                (Err(error), _) if error != neocogi_com_sdk::NC_E_NOINTERFACE => return Err(error),
                (_, Err(error)) | (Err(error), Ok(_)) => return Err(error),
            };
            // Specialized window content has one legal parent boundary. Reject nesting before
            // mount so ownership and the original unmounted candidate remain recoverable.
            if parent.is_some() {
                match mount.query_weak::<IWindowContentLayoutAbi>() {
                    Ok(_) => return Err(UI_E_POLICY),
                    Err(neocogi_com_sdk::NC_E_NOINTERFACE) => {}
                    Err(status) => return Err(status),
                }
            }
            let dispatcher = match mount.query_weak::<IWidgetDispatcherAbi>() {
                Ok(dispatcher) => Some(dispatcher),
                Err(neocogi_com_sdk::NC_E_NOINTERFACE) => None,
                Err(status) => return Err(status),
            };
            // Attachment forbids new node creation; callbacks may still destroy unrelated unmounted nodes.
            self.state
                .dispatcher_count
                .get()
                .checked_add(usize::from(dispatcher.is_some()))
                .ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
            let properties = widget.properties()?;
            properties.validate()?;
            super::mounted_node::local_frame(properties.frame)?;
            // All capability and topology checks precede the widget's sole attachment claim.
            widget.mount()?;
            if let NodeLayoutKind::Branch { children, .. } = &layout {
                // The host-wide attachment guard prevents another edit between the
                // capability/cycle validation and this one-way collection claim.
                children.claimed.set(true);
            }
            Ok((layout, properties, dispatcher))
        })();
        let (layout, properties, dispatcher) = match prepared {
            Ok(prepared) => prepared,
            Err(status) => return Err((status, mount)),
        };
        // No fallible operation follows the mount-once claim.
        // Read after mount callbacks so their legitimate drops are not overwritten.
        self.state.dispatcher_count.set(
            self.state
                .dispatcher_count
                .get()
                .checked_add(usize::from(dispatcher.is_some()))
                .expect("attachment prevented count increases"),
        );
        self.state.dispatch_order_changed.set(true);
        self.state.changes_pending.set(true);
        Ok(crate::runtime::Node::com_widget(ComNode {
            widget: mount,
            dispatcher,
            dirty: Cell::new(false),
            layout,
            properties,
            services: self.clone(),
        }))
    }

    /// Preflights issued collections even before a container is mounted. The
    /// weak registry suffices to detect a child transaction without calling a
    /// widget or lending runtime ownership across the shutdown boundary.
    pub(crate) fn ensure_child_transactions_idle(&self) -> Result<(), NcStatus> {
        let registered = self.children.try_borrow().map_err(|_| UI_E_BUSY)?;
        for children in registered.values().filter_map(std::rc::Weak::upgrade) {
            children.ensure_transaction_idle()?;
        }
        Ok(())
    }

    /// Rejects public work that could observe an incomplete native tree edit.
    pub(crate) fn check_tree_idle(&self) -> Result<(), NcStatus> {
        if self.topology_busy.get() { Err(UI_E_BUSY) } else { Ok(()) }
    }

    /// Admits one owner-facing edit before checkout or any foreign callback.
    pub(crate) fn begin_topology_edit(&self) -> Result<TopologyEdit<'_>, NcStatus> {
        self.check_tree_idle()?;
        Ok(self.begin_topology_drop())
    }

    /// Fences synchronous owner destruction, including nested child-editor drops.
    pub(super) fn begin_topology_drop(&self) -> TopologyEdit<'_> {
        TopologyEdit {
            busy: &self.topology_busy,
            previous: self.topology_busy.replace(true),
        }
    }
}

/// Restores the enclosing topology phase after the caller returns child storage and finishes Drop.
pub(crate) struct TopologyEdit<'a> {
    /// Host-wide admission observed by all tree entry points.
    busy: &'a Cell<bool>,
    /// An infallible descendant drop can run within an already-admitted edit.
    previous: bool,
}

impl Drop for TopologyEdit<'_> {
    fn drop(&mut self) {
        self.busy.set(self.previous);
    }
}
