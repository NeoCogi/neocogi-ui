//! Generated widget ownership, ordered input, and retained tooltip presentation.

use super::*;
use crate::support::render::display_list::DrawKind;
use std::time::Duration;

use super::shutdown::TestModalController;

/// A selected tooltip can release a hidden dialog with no application-owned window facade.
pub(super) fn hidden_dialog(
    ui: &neocogi_ui::Ui,
    runtime: &ComPtr<UiRuntimeAbi>,
    parent: ComRef<'_, IWindowAbi>,
    queue: ComRef<'_, neocogi_ui::events::IEventReceiverAbi>,
) -> (ComBox<IModalControllerAbi>, WeakComBox<IWidgetAbi>) {
    let controller = TestModalController::into_box(TestModalController).query::<IModalControllerAbi>().unwrap();
    let binding = ModalControllerBinding { controller: controller.downgrade() };
    let events = EventBinding::from_queue(Some(queue)).unwrap();
    let dialog_root = ui.widgets().button_unobserved("hidden modal").unwrap();
    let retired = dialog_root.node_interface().unwrap();
    runtime.query::<IModalWindowsAbi>().unwrap().create_managed_dialog(
        parent,
        NcCopyFromBufferOffset::new(0, b"hidden managed modal"),
        RECT,
        dialog_root.into_interface().query::<IWidgetAbi>().unwrap(),
        neocogi_com_sdk::NcValueRef::new(&events).unwrap(),
        neocogi_com_sdk::NcValueRef::new(&binding).unwrap(),
    ).unwrap();
    (controller, retired)
}

/// A leaf with the built-in tooltip setter and one independently controlled provider read.
fn help_leaf(runtime: &ComPtr<UiRuntimeAbi>, probe: &Rc<WidgetProbe>, text: &str) -> ComBox<IWidgetAbi> {
    let button = button(runtime);
    let help = neocogi_com_sdk::NcString::from_utf8_str(text);
    button.query_weak::<ITooltipAbi>().unwrap().set_tooltip_text(help.as_com_ref()).unwrap();
    RetainingWidget::into_box(RetainingWidget { button, runtime: runtime.clone(), probe: probe.clone() })
        .query::<IWidgetAbi>().unwrap()
}

#[test]
fn tooltip_retirement_dispatch_drains_input_before_the_same_update_commits() {
    tooltip_retirement(false);
}

/// An empty old sample need not dismiss new text when the same trigger remains eligible.
#[test]
fn late_authored_tooltip_text_can_replace_a_sampled_absence() {
    tooltip_retirement(true);
}

fn tooltip_retirement(add_help: bool) {
    let assets = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]).into_bundle().unwrap();
    let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
    let value = create_runtime_value(assets.as_com_ref(), gfx.as_com_ref()).unwrap();
    let storage = value.storage.clone();
    let runtime: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let probe = Rc::new(WidgetProbe::default());
    probe.text_input.set(true);
    probe.tooltip_notifies_during_read.set(true);
    let initial = if add_help { "" } else { "Fixture help" };
    let leaf = help_leaf(&runtime, &probe, initial);
    let widget = leaf.downgrade();
    let tooltip = leaf.query_weak::<ITooltipAbi>().unwrap();
    let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    column.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 24 })).unwrap();
    let window = ui.window("tooltip owner", RECT, column).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    let (queue, inbox) = neocogi_ui::events::channel();
    let (controller, retired) = hidden_dialog(&ui, &runtime, window.as_com_ref(), queue.as_com_ref());
    let app = neocogi_ui::events::testing::TestApp::new((ui.clone(), retired, 0, tooltip, add_help), inbox, |(ui, retired, deliveries, tooltip, add_help), message| {
        assert!(message.query::<IWindowDestroyedEventAbi>()?.is_some());
        assert!(!retired.is_alive());
        *deliveries += 1;
        if *add_help {
            tooltip.set_tooltip_text(neocogi_com_sdk::NcString::from_utf8_str("Fixture help").as_com_ref())
        } else {
            ui.input(UiInput::Text, "late")
        }
    });
    let clock = |millis| storage.context().unwrap().window_manager.test_tooltip_time(Duration::from_millis(millis));
    app.update(&ui, SIZE).unwrap();
    window.focus_widget(widget.as_com_ref()).unwrap();
    ui.input(UiInput::Pointer(Point { x: RECT.x + 10, y: RECT.y + 10 }), "").unwrap();
    app.update(&ui, SIZE).unwrap();
    assert!(app.state().1.is_alive());
    assert!(probe.texts.borrow().is_empty());
    *probe.tooltip_read.borrow_mut() = Some(Box::new(move || {
        assert_eq!(runtime.input(UiInput::Text, NcCopyFromBufferOffset::new(0, b"refused")), Err(UI_E_BUSY));
        drop(controller);
    }));
    clock(500);
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().2, 1);
    if add_help {
        assert_eq!(probe.tooltip_reads.get(), 2);
        let mut context = storage.context().unwrap();
        context.paint(SIZE).unwrap();
        assert!(context.window_manager.display_list_mut().text.contains("Fixture help"));
    } else {
        assert_eq!(*probe.texts.borrow(), ["late"]);
        assert_eq!(probe.tooltip_reads.get(), 1, "a geometry notification during observation does not require another read");
    }
    assert!(matches!(ui.text_input_area().unwrap(), TextInputArea::Area(_)));
}

/// Reusing tooltip text does not skip validating a later window covering the pointer.
#[test]
fn late_cover_dismisses_the_visible_tooltip_without_a_second_provider_read() {
    late_tooltip_change(true);
}

/// A late edit invalidates text even though the tooltip anchor and pointer are stationary.
#[test]
fn late_authored_tooltip_text_edit_resamples_unchanged_geometry() {
    late_tooltip_change(false);
}

fn late_tooltip_change(cover: bool) {
    let assets = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]).into_bundle().unwrap();
    let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
    let value = create_runtime_value(assets.as_com_ref(), gfx.as_com_ref()).unwrap();
    let storage = value.storage.clone();
    let runtime: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let probe = Rc::new(WidgetProbe::default());
    let leaf = help_leaf(&runtime, &probe, "Fixture help");
    let tooltip = leaf.query_weak::<ITooltipAbi>().unwrap();
    let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    column.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 24 })).unwrap();
    let window = ui.window("tooltip owner", RECT, column).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    let (queue, inbox) = neocogi_ui::events::channel();
    let (controller, retired) = hidden_dialog(&ui, &runtime, window.as_com_ref(), queue.as_com_ref());
    let tip_point = |storage: &RuntimeStorage| {
        let mut context = storage.context().unwrap();
        context.paint(SIZE).unwrap();
        let list = context.window_manager.display_list_mut();
        list.ops.iter().find_map(|op| match &op.kind {
            DrawKind::Text { pos, text, .. } if &list.text[text.clone()] == "Fixture help" => Some(Point { x: pos.x, y: pos.y }),
            _ => None,
        })
    };

    ui.input(UiInput::Pointer(Point { x: RECT.x + 10, y: RECT.y + 10 }), "").unwrap();
    ui.update(SIZE).unwrap();
    storage.context().unwrap().window_manager.test_tooltip_time(Duration::from_millis(500));
    ui.update(SIZE).unwrap();
    let point = tip_point(&storage).expect("the displayed tooltip supplies a point to cover");
    let covered = Rect { x: point.x - 4, y: point.y - 4, width: 40, height: 28 };
    assert!(covered.y >= RECT.y + 24);
    let app = neocogi_ui::events::testing::TestApp::new((ui.clone(), retired, covered, tooltip, cover), inbox, |(ui, retired, bounds, tooltip, cover), message| {
        assert!(message.query::<IWindowDestroyedEventAbi>()?.is_some());
        assert!(!retired.is_alive());
        if *cover {
            let window = ui.window("Foreground", *bounds, ui.widgets().button_unobserved("cover")?).map_err(|(status, _)| status)?;
            window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING)
        } else {
            tooltip.set_tooltip_text(neocogi_com_sdk::NcString::from_utf8_str("").as_com_ref())
        }
    });
    *probe.tooltip_read.borrow_mut() = Some(Box::new(move || drop(controller)));
    ui.input(UiInput::Pointer(point), "").unwrap();
    app.update(&ui, SIZE).unwrap();
    assert_eq!(probe.tooltip_reads.get(), if cover { 2 } else { 3 });
    assert!(tip_point(&storage).is_none());
}

#[test]
fn tooltip_delay_hover_exit_and_effective_focus() {
    let assets = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)])
        .into_bundle()
        .unwrap();
    let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
    let value = create_runtime_value(assets.as_com_ref(), gfx.as_com_ref()).unwrap();
    let storage = value.storage.clone();
    let runtime: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime).unwrap();

    let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    for (index, help) in ["First help", "Second help"].into_iter().enumerate() {
        let control = ui.widgets().button_with_queue("button", None).unwrap();
        let text = neocogi_com_sdk::NcString::from_utf8_str(help);
        control
            .as_interface()
            .query_weak::<ITooltipAbi>()
            .unwrap()
            .set_tooltip_text(text.as_com_ref())
            .unwrap();
        let edge = LinearEdge {
            main: LayoutTrack::Fixed { extent: 24 },
            cross: ChildCrossSize::Fixed { extent: 90 },
        };
        column.insert(index as u32, control, edge).unwrap();
    }
    let window = ui.window("tooltip owner", RECT, column).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();

    let update = |input| {
        ui.input(input, "").unwrap();
        ui.update(SIZE).unwrap();
    };
    let painted = |elapsed| {
        if let Some(millis) = elapsed {
            storage.context().unwrap().window_manager.test_tooltip_time(Duration::from_millis(millis));
            ui.update(SIZE).unwrap();
        }
        let mut context = storage.context().unwrap();
        context.paint(SIZE).unwrap();
        context.window_manager.display_list_mut().text.clone()
    };
    let key = |key| {
        UiInput::Key(KeyStroke {
            key,
            action: KeyAction::Pressed { repeat: false },
            modifiers: 0,
        })
    };
    let first = UiInput::Pointer(Point { x: RECT.x + 10, y: RECT.y + 10 });

    update(first);
    assert!(!painted(Some(499)).contains("First help"));
    assert!(painted(Some(500)).contains("First help"));
    update(UiInput::PointerLeft);
    assert!(!painted(None).contains("First help"));

    update(key(KeyCode::Tab));
    assert!(painted(Some(500)).contains("First help"));
    let help_point = {
        let mut context = storage.context().unwrap();
        let list = context.window_manager.display_list_mut();
        list.ops
            .iter()
            .find_map(|op| match &op.kind {
                DrawKind::Text { pos, text, .. } if &list.text[text.clone()] == "First help" => Some(Point { x: pos.x, y: pos.y }),
                _ => None,
            })
            .expect("a point inside the painted keyboard tooltip")
    };
    update(UiInput::Pointer(help_point));
    assert!(painted(None).contains("First help"), "crossing onto help preserves the keyboard tooltip");
    update(UiInput::PointerLeft);
    assert!(painted(None).contains("First help"), "pointer exit preserves keyboard focus");
    update(key(KeyCode::Escape));
    assert!(!painted(None).contains("First help"));

    update(first);
    assert!(painted(Some(500)).contains("First help"));
    let blocker = ui
        .window("foreground", RECT, ui.widgets().text_block("front", TextWrapping::None).unwrap())
        .unwrap();
    ui.update(SIZE).unwrap();
    assert!(!painted(None).contains("First help"), "layout revalidates a stationary pointer");
    blocker.close().unwrap();
    ui.update(SIZE).unwrap();
    assert!(!painted(None).contains("First help"), "geometry alone does not restart the delay");
}
