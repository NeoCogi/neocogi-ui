//! Exercises chooser lifetime across the generated provider, runtime and widget interfaces.
use super::*;
use neocogi_platform_contracts::render::abi::{IRenderDriverBound, IRenderDriverIdentityAbi, ITextureCreationResultAbi, ITextureFactory, InitialGpuData};

/// Keeps the actual chooser and nested Writer fully within the layout viewport.
const VIEWPORT: Size = Size { width: 900, height: 600 };
/// Ordinary parent geometry used by the chooser for centering.
const WINDOW_RECT: Rect = Rect { x: 10, y: 10, width: 800, height: 550 };

/// Texture creation must remain independent of these lifecycle-only tests.
#[com_object(interfaces(neocogi_platform_contracts::render::abi::ITextureFactory))]
struct UnusedTextureFactory;

impl IRenderDriverBound for UnusedTextureFactory {
    /// The CPU-only fixture never binds a renderer.
    fn driver_identity(&self) -> Result<ComPtr<IRenderDriverIdentityAbi>, NcStatus> {
        Err(neocogi_com_sdk::NC_E_NOINTERFACE)
    }
}

impl ITextureFactory for UnusedTextureFactory {
    /// No call schedules preview or Writer texture work.
    fn create_texture_result(&self, _: Size, _: NcValueRef<'_, InitialGpuData>) -> Result<ComBox<ITextureCreationResultAbi>, NcStatus> {
        panic!("a lifecycle test unexpectedly tried to publish a texture")
    }
}

/// Builds a real editor, leaving the caller in control of its current tree membership.
fn writer(ui: &Ui) -> OwnedWidget<IRichTextAreaAbi> {
    let style = TextStyle {
        font: TextFont::Theme(FontRole::Body),
        foreground: TextForeground::Theme,
        background: TextBackground::None,
        underline: false,
    };
    ui.widgets()
        .rich_text_area("A", &[TextStyleSpan { end_byte: 1, style }], &[], TextWrapping::None, false, None)
        .unwrap()
}

/// Calls the production facade, which invokes the generated provider constructor.
fn chooser(ui: &Ui, owner: &ComPtr<IWindowAbi>, editor: &RichTextAreaWidget) -> Result<ComBox<IFontDialogAbi>, NcStatus> {
    let nodes = crate::nodes::factory().unwrap();
    let textures = UnusedTextureFactory::from_value(UnusedTextureFactory).query::<ITextureFactoryAbi>().unwrap();
    ui.font_dialog(nodes.as_com_ref(), owner.as_com_ref(), editor, textures.as_com_ref())
}

/// Opens one registered fallback without scheduling a font rasterization job.
fn open(ui: &Ui, owner: &ComPtr<IWindowAbi>, editor: &RichTextAreaWidget) -> ComBox<IFontDialogAbi> {
    let mut chooser = chooser(ui, owner, editor).unwrap();
    let bytes = |data: &'static [u8]| NcCopyFromBufferOffset::new(0, data);
    chooser.add_face(bytes(b"Fixture"), bytes(b"Regular"), bytes(&[0]), 0).unwrap();
    chooser.open().unwrap();
    chooser
}

/// One actual owned Linear mounts the editor before the runtime has placed the window.
fn mount_writer(ui: &Ui, writer: OwnedWidget<IRichTextAreaAbi>) -> ComPtr<IWindowAbi> {
    let mut root = column(ui).unwrap();
    root.insert(0, writer, LinearEdge::new(FLEX)).unwrap();
    ui.window("Writer", WINDOW_RECT, root).unwrap()
}

/// Commits layout and gives the owner a remembered editable focus before opening its modal.
fn focus_writer(ui: &Ui, owner: &ComPtr<IWindowAbi>, editor: &RichTextAreaWidget) {
    ui.update(VIEWPORT).unwrap();
    owner.focus_widget(editor.node_interface().unwrap().as_com_ref()).unwrap();
}

/// Takes text from the editor's public immutable snapshot after routing has settled.
fn text(editor: &RichTextAreaWidget) -> String {
    editor.as_interface().snapshot().unwrap().text().unwrap().to_string().unwrap()
}

/// The provider requires one actual ordinary owner's content tree before the first layout pass.
#[test]
fn chooser_accepts_only_an_editor_mounted_in_the_given_owner() {
    let runtime = crate::nodes::test_support::create_runtime(crate::nodes::test_support::test_atlas());
    let ui = crate::nodes::bind_builtin_nodes(runtime).unwrap();
    let wrong = ui
        .window("Another window", WINDOW_RECT, ui.widgets().button_unobserved("ordinary child").unwrap())
        .unwrap();
    let unmounted = writer(&ui);
    let editor = unmounted.handle();
    assert!(matches!(chooser(&ui, &wrong, &editor), Err(UI_E_OWNER)));

    let owner = mount_writer(&ui, unmounted);
    assert!(matches!(chooser(&ui, &wrong, &editor), Err(UI_E_OWNER)));
    assert!(chooser(&ui, &owner, &editor).is_ok());
}

/// Dropping a mounted editor during a session makes settling retire its chooser safely.
#[test]
fn settling_retires_the_modal_after_the_writer_is_removed() {
    let ui = crate::nodes::bind_builtin_nodes(crate::nodes::test_support::create_runtime(crate::nodes::test_support::test_atlas())).unwrap();
    let mut root = column(&ui).unwrap();
    let writer = writer(&ui);
    let editor = writer.handle();
    root.insert(0, writer, LinearEdge::new(FLEX)).unwrap();
    let mut root_handle = root.handle();
    let owner = ui.window("Writer", WINDOW_RECT, root).unwrap();
    let mut chooser = open(&ui, &owner, &editor);
    let modal = chooser.window().unwrap();

    root_handle.as_interface_mut().remove(0).unwrap();
    assert!(!editor.as_interface().is_alive());
    assert_eq!(chooser.settle(), Ok(true));
    assert_eq!(chooser.active(), Ok(false));
    assert!(matches!(modal.snapshot(), Err(UI_E_CLOSED)));
    assert_eq!(chooser.open(), Err(NC_E_DROPPED));
    ui.update(VIEWPORT).unwrap();
}

/// Releasing the real runtime owner expires both mounted trees while chooser and windows survive.
#[test]
fn retaining_an_open_chooser_does_not_retain_the_runtime_or_writer() {
    let runtime = crate::nodes::test_support::create_runtime(crate::nodes::test_support::test_atlas());
    let weak_runtime = runtime.downgrade().unwrap();
    let ui = crate::nodes::bind_builtin_nodes(runtime).unwrap();
    let writer = writer(&ui);
    let editor = writer.handle();
    let owner = mount_writer(&ui, writer);
    let mut chooser = open(&ui, &owner, &editor);
    let modal = chooser.window().unwrap();

    drop(ui);
    assert!(weak_runtime.upgrade().unwrap().is_none());
    assert!(!editor.as_interface().is_alive());
    assert!(matches!(owner.snapshot(), Err(NC_E_DROPPED)));
    assert!(matches!(modal.snapshot(), Err(NC_E_DROPPED)));
    assert_eq!(chooser.open(), Err(NC_E_DROPPED));
    assert_eq!(chooser.settle(), Ok(true));
    assert_eq!(chooser.active(), Ok(false));
}

/// Real popup leaf that owns the controller until traversal takes that owner.
struct PopupChooserOwner {
    /// Released by the next update, or normally dropped when a hidden popup is retired.
    chooser: Option<ComBox<IFontDialogAbi>>,
    /// Records whether a routed callback released the handle.
    released: Rc<Cell<bool>>,
}

impl LeafContent for PopupChooserOwner {
    /// Gives the popup deterministic content geometry.
    fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size { width: 32, height: 24 })
    }

    /// This lifecycle probe has no draw operations.
    fn paint(&mut self, _: WidgetPaint, _: &mut Painter<'_>) -> Result<(), NcStatus> {
        Ok(())
    }

    /// Releases the last chooser owner while routing owns the runtime context.
    fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
        if let Some(chooser) = self.chooser.take() {
            drop(chooser);
            self.released.set(true);
        }
        Ok(GeometryChange::NoChange)
    }
}

/// A routed popup callback can release its own modal's controller without stranding input.
#[test]
fn routed_chooser_release_retires_modal_and_restores_writer_input() {
    let ui = crate::nodes::bind_builtin_nodes(crate::nodes::test_support::create_runtime(crate::nodes::test_support::test_atlas())).unwrap();
    let writer = writer(&ui);
    let mut editor = writer.handle();
    let owner = mount_writer(&ui, writer);
    editor
        .as_interface_mut()
        .set_selection(TextSelection { anchor_byte: 1, caret_byte: 1 })
        .unwrap();
    focus_writer(&ui, &owner, &editor);
    let chooser = open(&ui, &owner, &editor);
    let modal = chooser.window().unwrap();
    let released = Rc::new(Cell::new(false));
    let leaf = ui
        .widgets()
        .leaf(
            PopupChooserOwner {
                chooser: Some(chooser),
                released: released.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let mut popup = ui.popup(modal.as_com_ref(), "Owns chooser while routed", leaf).unwrap();
    popup.show_at(Rect { x: 30, y: 30, width: 32, height: 24 }).unwrap();

    ui.update(VIEWPORT).unwrap();
    assert!(released.get());
    assert!(matches!(modal.snapshot(), Err(UI_E_CLOSED)));
    assert_eq!(popup.visibility(), Err(UI_E_CLOSED));
    ui.input(UiInput::Text, " after release").unwrap();
    ui.update(VIEWPORT).unwrap();
    assert_eq!(text(&editor), "A after release");
}

/// Releasing a managed modal during InputBoundary::End settles popup dismissal outside the input
/// scope (between End and the next Begin for two inputs, and before commit for a single input).
#[test]
fn modal_release_in_input_end_settles_dismissal_outside_input_scope() {
    #[com_object(interfaces(IEventReceiver))]
    struct DismissQueue(std::sync::mpsc::Sender<&'static str>);
    impl IEventReceiver for DismissQueue {
        fn post(
            &mut self,
            _: neocogi_com_sdk::NcValueRef<'_, EventOrigin>,
            _: ComBox<IEventAbi>,
        ) -> Result<(), (NcStatus, ComBox<IEventAbi>)> {
            let _ = self.0.send("dismissed");
            Ok(())
        }
    }
    #[com_object(interfaces(IApplicationDispatcher), ownership = exclusive)]
    struct ReleaseOnEnd {
        chooser: Option<ComBox<IFontDialogAbi>>,
        rx: std::sync::mpsc::Receiver<&'static str>,
        trace: Rc<std::cell::RefCell<Vec<&'static str>>>,
    }
    impl IApplicationDispatcher for ReleaseOnEnd {
        fn dispatch_next(&mut self) -> Result<ApplicationDispatch, NcStatus> {
            match self.rx.try_recv() {
                Ok(tag) => {
                    self.trace.borrow_mut().push(tag);
                    Ok(ApplicationDispatch::MessageHandled)
                }
                Err(_) => Ok(ApplicationDispatch::Idle),
            }
        }
        fn input_boundary(&mut self, boundary: InputBoundary) -> Result<(), NcStatus> {
            match boundary {
                InputBoundary::Begin { .. } => self.trace.borrow_mut().push("begin"),
                InputBoundary::End => {
                    self.trace.borrow_mut().push("end");
                    drop(self.chooser.take());
                }
            }
            Ok(())
        }
    }

    for two_inputs in [false, true] {
        let ui = crate::nodes::bind_builtin_nodes(crate::nodes::test_support::create_runtime(crate::nodes::test_support::test_atlas())).unwrap();
        let writer = writer(&ui);
        let editor = writer.handle();
        let owner = mount_writer(&ui, writer);
        focus_writer(&ui, &owner, &editor);
        let chooser = open(&ui, &owner, &editor);
        let modal = chooser.window().unwrap();

        let (tx, rx) = std::sync::mpsc::channel();
        let receiver = DismissQueue::into_local(DismissQueue(tx)).query::<IEventReceiverAbi>().unwrap();
        let mut popup = ui
            .popup_with_queue(modal.as_com_ref(), "P", ui.widgets().button_unobserved("P").unwrap(), Some(receiver.as_com_ref()))
            .unwrap();
        popup.show_at(Rect { x: 20, y: 20, width: 60, height: 24 }).unwrap();
        ui.update(VIEWPORT).unwrap();

        let trace = Rc::new(std::cell::RefCell::new(Vec::new()));
        let dispatcher = ReleaseOnEnd::into_local_box(ReleaseOnEnd {
            chooser: Some(chooser),
            rx,
            trace: trace.clone(),
        })
        .into_interface::<IApplicationDispatcherAbi>()
        .unwrap();

        ui.input(UiInput::PointerLeft, "").unwrap();
        if two_inputs {
            ui.input(UiInput::Text, "!").unwrap();
        }
        ui.update_with_events(VIEWPORT, dispatcher.as_com_ref()).unwrap();
        if two_inputs {
            assert_eq!(*trace.borrow(), vec!["begin", "end", "dismissed", "begin", "end"]);
        } else {
            assert_eq!(*trace.borrow(), vec!["begin", "end", "dismissed"]);
        }
    }
}

/// Releases a managed modal after ordinary dispatch has already settled for this input.
#[com_object(interfaces(IApplicationDispatcher))]
struct ReleaseOnInput {
    /// Last owner of the first chooser; its subtree stores the second chooser.
    chooser: Option<ComBox<IFontDialogAbi>>,
}

impl IApplicationDispatcher for ReleaseOnInput {
    /// The only work is releasing an owner at the following input boundary.
    fn dispatch_next(&mut self) -> Result<ApplicationDispatch, NcStatus> {
        Ok(ApplicationDispatch::Idle)
    }

    /// Drops the first controller ahead of routing this same normalized input.
    fn input_boundary(&mut self, boundary: InputBoundary) -> Result<(), NcStatus> {
        if matches!(boundary, InputBoundary::Begin { .. }) {
            drop(self.chooser.take());
        }
        Ok(())
    }
}

/// Destroying one expired modal can release the next controller before the input routes.
#[test]
fn input_begin_reconciles_chained_chooser_releases_before_routing() {
    let ui = crate::nodes::bind_builtin_nodes(crate::nodes::test_support::create_runtime(crate::nodes::test_support::test_atlas())).unwrap();
    let writer = writer(&ui);
    let mut editor = writer.handle();
    let owner = mount_writer(&ui, writer);
    editor
        .as_interface_mut()
        .set_selection(TextSelection { anchor_byte: 1, caret_byte: 1 })
        .unwrap();
    focus_writer(&ui, &owner, &editor);
    let first = open(&ui, &owner, &editor);
    let first_window = first.window().unwrap();
    let second = open(&ui, &owner, &editor);
    let second_window = second.window().unwrap();
    let released = Rc::new(Cell::new(false));
    let leaf = ui
        .widgets()
        .leaf(
            PopupChooserOwner {
                chooser: Some(second),
                released: released.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let hidden = ui.popup(first_window.as_com_ref(), "Second chooser's owner", leaf).unwrap();
    let app = ReleaseOnInput::from_value(ReleaseOnInput { chooser: Some(first) })
        .query::<IApplicationDispatcherAbi>()
        .unwrap();

    ui.input(UiInput::Text, " after both close").unwrap();
    ui.update_with_events(VIEWPORT, app.as_com_ref()).unwrap();
    assert!(!released.get(), "the hidden popup dropped its chooser without updating");
    assert!(matches!(first_window.snapshot(), Err(UI_E_CLOSED)));
    assert!(matches!(second_window.snapshot(), Err(UI_E_CLOSED)));
    assert_eq!(hidden.visibility(), Err(UI_E_CLOSED));
    assert_eq!(text(&editor), "A after both close");
}

/// A failed modal lifecycle post during preparation cannot skip the consumed Cancel.
#[test]
fn failed_modal_retirement_still_cancels_remembered_writer_focus() {
    let ui = crate::nodes::bind_builtin_nodes(crate::nodes::test_support::create_runtime(crate::nodes::test_support::test_atlas())).unwrap();
    let writer = writer(&ui);
    let editor = writer.handle();
    let owner = mount_writer(&ui, writer);
    focus_writer(&ui, &owner, &editor);
    let chooser = open(&ui, &owner, &editor);
    let modal = chooser.window().unwrap();
    let (send, _unused) = mpsc::channel::<()>();
    let refuse = neocogi_ui_contracts::test_event_queue!(IPopupAbi, (), send, |_queue, _origin, event| {
        match event.query_weak::<IPopupDismissedEventAbi>() {
            Ok(_) => return Err(NC_E_INVALID_ARG),
            Err(neocogi_com_sdk::NC_E_NOINTERFACE) => (),
            Err(status) => return Err(status),
        }
    }).unwrap();
    let mut popup = ui.popup_with_queue(
        modal.as_com_ref(), "Refusing dismissal", ui.widgets().button_unobserved("Popup").unwrap(), Some(refuse.as_com_ref()),
    ).unwrap();
    popup.show_at(Rect { x: 30, y: 30, width: 128, height: 72 }).unwrap();
    let app = ReleaseOnInput::from_value(ReleaseOnInput { chooser: Some(chooser) }).query::<IApplicationDispatcherAbi>().unwrap();

    ui.input(UiInput::Cancel, "").unwrap();
    ui.input(UiInput::Text, " stale").unwrap();
    assert_eq!(ui.update_with_events(VIEWPORT, app.as_com_ref()), Err(NC_E_INVALID_ARG));
    assert_eq!(modal.snapshot(), Err(UI_E_CLOSED));
    assert_eq!(popup.visibility(), Err(UI_E_CLOSED));
    ui.update_with_events(VIEWPORT, app.as_com_ref()).unwrap();
    assert_eq!(text(&editor), "A");
}
