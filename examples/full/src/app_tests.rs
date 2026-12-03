//! Full application checks use the actual plugin graph, including GPU images and all theme choices.
use super::*;
use neocogi_ui_contracts::{abi::nodes::FontDialogField, events::testing::TestApp};

/// Reads the formatting of a byte through the public immutable snapshot.
fn writer_style_at(snapshot: &ComPtr<IRichTextSnapshotAbi>, byte: u64) -> Result<TextStyle, NcStatus> {
    let mut spans = neocogi_com_sdk::NcOutputBuffer::new();
    snapshot.style_spans(spans.output(0, snapshot.style_span_count()? as usize))?;
    spans.into_vec().into_iter().find(|span| byte < span.end_byte).map(|span| span.style).ok_or(NC_E_INVALID_ARG)
}

/// A routed toolbar activation formats a reversed selection once and restores editing focus.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and a native GPU window"]
fn packaged_full_font_dialog_accepts_and_cancels() {
    let (host, mut state, events) = create(crate::host_runtime()).unwrap();
    assert_eq!(state.font_dialog.add_face(
        NcCopyFromBufferOffset::new(0, &[0xff]),
        NcCopyFromBufferOffset::new(0, b"Regular"),
        NcCopyFromBufferOffset::new(0, &[0]),
        0,
    ), Err(NC_E_INVALID_ARG));
    let host = Rc::new(host);
    let size = host.window.size().unwrap();
    let app = TestApp::with_context(state, events, State::update, (host.clone(), size), |state, (host, size)| {
        state.apply_pending_changes(host, *size)
    }).with_input_boundary(|state, boundary, _| state.input_boundary(boundary));
    let start = std::time::Instant::now();
    let frame = || {
        app.state().frame(&host, size, start.elapsed().as_secs_f64()).unwrap();
        app.update(&host.ui, size).unwrap();
        app.state().after_update(&host, size).unwrap();
        pollster::block_on(render_frame(&host, size)).unwrap();
    };
    let key = |key, repeat| host.ui.input(UiInput::Key(KeyStroke {
        key, action: KeyAction::Pressed { repeat }, modifiers: 0,
    }), "").unwrap();
    let launch = || {
        let state = app.state();
        let (button, _) = state.inputs.buttons.iter().find(|(_, action)| matches!(action, Action::ChooseFont)).unwrap();
        let widget = button.query::<IWidgetAbi>().unwrap();
        state.rich_text_window.focus_widget(widget.as_com_ref()).unwrap();
        key(KeyCode::Enter, false);
    };
    let style_at = |snapshot: &ComPtr<IRichTextSnapshotAbi>, byte| writer_style_at(snapshot, byte).unwrap();
    let selection = TextSelection { anchor_byte: 9, caret_byte: 0 };
    app.state().rich_text.as_interface_mut().set_selection(selection).unwrap();
    let original = app.state().rich_text.as_interface().snapshot().unwrap();
    frame();
    launch();
    app.update(&host.ui, size).unwrap();
    app.state().font_dialog.focus(FontDialogField::Family).unwrap();
    key(KeyCode::Enter, false);
    key(KeyCode::Enter, true);
    app.update(&host.ui, size).unwrap();
    let finish_choice = || {
        let accepted_at = std::time::Instant::now();
        while app.state().font_dialog.active().unwrap() {
            assert!(accepted_at.elapsed() < std::time::Duration::from_secs(6), "font choice did not settle");
            frame();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    finish_choice();
    let snapshot = || app.state().rich_text.as_interface().snapshot().unwrap();
    let changed = snapshot();
    let TextFont::Custom(font) = style_at(&changed, 0).font else { panic!("exact font was not registered") };
    assert_eq!(changed.selection().unwrap(), selection);
    assert_eq!(style_at(&changed, 0), TextStyle { font: TextFont::Custom(font), ..style_at(&original, 0) });
    assert_eq!(changed.text().unwrap().to_string().unwrap(), original.text().unwrap().to_string().unwrap());
    assert!(changed.custom_font(font).unwrap().glyph_count().unwrap() > 90);
    assert!(app.state().rich_text.as_interface_mut().undo().unwrap());
    assert_eq!(style_at(&snapshot(), 0), style_at(&original, 0));
    assert!(!app.state().rich_text.as_interface_mut().undo().unwrap());
    assert!(app.state().rich_text.as_interface_mut().redo().unwrap());
    assert_eq!(style_at(&snapshot(), 0).font, TextFont::Custom(font));
    app.state().activate(Action::Theme(Theme::Windows95)).unwrap();
    frame();
    assert_eq!(style_at(&snapshot(), 0).font, TextFont::Custom(font));

    // Place a caret with the pointer and load a different sheet for subsequent input.
    let end = snapshot().text().unwrap().to_string().unwrap().len() as u64;
    assert_ne!(style_at(&snapshot(), end - 1).font, TextFont::Custom(font));
    let bounds = app.state().rich_text_window.snapshot().unwrap().rect;
    let point = Point { x: bounds.x + bounds.width - 45, y: bounds.y + bounds.height - 48 };
    let click_caret = || {
        host.ui.input(UiInput::Pointer(point), "").unwrap();
        host.ui.input(UiInput::Down { position: point, buttons: 1 }, "").unwrap();
        host.ui.input(UiInput::Up { position: point, buttons: 1 }, "").unwrap();
        app.update(&host.ui, size).unwrap();
        assert_eq!(snapshot().selection().unwrap(), TextSelection { anchor_byte: end, caret_byte: end });
    };
    click_caret();
    launch();
    app.update(&host.ui, size).unwrap();
    app.state().font_dialog.focus(FontDialogField::Family).unwrap();
    key(KeyCode::Home, false);
    key(KeyCode::Enter, false);
    app.update(&host.ui, size).unwrap();
    assert!(app.state().font_dialog.active().unwrap(), "this face has not been prepared yet");
    finish_choice();
    click_caret();
    host.ui.input(UiInput::Text, "N").unwrap();
    frame();
    assert!(snapshot().text().unwrap().to_string().unwrap().ends_with('N'));
    let TextFont::Custom(caret_font) = style_at(&snapshot(), end).font else { panic!("the new caret font did not persist") };
    assert_ne!(caret_font, font);

    // Cancel after the worker starts another face. Its late completion cannot format Writer.
    let before_cancel = snapshot();
    launch();
    app.update(&host.ui, size).unwrap();
    app.state().font_dialog.focus(FontDialogField::Family).unwrap();
    key(KeyCode::Home, false);
    app.update(&host.ui, size).unwrap();
    app.state().font_dialog.focus(FontDialogField::Size).unwrap();
    key(KeyCode::ArrowDown, false);
    key(KeyCode::Enter, false);
    app.update(&host.ui, size).unwrap();
    assert!(app.state().font_dialog.active().unwrap());
    app.state().after_update(&host, size).unwrap();
    key(KeyCode::Escape, false);
    frame();
    assert!(!app.state().font_dialog.active().unwrap());
    for _ in 0..4 { frame(); }
    let after_cancel = snapshot();
    assert_eq!(after_cancel.selection().unwrap(), before_cancel.selection().unwrap());
    assert_eq!(style_at(&after_cancel, 0), style_at(&before_cancel, 0));
    host.ui.input(UiInput::Text, "Y").unwrap();
    frame();
    assert_eq!(style_at(&snapshot(), end + 1).font, TextFont::Custom(caret_font));
    host.ui.close().unwrap();
    assert_eq!(app.state().font_dialog.open(), Err(neocogi_com_sdk::NC_E_DROPPED));
}

/// Publishes catalog rows, paints the selected face, and wheels the list without replacing the preview.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the packaged native plugin graph and a GPU window"]
fn packaged_full_font_dialog_scroll_keeps_live_preview() {
    let (host, mut state, events) = create(crate::host_runtime()).unwrap();
    let font = BundledFont::Sans.bytes(FONT_DIALOG_MAX_SOURCE_BYTES).unwrap();
    for index in 0..48 {
        let family = format!("Family {index:02}");
        state.font_dialog.add_face(
            NcCopyFromBufferOffset::new(0, family.as_bytes()),
            NcCopyFromBufferOffset::new(0, b"Regular"),
            NcCopyFromBufferOffset::new(0, &font),
            0,
        ).unwrap();
    }
    let host = Rc::new(host);
    let size = host.window.size().unwrap();
    let app = TestApp::with_context(state, events, State::update, (host.clone(), size), |state, (host, size)| {
        state.apply_pending_changes(host, *size)
    });
    app.state().activate(Action::ChooseFont).unwrap();
    let modal = app.state().font_dialog.window().unwrap().snapshot().unwrap().rect;
    let point = Point { x: modal.x + 24, y: modal.y + 116 };
    let start = std::time::Instant::now();
    let frame = || {
        let seconds = start.elapsed().as_secs_f64();
        app.state().frame(&host, size, seconds).unwrap();
        app.update(&host.ui, size).unwrap();
        app.state().after_update(&host, size).unwrap();
        pollster::block_on(render_frame(&host, size)).unwrap();
        app.state().font_dialog.preview_status().unwrap()
    };
    let mut revision = loop {
        let preview = frame();
        if preview.ready {
            break preview.revision;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(6), "missing preview");
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    host.ui.input(UiInput::Pointer(point), "").unwrap();
    for delta in [84, 84, 84, 84, -84, -84, -84, -84] {
        host.ui.input(UiInput::Scroll(Point { x: 0, y: delta }), "").unwrap();
        let preview = frame();
        assert_eq!(preview.revision, revision);
        assert!(preview.ready);
    }

    // Each selection change must publish a new ready image through the provider ABI.
    let mut change = |key| {
        host.ui.input(UiInput::Key(KeyStroke { key, action: KeyAction::Pressed { repeat: false }, modifiers: 0 }), "").unwrap();
        let started = std::time::Instant::now();
        loop {
            let preview = frame();
            if preview.revision > revision && preview.ready {
                revision = preview.revision;
                break;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(6), "changed choice did not refresh: {key:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    app.state().font_dialog.focus(FontDialogField::Style).unwrap();
    change(KeyCode::ArrowDown);
    app.state().font_dialog.focus(FontDialogField::Size).unwrap();
    change(KeyCode::ArrowDown);
    app.state().font_dialog.focus(FontDialogField::Family).unwrap();
    change(KeyCode::Home);
    change(KeyCode::End);
}

/// Exercise the same leaf constructor used by both scene viewports through actual UI routing.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and a native GPU window"]
fn packaged_full_viewport_wheel_routing() {
    /// Owns observations in a channel because the runtime exclusively owns the mounted content.
    struct WheelProbe(std::sync::mpsc::Sender<Point>);
    impl LeafContent for WheelProbe {
        /// Keep the leaf smaller than its window so layout cannot hide its hit target.
        fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 80, height: 24 })
        }
        /// Observe only scroll events admitted by the production pointer router and COM leaf.
        fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            if let WidgetEvent::Scroll { delta, .. } = event {
                assert!(!state.focused, "hovered wheel routing must not require keyboard focus");
                self.0.send(delta).unwrap();
            }
            Ok(GeometryChange::NoChange)
        }
        /// Routing assertions require no fixture-specific rendering operations.
        fn paint(&mut self, _: WidgetPaint, _: &mut Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }
    let (host, _state, _events) = create(crate::host_runtime()).unwrap();
    let ui = &host.ui;
    let size = host.window.size().unwrap();
    let (send, received) = std::sync::mpsc::channel();
    let leaf = viewport(ui, WheelProbe(send)).unwrap();
    let mut observed = leaf.handle();
    let window = ui.window("Wheel routing", rect(10, 10, 200, 100), leaf).unwrap();
    window
        .set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE)
        .unwrap();
    window.raise().unwrap();
    ui.update(size).unwrap();
    ui.input(UiInput::Pointer(Point { x: 30, y: 30 }), "").unwrap();
    for delta in [Point { x: 0, y: -30 }, Point { x: 0, y: 30 }, Point { x: 1, y: 0 }] {
        ui.input(UiInput::Scroll(delta), "").unwrap();
        ui.update(size).unwrap();
        assert_eq!(received.try_recv().unwrap(), delta);
        assert!(received.try_recv().is_err(), "one wheel event is delivered once");
    }
    // Removing the routing opt-in reproduces the original defect; restoring it recovers delivery.
    observed.clear_flags(WidgetOptions::GRAB_SCROLL).unwrap();
    ui.input(UiInput::Scroll(Point { x: 0, y: 30 }), "").unwrap();
    ui.update(size).unwrap();
    assert!(received.try_recv().is_err());
    observed.set_flags(WidgetOptions::GRAB_SCROLL).unwrap();
    ui.input(UiInput::Scroll(Point { x: 0, y: 1 }), "").unwrap();
    ui.update(size).unwrap();
    assert_eq!(received.try_recv().unwrap(), Point { x: 0, y: 1 });
    // Neither zero deltas nor a pointer outside the visible leaf may reach its scroll handler.
    ui.input(UiInput::Scroll(Point::default()), "").unwrap();
    ui.input(UiInput::Pointer(Point { x: 240, y: 140 }), "").unwrap();
    ui.input(UiInput::Scroll(Point { x: 0, y: 30 }), "").unwrap();
    ui.update(size).unwrap();
    assert!(received.try_recv().is_err());
    window.close().unwrap();
}

/// Compiles shipped themes through the deployed services without requiring a GPU window.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and adjacent theme assets"]
fn packaged_full_theme_loaders() {
    neocogi_demo_host::initialize(crate::host_runtime()).unwrap();
    let base = neocogi_demo_assets::load_bundle(crate::host_runtime()).unwrap();
    for theme in Theme::ALL {
        let loaded = theme
            .load(crate::host_runtime(), base.as_com_ref())
            .unwrap_or_else(|status| panic!("{} theme load failed: {status}", theme.label()));
        let tables = neocogi_ui_contracts::gfx::AssetTables::read(loaded.as_com_ref()).unwrap();
        for (role, size) in [(FontRole::Title, 12), (FontRole::Heading, 18), (FontRole::DocumentTitle, 24)] {
            let name = role.canonical_name().unwrap();
            let font = tables.fonts.iter().find(|font| tables.name(font.name) == Ok(name)).unwrap();
            assert_eq!(font.font_size, size, "{} {name}", theme.label());
        }
        use neocogi_ui_contracts::gfx::abi::{AssetPatch, SurfaceRole};
        let tooltip = &tables.surfaces[SurfaceRole::Tooltip.raw() as usize].normal;
        let AssetPatch::Flat { center, .. } = tooltip.patch else { panic!("expected a flat tooltip background") };
        let expected = match theme {
            Theme::Windows95 => [255, 255, 225, 255],
            Theme::Windows311 => [255, 255, 255, 255],
            Theme::MacOs9 => [243, 241, 237, 255],
            Theme::Default => [203, 203, 203, 255],
        };
        assert_eq!(center.to_le_bytes(), expected, "{} tooltip", theme.label());
    }
}

/// Runs selection under the production host, including platform polling and native IME placement.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and a native GPU window"]
fn packaged_full_host_selects_win311() {
    /// Ordered input stages; the press remains held through installation on the release frame.
    #[derive(Clone, Copy)]
    enum Step {
        /// Bring the demo above its sibling windows after initial construction.
        Raise,
        /// Focus its title after the first frame has committed layout.
        Focus,
        /// Open the View menu using the default theme's committed geometry.
        OpenView,
        /// Open View's nested Theme menu.
        OpenTheme,
        /// Press Windows 3.11; leave the mouse held at the end of this frame.
        PressTheme,
        /// Release on the frame that installs the theme prepared by the preceding dispatch.
        ReleaseTheme,
        /// Exercise another full platform/IME/render iteration after installation.
        RenderInstalled,
        /// Check the committed selection and stop the native loop.
        Verify,
    }
    /// Owns the actual application and advances one pointer selection across frames.
    struct Selection {
        /// All controls and application behavior use the production state.
        state: State,
        /// A finite forward-only sequence ends by returning false from Verify.
        steps: std::array::IntoIter<Step, 8>,
    }
    impl AppState for Selection {
        type Message = neocogi_ui_contracts::events::EventMessage;
        /// Preserve the production application's queued COM event handling.
        fn update(&mut self, message: Self::Message) -> Result<(), NcStatus> {
            self.state.update(message)
        }
        /// Inject only through this window's UI interface, then run the actual frame callback.
        fn frame(&mut self, host: &Host, size: Size, seconds: f64) -> Result<bool, NcStatus> {
            let step = self.steps.next().expect("Verify must terminate the host loop");
            match step {
                Step::Raise => self.state.demo.raise()?,
                Step::Focus | Step::OpenView | Step::OpenTheme | Step::PressTheme | Step::ReleaseTheme => {
                    let area = self.state.demo.snapshot()?.rect;
                    // Coordinates belong to the shipped default theme: 24-pixel title,
                    // 28-pixel menu rows, and View's fourth row opens the Theme submenu.
                    let (x, y) = match step {
                        Step::Focus => (100, 10),
                        Step::OpenView => (45, 39),
                        Step::OpenTheme => (50, 152),
                        Step::PressTheme | Step::ReleaseTheme => (205, 182),
                        _ => unreachable!(),
                    };
                    let position = Point { x: area.x + x, y: area.y + y };
                    host.ui.input(UiInput::Pointer(position), "")?;
                    if !matches!(step, Step::ReleaseTheme) {
                        host.ui.input(UiInput::Down { position, buttons: 1 }, "")?;
                    }
                    if !matches!(step, Step::PressTheme) {
                        host.ui.input(UiInput::Up { position, buttons: 1 }, "")?;
                    }
                }
                Step::RenderInstalled => {}
                Step::Verify => {
                    assert_eq!(self.state.themes[1].1.mark()?, MenuMark::Radio { selected: true });
                    return Ok(false);
                }
            }
            self.state.frame(host, size, seconds)
        }
    }
    let (host, state, events) = create(crate::host_runtime()).unwrap();
    let steps = [
        Step::Raise,
        Step::Focus,
        Step::OpenView,
        Step::OpenTheme,
        Step::PressTheme,
        Step::ReleaseTheme,
        Step::RenderInstalled,
        Step::Verify,
    ]
    .into_iter();
    host.run(Selection { state, steps }, events).unwrap();
}

/// Checks phase attribution and the original error chain through the actual native driver.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and a native GPU window"]
fn packaged_full_host_preserves_rejecting_operation() {
    /// Each injected rejection belongs to a distinct production driver boundary.
    #[derive(Clone, Copy)]
    enum Failure {
        /// Direct application preparation before event dispatch.
        Preparation,
        /// Pending changes invoked through the UI's real COM application dispatcher.
        Dispatch,
        /// Application work after successful dispatch and layout.
        AfterUpdate,
        /// IME rectangle selection after the frame updates have completed.
        TextArea,
    }
    impl Failure {
        /// Expected context belongs to the host operation that invokes this hook.
        fn operation(self) -> &'static str {
            match self {
                Self::Preparation => "application frame preparation",
                Self::Dispatch => "event and layout update",
                Self::AfterUpdate => "application frame update",
                Self::TextArea => "text input placement",
            }
        }
    }
    /// Keeps production widget ownership and callbacks, rejecting only the selected hook.
    struct Reject {
        /// Owns every real application control until host teardown.
        state: State,
        /// The sole hook allowed to produce this test's NC_E_INVALID_ARG.
        failure: Failure,
    }
    impl AppState for Reject {
        type Message = neocogi_ui_contracts::events::EventMessage;
        /// Preserve ordinary event handling for hooks that are not under test.
        fn update(&mut self, message: Self::Message) -> Result<(), NcStatus> {
            self.state.update(message)
        }
        /// Direct frame rejection retains its status before any UI update.
        fn frame(&mut self, host: &Host, size: Size, seconds: f64) -> Result<bool, NcStatus> {
            match self.failure {
                Failure::Preparation => Err(NC_E_INVALID_ARG),
                _ => self.state.frame(host, size, seconds),
            }
        }
        /// Dispatch failure crosses the generated checked COM interface and returns to the host.
        fn apply_pending_changes(&mut self, host: &Host, size: Size) -> Result<ApplyOutcome, NcStatus> {
            match self.failure {
                Failure::Dispatch => Err(NC_E_INVALID_ARG),
                _ => self.state.apply_pending_changes(host, size),
            }
        }
        /// Post-layout rejection is distinguishable from the preceding COM dispatch failure.
        fn after_update(&mut self, host: &Host, size: Size) -> Result<(), NcStatus> {
            match self.failure {
                Failure::AfterUpdate => Err(NC_E_INVALID_ARG),
                _ => self.state.after_update(host, size),
            }
        }
        /// IME preparation keeps its context instead of masquerading as a renderer failure.
        fn text_input_area(&self, host: &Host) -> Result<TextInputArea, NcStatus> {
            match self.failure {
                Failure::TextArea => Err(NC_E_INVALID_ARG),
                _ => self.state.text_input_area(host),
            }
        }
    }
    for failure in [Failure::Preparation, Failure::Dispatch, Failure::AfterUpdate, Failure::TextArea] {
        let (host, state, events) = create(crate::host_runtime()).unwrap();
        let error = host
            .run(Reject { state, failure }, events)
            .expect_err("the selected hook must reject this frame");
        assert!(
            matches!(error, HostError::Operation { operation, status, .. } if operation == failure.operation() && status == NC_E_INVALID_ARG),
            "{error}"
        );
        assert_eq!(error.to_string(), format!("{} failed: {NC_E_INVALID_ARG}", failure.operation()));
        assert_eq!(std::error::Error::source(&error).unwrap().to_string(), NC_E_INVALID_ARG.to_string());
    }
}

/// Renders without overwriting occupied streamed-buffer slots. Native waits occur only on Busy;
/// browsers also yield before each render so WebGL can retire fences between event-loop tasks.
async fn render_frame(host: &Host, size: Size) -> Result<(), HostError> {
    for attempt in 0..120 {
        // Yield before rendering: the caller must inspect the final framebuffer before the
        // browser can discard its unpreserved contents at the next animation boundary.
        #[cfg(target_arch = "wasm32")]
        browser::next_task().await?;
        match host.ui.render(size, host.renderer.as_com_ref()) {
            Ok(()) => return Ok(()),
            Err(error) if error.status == neocogi_platform_contracts::render::abi::RENDER_E_BUSY && attempt < 119 => {
                #[cfg(not(target_arch = "wasm32"))]
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!("the final attempt returns either the rendered frame or its original error")
}

/// Real paint failures exercise host retries, hook ordering and the successful-presentation limit.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and a native GPU window"]
fn packaged_full_host_retries_render_backpressure() {
    const CHILD: &str = "NEOCOGI_TEST_RENDER_BACKPRESSURE";
    if let Some(mode) = std::env::var_os(CHILD) {
        /// Reject two real paint traversals before allowing rendering or returning a terminal error.
        struct Probe {
            /// The finite prefix forces retries regardless of actual GPU scheduling.
            attempts: u32,
            /// Number of prepared GPU retries before submission can succeed.
            busy_attempts: u32,
            /// The terminal case proves non-Busy errors still leave the native loop.
            fatal: bool,
            /// Observations cross only the test-owned channel, not mutable application borrows.
            observed: std::sync::mpsc::Sender<NcStatus>,
        }
        impl LeafContent for Probe {
            /// Leave a positive paint target in the real window's content area.
            fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
                Ok(Size { width: 80, height: 24 })
            }
            /// Native focus/input must not change the deliberately controlled paint sequence.
            fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
                Ok(GeometryChange::NoChange)
            }
            /// Publish only statuses through the actual UI paint boundary, without GPU substitution.
            fn paint(&mut self, _: WidgetPaint, _: &mut Painter<'_>) -> Result<(), NcStatus> {
                self.attempts += 1;
                let status = if self.attempts <= self.busy_attempts {
                    neocogi_platform_contracts::render::abi::RENDER_E_BUSY
                } else if self.fatal {
                    NC_E_INVALID_ARG
                } else {
                    neocogi_com_sdk::NC_OK
                };
                self.observed.send(status).expect("test owns the receiver through teardown");
                if status.is_err() { Err(status) } else { Ok(()) }
            }
        }
        /// Keep all production GPU domains alive and observe each actual preparation callback.
        struct Prepared {
            /// Owns the full real scene until the host loop ends.
            state: State,
            /// A retry must not prepare or dispatch another application frame.
            observed: std::sync::mpsc::Sender<()>,
            /// Ordered host and UI observations during the controlled overflow case.
            input_trace: std::sync::mpsc::Sender<&'static str>,
            /// Only the fake Platform route issues a vetoed close in this test.
            scripted: bool,
        }
        impl AppState for Prepared {
            type Message = neocogi_ui_contracts::events::EventMessage;
            /// Keep production typed widget handlers active between prepared frames.
            fn update(&mut self, message: Self::Message) -> Result<(), NcStatus> {
                self.state.update(message)
            }
            /// Records the bounded sequence that reaches the ordinary host observer.
            fn input(&mut self, event: UiInput, text: &str) -> Result<(), NcStatus> {
                if self.scripted {
                    let fact = match event {
                        UiInput::Text if text.len() == 1024 * 1024 => "host text",
                        UiInput::Cancel => "host cancel",
                        _ => "unexpected input",
                    };
                    self.input_trace.send(fact).unwrap();
                }
                Ok(())
            }
            /// Checks the separately observed normalized sequence after real UI intake.
            fn input_boundary(&mut self, boundary: InputBoundary) -> Result<(), NcStatus> {
                if self.scripted
                    && let InputBoundary::Begin { event } = boundary
                {
                    let fact = match event {
                        WidgetEvent::Text => "UI text",
                        WidgetEvent::Cancel => "UI cancel",
                        _ => "unexpected UI input",
                    };
                    self.input_trace.send(fact).unwrap();
                }
                Ok(())
            }
            /// Vetoes the synthetic native close so its backlog is prepared immediately.
            fn close_requested(&mut self) -> Result<bool, NcStatus> {
                if self.scripted {
                    self.input_trace.send("veto").unwrap();
                }
                Ok(!self.scripted)
            }
            /// Each completed preparation is independently observed by the owning test.
            fn frame(&mut self, host: &Host, size: Size, seconds: f64) -> Result<bool, NcStatus> {
                self.observed.send(()).expect("test owns the receiver through teardown");
                if self.scripted {
                    self.input_trace.send("prepare").unwrap();
                }
                self.state.frame(host, size, seconds)
            }
        }
        use neocogi_platform_contracts::render::platform::{IPlatformWindow, IPlatformWindowAbi, IPlatformWindowVtblFor, ITextClipboardAbi, PollStatus};
        use neocogi_platform_contracts::render::abi::IRenderHostAbi;

        #[neocogi_com_sdk::com_object(interfaces(IPlatformWindow))]
        /// Controls poll ordering while keeping the production native drawable and renderer.
        struct ScriptedWindow {
            /// Native size, clipboard, graphics and text input still belong to this window.
            native: ComPtr<IPlatformWindowAbi>,
            /// Each poll removes one transition or reports Idle for the current retry.
            polls: std::cell::Cell<u32>,
            /// One borrowed commit, copied only if the real sink admits it.
            commit: Vec<u8>,
        }
        impl IPlatformWindow for ScriptedWindow {
            fn graphics_host(&self) -> Result<ComPtr<IRenderHostAbi>, NcStatus> {
                self.native.graphics_host()
            }
            fn clipboard(&self) -> Result<ComPtr<ITextClipboardAbi>, NcStatus> {
                self.native.clipboard()
            }
            fn size(&self) -> Result<Size, NcStatus> {
                self.native.size()
            }
            fn poll(&self, destination: ComRef<'_, IInputSinkAbi>) -> Result<PollStatus, NcStatus> {
                let poll = self.polls.get();
                self.polls.set(poll + 1);
                match poll {
                    1 | 3 | 5 | 7 => {
                        destination.input(UiInput::Text, NcCopyFromBufferOffset::new(0, &self.commit))?;
                        Ok(PollStatus::Event)
                    }
                    9 => {
                        destination.input(UiInput::Text, NcCopyFromBufferOffset::new(0, b"overflow"))?;
                        Ok(PollStatus::Event)
                    }
                    10 => Ok(PollStatus::Close),
                    _ => Ok(PollStatus::Idle),
                }
            }
            fn text_input(&self, area: TextInputArea) -> Result<(), NcStatus> {
                self.native.text_input(area)
            }
        }

        let (fatal, scripted) = match mode.to_str().unwrap() {
            "recover" => (false, false),
            "fatal" => (true, false),
            "overflow" => (false, true),
            _ => panic!("unknown backpressure case"),
        };
        let busy_attempts = if scripted { 5 } else { 2 };
        let (mut host, state, events) = create(crate::host_runtime()).unwrap();
        if scripted {
            host.window = ScriptedWindow::from_value(ScriptedWindow {
                native: host.window.clone(),
                polls: std::cell::Cell::new(0),
                commit: vec![b'x'; 1024 * 1024],
            }).query().unwrap();
        }
        let (paint_send, paints) = std::sync::mpsc::channel();
        let probe = viewport(&host.ui, Probe { attempts: 0, busy_attempts, fatal, observed: paint_send }).unwrap();
        let window = host.ui.window("Backpressure", rect(100, 100, 200, 80), probe).unwrap();
        window.raise().unwrap();
        let (prepare_send, preparations) = std::sync::mpsc::channel();
        let (input_trace, inputs) = std::sync::mpsc::channel();
        let result = host.run(Prepared { state, observed: prepare_send, input_trace, scripted }, events);
        let observed: Vec<_> = paints.try_iter().collect();
        let busy_attempts = busy_attempts as usize;
        assert!(observed.len() > busy_attempts, "paint attempts ended before recovery: {result:?}");
        assert!(observed[..busy_attempts].iter().all(|status| *status == neocogi_platform_contracts::render::abi::RENDER_E_BUSY));
        if fatal {
            let error = result.expect_err("a terminal paint error must stop after the retries");
            assert!(
                matches!(
                    error,
                    HostError::Operation {
                        operation: "frame rendering",
                        status: NC_E_INVALID_ARG,
                        ..
                    }
                ),
                "{error}"
            );
            assert_eq!(observed[2..], [NC_E_INVALID_ARG]);
            assert_eq!(preparations.try_iter().count(), 1);
        } else if scripted {
            result.unwrap();
            assert_eq!(preparations.try_iter().count(), 3, "veto invalidates the old preparation");
            assert_eq!(inputs.try_iter().collect::<Vec<_>>(), [
                "prepare", "veto", "host text", "host text", "host text", "host text", "host cancel",
                "prepare", "UI text", "UI text", "UI text", "UI text", "UI cancel", "prepare",
            ]);
        } else {
            result.unwrap();
            assert!(observed[2..].iter().all(|status| status.is_ok()));
            assert!(observed.len() >= 4, "two Busy attempts must not consume the two-frame presentation budget");
            assert_eq!(preparations.try_iter().count(), 2, "render retries must not repeat application updates");
        }
        println!("backpressure case completed: {}", mode.to_str().unwrap());
        return;
    }
    // Each case owns its frame-limit environment and SDL runtime in a fresh process.
    for mode in ["recover", "fatal", "overflow"] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "app::tests::packaged_full_host_retries_render_backpressure",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, mode)
            .env("NEOCOGI_DEMO_FRAMES", "2")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
        while child.try_wait().unwrap().is_none() {
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                let output = child.wait_with_output().unwrap();
                panic!("{mode} backpressure test timed out: {}", String::from_utf8_lossy(&output.stderr));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{mode}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains(&format!("backpressure case completed: {mode}")));
    }
}

/// Selects Win 3.11 through the real nested menu and verifies publication on the following frame.
async fn select_win311_from_menu(host: &Host, app: &TestApp<State, neocogi_ui_contracts::events::EventMessage>) -> Result<(), HostError> {
    let mut state = app.state();
    let size = host.window.size()?;
    let base = host.ui.assets()?;
    let demo = state.demo.clone();
    demo.raise()?;
    state.frame(host, size, 0.)?;
    drop(state);
    app.update(&host.ui, size)?;
    state = app.state();
    let installed = host.ui.assets()?;
    let area = demo.snapshot()?.rect;
    let position = Point { x: area.x + 100, y: area.y + 10 };
    for event in [
        UiInput::Pointer(position),
        UiInput::Down { position, buttons: 1 },
        UiInput::Up { position, buttons: 1 },
    ] {
        host.ui.input(event, "")?;
    }
    // Focus the main window, open View -> Theme and activate its second radio item.
    for key in [
        KeyCode::Function(10),
        KeyCode::ArrowRight,
        KeyCode::ArrowDown,
        KeyCode::ArrowDown,
        KeyCode::ArrowDown,
        KeyCode::ArrowDown,
        KeyCode::ArrowRight,
        KeyCode::ArrowDown,
        KeyCode::Enter,
    ] {
        host.ui.input(
            UiInput::Key(KeyStroke {
                key,
                action: neocogi_ui_contracts::KeyAction::Pressed { repeat: false },
                modifiers: 0,
            }),
            "",
        )?;
    }
    // This frame's callback precedes the input handlers. Selecting the theme prepares its assets,
    // but the current revision remains renderable after the single event/layout update completes.
    state.frame(host, size, 0.)?;
    drop(state);
    app.update(&host.ui, size)?;
    state = app.state();
    assert_eq!(state.themes[1].1.mark()?, MenuMark::Radio { selected: true });
    assert_eq!(state.ui.assets()?.metrics()?, installed.metrics()?);
    drop(state);
    render_frame(host, size).await?;
    state = app.state();
    // The following frame publishes the candidate and settles its geometry with one update too.
    state.frame(host, size, 0.)?;
    drop(state);
    app.update(&host.ui, size)?;
    state = app.state();
    assert_eq!(
        state.ui.assets()?.metrics()?,
        Theme::ALL[1].load(crate::host_runtime(), base.as_com_ref())?.metrics()?
    );
    drop(state);
    render_frame(host, size).await?;
    Ok(())
}

/// Construction helpers drop rejected candidates while preserving existing children.
/// Both parent storage forms must use the same real generated insertion boundary.
fn construction_rejection_checks(ui: &Ui) -> Result<(), NcStatus> {
    let mut parent = column(ui)?;
    let mut observed_parent = parent.handle();
    let child = label(ui, "retained child")?;
    let observed_child = child.handle();
    append(&mut parent, child, LayoutTrack::Content)?;

    let candidate = label(ui, "invalid owner-parent edge")?;
    let candidate_view = candidate.handle();
    assert_eq!(append(&mut parent, candidate, LayoutTrack::Fixed { extent: -1 }), Err(NC_E_INVALID_ARG));
    assert!(!candidate_view.as_interface().is_alive());
    assert_eq!(parent.children()?.child_count()?, 1);
    assert!(observed_child.as_interface().is_alive());

    let candidate = ui.widgets().button_unobserved("invalid weak-parent edge")?;
    let candidate_view = candidate.handle();
    assert_eq!(
        append(&mut observed_parent, candidate, LayoutTrack::Fixed { extent: -1 }),
        Err(NC_E_INVALID_ARG)
    );
    assert!(!candidate_view.as_interface().is_alive());
    assert_eq!(parent.children()?.child_count()?, 1);

    // A successful weak-parent insertion still moves the candidate into the tree.
    let child = ui.widgets().button_unobserved("accepted through weak parent")?;
    let child_view = child.handle();
    append(&mut observed_parent, child, LayoutTrack::Content)?;
    assert_eq!(parent.children()?.child_count()?, 2);
    assert!(child_view.as_interface().is_alive());
    drop(parent);
    assert!(!child_view.as_interface().is_alive());
    assert!(!observed_child.as_interface().is_alive());

    // A failure before insertion, while obtaining the parent's child count, also
    // disposes of the fresh candidate without attempting a reverse projection.
    let candidate = label(ui, "expired parent")?;
    let candidate_view = candidate.handle();
    assert_eq!(append(&mut observed_parent, candidate, LayoutTrack::Content), Err(neocogi_com_sdk::NC_E_DROPPED));
    assert!(!candidate_view.as_interface().is_alive());
    Ok(())
}

/// Native and WebGL exercise the same bounded Combo input and resize path.
async fn popup_scrolling_checks(host: &Host, size: Size) -> Result<(), HostError> {
    let column = host.ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch)?;
    let mut children = column.handle();
    let window = host
        .ui
        .window("Popup scrolling", Rect { x: 600, y: 400, width: 240, height: 180 }, column)
        .map_err(|(status, _candidate)| status)?;
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE)?;
    let combo = host.ui.combo_box_unobserved(window.as_com_ref(), &FRUIT, ChoiceSelection::Selected(0))?;
    let mut control = combo.handle();
    assert_eq!(control.max_visible_items()?, 10);
    control.set_max_visible_items(8)?;
    children
        .insert(0, combo, LinearEdge::new(LayoutTrack::Content))
        .map_err(|(status, _candidate)| status)?;
    host.ui.update(size)?;
    // The fresh unframed window has one header at its exact top-left. Route real
    // public pointer/keyboard events, leaving all menu state and fitting to core.
    let header = Point { x: 605, y: 405 };
    for event in [
        UiInput::Pointer(header),
        UiInput::Down { position: header, buttons: 1 },
        UiInput::Up { position: header, buttons: 1 },
    ] {
        host.ui.input(event, "")?;
    }
    host.ui.update(size)?;
    let key = |key| {
        host.ui.input(
            UiInput::Key(KeyStroke {
                key,
                action: neocogi_ui_contracts::KeyAction::Pressed { repeat: false },
                modifiers: 0,
            }),
            "",
        )
    };
    key(KeyCode::End)?;
    host.ui.update(size)?;
    render_frame(host, size).await?;
    // Shrink a live popup, then refit after a drawable-layout change; the complete
    // candidate/model remains usable through the exact same generated interfaces.
    control.set_max_visible_items(3)?;
    host.ui.update(Size { width: 300, height: 180 })?;
    host.ui.update(size)?;
    key(KeyCode::Enter)?;
    host.ui.update(size)?;
    assert_eq!(control.selection()?, ChoiceSelection::Selected(15));
    assert_eq!(control.display_text()?, "Tangerine");
    for event in [UiInput::Down { position: header, buttons: 1 }, UiInput::Up { position: header, buttons: 1 }] {
        host.ui.input(event, "")?;
    }
    key(KeyCode::Home)?;
    key(KeyCode::PageDown)?;
    host.ui.input(UiInput::Pointer(Point { x: 610, y: 450 }), "")?;
    host.ui.input(UiInput::Scroll(Point { x: 0, y: 60 }), "")?;
    host.ui.update(size)?;
    render_frame(host, size).await?;
    key(KeyCode::Escape)?;
    host.ui.update(size)?;
    assert_eq!(control.selection()?, ChoiceSelection::Selected(15), "scroll/cancel do not commit a candidate");
    window.close()?;
    host.ui.update(size)?;
    render_frame(host, size).await
}

/// The down arrow must remain clickable above the grow box, which must independently resize
/// both axes. Exercise the actual window/scroll pair rather than only its configured mode.
fn window_scroll_corner_checks(host: &Host, size: Size, window: &ComPtr<IWindowAbi>, scroll: &mut WindowScrollAreaWidget) -> Result<(), HostError> {
    let metrics = host.ui.assets()?.metrics()?;
    let original = window.snapshot()?.rect;
    window.raise()?;
    scroll.set_offset(Point::default())?;
    host.ui.update(size)?;
    assert!(scroll.info()?.maximum.y > 0, "the window must have a vertical scroll range");
    let corner = Point {
        x: original.x + original.width - metrics.window_border.right - metrics.scrollbar_size / 2,
        y: original.y + original.height - metrics.window_border.bottom - metrics.scrollbar_size / 2,
    };
    let arrow = Point {
        y: corner.y - metrics.scrollbar_size,
        ..corner
    };
    for event in [
        UiInput::Pointer(arrow),
        UiInput::Down { position: arrow, buttons: 1 },
        UiInput::Up { position: arrow, buttons: 1 },
    ] {
        host.ui.input(event, "")?;
    }
    host.ui.update(size)?;
    assert!(scroll.info()?.requested.y > 0, "the down arrow above the grow box must scroll this window");
    assert_eq!(window.snapshot()?.rect, original, "the down arrow must not hit the resize target");
    let dragged = Point { x: corner.x + 12, y: corner.y + 10 };
    for event in [
        UiInput::Pointer(corner),
        UiInput::Down { position: corner, buttons: 1 },
        UiInput::Pointer(dragged),
        UiInput::Up { position: dragged, buttons: 1 },
    ] {
        host.ui.input(event, "")?;
    }
    host.ui.update(size)?;
    assert_eq!(
        window.snapshot()?.rect,
        Rect {
            width: original.width + 12,
            height: original.height + 10,
            ..original
        }
    );
    window.set_rect(original)?;
    scroll.scroll_to_end()?;
    host.ui.update(size)?;
    Ok(())
}

/// Checks the complete order and accessible help of the icon-only Writer commands.
fn rich_text_toolbar(state: &mut State) -> Result<(), NcStatus> {
    let mut help = Vec::new();
    for (button, action) in &state.inputs.buttons {
        if matches!(action, Action::FormatRichText(_) | Action::ChooseFont | Action::ChooseRichTextColor(_) | Action::AlignRichText(_) | Action::UndoRichText | Action::RedoRichText) {
            assert!(button.label()?.to_string()?.is_empty(), "Writer commands are icon-only");
            let opens_chooser = matches!(action, Action::ChooseFont | Action::ChooseRichTextColor(_));
            let flags = button.query::<IWidgetAbi>()?.requested_flags()?;
            assert_eq!(flags.contains(WidgetOptions::NO_POINTER_FOCUS), !opens_chooser);
            let tooltip = button.query::<neocogi_ui_contracts::abi::core::ITooltipAbi>()?;
            help.push(tooltip.read_tooltip_text()?.to_string()?);
        }
    }
    assert_eq!(help.len(), 14);
    assert_eq!(&help[..2], ["Undo", "Redo"]);
    assert_eq!(&help[6..9], ["Choose font", "Text Color", "Text Highlight Color"]);
    assert!(help.iter().all(|label| !label.is_empty()));
    assert_eq!(&help[11..], ["Align left", "Center paragraph", "Align right"]);
    Ok(())
}

/// Exercises application-level composition against real runtime, platform and decoder objects.
async fn exercise() -> Result<(Host, TestApp<State, neocogi_ui_contracts::events::EventMessage>), HostError> {
    let (host, state, events) = create(crate::host_runtime())?;
    construction_rejection_checks(&host.ui)?;
    let app = TestApp::with_context(state, events, State::update, (), |state, ()| state.settle_font_dialog())
        .with_input_boundary(|state, boundary, ()| state.input_boundary(boundary));
    let size = host.window.size()?;
    let base = host.ui.assets()?;
    select_win311_from_menu(&host, &app).await?;
    let mut state = app.state();
    for theme in Theme::ALL.into_iter().cycle().take(2 * Theme::ALL.len()) {
        state.select_theme(theme)?;
        // Publish the prepared assets before the host's single update for this frame.
        state.frame(&host, size, 0.)?;
        // The photograph is below the initial viewport. Requesting the measured end guarantees
        // every theme crosses real image forwarding, clipping, validation and native GPU upload.
        state.sample_scroll.scroll_to_end()?;
        drop(state);
        app.update(&host.ui, size)?;
        render_frame(&host, size).await?;
        state = app.state();
        assert_eq!(state.ui.assets()?.metrics()?, theme.load(crate::host_runtime(), base.as_com_ref())?.metrics()?);
        for window in [&state.demo, &state.metrics_window] {
            assert!(
                !window.snapshot()?.options.contains(WindowOptions::NO_PADDING),
                "theme integration must not rewrite application window options"
            );
        }
        assert_eq!(state.style.window_scrolling.checked()?, theme == Theme::MacOs9);
        if theme == Theme::MacOs9 {
            let demo = state.demo.clone();
            window_scroll_corner_checks(&host, size, &demo, &mut state.sample_scroll)?;
            let metrics_window = state.metrics_window.clone();
            window_scroll_corner_checks(&host, size, &metrics_window, &mut state.metrics_scroll)?;
            // A newly created window participates without being registered in application state.
            let text = host.ui.widgets().text_block(&"automatic\n".repeat(80), TextWrapping::None)?;
            let owner = host.ui.widgets().window_scroll_area(text, true).map_err(|(status, _)| status)?;
            let mut scrolling = owner.handle();
            let extra = host
                .ui
                .window("Unregistered scrolling window", rect(700, 400, 240, 240), owner)
                .map_err(|(status, _)| status)?;
            extra.set_options(WindowOptions::FRAME)?;
            window_scroll_corner_checks(&host, size, &extra, &mut scrolling)?;
            extra.close()?;
        }
        if theme == Theme::Windows95 {
            border_only_resize_checks(&host, size)?;
        }
        for (choice, item) in &state.themes {
            assert_eq!(item.mark()?, MenuMark::Radio { selected: *choice == theme });
        }
        // Keep running after installation: lazy imports and timer-driven text edits must
        // remain renderable after the frame that first publishes a theme revision.
        for frame in 1..=4 {
            state.frame(&host, size, f64::from(frame) / 4.)?;
            drop(state);
            app.update(&host.ui, size)?;
            render_frame(&host, size).await?;
            state = app.state();
        }
        let original = state.demo.snapshot()?.rect;
        for (width, height) in [(240, 300), (400, 300), (640, 480)] {
            state.demo.set_rect(Rect { width, height, ..original })?;
            state.frame(&host, size, 2.)?;
            drop(state);
            app.update(&host.ui, size)?;
            render_frame(&host, size).await?;
            state = app.state();
        }
        state.demo.set_rect(original)?;
    }
    {
        rich_text_toolbar(&mut state)?;
        state.select_theme(Theme::Default)?;
        // Content and combo edge controls target independent fields through the same
        // command and immutable-style publication path as every other metric slider.
        use crate::style_editor::{Metric, Message as StyleMessage};
        for (metric, value) in [
            (Metric::ContentLeft, 6),
            (Metric::ContentTop, 7),
            (Metric::ContentRight, 8),
            (Metric::ContentBottom, 9),
            (Metric::ComboIndicator, 16),
            (Metric::ComboLeft, 2),
            (Metric::ComboTop, 1),
            (Metric::ComboRight, 3),
            (Metric::ComboBottom, 4),
            (Metric::ComboRowLeft, 1),
            (Metric::ComboRowTop, 0),
            (Metric::ComboRowRight, 2),
            (Metric::ComboRowBottom, 3),
        ] {
            state.command(Message::Style(StyleMessage::Metric(metric, value)))?;
        }
        state.command(Message::Style(StyleMessage::WindowScrolling(true)))?;
        state.activate(Action::Spacing(false))?;
        state.combo.set_selection(ChoiceSelection::Selected(2))?;
        assert_eq!(state.combo.selection()?, ChoiceSelection::Selected(2));
        assert_eq!(state.combo.display_text()?, "Cherry");
        state.entry.set_text("Unicode: 日本語")?;
        state.submit()?;
        assert!(state.entry.text()?.is_empty());
        assert!(state.log.text()?.ends_with("Unicode: 日本語"));
        state.demo.set_visibility(Visibility::Hidden)?;
        state.activate(Action::ShowDemo)?;
        assert_eq!(state.demo.snapshot()?.visibility, Visibility::Visible);
    }
    // Commit the final style edit before observing the installed immutable revision.
    state.frame(&host, size, 0.)?;
    assert_eq!(state.ui.assets()?.metrics()?.spacing, 2);
    assert_eq!(state.ui.assets()?.metrics()?.window_scroll_layout, WindowScrollLayout::Integrated);
    assert!(state.style.window_scrolling.checked()?);
    let content = state.ui.assets()?.metrics()?.window_content_insets;
    assert_eq!((content.left, content.top, content.right, content.bottom), (6, 7, 8, 9));
    let metrics = state.ui.assets()?.metrics()?;
    assert_eq!(metrics.combo_indicator_width, 16);
    let padding = metrics.combo_padding;
    assert_eq!((padding.left, padding.top, padding.right, padding.bottom), (2, 1, 3, 4));
    let padding = metrics.combo_row_padding;
    assert_eq!((padding.left, padding.top, padding.right, padding.bottom), (1, 0, 2, 3));
    drop(state);
    app.update(&host.ui, size)?;
    render_frame(&host, size).await?;
    popup_scrolling_checks(&host, size).await?;
    #[cfg(target_arch = "wasm32")]
    exercise_browser_font_dialog(&host, &app, size).await?;
    Ok((host, app))
}

/// Drives the browser worker through production layout, settle, upload and paint boundaries.
#[cfg(target_arch = "wasm32")]
async fn browser_font_frames(host: &Host, app: &TestApp<State, neocogi_ui_contracts::events::EventMessage>, size: Size,
                             seconds: &mut f64, count: u8) -> Result<(), HostError> {
    for _ in 0..count {
        *seconds += 1. / 30.;
        app.state().frame(host, size, *seconds)?;
        app.update(&host.ui, size)?;
        app.state().after_update(host, size)?;
        render_frame(host, size).await?;
    }
    Ok(())
}

/// Exercises a real browser preview, one undoable Writer change and cancellation with work in flight.
#[cfg(target_arch = "wasm32")]
async fn exercise_browser_font_dialog(host: &Host, app: &TestApp<State, neocogi_ui_contracts::events::EventMessage>, size: Size) -> Result<(), HostError> {
    let mut seconds = 3.;
    let selection = TextSelection { anchor_byte: 9, caret_byte: 0 };
    app.state().activate(Action::ShowRichText)?;
    app.state().rich_text.as_interface_mut().set_selection(selection)?;
    let snapshot = || app.state().rich_text.as_interface().snapshot();
    let original = snapshot()?;
    let original_style = writer_style_at(&original, 0)?;
    let original_text = original.text()?.to_string()?;
    let key = |key| -> Result<(), NcStatus> {
        for action in [KeyAction::Pressed { repeat: false }, KeyAction::Released] {
            host.ui.input(UiInput::Key(KeyStroke { key, action, modifiers: 0 }), "")?;
        }
        Ok(())
    };
    let open = || -> Result<(), NcStatus> {
        {
            let state = app.state();
            let (button, _) = state.inputs.buttons.iter().find(|(_, action)| matches!(action, Action::ChooseFont)).unwrap();
            state.rich_text_window.focus_widget(button.query::<IWidgetAbi>()?.as_com_ref())?;
        }
        key(KeyCode::Enter)
    };

    browser_font_frames(host, app, size, &mut seconds, 1).await?;
    open()?;
    browser_font_frames(host, app, size, &mut seconds, 5).await?;
    let first = app.state().font_dialog.preview_status()?;
    assert!(first.ready, "the browser worker did not publish the initial specimen");

    app.state().font_dialog.focus(FontDialogField::Style)?;
    key(KeyCode::ArrowDown)?; // Open Sans Bold
    browser_font_frames(host, app, size, &mut seconds, 5).await?;
    let styled = app.state().font_dialog.preview_status()?;
    assert!(styled.ready && styled.revision > first.revision, "the Bold specimen should replace the Regular specimen");

    app.state().font_dialog.focus(FontDialogField::Size)?;
    key(KeyCode::ArrowDown)?; // 18 points
    browser_font_frames(host, app, size, &mut seconds, 1).await?;
    let pending = app.state().font_dialog.preview_status()?;
    assert!(pending.revision > styled.revision && !pending.ready, "navigation should debounce a new specimen");
    browser_font_frames(host, app, size, &mut seconds, 5).await?;
    let second = app.state().font_dialog.preview_status()?;
    assert!(second.ready && second.revision == pending.revision, "the new browser specimen should become drawable");

    key(KeyCode::Enter)?;
    browser_font_frames(host, app, size, &mut seconds, 4).await?;
    assert!(!app.state().font_dialog.active()?);
    let applied = snapshot()?;
    let TextFont::Custom(font) = writer_style_at(&applied, 0)?.font else { panic!("the browser choice must format Writer") };
    assert_eq!(applied.selection()?, selection);
    assert_eq!(applied.text()?.to_string()?, original_text);
    assert_eq!(writer_style_at(&applied, 0)?, TextStyle { font: TextFont::Custom(font), ..original_style });
    assert!(applied.custom_font(font)?.glyph_count()? > 90);
    assert!(app.state().rich_text.as_interface_mut().undo()?);
    assert_eq!(writer_style_at(&snapshot()?, 0)?, original_style);

    open()?;
    browser_font_frames(host, app, size, &mut seconds, 2).await?;
    app.state().font_dialog.focus(FontDialogField::Family)?;
    key(KeyCode::Home)?; // Select the bundled Fixedsys face for a new pending choice.
    key(KeyCode::Enter)?;
    browser_font_frames(host, app, size, &mut seconds, 1).await?;
    assert!(app.state().font_dialog.active()?);
    key(KeyCode::Escape)?;
    browser_font_frames(host, app, size, &mut seconds, 4).await?;
    assert!(!app.state().font_dialog.active()?);
    let cancelled = snapshot()?;
    assert_eq!(cancelled.selection()?, selection);
    assert_eq!(cancelled.text()?.to_string()?, original_text);
    assert_eq!(writer_style_at(&cancelled, 0)?, original_style);
    assert!(!app.state().rich_text.as_interface_mut().undo()?);
    host.ui.input(UiInput::Text, "X")?;
    browser_font_frames(host, app, size, &mut seconds, 1).await?;
    assert_eq!(snapshot()?.text()?.to_string()?, format!("X{}", &original_text[9..]), "cancel should return typing focus to Writer");
    Ok(())
}

/// A grip-free theme leaves the scrollbar button clickable and resizes through its actual border.
fn border_only_resize_checks(host: &Host, size: Size) -> Result<(), HostError> {
    let text = host.ui.widgets().text_block(&"line\n".repeat(80), TextWrapping::None)?;
    let owner = host.ui.widgets().window_scroll_area(text, true).map_err(|(status, _)| status)?;
    let scroll = owner.handle();
    let window = host
        .ui
        .window("Plain resize corner", rect(700, 400, 240, 240), owner)
        .map_err(|(status, _)| status)?;
    window.set_options(WindowOptions::FRAME | WindowOptions::NO_TITLE | WindowOptions::NO_PADDING)?;
    host.ui.update(size)?;
    let original = window.snapshot()?.rect;
    let metrics = host.ui.assets()?.metrics()?;
    // This Windows 95 fixture has a two-pixel independent scroll-area frame. Its down-arrow
    // center was inside the old 16x16 invisible resize square despite being a client widget.
    let arrow = Point {
        x: original.x + original.width - metrics.window_border.right - 2 - metrics.scrollbar_size / 2,
        y: original.y + original.height - metrics.window_border.bottom - 2 - metrics.scrollbar_size / 2,
    };
    for event in [
        UiInput::Pointer(arrow),
        UiInput::Down { position: arrow, buttons: 1 },
        UiInput::Up { position: arrow, buttons: 1 },
    ] {
        host.ui.input(event, "")?;
    }
    host.ui.update(size)?;
    assert!(scroll.info()?.requested.y > 0, "the entire down arrow scrolls through the real input router");
    assert_eq!(window.snapshot()?.rect, original);
    let corner = Point {
        x: original.x + original.width - 1,
        y: original.y + original.height - 1,
    };
    let dragged = Point { x: corner.x + 12, y: corner.y + 10 };
    for event in [
        UiInput::Pointer(corner),
        UiInput::Down { position: corner, buttons: 1 },
        UiInput::Pointer(dragged),
        UiInput::Up { position: dragged, buttons: 1 },
    ] {
        host.ui.input(event, "")?;
    }
    host.ui.update(size)?;
    let resized = window.snapshot()?.rect;
    assert_eq!((resized.width, resized.height), (original.width + 12, original.height + 10));
    window.close()?;
    Ok(())
}

/// Drives both picker modes through actual popup Tab routing and queued writer input.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and a native GPU window"]
fn packaged_full_writer_applies_picker_color_and_restores_typing() {
    let (host, state, events) = create(crate::host_runtime()).unwrap();
    let mut editor = state.rich_text.as_interface().clone();
    let writer = state.rich_text_window.clone();
    let editor_focus = state.rich_text.node_interface().unwrap();
    let app = TestApp::new(state, events, State::update);
    let size = host.window.size().unwrap();
    app.update(&host.ui, size).unwrap();
    writer.raise().unwrap();
    writer.focus_widget(editor_focus.as_com_ref()).unwrap();
    let key = |key, modifiers| {
        for action in [KeyAction::Pressed { repeat: false }, KeyAction::Released] {
            host.ui.input(UiInput::Key(KeyStroke { key, action, modifiers }), "").unwrap();
        }
    };
    let update = || app.update(&host.ui, size).unwrap();
    let open = |steps| {
        for _ in 0..steps { key(KeyCode::Tab, 4); }
        key(KeyCode::Enter, 0);
        update();
    };
    let text = |value| {
        key(KeyCode::Character('a' as u32), 2);
        host.ui.input(UiInput::Text, value).unwrap();
    };
    let tab = |steps, modifiers| { for _ in 0..steps { key(KeyCode::Tab, modifiers); } };
    let style = |editor: &neocogi_com_sdk::WeakComBox<IRichTextAreaAbi>| {
        let snapshot = editor.snapshot().unwrap();
        let mut output = neocogi_com_sdk::NcOutputBuffer::new();
        snapshot.style_spans(output.output(0, snapshot.style_span_count().unwrap() as usize)).unwrap();
        output.into_vec()
    };
    let selection = TextSelection { anchor_byte: 4, caret_byte: 0 };
    editor.set_selection(selection).unwrap();
    open(6);
    tab(3, 0);
    text("#GG");
    tab(3, 0);
    key(KeyCode::Enter, 0);
    update();
    assert_eq!(editor.undo(), Ok(false), "invalid Apply leaves the draft open and history empty");
    tab(3, 4);
    text("#FEDCBA80");
    tab(3, 0);
    key(KeyCode::Enter, 0);
    update();
    assert_eq!(editor.selection(), Ok(selection));
    assert_eq!(style(&editor)[0].style.background, TextBackground::Rgba(0x80ba_dcfe));
    assert_eq!(editor.undo(), Ok(true));
    assert_eq!(style(&editor)[0].style.background, TextBackground::None);
    assert_eq!(editor.redo(), Ok(true));
    assert_eq!(style(&editor)[0].style.background, TextBackground::Rgba(0x80ba_dcfe));

    editor.set_selection(TextSelection { anchor_byte: 0, caret_byte: 0 }).unwrap();
    open(7);
    tab(3, 0);
    text("#43D9B8");
    tab(3, 0);
    key(KeyCode::Enter, 0);
    host.ui.input(UiInput::Text, "Ω").unwrap();
    update();
    assert!(editor.snapshot().unwrap().text().unwrap().to_string().unwrap().starts_with('Ω'));
    assert_eq!(style(&editor)[0].style.foreground, TextForeground::Rgba(0xffb8_d943));
    assert_eq!(style(&editor)[0].style.background, TextBackground::Rgba(0x80ba_dcfe));
    editor.set_selection(TextSelection { anchor_byte: 2, caret_byte: 0 }).unwrap();
    open(6);
    tab(4, 0);
    key(KeyCode::Enter, 0);
    update();
    assert_eq!(style(&editor)[0].style.background, TextBackground::None);
    assert_eq!(style(&editor)[0].style.foreground, TextForeground::Rgba(0xffb8_d943));
    pollster::block_on(render_frame(&host, size)).unwrap();
}

/// Exercises the real packaged Writer controls, selection, history and window lifecycle.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires the packaged native plugin graph and a native GPU window"]
fn packaged_full_rich_text_is_editable_at_startup() {
    let (host, state, events) = create(crate::host_runtime()).unwrap();
    let window = state.rich_text_window.clone();
    let area = window.snapshot().unwrap().rect;
    let editor = state.rich_text.clone();
    let app = TestApp::new(state, events, State::update);
    let size = host.window.size().unwrap();
    app.update(&host.ui, size).unwrap();
    pollster::block_on(render_frame(&host, size)).unwrap();

    let click = |point| {
        for event in [
            UiInput::Pointer(point),
            UiInput::Down { position: point, buttons: 1 },
            UiInput::Up { position: point, buttons: 1 },
        ] {
            host.ui.input(event, "").unwrap();
        }
        app.update(&host.ui, size).unwrap();
    };
    let press = |key, modifiers| {
        for action in [KeyAction::Pressed { repeat: false }, KeyAction::Released] {
            host.ui.input(UiInput::Key(KeyStroke { key, action, modifiers }), "").unwrap();
        }
        app.update(&host.ui, size).unwrap();
    };
    let document = Point { x: area.x + 60, y: area.y + 160 };
    let undo = Point { x: area.x + 21, y: area.y + 43 };
    let contents = || editor.as_interface().snapshot().unwrap().text().unwrap().to_string().unwrap();
    let editor_has_focus = || matches!(host.ui.text_input_area().unwrap(), TextInputArea::Area(_));

    // Click inside the document where it covers another sample window.
    click(document);
    let before = contents();
    click(undo);
    assert_eq!(contents(), before, "empty Undo preserves the document");
    assert!(editor_has_focus(), "mouse Undo preserves the editor's keyboard focus");
    host.ui.input(UiInput::Text, "Ω").unwrap();
    app.update(&host.ui, size).unwrap();
    let after = editor.as_interface().snapshot().unwrap().text().unwrap().to_string().unwrap();
    assert_eq!(after.len(), before.len() + 'Ω'.len_utf8());
    assert_eq!(after.replacen('Ω', "", 1), before);
    click(undo);
    assert_eq!(contents(), before);
    assert!(editor_has_focus());
    // Tab from the editor wraps to Undo, then advances to Redo.
    press(KeyCode::Tab, 0);
    press(KeyCode::Tab, 0);
    press(KeyCode::Space, 0);
    assert_eq!(contents(), after);
    press(KeyCode::Space, 0);
    assert_eq!(contents(), after, "empty Redo preserves the document");

    // Shift+Tab traverses Redo, Undo, and the editor in reverse.
    press(KeyCode::Tab, 4);
    press(KeyCode::Tab, 4);
    assert!(editor_has_focus());
    let mut command = editor.as_interface().clone();
    let selection = TextSelection { anchor_byte: 4, caret_byte: 0 };
    command.set_selection(selection).unwrap();
    let paragraph = || {
        let snapshot = editor.as_interface().snapshot().unwrap();
        let mut output = neocogi_com_sdk::NcOutputBuffer::new();
        snapshot.paragraph_alignments(output.output(0, snapshot.paragraph_alignment_count().unwrap() as usize)).unwrap();
        output.into_vec()[0]
    };
    // Reverse traversal walks from the editor through Right, Center, and Left.
    for expected in [ParagraphAlignment::Right, ParagraphAlignment::Center, ParagraphAlignment::Left] {
        press(KeyCode::Tab, 4);
        press(KeyCode::Enter, 0);
        assert_eq!(paragraph(), expected);
        assert_eq!(command.selection(), Ok(selection));
    }
    click(undo);
    assert_eq!(paragraph(), ParagraphAlignment::Center);
    // The click preserves keyboard focus on Align Left. Forward traversal reaches
    // Align Center, Align Right, and the editor before wrapping back to Undo and Redo.
    for _ in 0..3 {
        press(KeyCode::Tab, 0);
    }
    assert!(editor_has_focus());
    press(KeyCode::Tab, 0);
    press(KeyCode::Tab, 0);
    press(KeyCode::Enter, 0);
    assert_eq!(paragraph(), ParagraphAlignment::Left);
    assert_eq!(command.selection(), Ok(selection));


    let scrolling = editor.scrolling().unwrap();
    let viewport = scrolling.info().unwrap().viewport;
    window.set_rect(Rect { height: area.height + 64, ..area }).unwrap();
    app.update(&host.ui, size).unwrap();
    assert_eq!(scrolling.info().unwrap().viewport.height, viewport.height + 64);

    click(Point { x: area.x + area.width - 13, y: area.y + 12 });
    assert_eq!(window.snapshot().unwrap().visibility, Visibility::Hidden);
    app.state().activate(Action::ShowRichText).unwrap();
    app.update(&host.ui, size).unwrap();
    assert_eq!(window.snapshot().unwrap().visibility, Visibility::Visible);
    assert_eq!(editor.as_interface().snapshot().unwrap().text().unwrap().to_string().unwrap(), after);
    pollster::block_on(render_frame(&host, size)).unwrap();
}

/// Packaging supplies the actual adjacent libraries for the whole-app integration run.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "run scripts/test-demo.sh to stage the independently built native plugins"]
fn packaged_full_application_themes_images_actions_and_close() {
    let (host, app) = pollster::block_on(exercise()).unwrap();
    let retained = app.state().combo.clone();
    drop(host);
    assert_eq!(retained.selection(), Err(neocogi_com_sdk::NC_E_DROPPED));
    drop(app);
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use std::cell::Cell;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = "export function nextTask() { return new Promise(resolve => setTimeout(resolve, 0)); }")]
    extern "C" {
        /// Resolves in a new event-loop task, after previous GPU work can retire.
        #[wasm_bindgen(js_name = nextTask)]
        fn next_task_promise() -> js_sys::Promise;
    }

    /// Yields only the test driver; production rendering and resource ownership stay unchanged.
    pub(super) async fn next_task() -> Result<(), HostError> {
        wasm_bindgen_futures::JsFuture::from(next_task_promise())
            .await
            .map(|_| ())
            .map_err(|error| HostError::Message(format!("browser task failed: {error:?}")))
    }

    /// A drop-time callback count shared with the harness without retaining application state.
    type ReleasedFrames = Rc<Cell<Option<u32>>>;

    thread_local! {
        /// Independent observations do not keep the application, its session or its canvas alive.
        static RELEASED: RefCell<Option<[ReleasedFrames; 2]>> = const { RefCell::new(None) };
    }
    /// Concrete finite app checks the host's real RAF ownership paths after the full demo checks.
    struct Stop<Resources> {
        /// Keeps client-owned scene resources alive until the rendering loop itself stops.
        _resources: Resources,
        /// Counts ordinary callbacks before an explicit stop or deliberate frame error.
        frames: u32,
        /// Selects the error path independently of the normal stop path.
        fail: bool,
        /// Test-owned observation records the final callback count without retaining the state.
        released: ReleasedFrames,
    }
    impl<Resources: 'static> AppState for Stop<Resources> {
        /// The teardown fixture has no semantic messages.
        type Message = ();
        /// The successful run renders two frames; the failing run rejects its first callback.
        fn frame(&mut self, _: &Host, _: Size, _: f64) -> Result<bool, NcStatus> {
            self.frames += 1;
            if self.fail { Err(UI_E_RENDER) } else { Ok(self.frames < 3) }
        }
    }
    impl<Resources> Drop for Stop<Resources> {
        /// Final release proves the RAF closure/session cycle was broken at the expected callback.
        fn drop(&mut self) {
            self.released.set(Some(self.frames));
        }
    }
    /// Browser harness starts the real full demo checks followed by both asynchronous teardown paths.
    #[wasm_bindgen]
    pub async fn full_demo_checks() -> Result<(), JsValue> {
        let (host, app) = exercise().await.map_err(|error| JsValue::from_str(&error.to_string()))?;
        let released = [Rc::new(Cell::new(None)), Rc::new(Cell::new(None))];
        RELEASED.with_borrow_mut(|stored| *stored = Some(released.clone()));
        host.run(
            Stop {
                _resources: app,
                frames: 0,
                fail: false,
                released: released[0].clone(),
            },
            std::sync::mpsc::channel().1,
        )
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let host = Host::new(
            crate::host_runtime(),
            "Error teardown",
            Size { width: 160, height: 120 },
            neocogi_demo_assets::load_bundle(crate::host_runtime()).map_err(|error| JsValue::from_str(&error.to_string()))?,
        )
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
        host.run(
            Stop {
                _resources: (),
                frames: 0,
                fail: true,
                released: released[1].clone(),
            },
            std::sync::mpsc::channel().1,
        )
        .map_err(|error| JsValue::from_str(&error.to_string()))
    }
    /// Exercises the real binary reporting boundary with a deliberately failed startup result.
    /// The JavaScript fixture observes console output and the returned exit status; it does not
    /// replace initialization, a runtime, a provider, or an application implementation.
    #[wasm_bindgen]
    pub fn report_failed_startup() -> bool {
        neocogi_demo_host::report_exit(Err(HostError::Status(neocogi_com_sdk::NC_E_NOT_FOUND))) == std::process::ExitCode::FAILURE
    }
    /// The HTML harness also checks that both platform-owned canvases and input textareas disappeared.
    #[wasm_bindgen]
    pub fn demo_loops_released() -> bool {
        RELEASED.with_borrow(|stored| stored.as_ref().is_some_and(|counts| counts[0].get() == Some(3) && counts[1].get() == Some(1)))
    }
    /// Diagnoses early render failures separately from a loop that still owns its state.
    #[wasm_bindgen]
    pub fn demo_loop_frames() -> String {
        RELEASED.with_borrow(|stored| match stored {
            Some(counts) => format!("normal={:?}, error={:?}", counts[0].get(), counts[1].get()),
            None => "loops not started".to_owned(),
        })
    }
}
