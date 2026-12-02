//! Generated capability and routed input coverage for the reusable picker.
use super::*;
use neocogi_ui::{ColorPickerAbi, ColorPickerValue, TextboxAbi};

/// Selects the textbox contents through normal keyboard delivery and types one committed packet.
fn replace_hex(ui: &neocogi_ui::Ui, text: &str) {
    for action in [KeyAction::Pressed { repeat: false }, KeyAction::Released] {
        ui.input(UiInput::Key(KeyStroke { key: KeyCode::Character('a' as u32), action, modifiers: 2 }), "").unwrap();
    }
    ui.input(UiInput::Text, text).unwrap();
    ui.update(SIZE).unwrap();
}

/// Invalid hex, silent reset, captured color and a real hosted paint all share the same draft.
#[test]
fn color_picker_keeps_ordered_live_value_and_paints_mounted_gradients() {
    const RED: u32 = 0xff00_00ff;
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let (queue, inbox) = neocogi_ui::events::channel();
    let picker = ui.widgets().color_picker(RED, Some(queue.as_com_ref())).unwrap();
    let mut picker_handle = picker.handle();
    let projected = picker.node_interface().unwrap().query::<IContainerLayoutAbi>().unwrap();
    let children = projected.children().unwrap();
    assert_eq!(children.child_count(), Ok(4));
    let text = children.child(3).unwrap();
    assert!(text.query::<TextboxAbi>().is_ok());
    let window = ui.window("Picker", RECT, picker).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
    ui.update(SIZE).unwrap();
    let (renderer, probe) = renderer();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    let vertices = probe.vertices.borrow();
    assert!(vertices.as_chunks::<3>().0.iter().any(|tri| tri.iter().any(|v| v.rgba == RED) && tri.iter().any(|v| v.rgba == 0xffff_ffff)));
    assert!(vertices.as_chunks::<3>().0.iter().any(|tri| tri.iter().any(|v| v.rgba == 0xff00_0000) && tri.iter().any(|v| v.rgba == 0)));
    drop(vertices);

    window.focus_widget(text.as_com_ref()).unwrap();
    replace_hex(&ui, "#GG");
    assert_eq!(picker_handle.as_interface().value(), Ok(ColorPickerValue::InvalidHex));
    assert!(inbox.try_recv().is_err());
    picker_handle.as_interface_mut().set_rgba(RED).unwrap();
    assert_eq!(picker_handle.as_interface().value(), Ok(ColorPickerValue::Rgba(RED)));
    assert!(inbox.try_recv().is_err());
    replace_hex(&ui, "#FEDCBA00");
    let rgba = u32::from_le_bytes([254, 220, 186, 0]);
    assert_eq!(picker_handle.as_interface().value(), Ok(ColorPickerValue::Rgba(rgba)));
    let message = inbox.try_recv().unwrap();
    assert!(message.origin.widget::<ColorPickerAbi>().unwrap().unwrap().same_object(picker_handle.as_interface()));
    let captured = message.query::<IColorChangedEventAbi>().unwrap().unwrap();
    assert_eq!(captured.rgba(), Ok(rgba));
    assert!(inbox.try_recv().is_err());

    // Down chooses the plane. The next motion stays within that captured part even off its right edge.
    let start = Point { x: RECT.x + 10, y: RECT.y + 10 };
    let end = Point { x: RECT.x + 350, y: RECT.y + 11 };
    ui.input(UiInput::Down { position: start, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Pointer(end), "").unwrap();
    ui.input(UiInput::Up { position: end, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    let ColorPickerValue::Rgba(last) = picker_handle.as_interface().value().unwrap() else { panic!("plane did not recover") };
    assert_ne!(last, rgba);
    assert_eq!(last.to_le_bytes()[2..], [0, 0], "captured drag reaches full saturation and keeps opacity");
    assert_eq!(captured.rgba(), Ok(rgba), "later visual edits do not alter the event snapshot");
    window.close().unwrap();
}
