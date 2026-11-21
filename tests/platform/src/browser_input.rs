use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcStatus, com_object};
use neocogi_platform_contracts::render::{abi::*, platform::*};
use neocogi_ui_contracts::UI_E_UPDATE_REQUIRED;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{EventTarget, HtmlCanvasElement, HtmlTextAreaElement, WebGl2RenderingContext};
#[wasm_bindgen(inline_js = r#"
export function lose_test_context(context) {
    const extension = context.getExtension("WEBGL_lose_context");
    if (!extension) throw new Error("WebGL loss extension unavailable");
    extension.loseContext();
}
export function record_panic(text) {
    document.getElementById('result').dataset.panic = text;
}
export function exercise(target, name) {
    if (name === 'compose-start') {
        target.dispatchEvent(new CompositionEvent('compositionstart'));
        target.value = '日本';
        target.dispatchEvent(new InputEvent('input', {isComposing:true}));
        target.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter', isComposing:true}));
    } else if (name === 'compose-end') {
        target.dispatchEvent(new CompositionEvent('compositionend', {data:'日本'}));
        target.dispatchEvent(new InputEvent('input', {data:'日本'}));
    } else if (name === 'paste') {
        target.value = 'é\n pasted';
        target.dispatchEvent(new InputEvent('input', {inputType:'insertFromPaste'}));
    } else if (name === 'tab') {
        target.dispatchEvent(new KeyboardEvent('keydown', {key:'Tab'}));
        target.dispatchEvent(new KeyboardEvent('keyup', {key:'Tab'}));
    } else if (name === 'key') {
        target.dispatchEvent(new KeyboardEvent('keydown', {key:'F'}));
    } else if (name === 'wheel') {
        const halfPixel = 0.5 * target.clientHeight / target.height;
        target.dispatchEvent(new WheelEvent('wheel', {deltaY:halfPixel, deltaMode:0}));
        target.dispatchEvent(new WheelEvent('wheel', {deltaY:halfPixel, deltaMode:0}));
    } else if (name === 'down') {
        target.setPointerCapture = () => {};
        target.dispatchEvent(new PointerEvent('pointerdown', {pointerId:7, isPrimary:true, buttons:1, clientX:10, clientY:10}));
    } else if (name === 'chord') {
        target.dispatchEvent(new PointerEvent('pointermove', {pointerId:7, isPrimary:true, buttons:3}));
    } else if (name === 'up') {
        target.dispatchEvent(new PointerEvent('pointerup', {pointerId:7, isPrimary:true, buttons:0}));
        target.dispatchEvent(new PointerEvent('lostpointercapture', {pointerId:7, isPrimary:true}));
    } else if (name === 'cancel') {
        target.dispatchEvent(new PointerEvent('pointercancel', {pointerId:7, isPrimary:true}));
    }
}
"#)]
extern "C" {
    /// Keeps the Rust panic diagnostic in the dumped DOM even when wasm traps without unwinding.
    fn record_panic(text: &str);
    /// Requests real WebGL loss on the same context used by the Platform window.
    fn lose_test_context(context: &WebGl2RenderingContext);
    /// Dispatches one deterministic DOM sequence against the actual installed Rust listeners.
    fn exercise(target: &EventTarget, name: &str);
}

/// Executes the browser integration through the published Platform and UI interfaces.
#[wasm_bindgen]
pub async fn run_browser_input_tests() {
    std::panic::set_hook(Box::new(|info| record_panic(&info.to_string())));
    static_com_editing_and_webgl();
}

/// Records copied input in delivery order through the public COM polling boundary.
#[com_object(IInputSink)]
struct InputRecorder {
    /// Poll delivers through a shared receiver. Take the owned batch between calls.
    events: RefCell<Vec<(UiInput, Vec<u8>)>>,
}

impl IInputSink for InputRecorder {
    /// Copies the payload before the platform's callback releases its borrow.
    fn input(&self, event: UiInput, text: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
        assert_eq!(text.offset(), 0);
        self.events.borrow_mut().push((event, text.as_slice().to_vec()));
        Ok(())
    }
}

/// Checks DOM input routing through the same window and textarea used by the editor.
fn browser_input(window: &ComPtr<IPlatformWindowAbi>, canvas: &HtmlCanvasElement, text: &HtmlTextAreaElement) {
    let recorder = InputRecorder::into_local(InputRecorder { events: RefCell::default() });
    let sink = recorder.query::<IInputSinkAbi>().unwrap();
    let capture = |target: &EventTarget, name: &str| {
        exercise(target, name);
        let mut status = window.poll(sink.as_com_ref()).unwrap();
        while status == PollStatus::Event {
            status = window.poll(sink.as_com_ref()).unwrap();
        }
        assert_eq!(status, PollStatus::Idle);
        recorder.try_borrow().unwrap().events.take()
    };

    let text: &EventTarget = text.unchecked_ref();
    assert_eq!(capture(text, "paste"), [(UiInput::Text, "é\n pasted".as_bytes().to_vec())]);
    assert!(matches!(
        capture(text, "key").as_slice(),
        [(UiInput::Key(key), bytes)] if key.key == KeyCode::Character(u32::from('F')) && bytes.is_empty()
    ));
    let canvas: &EventTarget = canvas.unchecked_ref();
    assert_eq!(capture(canvas, "wheel"), [(UiInput::Scroll(Point { x: 0, y: 1 }), Vec::new())]);
    assert!(matches!(capture(canvas, "down").as_slice(), [(UiInput::Pointer(_), _), (UiInput::Down { buttons: 1, .. }, _)]));
    assert!(matches!(capture(canvas, "chord").as_slice(), [(UiInput::Pointer(_), _), (UiInput::Down { buttons: 2, .. }, _)]));
    assert!(matches!(
        capture(canvas, "up").as_slice(),
        [(UiInput::Pointer(_), _), (UiInput::Up { buttons: 1, .. }, _), (UiInput::Up { buttons: 2, .. }, _)]
    ));
    capture(canvas, "down");
    assert_eq!(capture(canvas, "cancel"), [(UiInput::Cancel, Vec::new())]);
}

/// Registers all provider descriptors in one linked runtime, then exercises real DOM input,
/// inherited editing, committed IME placement and WebGL submission through their COM interfaces.
fn static_com_editing_and_webgl() {
    let runtime = crate::host_runtime();
    // SAFETY: All descriptions and referenced code/data live in this statically linked wasm.
    unsafe {
        runtime.register_plugin_descriptor(neocogi_ui::plugin_descriptor()).unwrap();
        runtime.register_plugin_descriptor(neocogi_platform::platform::plugin_descriptor()).unwrap();
    }
    let platform = runtime
        .acquire_plugin_root::<PlatformAbi>(neocogi_com_sdk::guid_from_qualified_name("neocogi.platform.webgl"))
        .unwrap();
    let assets = neocogi_demo_assets::load_bundle(crate::host_runtime()).unwrap();
    let native = platform
        .create_window(NcCopyFromBufferOffset::new(0, b"Browser COM regression"), Size { width: 640, height: 400 })
        .unwrap();
    let document = web_sys::window().unwrap().document().unwrap();
    let canvas = document.query_selector("canvas").unwrap().unwrap().dyn_into::<HtmlCanvasElement>().unwrap();
    canvas.style().set_css_text("width:640px;height:400px");
    let renderer: ComPtr<IRendererAbi> = native.query().unwrap();
    let factory = neocogi_ui_contracts::services::ui(runtime).unwrap();
    let gfx = neocogi_ui_contracts::services::gfx(runtime).unwrap();
    let mut core = factory.create_runtime(assets.as_com_ref(), gfx.as_com_ref()).unwrap();
    let host = native.graphics_host().unwrap();
    let surface = host
        .query::<IRenderSurfaceFactoryAbi>()
        .unwrap()
        .create_surface(RenderSurfaceDesc::Framebuffer)
        .unwrap();
    core.set_render_host(host.as_com_ref(), surface.as_com_ref()).unwrap();
    let nodes = neocogi_ui_contracts::services::nodes(runtime).unwrap();
    let widgets = nodes.bind(core.as_com_ref()).unwrap();
    let ui = neocogi_ui_contracts::Ui::from_interfaces(core, widgets).unwrap();
    let editor_owner = ui.widgets().textbox_unobserved("").unwrap();
    // The window takes exclusive ownership; later assertions use only a typed weak handle.
    let editor = editor_owner.handle();
    let window = ui
        .window("Editable COM window", Rect { x: 10, y: 10, width: 400, height: 180 }, editor_owner)
        .unwrap();
    let input = ui.input_sink().unwrap();
    exercise(canvas.unchecked_ref(), "tab");
    while native.poll(input.as_com_ref()).unwrap() == PollStatus::Event {}
    let size = native.size().unwrap();
    ui.update(size).unwrap();
    native.text_input(ui.text_input_area().unwrap()).unwrap();
    let text = document.query_selector("textarea").unwrap().unwrap().dyn_into::<HtmlTextAreaElement>().unwrap();
    assert_eq!(document.active_element(), Some(text.clone().into()));
    exercise(text.unchecked_ref(), "compose-start");
    assert_eq!(native.poll(input.as_com_ref()).unwrap(), PollStatus::Idle);
    exercise(text.unchecked_ref(), "compose-end");
    while native.poll(input.as_com_ref()).unwrap() == PollStatus::Event {}
    assert_eq!(ui.text_input_area().unwrap(), TextInputArea::None);
    ui.update(size).unwrap();
    assert_eq!(editor.text().unwrap(), "日本");
    ui.render(size, renderer.as_com_ref()).unwrap();
    // Changing CSS size requires the same explicit update-before-render used on SDL drawables.
    canvas.style().set_property("width", "500px").unwrap();
    let resized = native.size().unwrap();
    assert_ne!(resized, size);
    assert_eq!(
        ui.render(resized, renderer.as_com_ref()).map_err(|error| error.status),
        Err(UI_E_UPDATE_REQUIRED)
    );
    ui.update(resized).unwrap();
    ui.render(resized, renderer.as_com_ref()).unwrap();
    browser_input(&native, &canvas, &text);
    let context = canvas.get_context("webgl2").unwrap().unwrap().dyn_into::<WebGl2RenderingContext>().unwrap();
    lose_test_context(&context);
    assert!(context.is_context_lost());
    assert_eq!(native.size(), Err(PLATFORM_E_BACKEND));
    window.close().unwrap();
    assert!(!editor.as_interface().is_alive(), "closing the window releases its exclusively owned editor");
    ui.close().unwrap();
    drop(renderer);
    drop(native);
    assert!(canvas.parent_node().is_none());
    assert!(text.parent_node().is_none());
}
