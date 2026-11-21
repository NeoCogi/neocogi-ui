//! Single-slot publication keeps failed candidates from replacing a live UI.
use crate::document::{Component, Document, Resources, runtime::Services, slot_root::SlotRoot};
use neocogi_com_sdk::{ComPtr, NcStatus, WeakLocalBox};
use neocogi_ui::*;

/// Application-owned slot-ID allocator for one message-dispatch domain.
/// Every slot whose generations can meet in a queue must use this same allocator,
/// including slots in different UI runtimes and replacements for destroyed slots.
/// Keep it across slot recreation; never reset/replace it while older messages can
/// enter that domain. Independent allocators define independent, incomparable domains.
///
/// Exclusive construction needs only &mut self. Concurrent callers must serialize
/// access to this one allocator rather than creating a counter per thread/library.
/// This Rust application helper is not a COM wire value or a process-global registry.
/// It intentionally implements neither Clone nor Copy: allocation history is owned.
#[derive(Debug, Default)]
pub struct ReloadIds {
    /// Last reserved slot ID; zero precedes the first reservation and is never issued.
    /// IDs remain consumed after slot destruction or a later construction failure.
    last_slot: u64,
}
impl ReloadIds {
    /// Starts a new dispatch domain. Do not create a fresh allocator per slot.
    pub const fn new() -> Self {
        Self { last_slot: 0 }
    }

    /// Reserves a non-recycled slot ID before invoking a concrete container factory.
    /// Attempt zero is private counter state; only reload() issues application tokens.
    fn reserve_slot(&mut self) -> Result<Generation, NcStatus> {
        self.last_slot = self.last_slot.checked_add(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        Ok(Generation { slot_id: self.last_slot, attempt: 0 })
    }
}

/// Identifies a construction attempt by (slot ID, slot-local attempt number).
/// Equality is meaningful only within the shared ReloadIds dispatch domain.
/// Tokens are plain copied values: no allocation, widget ownership or reference
/// counting. Keep the complete pair in messages; an attempt number alone is not
/// unique across slots. Generated events additionally check weak widget origins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generation {
    /// Stable reservation from the application's non-recycled slot-ID sequence.
    slot_id: u64,
    /// Nonzero reload attempt; rejected attempts are consumed just like successful ones.
    attempt: u64,
}
impl Generation {
    /// Advances the private per-slot counter before receivers can capture its token.
    /// On exhaustion leave the counter unchanged; never wrap into an earlier attempt.
    fn reserve_next(&mut self) -> Result<Self, NcStatus> {
        self.attempt = self.attempt.checked_add(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        Ok(*self)
    }
}

/// Identity of a fully committed replacement; dropping old ownership has no status.
pub struct Reloaded {
    /// Identity to associate with application messages from the new component.
    pub generation: Generation,
}

/// The accepted recipe remains available after retirement, but only a live
/// root and slot can make its generation current for application work.
struct Published {
    /// The last successfully accepted attempt.
    generation: Generation,
    /// Cached observation avoids asking the component COM object during a liveness check.
    root: Widget<IWidgetAbi>,
    /// Typed node lookups and authored persistence, without mounted tree ownership.
    component: Component,
}

/// Manages a retained container with one privately replaceable child.
pub struct ReloadSlot {
    /// Stable host context shared with the ordinary document loader.
    services: Services,
    /// Checks runtime lifetime even while the unmounted slot still has an owner.
    host: ComPtr<IWidgetHostAbi>,
    /// Application-visible observation carries no topology methods.
    slot: Widget<IWidgetAbi>,
    /// Local typed access uses the same exclusive gate as the mounted COM value.
    slot_control: WeakLocalBox<SlotRoot>,
    /// The helper owns the slot only before transferring it to the application.
    slot_owner: Option<OwnedWidget<IWidgetAbi>>,
    /// Empty until the first successful replacement; retirement does not erase the recipe.
    active: Option<Published>,
    /// Starts at private attempt zero. Rejections consume an attempt without publishing it.
    last_attempt: Generation,
}
impl ReloadSlot {
    /// Creates an empty unmounted slot; each candidate is bound before publication.
    /// Insert take_widget()? into the application's normal layout and drain the
    /// matching receiver after updates, including across component reloads. IDs must
    /// come from the application's shared dispatch-domain allocator, not a fresh local.
    /// Exhausted IDs return NC_E_OUT_OF_RANGE before constructing the slot widget.
    pub fn new(
        formats: &neocogi_ui_contracts::serialization::Formats,
        ids: &mut ReloadIds,
        ui: Ui,
        parent: ComPtr<IWindowAbi>,
        grid_limits: GridLimits,
    ) -> Result<Self, NcStatus> {
        Self::new_with_custom(formats, ids, ui, parent, crate::document::CustomWidgetRegistry::new(), grid_limits)
    }
    /// Creates a reload slot with application-installed custom COM widget factories.
    /// Uses the same shared-ID contract as new(); a reserved ID is never returned
    /// to the allocator, including when subsequent container construction fails.
    pub fn new_with_custom(
        formats: &neocogi_ui_contracts::serialization::Formats,
        ids: &mut ReloadIds,
        ui: Ui,
        parent: ComPtr<IWindowAbi>,
        custom: crate::document::CustomWidgetRegistry,
        grid_limits: GridLimits,
    ) -> Result<Self, NcStatus> {
        let services = Services::new(formats, ui, Some(parent), custom, grid_limits)?;
        let last_attempt = ids.reserve_slot()?;
        let host = services.widget_host()?;
        let local = SlotRoot::into_local_box(SlotRoot::new(host.clone())?);
        let slot_control = local.downgrade();
        let owner = local.into_interface::<IWidgetAbi>().map_err(|(status, _)| status)?;
        let owner = OwnedWidget::from_interface(owner);
        Ok(Self {
            services,
            host,
            slot: owner.handle(),
            slot_control,
            slot_owner: Some(owner),
            active: None,
            last_attempt,
        })
    }
    /// Transfers the slot into the application's owning layout exactly once.
    /// The returned owner can be mounted like any widget; its child edge stays private.
    pub fn take_widget(&mut self) -> Result<OwnedWidget<IWidgetAbi>, NcStatus> {
        self.slot_owner.take().ok_or(neocogi_com_sdk::NC_E_CLOSED)
    }
    /// Observes the stable slot widget and its common options without editing its child edge.
    pub fn widget(&self) -> &Widget<IWidgetAbi> {
        &self.slot
    }
    /// Borrows the last published component for typed lookup or authored saving.
    /// A retired component still supplies its recipe; access to its widgets is weak.
    pub fn component(&self) -> Option<&Component> {
        self.active.as_ref().map(|active| &active.component)
    }
    /// Publishes name and output aliases for the current component without replacing it.
    /// An empty slot returns `NC_E_NOT_FOUND`.
    pub fn replace_metadata(&mut self, document: &Document) -> Result<(), NcStatus> {
        self.active.as_mut().ok_or(neocogi_com_sdk::NC_E_NOT_FOUND)?.component.replace_metadata(document)
    }
    /// Checks the published attempt, runtime and retained widget owners before applying work.
    /// The sender and slot share one ReloadIds domain. Call DocumentEvent::event_for
    /// to authenticate the exact widget origin after admission.
    pub fn accepts(&self, generation: Generation) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.generation == generation
                && self.host.check_open().is_ok()
                && self.slot.as_interface().is_alive()
                && active.root.as_interface().is_alive()
        })
    }
    /// Builds and binds a candidate, then publishes it only if every preparation step succeeds.
    /// Reserve the attempt before preparing receivers; the second callback resolves
    /// fields on the complete candidate. A failed attempt never replaces active state
    /// or returns its number for reuse. Exhaustion fails before either callback runs.
    pub fn reload(
        &mut self,
        document: &Document,
        resources: Resources,
        events: impl FnOnce(Generation) -> Result<crate::document::EventBindings, NcStatus>,
        bind: impl FnOnce(&Component, Generation) -> Result<(), NcStatus>,
    ) -> Result<Reloaded, String> {
        let generation = self.last_attempt.reserve_next().map_err(|error| error.to_string())?;
        let receivers = events(generation).map_err(|error| error.to_string())?;
        let mut candidate = self.services.compile_with_events(document, &resources, receivers)?;
        bind(&candidate, generation).map_err(|error| error.to_string())?;
        let root = candidate.root().map_err(|error| error.to_string())?;
        // Widgets have retained their selected resources. Retire the caller's map
        // before publication because releasing unused COM resources can call the host.
        drop(resources);

        // The runtime consults this allocation's gate before tearing down the
        // slot or an ancestor. Keep it held through foreign mount and old-tree Drop.
        self.slot_control
            .with_mut(|slot| (&mut candidate).with_mount(|child| slot.publish(child)).map_err(|(status, _)| status))
            .and_then(core::convert::identity)
            .map_err(|error| error.to_string())?;
        self.active = Some(Published { generation, root, component: candidate });
        Ok(Reloaded { generation })
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    /// Equal attempt numbers from distinct slots remain different, copied queue values.
    #[test]
    fn copied_tokens_keep_slot_identity_across_threads_and_counter_progress() {
        let mut ids = ReloadIds::new();
        let mut first = ids.reserve_slot().unwrap();
        let mut second = ids.reserve_slot().unwrap();
        let first_attempt = first.reserve_next().unwrap();
        let second_attempt = second.reserve_next().unwrap();
        assert_eq!(first_attempt.attempt, second_attempt.attempt);
        assert_ne!(first_attempt, second_attempt);
        assert_eq!(core::mem::size_of::<Generation>(), 16);

        // Worker results can retain plain tokens without retaining the slot, its
        // counter or any COM allocation. UI mutation itself stays on its owner thread.
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(first_attempt).unwrap()).join().unwrap();
        assert_eq!(receive.recv().unwrap(), first_attempt);
        let next = first.reserve_next().unwrap();
        assert_eq!(next.slot_id, first_attempt.slot_id);
        assert_eq!(next.attempt, 2);
        assert_ne!(next, first_attempt);
        assert_ne!(next, second_attempt);
    }

    /// The final slot ID is usable; all later reservations fail without recycling zero.
    #[test]
    fn slot_id_exhaustion_is_permanent_and_preserves_existing_attempts() {
        let mut ids = ReloadIds { last_slot: u64::MAX - 1 };
        let mut last = ids.reserve_slot().unwrap();
        assert_eq!(last.slot_id, u64::MAX);
        for _ in 0..2 {
            assert_eq!(ids.reserve_slot(), Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
            assert_eq!(ids.last_slot, u64::MAX);
        }
        // Exhausting slot allocation does not prevent a previously created slot reloading.
        assert_eq!(last.reserve_next().unwrap().attempt, 1);
    }

    /// The final attempt is usable; exhaustion cannot make an old generation current again.
    #[test]
    fn attempt_exhaustion_preserves_the_last_reserved_pair() {
        let mut counter = Generation { slot_id: 7, attempt: u64::MAX - 1 };
        let last = counter.reserve_next().unwrap();
        assert_eq!(last, Generation { slot_id: 7, attempt: u64::MAX });
        for _ in 0..2 {
            assert_eq!(counter.reserve_next(), Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
            assert_eq!(counter, last);
        }
    }
}
