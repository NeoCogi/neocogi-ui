//! Input bookkeeping brackets actual routing and all its messages without a traversal borrow.
use super::*;
use neocogi_ui::{Ui, events::testing::TestApp};

/// Failures cover each admission/dispatch/completion edge and precedence when two hooks fail.
#[derive(Clone, Copy)]
enum Failure {
    /// Ordinary scope and message handling succeed.
    None,
    /// The first Begin consumes its attempted input before widget routing.
    Begin,
    /// A widget edit commits, but consuming its first semantic message fails.
    Handler,
    /// Successful routing/dispatch is followed by a failed End notification.
    End,
    /// Begin's invalid argument must survive End's different out-of-memory error.
    Both,
}

/// Owned fixture state records real callback order and checks nested-update admission.
struct State {
    /// Concrete runtime services remain callable outside traversal, with the outer update guarded.
    ui: Ui,
    /// Callback ordering independent of COM lifetime.
    trace: Vec<&'static str>,
    /// Exactly the requested first scope can reject; recovery uses ordinary success paths.
    failure: Failure,
}
impl State {
    /// Message errors consume only that message; the producer's text edit remains committed.
    fn handle(&mut self, (): ()) -> Result<(), NcStatus> {
        self.trace.push("message");
        match self.failure {
            Failure::Handler => {
                self.failure = Failure::None;
                Err(NC_E_INVALID_ARG)
            }
            _ => Ok(()),
        }
    }
    /// Bookkeeping executes outside context ownership, while nested updates remain forbidden.
    fn boundary(&mut self, boundary: InputBoundary, _: &()) -> Result<(), NcStatus> {
        assert_eq!(self.ui.update(SIZE), Err(UI_E_BUSY));
        match boundary {
            InputBoundary::Begin { event } => {
                self.trace.push(match event {
                    WidgetEvent::Key(key) if key.key == KeyCode::Tab => "tab",
                    WidgetEvent::Key(key) if key.key == KeyCode::Space => "space",
                    WidgetEvent::Text => "text",
                    WidgetEvent::PointerLeft => "exit",
                    WidgetEvent::Cancel => "cancel",
                    WidgetEvent::Down { .. } => "down",
                    WidgetEvent::Up { .. } => "up",
                    _ => panic!("unexpected fixture input"),
                });
                match self.failure {
                    Failure::Begin => {
                        self.failure = Failure::None;
                        Err(NC_E_INVALID_ARG)
                    }
                    Failure::Both => Err(NC_E_INVALID_ARG),
                    _ => Ok(()),
                }
            }
            InputBoundary::End => {
                self.trace.push("end");
                match self.failure {
                    Failure::End => {
                        self.failure = Failure::None;
                        Err(NC_E_INVALID_ARG)
                    }
                    Failure::Both => {
                        self.failure = Failure::None;
                        Err(neocogi_com_sdk::NC_E_OUT_OF_MEMORY)
                    }
                    _ => Ok(()),
                }
            }
        }
    }
}

/// One outer update contains separate scopes, with each semantic message preceding its End.
#[test]
fn scopes_follow_actual_input_and_settle_messages_before_end() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let (send, messages) = std::sync::mpsc::channel();
    let queue = neocogi_ui::test_event_queue!(neocogi_ui::ButtonAbi, (), send, |_queue, _origin, _event| ()).unwrap();
    let button = ui.widgets().button_with_queue("scope", Some(queue.as_com_ref())).unwrap();
    let window = ui.window("input scopes", RECT, button).unwrap();
    let app = TestApp::new(
        State {
            ui: ui.clone(),
            trace: Vec::new(),
            failure: Failure::None,
        },
        messages,
        State::handle,
    )
    .with_input_boundary(State::boundary);
    app.update(&ui, SIZE).unwrap();
    assert!(app.state().trace.is_empty(), "eventless work is outside an input scope");
    let pressed = |key| UiInput::Key(KeyStroke {
        key,
        action: neocogi_ui::KeyAction::Pressed { repeat: false },
        modifiers: 0,
    });
    for event in [pressed(KeyCode::Tab), UiInput::PointerLeft, pressed(KeyCode::Space)] {
        ui.input(event, "").unwrap();
    }
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().trace, ["tab", "end", "exit", "end", "space", "message", "end"]);
    window.close().unwrap();
}

/// Every failed attempt still ends its scope, preserves the first error and leaves later input queued.
#[test]
fn failed_begin_handler_and_end_close_scopes_and_allow_next_input_recovery() {
    for failure in [Failure::Begin, Failure::Handler, Failure::End, Failure::Both] {
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
        let (send, messages) = std::sync::mpsc::channel();
        let queue = neocogi_ui::test_event_queue!(neocogi_ui::TextboxAbi, (), send, |_queue, _origin, _event| ()).unwrap();
        let text = ui.widgets().textbox_with_queue("", Some(queue.as_com_ref())).unwrap();
        let observed = text.handle();
        let window = ui.window("failed scopes", RECT, text).unwrap();
        ui.input(
            UiInput::Key(KeyStroke {
                key: KeyCode::Tab,
                action: neocogi_ui::KeyAction::Pressed { repeat: false },
                modifiers: 0,
            }),
            "",
        )
        .unwrap();
        ui.update(SIZE).unwrap();
        let app = TestApp::new(
            State {
                ui: ui.clone(),
                trace: Vec::new(),
                failure,
            },
            messages,
            State::handle,
        )
        .with_input_boundary(State::boundary);
        ui.input(UiInput::Text, "x").unwrap();
        ui.input(UiInput::Text, "y").unwrap();
        assert_eq!(app.update(&ui, SIZE), Err(NC_E_INVALID_ARG));
        let rejected_before_routing = matches!(failure, Failure::Begin | Failure::Both);
        assert_eq!(observed.text().unwrap(), if rejected_before_routing { "" } else { "x" });
        assert_eq!(app.state().trace.last(), Some(&"end"));
        app.update(&ui, SIZE).unwrap();
        assert_eq!(observed.text().unwrap(), if rejected_before_routing { "y" } else { "xy" });
        let state = app.state();
        assert_eq!(state.trace.iter().filter(|&&entry| entry == "text").count(), 2);
        assert_eq!(state.trace.iter().filter(|&&entry| entry == "end").count(), 2);
        window.close().unwrap();
    }
}

/// After cancellation, a textbox handles focus loss before queued input can focus it again.
#[test]
fn cancel_revokes_text_focus_even_when_begin_and_end_fail() {
    /// Sources that can give a cancelled editor focus again on recovery.
    enum Refocus {
        /// The first focus-changing raw input is Tab.
        Tab,
        /// An application dispatch hook requests focus before the next raw input.
        Dispatch,
    }
    for (failure, stale_text, refocus) in [
        (Failure::None, false, Refocus::Tab),
        (Failure::Both, false, Refocus::Tab),
        (Failure::Both, true, Refocus::Tab),
        (Failure::Both, false, Refocus::Dispatch),
    ] {
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
        let owned = ui.widgets().textbox_unobserved("before").unwrap();
        let observed = owned.handle();
        let window = ui.window("Cancel routing", RECT, owned).unwrap();
        let press = |key| UiInput::Key(KeyStroke { key, action: neocogi_ui::KeyAction::Pressed { repeat: false }, modifiers: 0 });
        ui.input(press(KeyCode::Tab), "").unwrap();
        ui.input(press(KeyCode::Home), "").unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(observed.cursor().unwrap(), 0);

        let (_, messages) = std::sync::mpsc::channel();
        let app = TestApp::with_context(
            State { ui: ui.clone(), trace: Vec::new(), failure },
            messages,
            State::handle,
            (window, observed.node_interface().unwrap(), matches!(refocus, Refocus::Dispatch)),
            |state, (window, widget, refocus)| {
                use neocogi_ui::events::ApplyOutcome;
                if *refocus && state.trace == ["cancel", "end"] {
                    window.focus_widget(widget.as_com_ref())?;
                    state.trace.push("refocus");
                    Ok(ApplyOutcome::ChangesApplied)
                } else {
                    Ok(ApplyOutcome::NothingPending)
                }
            },
        ).with_input_boundary(|state, boundary, _| state.boundary(boundary, &()));
        ui.input(UiInput::Cancel, "").unwrap();
        let mut expected = vec!["cancel", "end"];
        if stale_text {
            ui.input(UiInput::Text, "+stale").unwrap();
            expected.extend(["text", "end"]);
        }
        match refocus {
            Refocus::Tab => {
                ui.input(press(KeyCode::Tab), "").unwrap();
                expected.extend(["tab", "end"]);
            }
            Refocus::Dispatch => expected.push("refocus"),
        }
        ui.input(UiInput::Text, "+new").unwrap();
        expected.extend(["text", "end"]);

        if matches!(failure, Failure::Both) {
            assert_eq!(app.update(&ui, SIZE), Err(NC_E_INVALID_ARG));
            assert_eq!(app.state().trace, ["cancel", "end"]);
            assert_eq!(observed.text().unwrap(), "before");
        }
        app.update(&ui, SIZE).unwrap();
        assert_eq!(app.state().trace, expected);
        assert_eq!(observed.text().unwrap(), "before+new");
    }
}

/// A rejected Cancel discards the old caption release and allows a fresh press on the same button.
#[test]
fn rejected_cancel_revokes_caption_capture_and_preserves_a_fresh_press() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let (queue, messages) = neocogi_ui::events::channel();
    let body = ui.widgets().button_unobserved("live").unwrap();
    let _window = ui.window_with_queue("Caption cancel", RECT, body, Some(queue.as_com_ref())).unwrap();
    let close = Point { x: RECT.x + RECT.width - 10, y: RECT.y + 10 };
    let press = || ui.input(UiInput::Down { position: close, buttons: 1 }, "").unwrap();
    let release = || ui.input(UiInput::Up { position: close, buttons: 1 }, "").unwrap();

    press();
    ui.update(SIZE).unwrap();
    let app = TestApp::new(State { ui: ui.clone(), trace: Vec::new(), failure: Failure::Begin }, messages, |state, event| {
        if event.query::<IWindowCloseRequestedEventAbi>()?.is_some() {
            state.trace.push("close");
        }
        Ok(())
    }).with_input_boundary(State::boundary);
    ui.input(UiInput::Cancel, "").unwrap();
    release();
    assert_eq!(app.update(&ui, SIZE), Err(NC_E_INVALID_ARG));
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().trace, ["cancel", "end", "up", "end"]);

    press();
    release();
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().trace, ["cancel", "end", "up", "end", "down", "end", "up", "close", "end"]);
}

/// Counts ordinary updates of a leaf that appears after the cancelled scope has been reconciled.
struct RecoveryLeaf(Rc<Cell<u32>>);

impl neocogi_ui::LeafContent for RecoveryLeaf {
    /// Gives the fixture a fixed, visible allocation in the new window.
    fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size { width: 20, height: 20 })
    }

    /// The fresh widget must see the ordinary eventless update after mounting.
    fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
        assert!(matches!(event, WidgetEvent::None));
        self.0.set(self.0.get() + 1);
        Ok(GeometryChange::NoChange)
    }

    /// This fixture observes update delivery without painting anything.
    fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
        Ok(())
    }
}

/// Recovery dispatch can add widgets after the old scope's neutral update even with no queued input.
#[test]
fn cancel_recovery_updates_new_windows_in_the_eventless_frame() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let body = ui.widgets().button_unobserved("Existing window").unwrap();
    let _window = ui.window("Existing window", RECT, body).unwrap();
    let updates = Rc::new(Cell::new(0));
    let (_, messages) = std::sync::mpsc::channel();
    let app = TestApp::with_context(
        State { ui: ui.clone(), trace: Vec::new(), failure: Failure::Begin },
        messages,
        State::handle,
        updates.clone(),
        |state, updates| {
            use neocogi_ui::events::ApplyOutcome;
            if state.trace == ["cancel", "end"] {
                let leaf = state.ui.widgets().leaf(RecoveryLeaf(updates.clone()), WidgetOptions::NONE)?;
                state.ui.window("New on recovery", RECT, leaf).map_err(|(status, _)| status)?;
                state.trace.push("mounted");
                Ok(ApplyOutcome::ChangesApplied)
            } else {
                Ok(ApplyOutcome::NothingPending)
            }
        },
    ).with_input_boundary(|state, boundary, _| state.boundary(boundary, &()));

    ui.input(UiInput::Cancel, "").unwrap();
    assert_eq!(app.update(&ui, SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(updates.get(), 0);
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().trace, ["cancel", "end", "mounted"]);
    assert_eq!(updates.get(), 1);
}

/// A2 regression: opening a modal and cancelling (successfully or with Begin/End failure)
/// resets a background textbox's cursor and commits an in-progress number edit before refocus.
#[test]
fn modal_cancel_resets_background_textbox_cursor_and_commits_number_edit() {
    let press = |key| UiInput::Key(KeyStroke {
        key,
        action: neocogi_ui::KeyAction::Pressed { repeat: false },
        modifiers: 0,
    });
    for failure in [Failure::None, Failure::Both] {
        // 1. Textbox cursor behind modal
        {
            let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
            let text = ui.widgets().textbox_unobserved("before").unwrap();
            let observed = text.handle();
            let target = text.node_interface().unwrap();
            let window = ui.window("A2 textbox", RECT, text).unwrap();
            ui.input(press(KeyCode::Tab), "").unwrap();
            ui.input(press(KeyCode::Home), "").unwrap();
            ui.update(SIZE).unwrap();
            assert_eq!(observed.cursor().unwrap(), 0);

            let blocker = ui.widgets().button_unobserved("Modal").unwrap();
            let dialog = ui.dialog(window.as_com_ref(), "Dialog", RECT, blocker).unwrap();
            dialog.set_visibility(Visibility::Visible).unwrap();
            ui.update(SIZE).unwrap();

            let (_, messages) = std::sync::mpsc::channel();
            let app = TestApp::new(State { ui: ui.clone(), trace: Vec::new(), failure }, messages, State::handle)
                .with_input_boundary(State::boundary);
            ui.input(UiInput::Cancel, "").unwrap();
            if matches!(failure, Failure::Both) {
                assert_eq!(app.update(&ui, SIZE), Err(NC_E_INVALID_ARG));
            } else {
                app.update(&ui, SIZE).unwrap();
            }

            // Close modal and immediately refocus textbox before any unfocused update.
            dialog.set_visibility(Visibility::Hidden).unwrap();
            window.focus_widget(target.as_com_ref()).unwrap();
            ui.input(UiInput::Text, "+new").unwrap();
            app.update(&ui, SIZE).unwrap();
            assert_eq!(observed.text().unwrap(), "before+new");
        }

        // 2. Number inline edit behind modal
        {
            let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
            let number = ui
                .widgets()
                .number_unobserved(neocogi_ui::NumberOptions { value: 10.0, step: 1.0, precision: 0 })
                .unwrap();
            let observed = number.handle();
            let target = number.node_interface().unwrap();
            let window = ui.window("A2 number", RECT, number).unwrap();
            ui.update(SIZE).unwrap();

            let point = Point { x: RECT.x + 40, y: RECT.y + 40 };
            ui.input(
                UiInput::Key(KeyStroke {
                    key: KeyCode::Shift,
                    action: neocogi_ui::KeyAction::Pressed { repeat: false },
                    modifiers: 4,
                }),
                "",
            )
            .unwrap();
            ui.input(UiInput::Pointer(point), "").unwrap();
            ui.input(UiInput::Down { position: point, buttons: 1 }, "").unwrap();
            ui.input(UiInput::Up { position: point, buttons: 1 }, "").unwrap();
            ui.input(
                UiInput::Key(KeyStroke {
                    key: KeyCode::Shift,
                    action: neocogi_ui::KeyAction::Released,
                    modifiers: 0,
                }),
                "",
            )
            .unwrap();
            ui.input(
                UiInput::Key(KeyStroke {
                    key: KeyCode::Character('a' as u32),
                    action: neocogi_ui::KeyAction::Pressed { repeat: false },
                    modifiers: 2,
                }),
                "",
            )
            .unwrap();
            ui.input(UiInput::Text, "42").unwrap();
            ui.update(SIZE).unwrap();
            // Still uncommitted while editing.
            assert_eq!(observed.value().unwrap(), 10.0);

            let blocker = ui.widgets().button_unobserved("Modal").unwrap();
            let dialog = ui.dialog(window.as_com_ref(), "Dialog", RECT, blocker).unwrap();
            dialog.set_visibility(Visibility::Visible).unwrap();
            ui.update(SIZE).unwrap();

            let (_, messages) = std::sync::mpsc::channel();
            let app = TestApp::new(State { ui: ui.clone(), trace: Vec::new(), failure }, messages, State::handle)
                .with_input_boundary(State::boundary);
            ui.input(UiInput::Cancel, "").unwrap();
            if matches!(failure, Failure::Both) {
                assert_eq!(app.update(&ui, SIZE), Err(NC_E_INVALID_ARG));
            } else {
                app.update(&ui, SIZE).unwrap();
            }

            dialog.set_visibility(Visibility::Hidden).unwrap();
            window.focus_widget(target.as_com_ref()).unwrap();
            app.update(&ui, SIZE).unwrap();
            assert_eq!(observed.value().unwrap(), 42.0);
        }
    }
}

/// Rapid focus swap (`focus(B)` -> `focus(A)`) and hide/show+refocus between updates both
/// deliver explicit `FocusLost` before new input so the cursor resets cleanly.
#[test]
fn rapid_focus_swap_and_hidden_refocus_deliver_explicit_focus_lost() {
    let press = |key| UiInput::Key(KeyStroke {
        key,
        action: neocogi_ui::KeyAction::Pressed { repeat: false },
        modifiers: 0,
    });
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let text = ui.widgets().textbox_unobserved("before").unwrap();
    let observed = text.handle();
    let text_ref = text.node_interface().unwrap();
    let other = ui.widgets().button_unobserved("Other").unwrap();
    let other_ref = other.node_interface().unwrap();
    let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    column.insert(0, text, LinearEdge::new(LayoutTrack::Content)).unwrap();
    column.insert(1, other, LinearEdge::new(LayoutTrack::Content)).unwrap();
    let window = ui.window("Rapid focus", RECT, column).unwrap();

    ui.input(press(KeyCode::Tab), "").unwrap();
    ui.input(press(KeyCode::Home), "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(observed.cursor().unwrap(), 0);

    // Swap focus away and back before any update runs.
    window.focus_widget(other_ref.as_com_ref()).unwrap();
    window.focus_widget(text_ref.as_com_ref()).unwrap();
    ui.input(UiInput::Text, "+1").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(observed.text().unwrap(), "before+1");

    // Move cursor to start again, hide, show, and refocus before any update runs.
    ui.input(press(KeyCode::Home), "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(observed.cursor().unwrap(), 0);
    window.set_visibility(Visibility::Hidden).unwrap();
    window.set_visibility(Visibility::Visible).unwrap();
    window.focus_widget(text_ref.as_com_ref()).unwrap();
    ui.input(UiInput::Text, "+2").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(observed.text().unwrap(), "before+1+2");
}

/// Custom leaf receives explicit `FocusLost` and `CaptureLost` lifecycle events across COM.
#[test]
fn custom_leaf_receives_explicit_focus_lost_and_capture_lost() {
    struct LifecycleProbe(Rc<std::cell::RefCell<Vec<&'static str>>>);
    impl neocogi_ui::LeafContent for LifecycleProbe {
        const KEYBOARD: u16 = 1; // FOCUSABLE
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 40 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            match event {
                WidgetEvent::FocusLost => self.0.borrow_mut().push("focus_lost"),
                WidgetEvent::CaptureLost => self.0.borrow_mut().push("capture_lost"),
                _ => {}
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let events = Rc::new(std::cell::RefCell::new(Vec::new()));
    let leaf = ui.widgets().leaf(LifecycleProbe(events.clone()), WidgetOptions::NONE).unwrap();
    let _window = ui.window("Lifecycle probe", RECT, leaf).unwrap();
    ui.update(SIZE).unwrap();

    // Press inside leaf to acquire both focus and left-button capture.
    let inside = Point { x: RECT.x + 30, y: RECT.y + 40 };
    ui.input(UiInput::Pointer(inside), "").unwrap();
    ui.input(UiInput::Down { position: inside, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(events.borrow().is_empty());

    // Cancel must deliver both FocusLost and CaptureLost directly.
    ui.input(UiInput::Cancel, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(*events.borrow(), ["focus_lost", "capture_lost"]);
}

/// Pointer menu open and in-dispatch modal show flush FocusLost before frame commit.
#[test]
fn menu_click_and_dispatch_modal_flush_focus_lost_before_commit() {
    // 1. Clicking a menu bar heading commits an in-progress Number edit in that same update.
    {
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
        let number = ui
            .widgets()
            .number_unobserved(neocogi_ui::NumberOptions { value: 10.0, step: 1.0, precision: 0 })
            .unwrap();
        let observed = number.handle();
        let window = ui.window("Menu flush", RECT, number).unwrap();
        let menus = ui.menus().unwrap();
        let bar = menus.create("").unwrap();
        bar.submenu("File").unwrap().item("Action").unwrap();
        menus.attach_bar(window.as_com_ref(), &bar).unwrap();
        ui.update(SIZE).unwrap();

        let num_pos = Point { x: RECT.x + 60, y: RECT.y + 80 };
        ui.input(
            UiInput::Key(KeyStroke {
                key: KeyCode::Shift,
                action: neocogi_ui::KeyAction::Pressed { repeat: false },
                modifiers: 4,
            }),
            "",
        )
        .unwrap();
        ui.input(UiInput::Pointer(num_pos), "").unwrap();
        ui.input(UiInput::Down { position: num_pos, buttons: 1 }, "").unwrap();
        ui.input(UiInput::Up { position: num_pos, buttons: 1 }, "").unwrap();
        ui.input(
            UiInput::Key(KeyStroke {
                key: KeyCode::Shift,
                action: neocogi_ui::KeyAction::Released,
                modifiers: 0,
            }),
            "",
        )
        .unwrap();
        ui.input(
            UiInput::Key(KeyStroke {
                key: KeyCode::Character('a' as u32),
                action: neocogi_ui::KeyAction::Pressed { repeat: false },
                modifiers: 2,
            }),
            "",
        )
        .unwrap();
        ui.input(UiInput::Text, "42").unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(observed.value().unwrap(), 10.0);

        // Click the "File" menu bar heading inside the window chrome.
        let menu_pos = Point { x: RECT.x + 20, y: RECT.y + 30 };
        ui.input(UiInput::Pointer(menu_pos), "").unwrap();
        ui.input(UiInput::Down { position: menu_pos, buttons: 1 }, "").unwrap();
        ui.input(UiInput::Up { position: menu_pos, buttons: 1 }, "").unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(observed.value().unwrap(), 42.0);
    }

    // 2. A NO_POINTER_FOCUS button Clicked handler opening a modal revokes textbox focus in the same update.
    {
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
        let (send, messages) = std::sync::mpsc::channel();
        let queue = neocogi_ui::test_event_queue!(neocogi_ui::ButtonAbi, (), send, |_q, _o, _e| ()).unwrap();
        let text = ui.widgets().textbox_unobserved("before").unwrap();
        let observed = text.handle();
        let button = ui.widgets().button_with_queue("Open modal", Some(queue.as_com_ref())).unwrap();
        let mut button_node = button.node_interface().unwrap();
        button_node.set_flags(WidgetOptions::NO_POINTER_FOCUS).unwrap();
        let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
        col.insert(0, text, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
        col.insert(1, button, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
        let window = ui.window("Dispatch modal", RECT, col).unwrap();
        let blocker = ui.widgets().button_unobserved("Modal").unwrap();
        let dialog = ui.dialog(window.as_com_ref(), "Dialog", RECT, blocker).unwrap();

        let press = |key| UiInput::Key(KeyStroke {
            key,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        });
        ui.input(press(KeyCode::Tab), "").unwrap();
        ui.input(press(KeyCode::Home), "").unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(observed.cursor().unwrap(), 0);

        let app = TestApp::new(dialog, messages, |dialog, ()| dialog.set_visibility(Visibility::Visible));
        let btn_pos = Point { x: RECT.x + 40, y: RECT.y + 65 };
        ui.input(UiInput::Pointer(btn_pos), "").unwrap();
        ui.input(UiInput::Down { position: btn_pos, buttons: 1 }, "").unwrap();
        ui.input(UiInput::Up { position: btn_pos, buttons: 1 }, "").unwrap();
        app.update(&ui, SIZE).unwrap();
        assert_eq!(observed.cursor().unwrap(), 6);
    }
}

/// CaptureLost preserves focused=true and FocusLost preserves active=true.
#[test]
fn capture_lost_preserves_focus_and_focus_lost_preserves_capture() {
    type LifecycleLog = Rc<std::cell::RefCell<Vec<(&'static str, bool, bool)>>>;
    struct StateProbe(LifecycleLog);
    impl neocogi_ui::LeafContent for StateProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            match event {
                WidgetEvent::FocusLost => self.0.borrow_mut().push(("focus_lost", state.focused, state.active)),
                WidgetEvent::CaptureLost => self.0.borrow_mut().push(("capture_lost", state.focused, state.active)),
                _ => {}
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let log = Rc::new(std::cell::RefCell::new(Vec::new()));
    let leaf = ui.widgets().leaf(StateProbe(log.clone()), WidgetOptions::NONE).unwrap();
    let other = ui.widgets().button_unobserved("Other").unwrap();
    let mut other_node = other.node_interface().unwrap();
    other_node.set_flags(WidgetOptions::NO_POINTER_FOCUS).unwrap();
    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    col.insert(1, other, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let window = ui.window("Lifecycle flags", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    // Left-press leaf -> focused + active. Right-press NO_POINTER_FOCUS sibling -> CaptureLost with focused=true.
    let leaf_pos = Point { x: RECT.x + 30, y: RECT.y + 35 };
    let other_pos = Point { x: RECT.x + 30, y: RECT.y + 70 };
    ui.input(UiInput::Pointer(leaf_pos), "").unwrap();
    ui.input(UiInput::Down { position: leaf_pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Pointer(other_pos), "").unwrap();
    ui.input(UiInput::Down { position: other_pos, buttons: 2 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(*log.borrow(), [("capture_lost", true, false)]);

    // Release buttons, re-capture leaf with left press, then move focus away while holding left button.
    log.borrow_mut().clear();
    ui.input(UiInput::Up { position: other_pos, buttons: 3 }, "").unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Pointer(leaf_pos), "").unwrap();
    ui.input(UiInput::Down { position: leaf_pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    window.focus_widget(other_node.as_com_ref()).unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(*log.borrow(), [("focus_lost", false, true)]);
}

/// committed_focus latches even when a later sibling fails update().
#[test]
fn committed_focus_latches_even_when_later_sibling_fails_update() {
    struct FocusObserver(Rc<Cell<u32>>);
    impl neocogi_ui::LeafContent for FocusObserver {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if matches!(event, WidgetEvent::FocusLost) {
                self.0.set(self.0.get() + 1);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct FailOnce(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for FailOnce {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.0.replace(false) {
                Err(NC_E_INVALID_ARG)
            } else {
                Ok(GeometryChange::NoChange)
            }
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let focus_losses = Rc::new(Cell::new(0));
    let fail = Rc::new(Cell::new(false));
    let observer = ui.widgets().leaf(FocusObserver(focus_losses.clone()), WidgetOptions::NONE).unwrap();
    let observer_ref = observer.node_interface().unwrap();
    let failing = ui.widgets().leaf(FailOnce(fail.clone()), WidgetOptions::NONE).unwrap();
    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, observer, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    col.insert(1, failing, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let window = ui.window("Committed focus latch", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    // Focus observer and trigger a sibling failure on the same update that commits observer's focus.
    window.focus_widget(observer_ref.as_com_ref()).unwrap();
    fail.set(true);
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));

    // Cancel must still deliver FocusLost to observer.
    ui.input(UiInput::Cancel, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(focus_losses.get(), 1);
}

/// bring_to_front round-trip between two modals revokes the displaced modal's textbox focus.
#[test]
fn bring_window_to_front_round_trip_revokes_previous_modal_focus() {
    let press = |key| UiInput::Key(KeyStroke {
        key,
        action: neocogi_ui::KeyAction::Pressed { repeat: false },
        modifiers: 0,
    });
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let base = ui.widgets().button_unobserved("Base").unwrap();
    let window = ui.window("Base", RECT, base).unwrap();

    let text = ui.widgets().textbox_unobserved("before").unwrap();
    let observed = text.handle();
    let d1 = ui.dialog(window.as_com_ref(), "D1", RECT, text).unwrap();
    let b2 = ui.widgets().button_unobserved("D2").unwrap();
    let d2 = ui.dialog(window.as_com_ref(), "D2", RECT, b2).unwrap();

    d2.set_visibility(Visibility::Visible).unwrap();
    d1.set_visibility(Visibility::Visible).unwrap();
    ui.input(press(KeyCode::Tab), "").unwrap();
    ui.input(press(KeyCode::Home), "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(observed.cursor().unwrap(), 0);

    d2.raise().unwrap();
    d1.raise().unwrap();
    ui.input(UiInput::Text, "+new").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(observed.text().unwrap(), "before+new");
}

/// Disabling an individual focused widget clears its restore hint so re-enabling does not auto-focus it.
#[test]
fn disabled_widget_does_not_reclaim_focus_on_reenable() {
    let press = |key| UiInput::Key(KeyStroke {
        key,
        action: neocogi_ui::KeyAction::Pressed { repeat: false },
        modifiers: 0,
    });
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let text = ui.widgets().textbox_unobserved("before").unwrap();
    let observed = text.handle();
    let mut node = text.node_interface().unwrap();
    let _window = ui.window("Disable widget", RECT, text).unwrap();

    ui.input(press(KeyCode::Tab), "").unwrap();
    ui.update(SIZE).unwrap();
    node.set_flags(WidgetOptions::NO_INTERACT).unwrap();
    ui.update(SIZE).unwrap();

    node.clear_flags(WidgetOptions::NO_INTERACT).unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Text, "+ghost").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(observed.text().unwrap(), "before");
}

/// If an earlier sibling fails during MouseUp, a subsequent Cancel still delivers CaptureLost.
#[test]
fn aborted_mouse_up_followed_by_cancel_delivers_capture_lost() {
    struct FailOnce(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for FailOnce {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 20 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.0.replace(false) {
                Err(NC_E_INVALID_ARG)
            } else {
                Ok(GeometryChange::NoChange)
            }
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct CaptureProbe {
        active: Rc<Cell<bool>>,
        capture_lost: Rc<Cell<u32>>,
    }
    impl neocogi_ui::LeafContent for CaptureProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            self.active.set(state.active);
            if matches!(event, WidgetEvent::CaptureLost) {
                self.capture_lost.set(self.capture_lost.get() + 1);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let fail = Rc::new(Cell::new(false));
    let active = Rc::new(Cell::new(false));
    let capture_lost = Rc::new(Cell::new(0));
    let first = ui.widgets().leaf(FailOnce(fail.clone()), WidgetOptions::NONE).unwrap();
    let second = ui
        .widgets()
        .leaf(
            CaptureProbe {
                active: active.clone(),
                capture_lost: capture_lost.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let _window = ui.window("Aborted MouseUp", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    // Press second leaf to acquire capture.
    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(active.get());

    // Fail during MouseUp before second leaf can observe release.
    fail.set(true);
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert!(active.get());

    // Cancel must still deliver CaptureLost and clear active state.
    ui.input(UiInput::Cancel, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(!active.get());
    assert_eq!(capture_lost.get(), 1);
}

/// Synchronous disable/re-enable while holding capture delivers FocusLost(false) then CaptureLost(false).
#[test]
fn disable_enable_round_trip_delivers_unfocused_capture_lost() {
    type LifecycleLog = Rc<std::cell::RefCell<Vec<(&'static str, bool, bool)>>>;
    struct StateProbe(LifecycleLog);
    impl neocogi_ui::LeafContent for StateProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            match event {
                WidgetEvent::FocusLost => self.0.borrow_mut().push(("focus_lost", state.focused, state.active)),
                WidgetEvent::CaptureLost => self.0.borrow_mut().push(("capture_lost", state.focused, state.active)),
                _ => {}
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let log = Rc::new(std::cell::RefCell::new(Vec::new()));
    let leaf = ui.widgets().leaf(StateProbe(log.clone()), WidgetOptions::NONE).unwrap();
    let window = ui.window("Disable capture", RECT, leaf).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();

    window.set_options(WindowOptions::FRAME | WindowOptions::DISABLED).unwrap();
    window.set_options(WindowOptions::FRAME).unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(*log.borrow(), [("focus_lost", false, false), ("capture_lost", false, false)]);
}

/// Disabling an individual captured widget via NO_INTERACT delivers CaptureLost once with no phantom follow-up.
#[test]
fn disabling_captured_widget_delivers_capture_lost_once() {
    struct CaptureProbe {
        active: Rc<Cell<bool>>,
        capture_lost: Rc<Cell<u32>>,
    }
    impl neocogi_ui::LeafContent for CaptureProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            self.active.set(state.active);
            if matches!(event, WidgetEvent::CaptureLost) {
                self.capture_lost.set(self.capture_lost.get() + 1);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let active = Rc::new(Cell::new(false));
    let capture_lost = Rc::new(Cell::new(0));
    let leaf = ui
        .widgets()
        .leaf(
            CaptureProbe {
                active: active.clone(),
                capture_lost: capture_lost.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let mut node = leaf.node_interface().unwrap();
    let _window = ui.window("Disable capture", RECT, leaf).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(active.get());

    node.set_flags(WidgetOptions::NO_INTERACT).unwrap();
    ui.update(SIZE).unwrap();
    assert!(!active.get());
    assert_eq!(capture_lost.get(), 1);

    // Subsequent release and Cancel must not produce a second phantom CaptureLost.
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Cancel, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(capture_lost.get(), 1);
}

/// If an earlier sibling fails during MouseUp, an eventless recovery update still delivers CaptureLost.
#[test]
fn aborted_mouse_up_followed_by_eventless_recovery_delivers_capture_lost() {
    struct FailOnce(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for FailOnce {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 20 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.0.replace(false) {
                Err(NC_E_INVALID_ARG)
            } else {
                Ok(GeometryChange::NoChange)
            }
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct CaptureProbe {
        active: Rc<Cell<bool>>,
        capture_lost: Rc<Cell<u32>>,
    }
    impl neocogi_ui::LeafContent for CaptureProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            self.active.set(state.active);
            if matches!(event, WidgetEvent::CaptureLost) {
                self.capture_lost.set(self.capture_lost.get() + 1);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let fail = Rc::new(Cell::new(false));
    let active = Rc::new(Cell::new(false));
    let capture_lost = Rc::new(Cell::new(0));
    let first = ui.widgets().leaf(FailOnce(fail.clone()), WidgetOptions::NONE).unwrap();
    let second = ui
        .widgets()
        .leaf(
            CaptureProbe {
                active: active.clone(),
                capture_lost: capture_lost.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let _window = ui.window("Eventless recovery", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(active.get());

    fail.set(true);
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert!(active.get());

    // Recover with an ordinary eventless update (no Cancel or MouseDown).
    ui.update(SIZE).unwrap();
    assert!(!active.get());
    assert_eq!(capture_lost.get(), 1);
}

/// Opening a modal clears hover presentation on modal-blocked background widgets during paint.
#[test]
fn modal_open_clears_background_hover_during_paint() {
    struct HoverPaintProbe(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for HoverPaintProbe {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn paint(&mut self, state: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            self.0.set(state.hovered);
            Ok(())
        }
    }

    let (renderer, _) = renderer();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let painted_hovered = Rc::new(Cell::new(false));
    let leaf = ui.widgets().leaf(HoverPaintProbe(painted_hovered.clone()), WidgetOptions::NONE).unwrap();
    let window = ui.window("Hover paint", RECT, leaf).unwrap();
    let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.update(SIZE).unwrap();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    assert!(painted_hovered.get());

    let blocker = ui.widgets().button_unobserved("Modal").unwrap();
    let dialog = ui.dialog(window.as_com_ref(), "Dialog", RECT, blocker).unwrap();
    dialog.set_visibility(Visibility::Visible).unwrap();
    ui.update(SIZE).unwrap();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    assert!(!painted_hovered.get());
}

/// Cancel and modal open+close both clear WidgetUpdate.hovered on subsequent eventless updates.
#[test]
fn cancel_and_modal_close_clear_widget_update_hover() {
    struct HoverUpdateProbe(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for HoverUpdateProbe {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            self.0.set(state.hovered);
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let update_hovered = Rc::new(Cell::new(false));
    let leaf = ui.widgets().leaf(HoverUpdateProbe(update_hovered.clone()), WidgetOptions::NONE).unwrap();
    let window = ui.window("Hover update", RECT, leaf).unwrap();
    let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };

    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(update_hovered.get());

    // After Cancel, a subsequent eventless update must observe hovered == false.
    ui.input(UiInput::Cancel, "").unwrap();
    ui.update(SIZE).unwrap();
    ui.update(SIZE).unwrap();
    assert!(!update_hovered.get());

    // Re-hover, open modal, close modal without pointer movement -> eventless update sees hovered == false.
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(update_hovered.get());
    let blocker = ui.widgets().button_unobserved("Modal").unwrap();
    let dialog = ui.dialog(window.as_com_ref(), "Dialog", RECT, blocker).unwrap();
    dialog.set_visibility(Visibility::Visible).unwrap();
    ui.update(SIZE).unwrap();
    dialog.set_visibility(Visibility::Hidden).unwrap();
    ui.update(SIZE).unwrap();
    assert!(!update_hovered.get());
}

/// Opening a modal during a click handler clears WidgetPaint.clicked on the rendered frame.
#[test]
fn modal_open_on_click_clears_painted_clicked_state() {
    struct ClickPaintProbe {
        clicked_tx: std::sync::mpsc::Sender<()>,
        painted_clicked: Rc<Cell<bool>>,
    }
    impl neocogi_ui::LeafContent for ClickPaintProbe {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if state.clicked {
                let _ = self.clicked_tx.send(());
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, state: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            self.painted_clicked.set(state.clicked);
            Ok(())
        }
    }

    let (renderer, _) = renderer();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let (send, messages) = std::sync::mpsc::channel();
    let painted_clicked = Rc::new(Cell::new(true));
    let leaf = ui
        .widgets()
        .leaf(
            ClickPaintProbe {
                clicked_tx: send,
                painted_clicked: painted_clicked.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let window = ui.window("Clicked paint", RECT, leaf).unwrap();
    let blocker = ui.widgets().button_unobserved("Modal").unwrap();
    let dialog = ui.dialog(window.as_com_ref(), "Dialog", RECT, blocker).unwrap();
    let app = TestApp::new(dialog, messages, |dialog, ()| dialog.set_visibility(Visibility::Visible));

    let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };
    app.update(&ui, SIZE).unwrap();
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    app.update(&ui, SIZE).unwrap();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    assert!(!painted_clicked.get());
}

/// Aborting a partial multi-button MouseUp still invalidates capture and delivers CaptureLost on recovery.
#[test]
fn aborted_partial_multibutton_mouse_up_delivers_capture_lost() {
    struct FailOnce(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for FailOnce {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 20 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.0.replace(false) {
                Err(NC_E_INVALID_ARG)
            } else {
                Ok(GeometryChange::NoChange)
            }
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct CaptureProbe {
        active: Rc<Cell<bool>>,
        capture_lost: Rc<Cell<u32>>,
    }
    impl neocogi_ui::LeafContent for CaptureProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            self.active.set(state.active);
            if matches!(event, WidgetEvent::CaptureLost) {
                self.capture_lost.set(self.capture_lost.get() + 1);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let fail = Rc::new(Cell::new(false));
    let active = Rc::new(Cell::new(false));
    let capture_lost = Rc::new(Cell::new(0));
    let first = ui.widgets().leaf(FailOnce(fail.clone()), WidgetOptions::NONE).unwrap();
    let second = ui
        .widgets()
        .leaf(
            CaptureProbe {
                active: active.clone(),
                capture_lost: capture_lost.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let _window = ui.window("Multi-button recovery", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 3 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(active.get());

    // Fail during partial LEFT release while RIGHT remains held in capture.
    fail.set(true);
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert!(active.get());

    // Eventless recovery followed by RIGHT release must deliver CaptureLost once and clear active.
    ui.update(SIZE).unwrap();
    assert!(!active.get());
    assert_eq!(capture_lost.get(), 1);
    ui.input(UiInput::Up { position: pos, buttons: 2 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(capture_lost.get(), 1);
}

/// Aborting an earlier sibling during MouseDown leaves no phantom capture, drag, release, or CaptureLost.
#[test]
fn aborted_mouse_down_does_not_install_phantom_capture() {
    struct FailOnce(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for FailOnce {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 20 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.0.replace(false) {
                Err(NC_E_INVALID_ARG)
            } else {
                Ok(GeometryChange::NoChange)
            }
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct PressProbe {
        saw_active: Rc<Cell<bool>>,
        painted_active: Rc<Cell<bool>>,
        events: Rc<RefCell<Vec<&'static str>>>,
    }
    impl neocogi_ui::LeafContent for PressProbe {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if state.active {
                self.saw_active.set(true);
            }
            let tag = match event {
                WidgetEvent::Down { .. } => Some("down"),
                WidgetEvent::Drag { .. } => Some("drag"),
                WidgetEvent::Up { .. } => Some("up"),
                WidgetEvent::CaptureLost => Some("capture_lost"),
                _ => None,
            };
            if let Some(tag) = tag {
                self.events.borrow_mut().push(tag);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, state: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            if state.active {
                self.painted_active.set(true);
            }
            Ok(())
        }
    }

    let (renderer, _) = renderer();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let fail = Rc::new(Cell::new(false));
    let saw_active = Rc::new(Cell::new(false));
    let painted_active = Rc::new(Cell::new(false));
    let events = Rc::new(RefCell::new(Vec::new()));
    let first = ui.widgets().leaf(FailOnce(fail.clone()), WidgetOptions::NONE).unwrap();
    let second = ui
        .widgets()
        .leaf(
            PressProbe {
                saw_active: saw_active.clone(),
                painted_active: painted_active.clone(),
                events: events.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let _window = ui.window("Aborted press", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.update(SIZE).unwrap();

    // Fail before the target receives MouseDown.
    fail.set(true);
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));

    // Eventless recovery, drag, and release must never observe active, drag, up, or CaptureLost.
    ui.update(SIZE).unwrap();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    ui.input(UiInput::Pointer(Point { x: pos.x + 5, y: pos.y }), "").unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Up { position: Point { x: pos.x + 5, y: pos.y }, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(!saw_active.get());
    assert!(!painted_active.get());
    assert!(events.borrow().is_empty(), "unexpected events after aborted MouseDown: {:?}", events.borrow());
}

/// Disabling a captured widget via NO_INTERACT during its MouseUp traversal does not emit a spurious CaptureLost.
#[test]
fn sibling_disabling_captured_widget_during_mouse_up_does_not_emit_spurious_capture_lost() {
    struct Disabler {
        armed: Rc<Cell<bool>>,
        target: Rc<RefCell<Option<neocogi_com_sdk::WeakComBox<neocogi_ui::IWidgetAbi>>>>,
    }
    impl neocogi_ui::LeafContent for Disabler {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 20 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.armed.replace(false)
                && let Some(target) = self.target.borrow_mut().as_mut()
            {
                target.set_flags(WidgetOptions::NO_INTERACT)?;
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct ReleaseProbe {
        ups: Rc<Cell<u32>>,
        capture_lost: Rc<Cell<u32>>,
        painted_active: Rc<Cell<bool>>,
        painted_focused: Rc<Cell<bool>>,
    }
    impl neocogi_ui::LeafContent for ReleaseProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            match event {
                WidgetEvent::Up { .. } => self.ups.set(self.ups.get() + 1),
                WidgetEvent::CaptureLost => self.capture_lost.set(self.capture_lost.get() + 1),
                _ => {}
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, state: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            self.painted_active.set(state.active);
            self.painted_focused.set(state.focused);
            Ok(())
        }
    }

    let (renderer, _) = renderer();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let armed = Rc::new(Cell::new(false));
    let target_slot = Rc::new(RefCell::new(None));
    let ups = Rc::new(Cell::new(0));
    let capture_lost = Rc::new(Cell::new(0));
    let painted_active = Rc::new(Cell::new(true));
    let painted_focused = Rc::new(Cell::new(true));

    let first = ui
        .widgets()
        .leaf(
            Disabler {
                armed: armed.clone(),
                target: target_slot.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let second = ui
        .widgets()
        .leaf(
            ReleaseProbe {
                ups: ups.clone(),
                capture_lost: capture_lost.clone(),
                painted_active: painted_active.clone(),
                painted_focused: painted_focused.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    *target_slot.borrow_mut() = Some(second.node_interface().unwrap());

    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let _window = ui.window("Disable on release", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();

    // Arm the earlier sibling to set NO_INTERACT on the captured widget during its MouseUp update.
    armed.set(true);
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    assert_eq!(ups.get(), 1);
    assert_eq!(capture_lost.get(), 0);
    assert!(!painted_active.get());
    assert!(!painted_focused.get());

    // Follow-up update must not emit a spurious CaptureLost.
    ui.update(SIZE).unwrap();
    assert_eq!(capture_lost.get(), 0);
}

/// Disabling a target widget via NO_INTERACT during its MouseDown traversal pairs the observed press with CaptureLost and suppresses drag/release.
#[test]
fn sibling_disabling_target_during_mouse_down_pairs_press_with_capture_lost() {
    struct Disabler {
        armed: Rc<Cell<bool>>,
        target: Rc<RefCell<Option<neocogi_com_sdk::WeakComBox<neocogi_ui::IWidgetAbi>>>>,
    }
    impl neocogi_ui::LeafContent for Disabler {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 20 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.armed.replace(false)
                && let Some(target) = self.target.borrow_mut().as_mut()
            {
                target.set_flags(WidgetOptions::NO_INTERACT)?;
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct PressProbe {
        saw_active: Rc<Cell<bool>>,
        saw_focused: Rc<Cell<bool>>,
        painted_active: Rc<Cell<bool>>,
        painted_focused: Rc<Cell<bool>>,
        events: Rc<RefCell<Vec<&'static str>>>,
    }
    impl neocogi_ui::LeafContent for PressProbe {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if state.active {
                self.saw_active.set(true);
            }
            if state.focused {
                self.saw_focused.set(true);
            }
            let tag = match event {
                WidgetEvent::Down { .. } => Some("down"),
                WidgetEvent::Drag { .. } => Some("drag"),
                WidgetEvent::Up { .. } => Some("up"),
                WidgetEvent::CaptureLost => Some("capture_lost"),
                WidgetEvent::FocusLost => Some("focus_lost"),
                _ => None,
            };
            if let Some(tag) = tag {
                self.events.borrow_mut().push(tag);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, state: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            self.painted_active.set(state.active);
            self.painted_focused.set(state.focused);
            Ok(())
        }
    }

    let (renderer, _) = renderer();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let armed = Rc::new(Cell::new(false));
    let target_slot = Rc::new(RefCell::new(None));
    let saw_active = Rc::new(Cell::new(false));
    let saw_focused = Rc::new(Cell::new(false));
    let painted_active = Rc::new(Cell::new(true));
    let painted_focused = Rc::new(Cell::new(true));
    let events = Rc::new(RefCell::new(Vec::new()));

    let first = ui
        .widgets()
        .leaf(
            Disabler {
                armed: armed.clone(),
                target: target_slot.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let second = ui
        .widgets()
        .leaf(
            PressProbe {
                saw_active: saw_active.clone(),
                saw_focused: saw_focused.clone(),
                painted_active: painted_active.clone(),
                painted_focused: painted_focused.clone(),
                events: events.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    *target_slot.borrow_mut() = Some(second.node_interface().unwrap());

    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let _window = ui.window("Disable on press", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.update(SIZE).unwrap();

    // Arm the earlier sibling to set NO_INTERACT on the target during its MouseDown update.
    // Because ComNode refreshes properties after the node's update, the press is observed once
    // and then immediately torn down with paired FocusLost + CaptureLost before paint.
    armed.set(true);
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();

    // Follow-up drag and release must be suppressed with no further events.
    ui.input(UiInput::Pointer(Point { x: pos.x + 5, y: pos.y }), "").unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Up { position: Point { x: pos.x + 5, y: pos.y }, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(saw_active.get());
    assert!(saw_focused.get());
    assert!(!painted_active.get());
    assert!(!painted_focused.get());
    assert_eq!(*events.borrow(), vec!["down", "focus_lost", "capture_lost"]);
}

/// Hiding a window after an aborted MouseDown revokes the abandoned button so drag/release do not leak to a lower window.
#[test]
fn hiding_window_after_aborted_mouse_down_suppresses_drag_and_release_on_lower_window() {
    struct FailOnce(Rc<Cell<bool>>);
    impl neocogi_ui::LeafContent for FailOnce {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 20 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.0.replace(false) {
                Err(NC_E_INVALID_ARG)
            } else {
                Ok(GeometryChange::NoChange)
            }
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct PointerEventLog(Rc<RefCell<Vec<&'static str>>>);
    impl neocogi_ui::LeafContent for PointerEventLog {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 120, height: 100 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            let tag = match event {
                WidgetEvent::Down { .. } => Some("down"),
                WidgetEvent::Drag { .. } => Some("drag"),
                WidgetEvent::Up { .. } => Some("up"),
                WidgetEvent::CaptureLost => Some("capture_lost"),
                _ => None,
            };
            if let Some(tag) = tag {
                self.0.borrow_mut().push(tag);
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let lower_events = Rc::new(RefCell::new(Vec::new()));
    let lower_leaf = ui.widgets().leaf(PointerEventLog(lower_events.clone()), WidgetOptions::NONE).unwrap();
    let _lower = ui.window("Lower", RECT, lower_leaf).unwrap();

    let fail = Rc::new(Cell::new(false));
    let upper_events = Rc::new(RefCell::new(Vec::new()));
    let first = ui.widgets().leaf(FailOnce(fail.clone()), WidgetOptions::NONE).unwrap();
    let second = ui.widgets().leaf(PointerEventLog(upper_events.clone()), WidgetOptions::NONE).unwrap();
    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second, LinearEdge::new(LayoutTrack::Fixed { extent: 60 })).unwrap();
    let upper = ui.window("Upper", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.update(SIZE).unwrap();

    // Abort MouseDown on the upper window, then hide it before recovery.
    fail.set(true);
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    upper.set_visibility(Visibility::Hidden).unwrap();
    ui.update(SIZE).unwrap();

    // Drag and release for the abandoned press must not leak to the revealed lower window.
    ui.input(UiInput::Pointer(Point { x: pos.x + 5, y: pos.y }), "").unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Up { position: Point { x: pos.x + 5, y: pos.y }, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(upper_events.borrow().is_empty());
    assert!(lower_events.borrow().is_empty(), "leaked pointer events to lower window: {:?}", lower_events.borrow());
}

/// Opening a choice menu flushes FocusLost before widget dispatchers run, including when a dispatcher fails.
#[test]
fn choice_menu_open_flushes_focus_lost_before_widget_dispatch() {
    struct FocusTraceLeaf(Rc<RefCell<Vec<&'static str>>>);
    impl neocogi_ui::LeafContent for FocusTraceLeaf {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if matches!(event, WidgetEvent::FocusLost) {
                self.0.borrow_mut().push("focus_lost");
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct DispatchProbe {
        trace: Rc<RefCell<Vec<&'static str>>>,
        fail: bool,
    }
    impl neocogi_ui::events::MessageProcessor for DispatchProbe {
        type Message = ();
        fn handle(&mut self, (): ()) -> Result<(), NcStatus> {
            self.trace.borrow_mut().push("dispatch");
            if self.fail {
                Err(NC_E_INVALID_ARG)
            } else {
                Ok(())
            }
        }
    }

    for fail in [false, true] {
        let rt = runtime();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
        let trace = Rc::new(RefCell::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        let (composite, mut handle) = super::composite_fixture::Composite::build(
            &ui,
            DispatchProbe { trace: trace.clone(), fail },
            rx,
        );
        let leaf = ui.widgets().leaf(FocusTraceLeaf(trace.clone()), WidgetOptions::NONE).unwrap();
        handle.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
        let window = ui.window("Choice focus-loss order", RECT, composite.into_interface::<IWidgetAbi>().unwrap()).unwrap();
        ui.update(SIZE).unwrap();

        // Focus the leaf via pointer press.
        let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };
        ui.input(UiInput::Pointer(pos), "").unwrap();
        ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
        ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
        ui.update(SIZE).unwrap();
        assert!(trace.borrow().is_empty());

        // Queue private widget work and open a choice menu on the same update.
        let entries = [ChoiceMenuEntry::Choice { id: 1, label: MenuTextRange { first: 0, count: 1 } }];
        let mut menu = rt
            .query::<IChoiceMenusAbi>()
            .unwrap()
            .create_choice_menu(
                window.as_com_ref(),
                NcCopyFromBufferOffset::new(0, b"a"),
                NcCopyFromBufferOffset::new(0, &entries),
                ChoiceSelection::Selected(1),
                neocogi_com_sdk::NcValueRef::new(&EventBinding::Unobserved).unwrap(),
            )
            .unwrap();
        tx.send(()).unwrap();
        menu.show_at(Rect { x: RECT.x + 10, y: RECT.y + 80, width: 100, height: 24 }).unwrap();

        let result = ui.update(SIZE);
        if fail {
            assert_eq!(result, Err(NC_E_INVALID_ARG));
        } else {
            assert_eq!(result, Ok(()));
        }
        assert_eq!(*trace.borrow(), vec!["focus_lost", "dispatch"]);
    }
}

/// An application dispatcher returning Idle after revoking focus still flushes FocusLost before frame commit.
#[test]
fn idle_application_dispatcher_revoking_focus_flushes_before_commit() {
    struct FocusTraceLeaf(Rc<RefCell<Vec<&'static str>>>);
    impl neocogi_ui::LeafContent for FocusTraceLeaf {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if matches!(event, WidgetEvent::FocusLost) {
                self.0.borrow_mut().push("focus_lost");
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    #[com_object(interfaces(IApplicationDispatcher), ownership = exclusive)]
    struct IdleRevoker {
        armed: Rc<Cell<bool>>,
        window: ComPtr<IWindowAbi>,
    }
    impl IApplicationDispatcher for IdleRevoker {
        fn input_boundary(&mut self, _: InputBoundary) -> Result<(), NcStatus> {
            Ok(())
        }
        fn dispatch_next(&mut self) -> Result<ApplicationDispatch, NcStatus> {
            if self.armed.replace(false) {
                self.window.set_options(WindowOptions::FRAME | WindowOptions::DISABLED)?;
            }
            Ok(ApplicationDispatch::Idle)
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let leaf = ui.widgets().leaf(FocusTraceLeaf(trace.clone()), WidgetOptions::NONE).unwrap();
    let window = ui.window("Idle app revoke", RECT, leaf).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(trace.borrow().is_empty());

    let armed = Rc::new(Cell::new(true));
    let dispatcher = IdleRevoker::into_local_box(IdleRevoker { armed, window });
    let dispatcher = dispatcher.into_interface::<IApplicationDispatcherAbi>().unwrap();
    ui.update_with_events(SIZE, dispatcher.as_com_ref()).unwrap();
    assert_eq!(*trace.borrow(), vec!["focus_lost"]);
}

/// A choice owner can request opening or expire in either input hook.
#[test]
fn input_hooks_settle_choice_intent_and_lifetime_before_routing() {
    #[com_object(interfaces(IApplicationDispatcher), ownership = exclusive)]
    struct ChoiceDuringInput {
        choice: Option<ComPtr<IChoiceMenuAbi>>,
        at_begin: bool,
        open: bool,
    }

    impl IApplicationDispatcher for ChoiceDuringInput {
        fn input_boundary(&mut self, boundary: InputBoundary) -> Result<(), NcStatus> {
            if matches!(boundary, InputBoundary::Begin { .. }) == self.at_begin {
                let choice = self.choice.take();
                if self.open && let Some(mut choice) = choice {
                    choice.show_at(Rect { x: RECT.x + 10, y: RECT.y + 80, width: 100, height: 24 })?;
                }
            }
            Ok(())
        }
        fn dispatch_next(&mut self) -> Result<ApplicationDispatch, NcStatus> {
            Ok(ApplicationDispatch::Idle)
        }
    }

    for (at_begin, open, expected) in [(true, true, ""), (false, true, "first"), (true, false, "firstsecond"), (false, false, "second")] {
        let rt = runtime();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
        let textbox = ui.widgets().textbox_unobserved("").unwrap();
        let handle = textbox.handle();
        let widget = textbox.node_interface().unwrap();
        let window = ui.window("Editor", RECT, textbox).unwrap();
        let item = ChoiceMenuEntry::Choice { id: 1, label: MenuTextRange { first: 0, count: 1 } };
        let mut choice = rt.query::<IChoiceMenusAbi>().unwrap().create_choice_menu(
            window.as_com_ref(),
            NcCopyFromBufferOffset::new(0, b"a"),
            NcCopyFromBufferOffset::new(0, &[item]),
            ChoiceSelection::Selected(1),
            neocogi_com_sdk::NcValueRef::new(&EventBinding::Unobserved).unwrap(),
        ).unwrap();
        ui.update(SIZE).unwrap();
        window.focus_widget(widget.as_com_ref()).unwrap();
        ui.update(SIZE).unwrap();
        if !open {
            choice.show_at(Rect { x: RECT.x + 10, y: RECT.y + 80, width: 100, height: 24 }).unwrap();
            ui.update(SIZE).unwrap();
        }
        let _retained = open.then(|| choice.clone());
        ui.input(UiInput::Text, "first").unwrap();
        ui.input(UiInput::Text, "second").unwrap();
        let owner = ChoiceDuringInput { choice: Some(choice), at_begin, open };
        let dispatcher = ChoiceDuringInput::into_box(owner).query::<IApplicationDispatcherAbi>().unwrap();
        ui.update_with_events(SIZE, dispatcher.as_com_ref()).unwrap();
        assert_eq!(handle.text().unwrap(), expected, "at_begin={at_begin}, open={open}");
        assert_eq!(matches!(ui.text_input_area().unwrap(), TextInputArea::Area(_)), !open);
    }
}

/// A native surface setter has to place the root before the already-consumed press routes.
#[test]
fn begin_window_rect_edit_settles_before_routing() {
    #[com_object(interfaces(IApplicationDispatcher), ownership = exclusive)]
    struct MoveOnBegin(ComPtr<IWindowAbi>, Rect);

    impl IApplicationDispatcher for MoveOnBegin {
        fn input_boundary(&mut self, boundary: InputBoundary) -> Result<(), NcStatus> {
            if matches!(boundary, InputBoundary::Begin { .. }) {
                self.0.set_rect(self.1)?;
            }
            Ok(())
        }
        fn dispatch_next(&mut self) -> Result<ApplicationDispatch, NcStatus> {
            Ok(ApplicationDispatch::Idle)
        }
    }

    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let probe = Rc::new(WidgetProbe::default());
    let root = RetainingWidget::into_box(RetainingWidget { button: button(&rt), runtime: rt, probe: probe.clone() });
    let original = Rect { x: 20, y: 20, width: 100, height: 100 };
    let moved = Rect { x: 240, y: 20, ..original };
    let window = ui.window("move before routing", original, root.query::<IWidgetAbi>().unwrap()).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Down { position: Point { x: moved.x + 15, y: moved.y + 15 }, buttons: 1 }, "").unwrap();
    let owner = MoveOnBegin::into_box(MoveOnBegin(window, moved)).query::<IApplicationDispatcherAbi>().unwrap();
    ui.update_with_events(SIZE, owner.as_com_ref()).unwrap();
    assert!(probe.events.borrow().iter().any(|event| matches!(event, WidgetEvent::Down { buttons: 1, .. })), "{:?}", probe.events.borrow());
}

/// A widget dispatcher returning Ok(false) after revoking focus flushes FocusLost before later dispatchers run.
#[test]
fn idle_widget_dispatcher_revoking_focus_flushes_before_later_dispatchers() {
    struct FocusTraceLeaf(Rc<RefCell<Vec<&'static str>>>);
    impl neocogi_ui::LeafContent for FocusTraceLeaf {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if matches!(event, WidgetEvent::FocusLost) {
                self.0.borrow_mut().push("focus_lost");
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    #[com_object(interfaces(IWidget, IContainerLayout, IWidgetDispatcher), ownership = exclusive)]
    struct IdleWidgetRevoker {
        shell: neocogi_ui::OwnedWidget<neocogi_ui::LinearAbi>,
        layout: WeakComBox<IContainerLayoutAbi>,
        armed: Rc<Cell<bool>>,
        window: Rc<RefCell<Option<ComPtr<IWindowAbi>>>>,
        choice: Option<ComPtr<IChoiceMenuAbi>>,
        trace: Rc<RefCell<Vec<&'static str>>>,
    }
    impl IWidget for IdleWidgetRevoker {
        fn host(&self) -> Result<ComPtr<IWidgetHostAbi>, NcStatus> {
            self.shell.node_interface()?.host()
        }
        fn mount(&mut self) -> Result<(), NcStatus> {
            self.shell.node_interface()?.mount()
        }
        fn properties(&self) -> Result<WidgetProperties, NcStatus> {
            self.shell.node_interface()?.properties()
        }
        fn requested_flags(&self) -> Result<WidgetOptions, NcStatus> {
            self.shell.node_interface()?.requested_flags()
        }
        fn set_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
            self.shell.node_interface()?.set_flags(flags)
        }
        fn clear_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
            self.shell.node_interface()?.clear_flags(flags)
        }
        fn replace_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
            self.shell.node_interface()?.replace_flags(flags)
        }
        fn take_change(&mut self) -> Result<GeometryChange, NcStatus> {
            self.shell.node_interface()?.take_change()
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, text: NcCopyFromBufferOffset<'_, u8>) -> Result<GeometryChange, NcStatus> {
            self.shell.node_interface()?.update(state, event, text)
        }
        fn paint(&mut self, scope: PaintScope, state: WidgetPaint, painter: ComRef<'_, IPainterAbi>) -> Result<(), NcStatus> {
            self.shell.node_interface()?.paint(scope, state, painter)
        }
    }
    impl IContainerLayout for IdleWidgetRevoker {
        fn children(&self) -> Result<ComPtr<IChildrenAbi>, NcStatus> {
            self.layout.children()
        }
        fn measure(&mut self, scope: LayoutScope, limits: LayoutLimits, service: ComRef<'_, ILayoutServiceAbi>) -> Result<Size, NcStatus> {
            self.layout.measure(scope, limits, service)
        }
        fn place(&mut self, scope: LayoutScope, content: Size, service: ComRef<'_, ILayoutServiceAbi>) -> Result<ContainerGeometry, NcStatus> {
            self.layout.place(scope, content, service)
        }
        fn accepts_event(&self, event: WidgetEvent, text: NcCopyFromBufferOffset<'_, u8>) -> Result<bool, NcStatus> {
            self.layout.accepts_event(event, text)
        }
    }
    impl IWidgetDispatcher for IdleWidgetRevoker {
        fn dispatch_next(&mut self) -> Result<bool, NcStatus> {
            if self.armed.replace(false) {
                self.trace.borrow_mut().push("revoker");
                if let Some(menu) = self.choice.as_mut() {
                    menu.show_at(Rect { x: RECT.x + 10, y: RECT.y + 80, width: 100, height: 24 })?;
                } else if let Some(window) = self.window.borrow_mut().as_mut() {
                    window.set_options(WindowOptions::FRAME | WindowOptions::DISABLED)?;
                }
            }
            Ok(false)
        }
    }
    struct LaterDispatch(Rc<RefCell<Vec<&'static str>>>);
    impl neocogi_ui::events::MessageProcessor for LaterDispatch {
        type Message = ();
        fn handle(&mut self, (): ()) -> Result<(), NcStatus> {
            self.0.borrow_mut().push("later_dispatch");
            Ok(())
        }
    }

    for open_choice in [false, true] {
        let rt = runtime();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
        let trace = Rc::new(RefCell::new(Vec::new()));
        let armed = Rc::new(Cell::new(false));
        let window_slot = Rc::new(RefCell::new(None));
        let col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
        let mut column = col.handle();
        let window = ui.window("Idle widget revoke", RECT, col).unwrap();
        let choice = open_choice.then(|| {
            let entries = [ChoiceMenuEntry::Choice { id: 1, label: MenuTextRange { first: 0, count: 1 } }];
            rt.query::<IChoiceMenusAbi>().unwrap().create_choice_menu(
                window.as_com_ref(),
                NcCopyFromBufferOffset::new(0, b"a"),
                NcCopyFromBufferOffset::new(0, &entries),
                ChoiceSelection::Selected(1),
                neocogi_com_sdk::NcValueRef::new(&EventBinding::Unobserved).unwrap(),
            ).unwrap()
        });
        *window_slot.borrow_mut() = Some(window);

        let shell = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
        let layout = shell.node_interface().unwrap().query().unwrap();
        let first = IdleWidgetRevoker::into_local_box(IdleWidgetRevoker {
            shell, layout, armed: armed.clone(), window: window_slot, choice, trace: trace.clone(),
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let (second, mut second_handle) = super::composite_fixture::Composite::build(&ui, LaterDispatch(trace.clone()), rx);
        let leaf = ui.widgets().leaf(FocusTraceLeaf(trace.clone()), WidgetOptions::NONE).unwrap();
        second_handle.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
        column.insert(0, first.into_interface::<IWidgetAbi>().unwrap(), LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
        column.insert(1, second.into_interface::<IWidgetAbi>().unwrap(), LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
        ui.update(SIZE).unwrap();

        let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
        ui.input(UiInput::Pointer(pos), "").unwrap();
        ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
        ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
        ui.update(SIZE).unwrap();
        assert!(trace.borrow().is_empty());
        armed.set(true);
        tx.send(()).unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(*trace.borrow(), vec!["revoker", "focus_lost", "later_dispatch"]);
    }
}

/// An idle widget dispatcher mutating NO_INTERACT on a focused/captured leaf settles FocusLost and CaptureLost before later dispatchers.
#[test]
fn idle_widget_dispatcher_no_interact_settles_before_later_dispatchers() {
    struct LifecycleLeaf(Rc<RefCell<Vec<&'static str>>>);
    impl neocogi_ui::LeafContent for LifecycleLeaf {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            match event {
                WidgetEvent::FocusLost => self.0.borrow_mut().push("focus_lost"),
                WidgetEvent::CaptureLost => self.0.borrow_mut().push("capture_lost"),
                _ => {}
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    #[com_object(interfaces(IWidget, IContainerLayout, IWidgetDispatcher), ownership = exclusive)]
    struct IdleFlagSetter {
        shell: neocogi_ui::OwnedWidget<neocogi_ui::LinearAbi>,
        layout: WeakComBox<IContainerLayoutAbi>,
        armed: Rc<Cell<bool>>,
        target: Rc<RefCell<Option<WeakComBox<IWidgetAbi>>>>,
        trace: Rc<RefCell<Vec<&'static str>>>,
    }
    impl IWidget for IdleFlagSetter {
        fn host(&self) -> Result<ComPtr<IWidgetHostAbi>, NcStatus> {
            self.shell.node_interface()?.host()
        }
        fn mount(&mut self) -> Result<(), NcStatus> {
            self.shell.node_interface()?.mount()
        }
        fn properties(&self) -> Result<WidgetProperties, NcStatus> {
            self.shell.node_interface()?.properties()
        }
        fn requested_flags(&self) -> Result<WidgetOptions, NcStatus> {
            self.shell.node_interface()?.requested_flags()
        }
        fn set_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
            self.shell.node_interface()?.set_flags(flags)
        }
        fn clear_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
            self.shell.node_interface()?.clear_flags(flags)
        }
        fn replace_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
            self.shell.node_interface()?.replace_flags(flags)
        }
        fn take_change(&mut self) -> Result<GeometryChange, NcStatus> {
            self.shell.node_interface()?.take_change()
        }
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, text: NcCopyFromBufferOffset<'_, u8>) -> Result<GeometryChange, NcStatus> {
            self.shell.node_interface()?.update(state, event, text)
        }
        fn paint(&mut self, scope: PaintScope, state: WidgetPaint, painter: ComRef<'_, IPainterAbi>) -> Result<(), NcStatus> {
            self.shell.node_interface()?.paint(scope, state, painter)
        }
    }
    impl IContainerLayout for IdleFlagSetter {
        fn children(&self) -> Result<ComPtr<IChildrenAbi>, NcStatus> {
            self.layout.children()
        }
        fn measure(&mut self, scope: LayoutScope, limits: LayoutLimits, service: ComRef<'_, ILayoutServiceAbi>) -> Result<Size, NcStatus> {
            self.layout.measure(scope, limits, service)
        }
        fn place(&mut self, scope: LayoutScope, content: Size, service: ComRef<'_, ILayoutServiceAbi>) -> Result<ContainerGeometry, NcStatus> {
            self.layout.place(scope, content, service)
        }
        fn accepts_event(&self, event: WidgetEvent, text: NcCopyFromBufferOffset<'_, u8>) -> Result<bool, NcStatus> {
            self.layout.accepts_event(event, text)
        }
    }
    impl IWidgetDispatcher for IdleFlagSetter {
        fn dispatch_next(&mut self) -> Result<bool, NcStatus> {
            if self.armed.replace(false)
                && let Some(target) = self.target.borrow_mut().as_mut()
            {
                self.trace.borrow_mut().push("revoker");
                target.set_flags(WidgetOptions::NO_INTERACT)?;
            }
            Ok(false)
        }
    }
    struct LaterDispatch(Rc<RefCell<Vec<&'static str>>>);
    impl neocogi_ui::events::MessageProcessor for LaterDispatch {
        type Message = ();
        fn handle(&mut self, (): ()) -> Result<(), NcStatus> {
            self.0.borrow_mut().push("later_dispatch");
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let armed = Rc::new(Cell::new(false));
    let target_slot = Rc::new(RefCell::new(None));

    let shell = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let layout = shell.node_interface().unwrap().query().unwrap();
    let first = IdleFlagSetter::into_local_box(IdleFlagSetter {
        shell,
        layout,
        armed: armed.clone(),
        target: target_slot.clone(),
        trace: trace.clone(),
    });

    let (tx, rx) = std::sync::mpsc::channel();
    let (second, mut second_handle) = super::composite_fixture::Composite::build(&ui, LaterDispatch(trace.clone()), rx);
    let leaf = ui.widgets().leaf(LifecycleLeaf(trace.clone()), WidgetOptions::NONE).unwrap();
    *target_slot.borrow_mut() = Some(leaf.node_interface().unwrap());
    second_handle.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();

    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, first.into_interface::<IWidgetAbi>().unwrap(), LinearEdge::new(LayoutTrack::Fixed { extent: 20 })).unwrap();
    col.insert(1, second.into_interface::<IWidgetAbi>().unwrap(), LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let _window = ui.window("Geometry-only revoke", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 60 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(trace.borrow().is_empty());

    armed.set(true);
    tx.send(()).unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(*trace.borrow(), vec!["revoker", "focus_lost", "capture_lost", "later_dispatch"]);
}

/// An earlier choice menu's popup-dismissal error is returned first before visiting a later choice menu.
#[test]
fn choice_menu_sync_returns_first_dismissal_error_before_later_controller() {
    #[com_object(interfaces(IEventReceiver))]
    struct FailingDismissal;
    impl IEventReceiver for FailingDismissal {
        fn post(
            &mut self,
            _: neocogi_com_sdk::NcValueRef<'_, EventOrigin>,
            event: neocogi_com_sdk::ComBox<IEventAbi>,
        ) -> Result<(), (NcStatus, neocogi_com_sdk::ComBox<IEventAbi>)> {
            Err((NC_E_INVALID_ARG, event))
        }
    }

    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let win_a = ui.window("Win A", RECT, ui.widgets().button_unobserved("A").unwrap()).unwrap();
    let win_b = ui
        .window("Win B", Rect { x: 200, y: 10, width: 160, height: 120 }, ui.widgets().button_unobserved("B").unwrap())
        .unwrap();
    ui.update(SIZE).unwrap();

    let entries = [ChoiceMenuEntry::Choice { id: 1, label: MenuTextRange { first: 0, count: 1 } }];
    let mut choice_a = rt
        .query::<IChoiceMenusAbi>()
        .unwrap()
        .create_choice_menu(
            win_a.as_com_ref(),
            NcCopyFromBufferOffset::new(0, b"a"),
            NcCopyFromBufferOffset::new(0, &entries),
            ChoiceSelection::Selected(1),
            neocogi_com_sdk::NcValueRef::new(&EventBinding::Unobserved).unwrap(),
        )
        .unwrap();
    let mut choice_b = rt
        .query::<IChoiceMenusAbi>()
        .unwrap()
        .create_choice_menu(
            win_b.as_com_ref(),
            NcCopyFromBufferOffset::new(0, b"b"),
            NcCopyFromBufferOffset::new(0, &entries),
            ChoiceSelection::Selected(1),
            neocogi_com_sdk::NcValueRef::new(&EventBinding::Unobserved).unwrap(),
        )
        .unwrap();

    let receiver = FailingDismissal::into_local(FailingDismissal).query::<IEventReceiverAbi>().unwrap();
    let mut regular_popup = ui
        .popup_with_queue(win_a.as_com_ref(), "P", ui.widgets().button_unobserved("P").unwrap(), Some(receiver.as_com_ref()))
        .unwrap();
    regular_popup
        .show_at(Rect { x: RECT.x + 10, y: RECT.y + 40, width: 80, height: 24 })
        .unwrap();
    ui.update(SIZE).unwrap();

    choice_a.show_at(Rect { x: RECT.x + 10, y: RECT.y + 70, width: 80, height: 24 }).unwrap();
    choice_b.show_at(Rect { x: 210, y: 70, width: 80, height: 24 }).unwrap();
    win_b.set_visibility(Visibility::Hidden).unwrap();

    // First update must surface A's popup-dismissal error, not B's hidden-owner UI_E_POLICY.
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    // Retry visits B (and does not replay A's already-drained dismissal error).
    assert_eq!(ui.update(SIZE), Err(UI_E_POLICY));
}

/// A failing ChoiceMenu event receiver still hides the choice popup on item selection.
#[test]
fn choice_menu_submit_error_still_hides_popup() {
    #[com_object(interfaces(IEventReceiver))]
    struct FailingChoiceReceiver;
    impl IEventReceiver for FailingChoiceReceiver {
        fn post(
            &mut self,
            _: neocogi_com_sdk::NcValueRef<'_, EventOrigin>,
            event: neocogi_com_sdk::ComBox<IEventAbi>,
        ) -> Result<(), (NcStatus, neocogi_com_sdk::ComBox<IEventAbi>)> {
            Err((NC_E_INVALID_ARG, event))
        }
    }

    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let window = ui.window("Choice error", RECT, ui.widgets().button_unobserved("W").unwrap()).unwrap();
    ui.update(SIZE).unwrap();

    let entries = [
        ChoiceMenuEntry::Choice { id: 1, label: MenuTextRange { first: 0, count: 1 } },
        ChoiceMenuEntry::Choice { id: 2, label: MenuTextRange { first: 1, count: 1 } },
    ];
    let receiver = FailingChoiceReceiver::into_local(FailingChoiceReceiver)
        .query::<IEventReceiverAbi>()
        .unwrap();
    let binding = EventBinding::from_queue(Some(receiver.as_com_ref())).unwrap();
    let mut menu = rt
        .query::<IChoiceMenusAbi>()
        .unwrap()
        .create_choice_menu(
            window.as_com_ref(),
            NcCopyFromBufferOffset::new(0, b"ab"),
            NcCopyFromBufferOffset::new(0, &entries),
            ChoiceSelection::Selected(1),
            neocogi_com_sdk::NcValueRef::new(&binding).unwrap(),
        )
        .unwrap();
    menu.show_at(Rect { x: RECT.x + 10, y: RECT.y + 40, width: 100, height: 24 }).unwrap();
    ui.update(SIZE).unwrap();

    // Select the second item via keyboard; submit fails with NC_E_INVALID_ARG, yet popup closes.
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::End,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }),
        "",
    )
    .unwrap();
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Enter,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }),
        "",
    )
    .unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(menu.selection().unwrap(), ChoiceSelection::Selected(2));

    // Because the popup already closed, subsequent Home+Enter cannot re-select item 1 or re-trigger post().
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Home,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }),
        "",
    )
    .unwrap();
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Enter,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }),
        "",
    )
    .unwrap();
    assert_eq!(ui.update(SIZE), Ok(()));
    assert_eq!(menu.selection().unwrap(), ChoiceSelection::Selected(2));
}

/// WidgetFactory::leaf rejects invalid KEYBOARD bits at construction and forbids creation during measure/paint.
#[test]
fn leaf_factory_enforces_mutation_phase_and_validates_properties_at_construction() {
    struct InvalidKeyboardLeaf;
    impl neocogi_ui::LeafContent for InvalidKeyboardLeaf {
        const KEYBOARD: u16 = 0x8000;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 10, height: 10 })
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct TooltipFrameLeaf;
    impl neocogi_ui::LeafContent for TooltipFrameLeaf {
        const FRAME: neocogi_ui::WidgetFrame = neocogi_ui::WidgetFrame::Tooltip;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 10, height: 10 })
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    struct PhaseProbe {
        factory: neocogi_ui::WidgetFactory,
        measure_status: Rc<Cell<Option<NcStatus>>>,
    }
    impl neocogi_ui::LeafContent for PhaseProbe {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            self.measure_status
                .set(Some(self.factory.leaf(TooltipFrameLeaf, WidgetOptions::NONE).err().unwrap()));
            Ok(Size { width: 20, height: 20 })
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    assert!(matches!(
        ui.widgets().leaf(InvalidKeyboardLeaf, WidgetOptions::NONE),
        Err(NC_E_INVALID_ARG)
    ));
    // WidgetFrame::Tooltip (19) must now pass both construction and mount validation.
    let tooltip_leaf = ui.widgets().leaf(TooltipFrameLeaf, WidgetOptions::NONE).unwrap();
    let _tooltip_window = ui.window("Tooltip frame", RECT, tooltip_leaf).unwrap();

    let measure_status = Rc::new(Cell::new(None));
    let probe = ui
        .widgets()
        .leaf(
            PhaseProbe {
                factory: ui.widgets().clone(),
                measure_status: measure_status.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let _window = ui.window("Phase probe", RECT, probe).unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(measure_status.get(), Some(UI_E_BUSY));
}

/// Slider with NO_POINTER_FOCUS drags cleanly without stealing focus, and focused sliders ignore uncaptured drags.
#[test]
fn slider_no_pointer_focus_drags_and_focused_slider_ignores_uncaptured_drag() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let editor = ui.widgets().textbox_unobserved("hi").unwrap();
    let editor_handle = editor.handle();
    let editor_node = editor.node_interface().unwrap();
    let slider = ui
        .widgets()
        .slider_unobserved(neocogi_ui::SliderOptions {
            value: 0.0,
            low: 0.0,
            high: 100.0,
            step: 1.0,
            precision: 0,
        })
        .unwrap();
    let slider_handle = slider.handle();
    let mut slider_node = slider.node_interface().unwrap();
    slider_node.set_flags(WidgetOptions::NO_POINTER_FOCUS).unwrap();

    let mut col = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    col.insert(0, editor, LinearEdge::new(LayoutTrack::Fixed { extent: 28 })).unwrap();
    col.insert(1, slider, LinearEdge::new(LayoutTrack::Fixed { extent: 28 })).unwrap();
    let window = ui.window("Slider drag", RECT, col).unwrap();
    ui.update(SIZE).unwrap();

    // Focus the textbox, then drag the NO_POINTER_FOCUS slider.
    window.focus_widget(editor_node.as_com_ref()).unwrap();
    ui.update(SIZE).unwrap();
    let start = Point { x: RECT.x + 20, y: RECT.y + 66 };
    let end = Point { x: RECT.x + 100, y: RECT.y + 66 };
    ui.input(UiInput::Pointer(start), "").unwrap();
    ui.input(UiInput::Down { position: start, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Pointer(end), "").unwrap();
    ui.input(UiInput::Up { position: end, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    let after_drag = slider_handle.value().unwrap();
    assert!(after_drag > 20.0, "NO_POINTER_FOCUS slider must adjust on drag, got {after_drag}");

    // Textbox must still own keyboard focus.
    ui.input(UiInput::Text, "!").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(editor_handle.text().unwrap(), "hi!");

    // Now allow focus on slider, focus it, press outside on inert background, and drag across slider.
    slider_node.clear_flags(WidgetOptions::NO_POINTER_FOCUS).unwrap();
    ui.update(SIZE).unwrap();
    window.focus_widget(slider_node.as_com_ref()).unwrap();
    ui.update(SIZE).unwrap();
    let outside = Point { x: RECT.x + RECT.width + 50, y: RECT.y + 66 };
    ui.input(UiInput::Pointer(outside), "").unwrap();
    ui.input(UiInput::Down { position: outside, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Pointer(start), "").unwrap();
    ui.input(UiInput::Up { position: start, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(slider_handle.value().unwrap(), after_drag, "uncaptured drag must not move focused slider");
}

/// Shift+Click inside an already-active inline numeric editor preserves the in-progress buffer.
#[test]
fn shift_click_inside_active_numeric_edit_preserves_buffer() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let number = ui
        .widgets()
        .number_unobserved(neocogi_ui::NumberOptions {
            value: 10.0,
            step: 1.0,
            precision: 0,
        })
        .unwrap();
    let number_handle = number.handle();
    let _window = ui.window("Numeric shift click", RECT, number).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: RECT.x + 30, y: RECT.y + 40 };
    // Shift+Click enters inline editing.
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Shift,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 4,
        }),
        "",
    )
    .unwrap();
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();

    // Type a new digit and Shift+Click again while editing; buffer must NOT reset to "10".
    ui.input(UiInput::Text, "5").unwrap();
    ui.input(UiInput::Down { position: Point { x: pos.x - 10, y: pos.y }, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Up { position: Point { x: pos.x - 10, y: pos.y }, buttons: 1 }, "").unwrap();
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Enter,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }),
        "",
    )
    .unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(number_handle.value().unwrap(), 105.0);
}

/// Escape dismissing a popup returns the earlier PopupDismissed transport error before a failing FocusLost callback,
/// and never leaks that transport error into a subsequent retry update.
#[test]
fn escape_popup_dismissal_returns_transport_error_before_failing_focus_lost() {
    #[com_object(interfaces(IEventReceiver))]
    struct CountingFailingDismissal(Rc<Cell<usize>>);
    impl IEventReceiver for CountingFailingDismissal {
        fn post(
            &mut self,
            _: neocogi_com_sdk::NcValueRef<'_, EventOrigin>,
            event: neocogi_com_sdk::ComBox<IEventAbi>,
        ) -> Result<(), (NcStatus, neocogi_com_sdk::ComBox<IEventAbi>)> {
            self.0.set(self.0.get() + 1);
            Err((NC_E_INVALID_ARG, event))
        }
    }

    struct FailOnceFocusLostLeaf {
        fail_once: Rc<Cell<bool>>,
        focus_lost_calls: Rc<Cell<usize>>,
    }
    impl neocogi_ui::LeafContent for FailOnceFocusLostLeaf {
        const KEYBOARD: u16 = 1;
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if matches!(event, WidgetEvent::FocusLost) {
                self.focus_lost_calls.set(self.focus_lost_calls.get() + 1);
                if self.fail_once.replace(false) {
                    return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
                }
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let window = ui.window("Escape owner", RECT, ui.widgets().button_unobserved("Bg").unwrap()).unwrap();
    ui.update(SIZE).unwrap();

    let dismissal_calls = Rc::new(Cell::new(0usize));
    let receiver = CountingFailingDismissal::into_local(CountingFailingDismissal(dismissal_calls.clone()))
        .query::<IEventReceiverAbi>()
        .unwrap();
    let fail_once = Rc::new(Cell::new(true));
    let focus_lost_calls = Rc::new(Cell::new(0usize));
    let leaf = ui
        .widgets()
        .leaf(
            FailOnceFocusLostLeaf {
                fail_once: fail_once.clone(),
                focus_lost_calls: focus_lost_calls.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();

    let binding = EventBinding::from_queue(Some(receiver.as_com_ref())).unwrap();
    let mut popup = rt
        .query::<IWindowManagerAbi>()
        .unwrap()
        .create_popup(
            window.as_com_ref(),
            NcCopyFromBufferOffset::new(0, b"escape-popup"),
            leaf.into_interface(),
            neocogi_com_sdk::NcValueRef::new(&binding).unwrap(),
        )
        .unwrap();
    popup.show_at(Rect { x: 40, y: 40, width: 120, height: 60 }).unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(popup.visibility().unwrap(), Visibility::Visible);

    // Focus the Tab-stop leaf inside the popup via click.
    let inside = Point { x: 60, y: 55 };
    ui.input(UiInput::Pointer(inside), "").unwrap();
    ui.input(UiInput::Down { position: inside, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Up { position: inside, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(focus_lost_calls.get(), 0);

    // Pressing Escape dismisses the popup (transport returns NC_E_INVALID_ARG) and queues FocusLost.
    // The first update must return NC_E_INVALID_ARG without running FocusLost yet.
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::Escape,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }),
        "",
    )
    .unwrap();
    assert_eq!(ui.update(SIZE).unwrap_err(), NC_E_INVALID_ARG);
    assert_eq!(popup.visibility().unwrap(), Visibility::Hidden, "popup must remain hidden after dismissal");
    assert_eq!(dismissal_calls.get(), 1, "dismissal receiver must be called once");
    assert_eq!(focus_lost_calls.get(), 0, "FocusLost must not supersede earlier dismissal error");

    // Retry invokes the deferred FocusLost, which fails once with NC_E_OUT_OF_RANGE.
    // The earlier NC_E_INVALID_ARG must not leak into this update.
    assert_eq!(ui.update(SIZE).unwrap_err(), neocogi_com_sdk::NC_E_OUT_OF_RANGE);
    assert_eq!(dismissal_calls.get(), 1);
    assert_eq!(focus_lost_calls.get(), 1);

    // Subsequent retry flushes FocusLost cleanly and succeeds.
    ui.update(SIZE).unwrap();
    assert_eq!(dismissal_calls.get(), 1);
    assert_eq!(focus_lost_calls.get(), 2);
}


/// Pointer submission settles both ports and retires the popup before widget updates.
#[test]
fn pointer_menu_settles_activation_and_dismissal_before_widget_update() {
    struct FailAfterActivation {
        posted: Rc<Cell<bool>>,
        calls: Rc<Cell<usize>>,
    }
    impl neocogi_ui::LeafContent for FailAfterActivation {
        fn measure(&self, _: neocogi_ui::LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 30 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if self.posted.get() {
                self.calls.set(self.calls.get() + 1);
                if self.calls.get() == 1 {
                    return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
                }
            }
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    for (activation_error, dismissal_error) in [
        (Some(NC_E_INVALID_ARG), Some(UI_E_BUSY)),
        (None, Some(UI_E_BUSY)),
        (None, None),
    ] {
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
        let posted = Rc::new(Cell::new(false));
        let ordinary_calls = Rc::new(Cell::new(0));
        let leaf = ui.widgets().leaf(FailAfterActivation { posted: posted.clone(), calls: ordinary_calls.clone() }, WidgetOptions::NONE).unwrap();
        let window = ui.window("Command owner", RECT, leaf).unwrap();
        let menus = ui.menus().unwrap();
        let builder = menus.create("Commands").unwrap();
        let (sender, messages) = std::sync::mpsc::channel();
        let activation = neocogi_ui::test_event_queue!(
            IMenuItemAbi, (), sender, |queue, _origin, event| {
                event.query_ref::<IActivatedEventAbi>()?;
                assert!(!queue.posted.replace(true), "activation must only be attempted once");
                if let Some(status) = queue.rejected {
                    return Err(status);
                }
            }, { posted: Rc<Cell<bool>> = posted.clone(), rejected: Option<NcStatus> = activation_error }
        ).unwrap();
        let _item = builder.item_with_queue("Run", Some(activation.as_com_ref())).unwrap();
        let dismissals = Rc::new(Cell::new(0));
        let (dismissal_sender, _dismissal_messages) = std::sync::mpsc::channel();
        let dismissal = neocogi_ui::test_event_queue!(
            IPopupAbi, (), dismissal_sender, |queue, _origin, event| {
                event.query_ref::<IPopupDismissedEventAbi>()?;
                assert!(queue.posted.get(), "activation must precede dismissal");
                queue.calls.set(queue.calls.get() + 1);
                if let Some(status) = queue.rejected {
                    return Err(status);
                }
            }, {
                posted: Rc<Cell<bool>> = posted.clone(), calls: Rc<Cell<usize>> = dismissals.clone(),
                rejected: Option<NcStatus> = dismissal_error,
            }
        ).unwrap();
        let mut popup = menus.popup_with_queue(window.as_com_ref(), &builder, Some(dismissal.as_com_ref())).unwrap();
        popup.show_at(Rect { x: 60, y: 60, width: 20, height: 20 }).unwrap();
        ui.update(SIZE).unwrap();
        let app = TestApp::new((popup.clone(), 0), messages, |state, ()| {
            assert_eq!(state.0.visibility()?, Visibility::Hidden);
            state.1 += 1;
            Ok(())
        });
        ui.input(UiInput::Down { position: Point { x: 70, y: 68 }, buttons: 1 }, "").unwrap();
        let earlier_error = activation_error.or(dismissal_error);
        let expected = earlier_error.unwrap_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
        assert_eq!(ui.update_with_events(SIZE, app.as_interface()), Err(expected));
        assert_eq!(popup.visibility(), Ok(Visibility::Hidden));
        assert_eq!(dismissals.get(), 1);
        assert_eq!(ordinary_calls.get(), usize::from(earlier_error.is_none()));
        assert_eq!(app.state().1, 0);

        let retry = ui.update_with_events(SIZE, app.as_interface());
        if earlier_error.is_some() {
            assert_eq!(retry, Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
            ui.update_with_events(SIZE, app.as_interface()).unwrap();
        } else {
            retry.unwrap();
        }
        assert_eq!(app.state().1, usize::from(activation_error.is_none()));
        assert_eq!(dismissals.get(), 1);
    }
}
