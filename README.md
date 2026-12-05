# NeoCogi UI

NeoCogi UI is a retained Rust UI library for native and browser applications.
It includes built-in widgets, resource and theme services, and UI document
loading. Applications use typed COM interfaces.

| Crate | Use |
| --- | --- |
| [`neocogi-ui`](https://crates.io/crates/neocogi-ui) | Link the UI implementation into your Rust application. |
| [`neocogi-ui-dylib`](https://crates.io/crates/neocogi-ui-dylib) | Load the same implementation as the native `nc_ui` shared library. |
| [`neocogi-ui-contracts`](https://crates.io/crates/neocogi-ui-contracts) | Use typed clients, shared values and NCIDL schemas for hosts, plugins and code generation. |

NeoCogi UI `0.3.1` uses COM ABI v3 with COM, IDL, serialization and Platform
`0.4.0`. Platform supplies native and browser services, graphics resources, shader
compilation and renderer backends. Rebuild hosts and providers together when
changing versions. [NeoCogi Platform](https://github.com/NeoCogi/neocogi-platform)

## Getting started

### Static linking

Enable the services your application needs and register `neocogi_ui::plugin_descriptor()`
with the COM host. The static crate reexports the typed contracts and starts with
empty default features.

```toml
[dependencies]
neocogi-ui = { version = "=0.3.1", features = ["ui", "gfx", "skin"] }
neocogi-com-sdk = "=0.4.0"
```

### Dynamic loading

Build the shared library from the extracted `neocogi-ui-dylib` crate directory.
Its defaults enable `ui` and `gfx`. This command also enables the font chooser.

```sh
cargo build --locked --release --features font-dialog
```

Load `libnc_ui.so` on Linux, `libnc_ui.dylib` on macOS or `nc_ui.dll` on Windows
with the application's COM host. The library exports `nc_get_plugin_descriptor_v3`.
Both linkage modes expose the same `neocogi.ui` root and use the runtime supplied
by the host. [Native deployment guide](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/guides/COM_NATIVE.md)

### Features

Use `ui` for the retained runtime and built-in nodes, `gfx` for graphics services,
`builder` for font and atlas construction, `skin` for appearance compilation and
`theme-json` for external themes. The static crate also provides the `document`
feature for UI documents. Both providers offer `font-dialog` for the standard font
chooser and its preview worker. Getters for disabled services return
`NC_E_NOT_FOUND`. [Cargo feature reference](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/guides/FEATURES.md)

`neocogi_ui::json` uses the COM JSON provider for owned values, bounded sessions
and diagnostics. The API is available without enabling UI runtime features.
[JSON format contract](https://github.com/NeoCogi/neocogi-ui/blob/master/crates/ui/docs/json.md)

## Themes

The full demo shows the default skin and the bundled Windows 3.11 and classic
Mac OS 9 themes. Select a theme from **View → Theme** in the Demo Window.

### Default

![Full demo with the default dark skin](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/2f12f555a89535fb6ab398b6b7f740292038384d/docs/screenshots/default.png)

### Windows 3.11

![Full demo with the Windows 3.11 for Workgroups theme](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/2f12f555a89535fb6ab398b6b7f740292038384d/docs/screenshots/windows-3.11.png)

### Mac OS 9

![Full demo with the classic Mac OS 9 Platinum theme](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/2f12f555a89535fb6ab398b6b7f740292038384d/docs/screenshots/mac-os-9.png)

## Writer in the full demo

Writer supports mixed fonts, colors and underline in one document, with
paragraph alignment and undo and redo.

![Writer showing mixed font sizes, underlined text, colored code, and the formatting toolbar](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/2f12f555a89535fb6ab398b6b7f740292038384d/docs/screenshots/rich-text-editor.png)

Enable `font-dialog` to preview and apply a font family, style and point size.

![Font chooser with Open Sans Bold at 14 points and a live preview](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/2f12f555a89535fb6ab398b6b7f740292038384d/docs/screenshots/font-chooser.png)

The color picker supports hue, saturation, opacity and hex entry for text
and highlights.

![Writer text color picker showing the color plane, opacity slider, and hex input](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/2f12f555a89535fb6ab398b6b7f740292038384d/docs/screenshots/writer-color-picker.png)

## Typed application code

Use an initialized `Ui` to create a window and mount a button.

<!-- checked-example: application-install -->
```rust
use neocogi_ui::*;
use neocogi_com_sdk::{ComPtr, NcStatus};

fn install(ui: &Ui) -> Result<ComPtr<IWindowAbi>, NcStatus> {
    let hello = ui.widgets().button_unobserved("Hello, world!")?;
    let mut content = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch)?;
    content.insert(0, hello, LinearEdge::new(LayoutTrack::Content))
        .map_err(|(status, _returned_widget)| status)?;
    ui.window("Hello", Rect { x: 40, y: 40, width: 300, height: 120 }, content)
        .map_err(|(status, _returned_root)| status)
}
```

The `neocogi.ui` root exposes typed `ui()`, `nodes()`, `gfx()` and `skin()` services.
`NodesPluginFactory::bind` takes a borrowed `UiRuntime`, queries the public
`IConstructionHost`, `IChoiceMenus`, window and resource capabilities, and returns
one host-bound factory. `Ui::from_interfaces(runtime, factory)` verifies that both
sides expose the same canonical `IWidgetHost` identity before permitting construction.

Use `events::channel()` to obtain one common `IEventReceiver` and its inbox.
Pass the same receiver to observed widgets through `*_with_queue`. Each message
owns a `ComBox<IEventAbi>` and a weak origin. Later, the dispatcher queries the
concrete immutable event interface and updates ordinary mutable application state.

<!-- checked-example: application-events -->
```rust
use neocogi_ui::events::{channel, Dispatcher, EventMessage, MessageProcessor};

/// Application state changed at the deferred handler boundary.
struct Counter {
    /// Accepted activations from a still-live button.
    count: u32,
}
impl MessageProcessor for Counter {
    type Message = EventMessage;
    /// This application ignores queued work from a removed button.
    fn handle(&mut self, message: EventMessage) -> Result<(), NcStatus> {
        let Some(origin) = message.origin.widget::<ButtonAbi>()? else { return Ok(()); };
        if origin.is_alive() && message.query::<IActivatedEventAbi>()?.is_some() {
            self.count += 1;
        }
        Ok(())
    }
}

// Inside application setup, with an initialized `ui: &Ui`:
let (queue, messages) = channel();
let button = ui.widgets().button_with_queue("Count", Some(queue.as_com_ref()))?;
let window = ui.window("Counter", Rect { x: 20, y: 20, width: 400, height: 200 }, button)
    .map_err(|(status, _unmounted)| status)?;
let app = Dispatcher::into_local(Dispatcher::new(Counter { count: 0 }, messages));
let dispatcher = app.query::<IApplicationDispatcherAbi>()?;
```

Retain `app` and `dispatcher` in application state. After forwarding platform input
each frame, call the outer update with the current `size: Size`, then synchronize
text-input geometry and render.

<!-- checked-example: application-update -->
```rust
ui.update_with_events(size, dispatcher.as_com_ref())?;
```

This handler ignores removed buttons. Their captured event facts remain readable.
`is_alive()` observes liveness, and later widget calls check it again. Use
`*_unobserved` to construct a widget without event delivery. The Button walkthrough
exercises activation and a queued event after removal. [Button walkthrough](https://github.com/NeoCogi/neocogi-ui/blob/master/crates/ui-contracts/docs/button_events.rs) · [Event delivery and ownership](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/contracts/CLASS_EVENT_STREAMS.md)

Nested components own their inbox inside the widget and implement
`IWidgetDispatcher::dispatch_next`. The runtime settles descendants before
application messages and later raw input. Deferred application publication uses
`MessageProcessor::apply_pending_changes` with an explicit `ApplyOutcome` at the
guarded application boundary. Setters retain invalidation. Custom widget updates
report `GeometryChange::Changed` when measurement or placement inputs change.
Resize invalidation is independent.

External shared state, hidden/skipped updates and observational painting remain
explicit widget/app responsibilities. Read [COM_AUTHORS.md](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/contracts/COM_AUTHORS.md)
for the complete requirements and examples. Local custom leaves implement
`LeafContent`; custom graphics use restricted GPU resource factories and scoped
render views. Clients define their own vertex layouts, shaders and uniform bytes.
[GPU rendering contracts](https://github.com/NeoCogi/neocogi-platform/blob/master/docs/contracts/GPU_RENDERING.md) describe lifetime,
validation and viewport authority. Native GPU types stay inside their renderer plugin.

The [documentation index](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/README.md) links authoring, assets, deployment and
implementation references. [Examples](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/guides/EXAMPLES.md) maps each feature to working
source. [FEATURES.md](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/guides/FEATURES.md) defines current feature ownership, while
[COM_DESIGN.md](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/architecture/COM_DESIGN.md) defines the accepted component architecture.

## Develop from a checkout

### Workspace layout

| Directory | Purpose |
| --- | --- |
| `crates/ui-contracts` | Canonical UI/GFX/Skin/design contracts, portable values, typed clients and packaged IDL/build support |
| `crates/ui` | Feature-selected retained runtime, nodes, graphics, skin, authoring and documents |
| `crates/ui-dylib` | Thin `nc_ui` shared library exposing the static implementation's single service root |
| `examples` | Full/basic/smoke applications, runtime loading and an independent UI extension |
| `tools` | Asset export |
| `tests/platform` | UI/GFX integration against platform/backend contracts |
| `docs` | UI contracts, architecture, deployment and attribution |

The COM SDK, host implementation, IDL compiler and inspector are maintained
together. All COM dependencies use the exact crates.io release `0.4.0`.
[NeoCogi COM](https://github.com/NeoCogi/neocogi-com) · [Dependency updates](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/guides/COM_DEPENDENCY.md) · [Releasing](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/project/RELEASING.md) · [UI and COM history](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/project/HISTORY.md)

### Build and run

The following commands run from a clone of the [NeoCogi UI repository](https://github.com/NeoCogi/neocogi-ui).
The development workspace selects `nightly-2026-09-29` with `rust-src` for
Cargo artifact dependencies and the min-size profile. Native applications need
SDL2 and the libraries for their selected graphics backend.
[Backend prerequisites](https://github.com/NeoCogi/neocogi-ui/blob/master/crates/ui/docs/runtime/BACKENDS.md)

Platform, COM, and IDL packages use exact `=0.4.0` requirements, and
`rs-math3d` uses `=0.21.0`. Internal production/build dependencies
use the exact UI version `=0.3.1`. The checked-in lockfile pins the registry
dependencies for checkout builds.

```sh
cargo fetch --locked
cargo run --locked -p neocogi-demo-basic --bin neocogi-demo-calculator
cargo run --locked -p neocogi-demo-full
cargo run --locked -p neocogi-demo-full --no-default-features --features monolith,glow,embed-assets
cargo run --locked -p neocogi-runtime-ui-example
```

Native defaults select dynamic providers and Glow. Build Vulkan or WGPU with
`--no-default-features --features dynamic,vulkan` or `dynamic,wgpu`.
The linkage choice applies to UI, Platform and serialization. All three use
DLLs with `dynamic` and linked descriptors with `monolith`. Cargo stages
providers and resources beside the executable. [Example programs](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/guides/EXAMPLES.md)

For the browser, run `scripts/web-demo.sh serve` and follow the local URL.
The [WebGL guide](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/guides/WEB.md) covers input and browser validation.

### Validation

```sh
python3 scripts/package_inputs.py --check
python3 -m unittest discover -s scripts -p 'test_*.py'
cargo test --locked -p neocogi-ui-contracts -p neocogi-ui --all-features --features neocogi-platform/glow --all-targets
```

[UI testing](https://github.com/NeoCogi/neocogi-ui/blob/master/crates/ui/docs/runtime/TESTING.md) and
[CI](https://github.com/NeoCogi/neocogi-ui/blob/master/.github/workflows/rust.yml) describe independent consumers, providers,
native rendering, and browser checks.

## License

Project-authored code uses the [BSD 3-Clause License](https://github.com/NeoCogi/neocogi-ui/blob/master/LICENSE). The external
[neocogi-com SDK](https://github.com/NeoCogi/neocogi-com/blob/92fa66ebc70888f71f2d07f2bbc14335a2ffd4e6/LICENSE-MIT)
and portions derived from rxi/microui use MIT terms. The retained GFX allocation
probe and document test schema keep their [COM fixture MIT notice](https://github.com/NeoCogi/neocogi-ui/blob/master/LICENSES/COM-fixtures-MIT.txt). Bundled assets retain the
licenses recorded in [asset attribution](https://github.com/NeoCogi/neocogi-ui/blob/master/docs/project/ASSETS.md).
