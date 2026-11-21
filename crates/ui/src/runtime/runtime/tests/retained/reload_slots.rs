//! Real owner retirement and reentry across the sealed reload topology boundary.
use super::*;
use neocogi_com_sdk::{ComRef, NC_E_DROPPED, NC_E_INVALID_ARG, NC_E_NOINTERFACE, NcCopyFromBufferOffset, WeakComPtr};
use neocogi_ui::document::*;
use neocogi_ui_contracts::com::widget::WidgetState;
use std::cell::Cell;

/// Typical host-selected limits shared by the reload fixtures.
const GRID_LIMITS: GridLimits = GridLimits { max_columns: 64, max_rows: 256 };

/// The parent mounts only the common widget, with the editor owned inside that widget.
fn create_slot(ui: &Ui, custom: CustomWidgetRegistry) -> (ReloadSlot, ComPtr<IWindowAbi>, LinearWidget) {
    let owner = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let parent = owner.handle();
    let window = window(ui, "slot ownership", Rect { x: 0, y: 0, width: 240, height: 180 }, owner);
    let mut ids = ReloadIds::new();
    let slot = ReloadSlot::new_with_custom(&crate::test_formats(), &mut ids, ui.clone(), window.clone(), custom, GRID_LIMITS).unwrap();
    (slot, window, parent)
}

/// Every public projection denies the writer, including the runtime-owned read view.
#[test]
fn mounted_slot_retires_its_generation_on_parent_removal_or_window_close() {
    for close_window in [false, true] {
        let fixture = Headless::standard();
        let (mut slot, window, mut parent) = create_slot(&fixture.ui, CustomWidgetRegistry::new());
        let owner = slot.take_widget().unwrap();
        let layout = owner.as_interface().query_weak::<IContainerLayoutAbi>().unwrap();
        assert_eq!(owner.as_interface().query_weak::<LinearAbi>().unwrap_err(), NC_E_NOINTERFACE);
        assert_eq!(owner.as_interface().query_weak::<IContainerAbi>().unwrap_err(), NC_E_NOINTERFACE);
        assert_eq!(slot.widget().as_interface().query::<IChildrenEditorAbi>().unwrap_err(), NC_E_NOINTERFACE);
        let view = layout.children().unwrap();
        assert_eq!(view.query::<IChildrenEditorAbi>().unwrap_err(), NC_E_NOINTERFACE);
        assert_eq!(view.child_count().unwrap(), 0);
        parent.insert(0, owner, LinearEdge::new(LayoutTrack::Flex { weight: 1.0 })).unwrap();

        let document = Document::new("retired form");
        let generation = slot
            .reload(&document, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(()))
            .unwrap()
            .generation;
        assert_eq!(view.child_count().unwrap(), 1);
        assert!(slot.accepts(generation));
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send((generation, "background save")).unwrap()).join().unwrap();
        let button = slot.component().unwrap().widget::<ButtonAbi>("save").unwrap();
        let queued = DocumentEvent {
            generation,
            message: neocogi_ui::events::EventMessage {
                origin: neocogi_ui::events::EventOrigin::Widget(button.as_interface().clone().into_unknown()),
                event: neocogi_ui::events::activated().unwrap(),
            },
        };
        assert!(queued.event_for(&slot, "save").unwrap().is_some());
        let saved = slot.component().unwrap().save(&crate::runtime::test_support::host_runtime()).unwrap();

        if close_window {
            window.close().unwrap();
        } else {
            parent.remove(0).unwrap();
        }
        assert!(!slot.widget().as_interface().is_alive());
        assert!(!button.as_interface().is_alive());
        assert_eq!(view.child_count(), Err(UI_E_CLOSED));
        let (token, payload) = receive.recv().unwrap();
        assert_eq!(payload, "background save");
        assert!(!slot.accepts(token));
        assert!(queued.event_for(&slot, "save").unwrap().is_none());
        assert_eq!(slot.component().unwrap().save(&crate::runtime::test_support::host_runtime()).unwrap(), saved);
    }
}

/// Closing a runtime also rejects current work from a still allocated detached form.
#[test]
fn runtime_shutdown_retires_the_generation_of_a_detached_slot() {
    let fixture = Headless::standard();
    let (mut slot, _window, _parent) = create_slot(&fixture.ui, CustomWidgetRegistry::new());
    let document = Document::new("detached form");
    let generation = slot
        .reload(&document, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(()))
        .unwrap()
        .generation;
    let root = slot.component().unwrap().root().unwrap();
    assert!(slot.accepts(generation));
    fixture.ui.close().unwrap();
    assert!(root.as_interface().is_alive());
    assert!(slot.widget().as_interface().is_alive());
    assert!(!slot.accepts(generation));
    assert!(slot.component().unwrap().save(&crate::runtime::test_support::host_runtime()).is_ok());
}

/// Authored metadata changes reach the same component without disturbing its lifetime.
#[test]
fn slot_metadata_keeps_its_root_and_generation() {
    let fixture = Headless::standard();
    let (mut slot, _window, _parent) = create_slot(&fixture.ui, CustomWidgetRegistry::new());
    let mut document = Document::new("first name");
    assert_eq!(slot.replace_metadata(&document), Err(neocogi_com_sdk::NC_E_NOT_FOUND));
    let generation = slot.reload(&document, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(())).unwrap().generation;
    let root = slot.component().unwrap().root().unwrap();
    document.name = "new name".into();
    slot.replace_metadata(&document).unwrap();
    let current = slot.component().unwrap();
    assert!(slot.accepts(generation));
    let root_now = current.root().unwrap();
    assert_eq!(root.as_interface().as_raw().object, root_now.as_interface().as_raw().object);
    let saved = current.save(&crate::runtime::test_support::host_runtime()).unwrap();
    assert_eq!(Document::from_binary(&crate::test_formats(), &saved).unwrap().name, "new name");
}

#[neocogi_com_sdk::com_object(interfaces(ITexture))]
/// An unused caller resource records ordinary runtime shutdown when its last reference retires.
struct RetiredTexture {
    /// Access to the UI without retaining its context.
    runtime: neocogi_com_sdk::WeakComPtr<UiRuntimeAbi>,
    /// Records whether destruction happened before publication.
    shutdown: Rc<Cell<Option<Result<(), NcStatus>>>>,
}

impl neocogi_platform_contracts::render::abi::IRenderDriverBound for RetiredTexture {
    fn driver_identity(&self) -> Result<ComPtr<neocogi_platform_contracts::render::abi::IRenderDriverIdentityAbi>, NcStatus> {
        Err(NC_E_NOINTERFACE)
    }
}

impl ITexture for RetiredTexture {
    fn size(&self) -> Result<Size, NcStatus> {
        Ok(Size { width: 1, height: 1 })
    }
}

impl Drop for RetiredTexture {
    fn drop(&mut self) {
        self.shutdown.set(Some(self.runtime.upgrade().and_then(|runtime| runtime.ok_or(UI_E_CLOSED)?.close())));
    }
}

/// Releasing unused attempt resources may close the UI before the replacement can commit.
#[test]
fn unused_resource_retires_before_reload_publication() {
    let core = super::super::runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(core.clone()).unwrap();
    let (mut slot, _window, _parent) = create_slot(&ui, CustomWidgetRegistry::new());
    let original = Document::new("previous publication");
    let generation = slot.reload(&original, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(())).unwrap().generation;
    assert!(slot.accepts(generation));
    let saved = slot.component().unwrap().save(&crate::runtime::test_support::host_runtime()).unwrap();

    let shutdown = Rc::new(Cell::new(None));
    let runtime = core.downgrade().unwrap();
    let texture = RetiredTexture::from_value(RetiredTexture { runtime, shutdown: shutdown.clone() }).query().unwrap();
    let mut resources = Resources::new();
    resources.insert_image("unused", texture).unwrap();
    let candidate = Document::new("new candidate");
    assert!(slot.reload(&candidate, resources, |_| Ok(EventBindings::new()), |_, _| Ok(())).is_err());
    assert_eq!(shutdown.get(), Some(Ok(())));
    assert_eq!(slot.component().unwrap().save(&crate::runtime::test_support::host_runtime()).unwrap(), saved);
    assert!(!slot.accepts(generation));
}

/// A candidate or retired owner calls the real UI from separate COM phases.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Callback {
    /// The runtime is trying to attach the unpublished candidate.
    Mount,
    /// The outer transaction is destroying the previous sole owner.
    Drop,
}

/// Shared observations cross generated COM and Rust destructor calls on the UI thread.
type CloseAttempts = Rc<RefCell<Vec<(Callback, Result<(), NcStatus>)>>>;

/// Close authority for the mounted and detached scenarios.
#[derive(Clone)]
enum CloseTarget {
    /// Attempts ordinary ancestor teardown during mount and retirement.
    Window(ComPtr<IWindowAbi>),
    /// Attempts whole-runtime shutdown during detached retirement.
    Runtime(WeakComPtr<UiRuntimeAbi>),
}

#[neocogi_com_sdk::com_object(interfaces(IWidget, ILeafLayout), ownership = exclusive)]
/// A foreign-shaped constructor probe with no separate tree owner.
struct ReentrantLeaf {
    /// Normal mount and flag rules remain authoritative.
    state: WidgetState,
    /// Callable teardown authority retains no widget tree.
    close: CloseTarget,
    /// Close results are inspected after the owning operation returns.
    attempts: CloseAttempts,
    /// Selects whether the mount intentionally rejects.
    reject_mount: bool,
    /// Records retirement only for the original mounted leaf.
    close_on_drop: bool,
}

impl IWidget for ReentrantLeaf {
    fn host(&self) -> Result<ComPtr<IWidgetHostAbi>, NcStatus> {
        self.state.host().try_add_ref()
    }
    fn mount(&mut self) -> Result<(), NcStatus> {
        if let CloseTarget::Window(window) = &self.close {
            let result = window.close();
            self.attempts.borrow_mut().push((Callback::Mount, result));
        }
        if self.reject_mount {
            return Err(NC_E_INVALID_ARG);
        }
        self.state.mount()
    }
    fn properties(&self) -> Result<WidgetProperties, NcStatus> {
        Ok(WidgetProperties {
            options: self.state.requested_flags()?,
            keyboard: 0,
            frame: WidgetFrame::Generic,
        })
    }
    fn requested_flags(&self) -> Result<WidgetOptions, NcStatus> {
        self.state.requested_flags()
    }
    fn replace_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.replace_flags(flags)
    }
    fn set_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.set_flags(flags)
    }
    fn clear_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.clear_flags(flags)
    }
    fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: NcCopyFromBufferOffset<'_, u8>) -> Result<GeometryChange, NcStatus> {
        Ok(GeometryChange::NoChange)
    }
    fn take_change(&mut self) -> Result<GeometryChange, NcStatus> {
        self.state.take_change()
    }
    fn paint(&mut self, _: PaintScope, _: WidgetPaint, _: ComRef<'_, IPainterAbi>) -> Result<(), NcStatus> {
        Ok(())
    }
}
impl ILeafLayout for ReentrantLeaf {
    fn measure(&mut self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size { width: 15, height: 10 })
    }
}
impl Drop for ReentrantLeaf {
    fn drop(&mut self) {
        if self.close_on_drop {
            let result = match &self.close {
                CloseTarget::Window(window) => window.close(),
                CloseTarget::Runtime(runtime) => runtime.upgrade().and_then(|owner| owner.ok_or(NC_E_DROPPED)?.close()),
            };
            self.attempts.borrow_mut().push((Callback::Drop, result));
        }
    }
}

/// Registered local provider supplies the same generated widget contract as a COM plugin.
struct ReentrantFactory {
    /// Teardown authority used during selected widget callbacks.
    close: CloseTarget,
    /// Mount and destructor results available to the owning test.
    attempts: CloseAttempts,
}
impl CustomWidgetFactory for ReentrantFactory {
    fn manifest(&self) -> Result<design::DesignWidgetManifest, String> {
        design::DesignWidgetManifest::from_source(
            "test.reentrant",
            vec![],
            &EventSourceMetadata {
                interface: &IWidgetAbi::IDL_INTERFACE,
                events: &[],
            },
        )
    }
    fn create(&self, ui: &Ui, settings: &[u8], _: Option<ComPtr<neocogi_ui::events::IEventReceiverAbi>>) -> Result<OwnedWidget<IWidgetAbi>, NcStatus> {
        let phase: u8 = design::decode_settings(&crate::test_formats(), settings).map_err(|_| NC_E_INVALID_ARG)?;
        let widget = ReentrantLeaf::into_box(ReentrantLeaf {
            state: WidgetState::new(ui.widgets().host()?, WidgetOptions::NONE),
            close: self.close.clone(),
            attempts: self.attempts.clone(),
            reject_mount: phase == 1,
            close_on_drop: phase == 0,
        });
        Ok(OwnedWidget::from_interface(widget.query().map_err(|(status, _)| status)?))
    }
}

/// Replacement returns the original child on rejection and holds the slot COM
/// gate across foreign mount and old-child Drop on success.
#[test]
fn replacement_holds_the_slot_gate_until_the_old_owner_is_destroyed() {
    let fixture = Headless::standard();
    let ui = &fixture.ui;
    let root = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let mut parent = root.handle();
    let window = window(ui, "reentry", Rect { x: 0, y: 0, width: 240, height: 180 }, root);
    let attempts = CloseAttempts::default();
    let mut registry = CustomWidgetRegistry::new();
    registry
        .register(Rc::new(ReentrantFactory {
            close: CloseTarget::Window(window.clone()),
            attempts: attempts.clone(),
        }))
        .unwrap();
    let formats = crate::test_formats();
    let mut ids = ReloadIds::new();
    let mut slot = ReloadSlot::new_with_custom(&formats, &mut ids, ui.clone(), window.clone(), registry, GRID_LIMITS).unwrap();
    parent.insert(0, slot.take_widget().unwrap(), LinearEdge::new(LayoutTrack::Content)).unwrap();
    let view = slot.widget().as_interface().query::<IContainerLayoutAbi>().unwrap().children().unwrap();
    let mut document = Document::new("reentrant widget");
    document.outputs.clear();

    let update = |document: &mut Document, phase: u8| {
        let settings = design::encode_settings(&formats, &phase).unwrap();
        document.root = Node::new("root", WidgetSpec::Custom { kind: "test.reentrant".into(), settings });
    };
    update(&mut document, 0);
    let old = slot
        .reload(&document, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(()))
        .unwrap()
        .generation;
    let previous = view.child(0).unwrap();
    let mut rejected = None;
    update(&mut document, 1);
    assert!(
        slot.reload(
            &document,
            Resources::new(),
            |_| Ok(EventBindings::new()),
            |component, token| {
                rejected = Some((component.root()?, token));
                Ok(())
            }
        )
        .is_err()
    );
    let (rejected, rejected_token) = rejected.unwrap();
    assert!(!rejected.as_interface().is_alive());
    assert!(!slot.accepts(rejected_token));
    assert!(slot.accepts(old));
    assert_eq!(view.child_count().unwrap(), 1);
    assert!(previous.same_object(&view.child(0).unwrap()));

    update(&mut document, 2);
    let new = slot
        .reload(&document, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(()))
        .unwrap()
        .generation;
    assert!(slot.accepts(new));
    assert!(!slot.accepts(old));
    assert!(!previous.is_alive());
    assert_eq!(view.child_count().unwrap(), 1);
    assert_eq!(
        *attempts.borrow(),
        [
            (Callback::Mount, Err(UI_E_BUSY)),
            (Callback::Mount, Err(UI_E_BUSY)),
            (Callback::Mount, Err(UI_E_BUSY)),
            (Callback::Drop, Err(UI_E_BUSY)),
        ],
    );
    window.close().unwrap();
}

/// An old child cannot shut down its runtime while a detached reload owns the collection.
#[test]
fn detached_replacement_finishes_before_runtime_shutdown_can_commit() {
    let core = super::super::runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(core.clone()).unwrap();
    let attempts = CloseAttempts::default();
    let mut registry = CustomWidgetRegistry::new();
    registry
        .register(Rc::new(ReentrantFactory {
            close: CloseTarget::Runtime(core.downgrade().unwrap()),
            attempts: attempts.clone(),
        }))
        .unwrap();
    let (mut slot, _window, _parent) = create_slot(&ui, registry);
    let formats = crate::test_formats();
    let mut document = Document::new("detached replacement");
    document.outputs.clear();

    let replace = |slot: &mut ReloadSlot, document: &mut Document, phase: u8| {
        let settings = design::encode_settings(&formats, &phase).unwrap();
        document.root = Node::new("root", WidgetSpec::Custom { kind: "test.reentrant".into(), settings });
        slot.reload(document, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(()))
            .unwrap()
            .generation
    };
    let old = replace(&mut slot, &mut document, 0);
    let root = slot.component().unwrap().root().unwrap();
    assert!(slot.accepts(old));

    let new = replace(&mut slot, &mut document, 2);
    assert_eq!(*attempts.borrow(), [(Callback::Drop, Err(UI_E_BUSY))]);
    assert!(!root.as_interface().is_alive());
    assert!(!slot.accepts(old));
    assert!(slot.accepts(new), "the successful publication still belongs to a live runtime");
    ui.close().unwrap();
    assert!(!slot.accepts(new));
}

/// A child's preferred width responds to the exact height selected by its container.
struct ResponsiveLeaf {
    /// Paint observes the final allocation and clipping at the COM boundary.
    paint: Rc<RefCell<Option<WidgetPaint>>>,
}
impl LeafContent for ResponsiveLeaf {
    fn measure(&self, bounds: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size {
            width: if bounds.height.kind == LimitKind::Finite {
                bounds.height.extent.saturating_add(20)
            } else {
                50
            },
            height: 17,
        })
    }

    fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
        Ok(GeometryChange::NoChange)
    }

    fn paint(&mut self, state: WidgetPaint, _: &mut Painter<'_>) -> Result<(), NcStatus> {
        *self.paint.borrow_mut() = Some(state);
        Ok(())
    }
}

impl CustomWidgetFactory for ResponsiveLeaf {
    fn manifest(&self) -> Result<design::DesignWidgetManifest, String> {
        design::DesignWidgetManifest::from_source(
            "test.responsive",
            vec![],
            &EventSourceMetadata {
                interface: &IWidgetAbi::IDL_INTERFACE,
                events: &[],
            },
        )
    }

    fn create(&self, ui: &Ui, _: &[u8], _: Option<ComPtr<neocogi_ui::events::IEventReceiverAbi>>) -> Result<OwnedWidget<IWidgetAbi>, NcStatus> {
        ui.widgets().leaf(Self { paint: self.paint.clone() }, WidgetOptions::NONE)
    }
}

/// Compare the slot with a one-child vertical Linear in empty, intrinsic and narrow allocations.
#[test]
fn slot_preserves_single_flex_child_measurement_and_placement() {
    let mut fixture = Headless::standard();
    let ui = fixture.ui.clone();
    let old_layout = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let mut baseline = old_layout.handle();
    let old_window = window(&ui, "baseline", Rect { x: 10, y: 10, width: 80, height: 60 }, old_layout);
    let baseline_paint = Rc::new(RefCell::new(None));
    let slot_paint = Rc::new(RefCell::new(None));
    let mut registry = CustomWidgetRegistry::new();
    registry.register(Rc::new(ResponsiveLeaf { paint: slot_paint.clone() })).unwrap();
    let mut ids = ReloadIds::new();
    let mut slot = ReloadSlot::new_with_custom(&crate::test_formats(), &mut ids, ui.clone(), old_window.clone(), registry, GRID_LIMITS).unwrap();
    let slot_window = window(&ui, "sealed slot", Rect { x: 200, y: 10, width: 80, height: 60 }, slot.take_widget().unwrap());

    for window in [&old_window, &slot_window] {
        window.set_options(PLAIN | WindowOptions::AUTO_SIZE).unwrap();
    }
    let window_size = |window: &ComPtr<IWindowAbi>| {
        let rect = window.snapshot().unwrap().rect;
        (rect.width, rect.height)
    };
    fixture.frame(VIEW).unwrap();
    assert_eq!(window_size(&slot_window), window_size(&old_window));

    let original = ui
        .widgets()
        .leaf(ResponsiveLeaf { paint: baseline_paint.clone() }, WidgetOptions::NONE)
        .unwrap();
    baseline.insert(0, original, LinearEdge::new(LayoutTrack::Flex { weight: 1.0 })).unwrap();
    let mut document = Document::new("responsive");
    document.outputs.clear();
    document.root = Node::new(
        "root",
        WidgetSpec::Custom {
            kind: "test.responsive".into(),
            settings: vec![],
        },
    );
    slot.reload(&document, Resources::new(), |_| Ok(EventBindings::new()), |_, _| Ok(())).unwrap();
    fixture.frame(VIEW).unwrap();
    assert_eq!(window_size(&slot_window), (37, 17));
    assert_eq!(window_size(&slot_window), window_size(&old_window));

    // The child prefers more width than this allocation. Both containers clip it alike.
    for (window, x) in [(&old_window, 10), (&slot_window, 200)] {
        window.set_options(PLAIN).unwrap();
        window.set_rect(Rect { x, y: 10, width: 12, height: 8 }).unwrap();
    }
    fixture.frame(VIEW).unwrap();
    let baseline_paint = baseline_paint.borrow().expect("baseline child painted");
    let slot_paint = slot_paint.borrow().expect("slot child painted");
    assert_eq!(slot_paint.rect, baseline_paint.rect);
    assert_eq!(slot_paint.clip, baseline_paint.clip);
    assert_eq!((slot_paint.rect.width, slot_paint.rect.height), (12, 8));
}
