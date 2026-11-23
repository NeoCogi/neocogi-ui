//! Generated widget ownership, ordered input, and retained tooltip presentation.

use super::*;
use crate::support::render::display_list::DrawKind;
use std::time::Duration;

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
