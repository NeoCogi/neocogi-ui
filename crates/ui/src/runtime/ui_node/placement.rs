//! Exact outcome of one manager-owned layout segment and its scoped placement providers.

use std::{cell::{Cell, RefCell}, rc::Rc};

/// A layout segment chooses one terminal result for each projection it touched.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Status {
    /// Same-segment geometry may consult candidates. Public readers use committed values.
    Pending,
    /// All geometry checks in this segment succeeded.
    Committed,
    /// The segment ended before its geometry was publishable.
    Aborted,
}

/// A stable observation of the exact segment that computed a candidate.
#[derive(Clone)]
pub(crate) struct PlacementOutcome(Rc<Cell<Status>>);

impl PlacementOutcome {
    /// Returns the settled result. While pending, a provider still exposes its preceding placement.
    pub(crate) fn resolved(&self) -> Option<bool> {
        match self.0.get() {
            Status::Pending => None,
            Status::Committed => Some(true),
            Status::Aborted => Some(false),
        }
    }
}

/// One copied committed value and an optional candidate with independent lifetime.
pub(crate) struct PlacementState<T: Copy> {
    /// Last successfully settled value, or the most recent explicit semantic edit.
    committed: Cell<T>,
    /// No reference into the runtime stack or tree travels with this candidate.
    next: RefCell<Option<(PlacementOutcome, T)>>,
}

impl<T: Copy> PlacementState<T> {
    /// Initializes a placement owner before its first candidate exists.
    pub(crate) fn new(value: T) -> Self {
        Self { committed: Cell::new(value), next: RefCell::new(None) }
    }

    /// Reads the entire last settled value without waiting for any provider.
    pub(crate) fn published(&self) -> T {
        self.publish().0
    }

    /// Reports the exact transition so the owner can settle matching independent requests.
    pub(crate) fn publish(&self) -> (T, bool) {
        let mut next = self.next.borrow_mut();
        let status = next.as_ref().map(|(receipt, _)| receipt.0.get());
        match status {
            Some(Status::Committed) => self.committed.set(next.take().expect("observed candidate").1),
            Some(Status::Aborted) => { next.take(); }
            _ => {}
        }
        (self.committed.get(), status == Some(Status::Committed))
    }

    /// The tree itself is checked out while a candidate is in progress. Its internal geometry
    /// walks see the exact working value, and later walks see the settled value.
    pub(crate) fn working(&self) -> T {
        if let Some((outcome, value)) = self.next.borrow().as_ref() && outcome.0.get() == Status::Pending {
            return *value;
        }
        self.published()
    }

    /// Applies an independent change to both views, such as invalidation of preferred size.
    pub(crate) fn edit(&self, operation: impl Fn(&mut T)) {
        let mut value = self.published();
        operation(&mut value);
        self.committed.set(value);
        if let Some((_, value)) = self.next.borrow_mut().as_mut() {
            operation(value);
        }
    }

    /// Gives an explicit semantic edit immediate authority over this value.
    pub(crate) fn replace(&self, value: T) {
        self.next.borrow_mut().take();
        self.committed.set(value);
    }

    /// Retains a candidate until the owning segment settles. With an external layout host
    /// using only the public interface, the provider settles its own completed invocation.
    pub(crate) fn stage(&self, receipt: Option<&PlacementOutcome>, value: T) {
        if let Some(receipt) = receipt {
            self.published();
            *self.next.borrow_mut() = Some((receipt.clone(), value));
        } else {
            self.replace(value);
        }
    }
}

impl<T: Copy + Default> Default for PlacementState<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

/// One manager's reusable segment slot. Traversals and provider scopes carry this exact owner.
#[derive(Clone, Default)]
pub(crate) struct PlacementBatch(Rc<RefCell<Option<PlacementOutcome>>>);

impl PlacementBatch {
    /// Begins one synchronous manager layout with no outstanding segment.
    pub(crate) fn begin(&self) -> PlacementPass {
        debug_assert!(self.0.borrow().is_none());
        PlacementPass(self.clone())
    }

    /// Allocates a receipt only when the enclosing layout touches candidate geometry.
    pub(crate) fn outcome(&self) -> PlacementOutcome {
        self.0.borrow_mut().get_or_insert_with(|| PlacementOutcome(Rc::new(Cell::new(Status::Pending)))).clone()
    }

    /// Settles the active segment without calling a provider or acquiring a child store.
    fn settle(&self, status: Status) {
        if let Some(outcome) = self.0.borrow_mut().take() {
            outcome.0.set(status);
        }
    }
}

/// Geometry authority for one manager operation. Drop aborts only this manager's uncommitted work.
pub(crate) struct PlacementPass(PlacementBatch);

impl PlacementPass {
    /// Publishes the checked segment before any subsequent independent manager action.
    pub(crate) fn commit_segment(&self) {
        self.0.settle(Status::Committed);
    }
}

impl Drop for PlacementPass {
    fn drop(&mut self) {
        self.0.settle(Status::Aborted);
    }
}

thread_local! {
    /// Active provider calls, searched by native service identity rather than ambient runtime.
    static PROVIDERS: RefCell<Vec<ProviderKey>> = const { RefCell::new(Vec::new()) };
}

/// Receiver authority and its manager's owned settlement slot.
struct ProviderKey {
    /// Borrowed native COM service identity, never dereferenced through this number.
    service: usize,
    /// Exact validated scope for this synchronous call.
    invocation: u64,
    /// Canonical child-view identity of the mounted receiver.
    children: usize,
    /// Exact manager segment that owns any candidate created during this call.
    batch: PlacementBatch,
}

/// Restores native placement authentication when the provider call ends.
pub(super) struct PlacementProvider;

impl PlacementProvider {
    /// Registers only the real mounted receiver's synchronous placement authority.
    pub(super) fn enter(service: usize, invocation: u64, children: usize, batch: &PlacementBatch) -> Result<Self, neocogi_com_sdk::NcStatus> {
        PROVIDERS.with(|providers| {
            let mut providers = providers.borrow_mut();
            providers.try_reserve(1).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
            providers.push(ProviderKey { service, invocation, children, batch: batch.clone() });
            Ok(Self)
        })
    }
}

impl Drop for PlacementProvider {
    fn drop(&mut self) {
        PROVIDERS.with(|providers| {
            providers.borrow_mut().pop().expect("provider exit is in stack order");
        });
    }
}

/// Looks up the authentic receiver's segment. Independent services retain their own contract.
pub(crate) fn provider_outcome(service: usize, invocation: u64, children: usize) -> Result<Option<PlacementOutcome>, neocogi_com_sdk::NcStatus> {
    PROVIDERS.with(|providers| {
        let providers = providers.borrow();
        let Some(key) = providers.iter().rev().find(|key| key.service == service) else {
            return Ok(None);
        };
        if key.invocation != invocation || key.children != children {
            return Err(neocogi_ui::abi::core::UI_E_OWNER);
        }
        Ok(Some(key.batch.outcome()))
    })
}
