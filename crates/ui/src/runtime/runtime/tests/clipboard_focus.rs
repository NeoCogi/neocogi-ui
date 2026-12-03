//! Deferred cut and paste are authorized by real runtime focus, including normally skipped updates.
use super::*;
use neocogi_ui::abi::core::{IClipboardCompletionAbi, ITextClipboard, ITextClipboardAbi};
use std::sync::mpsc::{self, Receiver, Sender};

/// One request captured through the platform clipboard COM boundary.
enum Request {
    /// Deferred clipboard read.
    Read(ComPtr<IClipboardCompletionAbi>),
    /// Exact selected text and its deferred write acknowledgement.
    Write(String, ComPtr<IClipboardCompletionAbi>),
}

#[com_object(interfaces(neocogi_ui::abi::core::ITextClipboard))]
/// Completes reads immediately when configured, or transfers the receipt to the test.
struct Clipboard {
    /// Retains only the bounded receipt, independently of widget ownership.
    requests: Sender<Request>,
    /// Test text for the synchronous native completion path.
    immediate_text: Option<&'static str>,
}

impl ITextClipboard for Clipboard {
    fn read(&self, completion: ComRef<'_, IClipboardCompletionAbi>) -> Result<(), NcStatus> {
        if let Some(text) = self.immediate_text {
            return completion.complete(0, NcCopyFromBufferOffset::new(0, text.as_bytes()));
        }
        self.requests.send(Request::Read(completion.try_add_ref()?)).map_err(|_| UI_E_CLOSED)
    }

    fn write(&self, text: NcCopyFromBufferOffset<'_, u8>, completion: ComRef<'_, IClipboardCompletionAbi>) -> Result<(), NcStatus> {
        let text = std::str::from_utf8(text.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
        self.requests
            .send(Request::Write(text.to_owned(), completion.try_add_ref()?))
            .map_err(|_| UI_E_CLOSED)
    }
}

/// Installs an ordinary host capability and retains the test side of its request channel.
fn install(ui: &mut neocogi_ui::Ui, immediate_text: Option<&'static str>) -> Receiver<Request> {
    let (requests, observe) = mpsc::channel();
    let clipboard = Clipboard::from_value(Clipboard { requests, immediate_text })
        .query::<ITextClipboardAbi>()
        .unwrap();
    ui.set_clipboard(clipboard.as_com_ref()).unwrap();
    observe
}

#[com_object(interfaces(neocogi_ui::events::IEventReceiver))]
/// Refuses a hide notification after the manager commits visibility.
struct RejectHide;

impl neocogi_ui::events::IEventReceiver for RejectHide {
    fn post(
        &mut self,
        _: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventOrigin>,
        event: ComBox<neocogi_ui::events::IEventAbi>,
    ) -> Result<(), (NcStatus, ComBox<neocogi_ui::events::IEventAbi>)> {
        if event.query_weak::<neocogi_ui::IWindowHiddenEventAbi>().is_ok() {
            return Err((NC_E_INVALID_ARG, event));
        }
        Ok(())
    }
}

/// Starts a real retained runtime with production Nodes and a delayed provider.
fn fixture() -> (neocogi_ui::Ui, Receiver<Request>) {
    let mut ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let requests = install(&mut ui, None);
    (ui, requests)
}

/// Queues a complete host key transition carrying the explicit modifier snapshot.
fn key(ui: &neocogi_ui::Ui, code: KeyCode, modifiers: u8) {
    for action in [KeyAction::Pressed { repeat: false }, KeyAction::Released] {
        ui.input(UiInput::Key(KeyStroke { key: code, action, modifiers }), "").unwrap();
    }
}

/// Queues a conventional Control editing chord.
fn shortcut(ui: &neocogi_ui::Ui, character: char) {
    key(ui, KeyCode::Character(character as u32), 2);
}

/// Observes exactly one delayed read without waiting for an unexpected callback.
fn read(requests: &Receiver<Request>) -> ComPtr<IClipboardCompletionAbi> {
    let Request::Read(receipt) = requests.try_recv().unwrap() else {
        panic!("expected a clipboard read")
    };
    receipt
}

/// Observes one delayed write and checks the exact live selection.
fn write(requests: &Receiver<Request>, selected: &str) -> ComPtr<IClipboardCompletionAbi> {
    let Request::Write(text, receipt) = requests.try_recv().unwrap() else {
        panic!("expected a clipboard write")
    };
    assert_eq!(text, selected);
    receipt
}

/// Completes the platform operation through the generated callback.
fn complete(receipt: &ComPtr<IClipboardCompletionAbi>, text: &str) -> Result<(), NcStatus> {
    receipt.complete(0, NcCopyFromBufferOffset::new(0, text.as_bytes()))
}

/// The next semantic message must describe exactly one committed text mutation.
fn changed(messages: &Receiver<neocogi_ui::events::EventMessage>, text: &str) {
    let message = messages.try_recv().unwrap();
    let change = message.query::<neocogi_ui::ITextChangedEventAbi>().unwrap().unwrap();
    assert_eq!(change.text().unwrap().to_string().unwrap(), text);
    assert!(matches!(messages.try_recv(), Err(mpsc::TryRecvError::Empty)));
}

/// A hidden root can skip all ordinary updates before reacquiring the identical editor.
#[test]
fn hidden_paste_expires_and_refocus_admits_a_fresh_paste() {
    for (skip_hidden_update, reject_hide) in [(false, false), (true, false), (true, true)] {
        let (ui, requests) = fixture();
        let (events, messages) = neocogi_ui::events::channel();
        let editor = ui.widgets().textbox_with_queue("original", Some(events.as_com_ref())).unwrap();
        let text = editor.handle();
        let receiver = reject_hide.then(|| RejectHide::from_value(RejectHide).query::<neocogi_ui::events::IEventReceiverAbi>().unwrap());
        let window = ui.window_with_queue("Editor", RECT, editor, receiver.as_ref().map(ComPtr::as_com_ref)).unwrap();
        key(&ui, KeyCode::Tab, 0);
        shortcut(&ui, 'v');
        ui.update(SIZE).unwrap();
        let stale = read(&requests);
        if skip_hidden_update && !reject_hide {
            complete(&stale, "STALE").unwrap();
        }
        let hidden = window.set_visibility(Visibility::Hidden);
        assert_eq!(hidden, if reject_hide { Err(NC_E_INVALID_ARG) } else { Ok(()) });
        assert_eq!(window.snapshot().unwrap().visibility, Visibility::Hidden);
        if !skip_hidden_update {
            ui.update(SIZE).unwrap();
            assert_eq!(ui.text_input_area(), Ok(TextInputArea::None));
            // Explicit FocusLost already ran on hide and dropped the pending receipt.
            assert_eq!(complete(&stale, "STALE"), Err(UI_E_CLOSED));
        }
        window.set_visibility(Visibility::Visible).unwrap();
        key(&ui, KeyCode::Tab, 0);
        shortcut(&ui, 'v');
        ui.update(SIZE).unwrap();
        assert_eq!(text.text().unwrap(), "original");
        assert_eq!(text.cursor().unwrap(), 8);
        assert!(matches!(messages.try_recv(), Err(mpsc::TryRecvError::Empty)));

        let fresh = read(&requests);
        if reject_hide {
            assert_eq!(complete(&stale, "STALE"), Err(UI_E_CLOSED));
        }
        window.set_title(NcCopyFromBufferOffset::new(0, b"Renamed editor")).unwrap();
        ui.update(SIZE).unwrap();
        complete(&fresh, "+fresh").unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(text.text().unwrap(), "original+fresh");
        assert_eq!(text.cursor().unwrap(), 14);
        changed(&messages, "original+fresh");

        shortcut(&ui, 'z');
        ui.update(SIZE).unwrap();
        assert_eq!(text.cursor().unwrap(), 8);
        changed(&messages, "original");
        shortcut(&ui, 'z');
        ui.update(SIZE).unwrap();
        assert!(matches!(messages.try_recv(), Err(mpsc::TryRecvError::Empty)));
    }
}

/// Disabling a visible surface revokes authority even when it retains its selected text and Tab target.
#[test]
fn disable_enable_between_updates_revokes_cut_acknowledgement() {
    let (ui, requests) = fixture();
    let (events, messages) = neocogi_ui::events::channel();
    let editor = ui.widgets().textbox_with_queue("selected", Some(events.as_com_ref())).unwrap();
    let text = editor.handle();
    let window = ui.window("Cut editor", RECT, editor).unwrap();
    key(&ui, KeyCode::Tab, 0);
    shortcut(&ui, 'a');
    shortcut(&ui, 'x');
    ui.update(SIZE).unwrap();
    let stale = write(&requests, "selected");

    window.set_options(WindowOptions::FRAME | WindowOptions::DISABLED).unwrap();
    window.set_options(WindowOptions::FRAME).unwrap();
    complete(&stale, "").unwrap();
    // FocusLost clears selection when disabling; re-select before the fresh cut.
    shortcut(&ui, 'a');
    shortcut(&ui, 'x');
    ui.update(SIZE).unwrap();
    assert_eq!(text.text().unwrap(), "selected");
    assert!(matches!(messages.try_recv(), Err(mpsc::TryRecvError::Empty)));

    let fresh = write(&requests, "selected");
    complete(&fresh, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(text.text().unwrap(), "");
    assert_eq!(text.cursor().unwrap(), 0);
    changed(&messages, "");
    shortcut(&ui, 'z');
    ui.update(SIZE).unwrap();
    assert_eq!(text.text().unwrap(), "selected");
    assert_eq!(text.cursor().unwrap(), 8);
    changed(&messages, "selected");
    shortcut(&ui, 'c');
    ui.update(SIZE).unwrap();
    complete(&write(&requests, "selected"), "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(matches!(messages.try_recv(), Err(mpsc::TryRecvError::Empty)));
}

/// A modal or popup may take keyboard ownership and return it before any widget update.
#[test]
fn synchronous_modal_and_popup_round_trip_expire_ready_receipts() {
    for modal in [false, true] {
        let (ui, requests) = fixture();
        let editor = ui.widgets().textbox_unobserved("before").unwrap();
        let text = editor.handle();
        let window = ui.window("Background", RECT, editor).unwrap();
        key(&ui, KeyCode::Tab, 0);
        shortcut(&ui, 'v');
        ui.update(SIZE).unwrap();
        complete(&read(&requests), "STALE").unwrap();
        let blocker = ui.widgets().button_unobserved("Block keyboard").unwrap();
        if modal {
            let dialog = ui.dialog(window.as_com_ref(), "Modal", RECT, blocker).unwrap();
            dialog.set_visibility(Visibility::Visible).unwrap();
            dialog.set_visibility(Visibility::Hidden).unwrap();
        } else {
            let mut popup = ui.popup(window.as_com_ref(), "Popup", blocker).unwrap();
            popup.show_at(RECT).unwrap();
            popup.hide().unwrap();
        }
        // The underlying editor's remembered target is already active again.
        ui.input(UiInput::Text, "+current").unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(text.text().unwrap(), "before+current");
    }
}

/// Opening and hiding a temporary front window before update still revokes a ready paste.
#[test]
fn temporary_front_window_round_trip_expires_ready_paste() {
    let (ui, requests) = fixture();
    let editor = ui.widgets().textbox_unobserved("before").unwrap();
    let text = editor.handle();
    let _window = ui.window("Background", RECT, editor).unwrap();
    key(&ui, KeyCode::Tab, 0);
    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    complete(&read(&requests), "STALE").unwrap();

    let temp_body = ui.widgets().button_unobserved("Temp").unwrap();
    let temp = ui.window("Temp", RECT, temp_body).unwrap();
    temp.set_visibility(Visibility::Hidden).unwrap();
    ui.input(UiInput::Text, "+current").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(text.text().unwrap(), "before+current");
}

/// Host Cancel, node traversal, and window cycling each end the previous effective clipboard authority.
#[test]
fn input_scope_changes_revoke_a_ready_paste() {
    for transition in [KeyCode::Tab, KeyCode::Function(6), KeyCode::Escape] {
        let (ui, requests) = fixture();
        let other = ui.widgets().button_unobserved("Other window").unwrap();
        let _other_window = ui.window("Other", Rect { x: 480, y: 20, width: 140, height: 140 }, other).unwrap();
        let editor = ui.widgets().textbox_unobserved("before").unwrap();
        let text = editor.handle();
        let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
        column.insert(0, editor, LinearEdge::new(LayoutTrack::Content)).unwrap();
        column
            .insert(1, ui.widgets().button_unobserved("Next node").unwrap(), LinearEdge::new(LayoutTrack::Content))
            .unwrap();
        let _window = ui.window("Editor", RECT, column).unwrap();
        key(&ui, KeyCode::Tab, 0);
        shortcut(&ui, 'v');
        ui.update(SIZE).unwrap();
        complete(&read(&requests), "STALE").unwrap();

        if transition == KeyCode::Escape {
            ui.input(UiInput::Cancel, "").unwrap();
            key(&ui, KeyCode::Tab, 0);
        } else {
            let modifiers = if transition == KeyCode::Function(6) { 2 } else { 0 };
            key(&ui, transition, modifiers);
            key(&ui, transition, modifiers);
        }
        ui.input(UiInput::Text, "+current").unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(text.text().unwrap(), "before+current");
    }
}

/// Layout can suspend the actual TextArea editor behind a collapsed ancestor.
#[test]
fn collapsed_multiline_editor_cannot_apply_a_late_paste() {
    let (mut ui, requests) = fixture();
    let (events, messages) = neocogi_ui::events::channel();
    let area = ui
        .widgets()
        .text_area_with_queue("line", TextWrapping::None, true, Some(events.as_com_ref()))
        .unwrap();
    let text = area.handle();
    let disclosure = ui.widgets().disclosure("Details", DisclosureStyle::Header, true).unwrap();
    disclosure
        .body()
        .unwrap()
        .insert(0, area, LinearEdge::new(LayoutTrack::Fixed { extent: 70 }))
        .unwrap();
    let mut toggle = disclosure.handle();
    let _window = ui.window("Multiline", RECT, disclosure).unwrap();
    key(&ui, KeyCode::Tab, 0);
    key(&ui, KeyCode::Tab, 0);
    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    let stale = read(&requests);
    toggle.set_expanded(false).unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(ui.text_input_area(), Ok(TextInputArea::None));
    // Explicit FocusLost already ran when the ancestor collapsed and dropped the pending receipt.
    assert_eq!(complete(&stale, "STALE"), Err(UI_E_CLOSED));

    toggle.set_expanded(true).unwrap();
    key(&ui, KeyCode::Tab, 0);
    key(&ui, KeyCode::Tab, 0);
    let _immediate = install(&mut ui, Some("\r\nnext"));
    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    assert_eq!(text.text().unwrap(), "line\nnext");
    changed(&messages, "line\nnext");
}

/// F10 keeps the numeric editor remembered while the menu suspends actual keyboard ownership.
#[test]
fn same_root_menu_revokes_clipboard_authority_of_numeric_editor() {
    let (mut ui, requests) = fixture();
    let number = ui.widgets().number_unobserved(NumberOptions { value: 9.0, step: 1.0, precision: 0 }).unwrap();
    let value = number.handle();
    let window = ui.window("Number", RECT, number).unwrap();
    let menus = ui.menus().unwrap();
    let bar = menus.create("").unwrap();
    bar.submenu("File").unwrap().item("Action").unwrap();
    menus.attach_bar(window.as_com_ref(), &bar).unwrap();
    let position = Point { x: 90, y: 120 };
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Shift,
            action: KeyAction::Pressed { repeat: false },
            modifiers: 4,
        }),
        "",
    )
    .unwrap();
    ui.input(UiInput::Pointer(position), "").unwrap();
    ui.input(UiInput::Down { position, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Up { position, buttons: 1 }, "").unwrap();
    key(&ui, KeyCode::Shift, 0);
    shortcut(&ui, 'a');
    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    let stale = read(&requests);
    assert!(matches!(ui.text_input_area().unwrap(), TextInputArea::Area(_)));

    key(&ui, KeyCode::Function(10), 0);
    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    assert_eq!(ui.text_input_area(), Ok(TextInputArea::None));
    assert_eq!(complete(&stale, "8"), Err(UI_E_CLOSED));
    assert!(matches!(requests.try_recv(), Err(mpsc::TryRecvError::Empty)));

    key(&ui, KeyCode::Function(10), 0);
    // Closing the menu restores focus; re-enter numeric inline edit via Shift-click.
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Shift,
            action: KeyAction::Pressed { repeat: false },
            modifiers: 4,
        }),
        "",
    )
    .unwrap();
    ui.input(UiInput::Pointer(position), "").unwrap();
    ui.input(UiInput::Down { position, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Up { position, buttons: 1 }, "").unwrap();
    key(&ui, KeyCode::Shift, 0);
    shortcut(&ui, 'a');
    let _immediate = install(&mut ui, Some("7"));
    shortcut(&ui, 'v');
    key(&ui, KeyCode::Enter, 0);
    ui.update(SIZE).unwrap();
    assert_eq!(value.value(), Ok(7.0));
}

/// Denied or stale platform requests never suppress typed text or delete the rich selection.
#[test]
fn rich_clipboard_denial_empty_and_stale_receipts_preserve_edits() {
    use neocogi_ui::{FontRole, TextBackground, TextForeground, TextSelection, TextStyle, TextStyleSpan};

    let (ui, requests) = fixture();
    let spans = [TextStyleSpan {
        end_byte: 3,
        style: TextStyle {
            font: neocogi_ui::TextFont::Theme(FontRole::Title),
            foreground: TextForeground::Theme,
            background: TextBackground::None,
            underline: false,
        },
    }];
    let rich = ui.widgets().rich_text_area("aé", &spans, &[], TextWrapping::Word, false, None).unwrap();
    let handle = rich.handle();
    let mut editor = handle.as_interface().clone();
    let window = ui.window("Rich", RECT, rich).unwrap();
    key(&ui, KeyCode::Tab, 0);
    ui.update(SIZE).unwrap();
    editor.set_selection(TextSelection { anchor_byte: 1, caret_byte: 3 }).unwrap();

    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    complete(&read(&requests), "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(editor.snapshot().unwrap().text().unwrap().to_string().unwrap(), "aé");
    assert_eq!(editor.selection().unwrap().anchor_byte, 1);

    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    read(&requests).complete(NC_E_INVALID_ARG.code(), NcCopyFromBufferOffset::new(0, b"")).unwrap();
    ui.input(UiInput::Text, "Ω").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(editor.snapshot().unwrap().text().unwrap().to_string().unwrap(), "aΩ");

    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();
    let stale = read(&requests);
    complete(&stale, "STALE").unwrap();
    window.set_visibility(Visibility::Hidden).unwrap();
    window.set_visibility(Visibility::Visible).unwrap();
    key(&ui, KeyCode::Tab, 0);
    ui.update(SIZE).unwrap();
    assert_eq!(editor.snapshot().unwrap().text().unwrap().to_string().unwrap(), "aΩ");
}

/// A received paste followed by Undo in the same update returns to the entry revision.
#[test]
fn rich_text_ready_paste_and_undo_publish_only_the_final_revision() {
    let (ui, requests) = fixture();
    let (events, messages) = neocogi_ui::events::channel();
    let rich = ui
        .widgets()
        .rich_text_area("", &[], &[], TextWrapping::Word, false, Some(events.as_com_ref()))
        .unwrap();
    let editor = rich.handle();
    let _window = ui.window("Rich history", RECT, rich).unwrap();
    key(&ui, KeyCode::Tab, 0);
    shortcut(&ui, 'v');
    ui.update(SIZE).unwrap();

    let old = editor.as_interface().snapshot().unwrap();
    complete(&read(&requests), "é").unwrap();
    shortcut(&ui, 'z');
    ui.update(SIZE).unwrap();
    assert!(editor.as_interface().snapshot().unwrap().text().unwrap().is_empty().unwrap());
    assert!(matches!(messages.try_recv(), Err(mpsc::TryRecvError::Empty)));

    shortcut(&ui, 'y');
    ui.update(SIZE).unwrap();
    let message = messages.try_recv().unwrap();
    assert!(message.origin.widget::<IRichTextAreaAbi>().unwrap().unwrap().same_object(editor.as_interface()));
    let change = message.query::<IRichTextChangedEventAbi>().unwrap().unwrap();
    assert_eq!(change.snapshot().unwrap().text().unwrap().to_string().unwrap(), "é");
    assert!(old.text().unwrap().is_empty().unwrap());
    assert!(matches!(messages.try_recv(), Err(mpsc::TryRecvError::Empty)));
}
