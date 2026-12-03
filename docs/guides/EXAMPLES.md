# Examples

| Example | Demonstrates |
| --- | --- |
| [simple](../../examples/basic/src/bin/simple.rs) | A small facade-only application with one framed button. |
| [calculator](../../examples/basic/src/bin/calculator.rs) | Concrete typed actions, text updates and weighted layout. |
| [backend-frame-cube](../../examples/basic/src/bin/backend-frame-cube.rs) | A local COM leaf emitting solid triangles through the shared painter. |
| [full](../../examples/full/src/app.rs) | Menus, dialogs, editing, images, themes, containers and custom graphics. |
| [smoke](../../examples/smoke/src/main.rs) | Independent dynamic loading and explicit runtime/renderer boundary checks. |

Build and run the selected application directly:

```sh
cargo run -p neocogi-demo-basic --bin neocogi-demo-calculator
cargo run -p neocogi-demo-full --release --no-default-features --features dynamic,vulkan
```

Native defaults select `dynamic,glow`. The [native guide](COM_NATIVE.md) explains
Cargo artifact dependencies, monoliths, resources and browser builds. `-p` selects
the Cargo package and `--bin` selects one executable:

| Cargo package | Executable | Selection |
| --- | --- | --- |
| `neocogi-demo-full` | `neocogi-demo-full` | `full` |
| `neocogi-demo-basic` | `neocogi-demo-simple` | `simple` |
| `neocogi-demo-basic` | `neocogi-demo-calculator` | `calculator` |
| `neocogi-demo-basic` | `neocogi-demo-cube` | `backend-frame-cube` |
| `neocogi-demo-smoke` | `neocogi-demo-smoke` | `smoke` |
| `neocogi-demo-smoke` | `neocogi-com-bench` | Direct Cargo; requires `benchmark`, one linkage mode and one renderer |
| `neocogi-runtime-ui-example` | `neocogi-example-ui` | `runtime-ui` |
| `neocogi-asset-tools` | `neocogi-atlas-export` | Direct Cargo |
| `neocogi-asset-tools` | `neocogi-mac-os-9-theme-export` | Direct Cargo; requires `png_source` |
| `neocogi-inspect` (upstream) | `neocogi-inspect` | [Install the pinned upstream tool](COM_DEPENDENCY.md#inspector) |

Windows adds `.exe`. Browser binary targets use the same base names with `.wasm`.
For example, `cargo build -p neocogi-demo-basic --bin neocogi-demo-calculator`
builds the calculator and its native Cargo dependencies. The
[short native library names](COM_NATIVE.md#profiles-and-output) remain unchanged.

The CPU harness uses the selected provider composition and accepts `single`,
`deep` or `wide` as its workload argument. For example:

```sh
cargo run --locked -p neocogi-demo-smoke --profile min-size --no-default-features --features benchmark,dynamic,vulkan --bin neocogi-com-bench -- single
```

Use `monolith` in place of `dynamic` to link every provider statically. Timings
exclude composition setup; keep matching libraries beside a retained dynamic
benchmark executable when comparing builds.

The full demo preserves the fullscreen layer-zero X-Y grid beneath content-clipped
floating children. Left-drag the grid to orbit, use its wheel to zoom, or choose
Grid > Reset View. Grid > Minor Lines controls density. Closing the main Demo
Window hides it; Grid > Show Demo Window restores the same object. Minimize,
maximize and restore use the window manager's geometry policy.

Writer's **Choose font** icon sits beside the Body, Title, Heading, and Mono
presets. Search the Family list, choose a Style, and enter or select a Size in
points. OK applies the face and size to the selection as one undoable edit. With
a caret, the choice applies to subsequent typing, including after a click at the
same position. Moving to a different position resumes the local formatting.
Cancel and Escape discard the draft and return keyboard focus to Writer.

The chooser draws only visible selector rows in the theme font. Linux loads
installed outline-font metadata through Fontconfig when `fc-list` is available.
The chooser lists outline faces covering printable ASCII and within the 16 MiB
file limit.
Other targets offer bundled faces, which are also available while Linux discovers
its catalog. The UI provider owns the chooser and its worker. Browser builds
use the same chooser on the browser thread after the same debounce. Dynamic
native builds load the chooser with `libnc_ui`.
The preview uses 96 DPI and up to 512 × 128 physical pixels. At large sizes it can
show a clipped glyph at the selected size. The chooser retains the bytes behind the
matching ready preview through Apply, even when an installed font file has since
been replaced. If you confirm before that preview is ready, the worker reads the
chosen face once for Apply. Obsolete preview results are discarded before upload.

Accepted choices use separate immutable glyph sheets at the selected size. The
editor shares their coordinates between wrapping, hit testing, and paint, and
retains the sheets through undo, redo, and theme changes. The chooser prepares the
font's printable Latin-1 glyphs with an underscore fallback and reuses an
already admitted face revision and size for the lifetime of the editor. Each sheet is
bounded to 2048 × 2048 pixels, and Writer admits at most 32 sheets or 32 MiB of
RGBA payload. A choice that exceeds these limits leaves the dialog open.

File/View/Help menus demonstrate ordinary, disabled, checked and radio commands,
cascading theme/spacing menus and a separate Popup button. Menu shortcuts are
presentation hints; they do not automatically register keyboard accelerators.
The fruit Combo retains sixteen choices in an eight-row scrolling dropdown; menus
also scroll when frame space restricts them and flip or fit at the frame edges.
View > Show Textures scrolls to the sampler's images. The sample includes native
RGBA images, a compressed photograph and a deterministic noise texture. Images and
the Suzanne mesh are external by default, resolved beside the native executable.
The explicit `embed-assets` feature includes their bytes; browser `webgl` enables it.

The palette editor exposes 18 RGBA roles and five layout metrics. Default Skin
permits palette edits; image themes make those color controls inert and retain
their authored artwork. Scalar metrics remain editable. All four themes are
available on native and browser targets. Native file packages use the Skin service's
JSON loader; embedded builds compile them on Cargo's build host.
Accepted edits publish one immutable revision; animation frames do not repeatedly
reinstall unchanged styles. The log uses the actual TextBlock as its stored text,
and Enter/Submit share the concrete submission operation.

The [painter](../../examples/full/src/painter_demo.rs),
[falloff editor](../../examples/full/src/falloff.rs),
[grid](../../examples/full/src/grid.rs) and
[Suzanne viewport](../../examples/full/src/mesh.rs) implement `LeafContent` directly.
There is one COM widget allocation for each. Solid drawing uses the shared UI
painter; Suzanne owns its buffers, shaders, pipeline and camera uniform encoding.
It receives a restricted resource factory and records generic indexed draws in a
runtime-bounded view. The renderer has no semantic mesh or scene service.

Suzanne's OBJ decoder accepts finite three-component positions/normals, two-component
UVs, and faces with at least three positive absolute one-based indices. Positive
forward references resolve against the final arrays; zero, negative and out-of-range
indices fail with line context. Comments and other OBJ records are ignored. Missing
UVs become zero per corner, missing normals use the emitted triangle's flat normal,
and supplied normals are normalized. Zero-area triangles, unusable geometry and
invalid UTF-8 fail before mesh GPU creation. Polygon faces retain fan triangulation;
concave polygons and material loading are outside this decoder's supported subset.

Only finalized vertex values, triangle indices and referenced-position bounds leave
the decoder. Camera setup uses those bounds to choose clip planes and a finite zoom
interval once. Resize, orbit, pan and wheel/W/S zoom preserve the planes and publish
only usable matrices. Scales or translations unsupported by the demo's f32 camera
produce a setup error instead of silently rescaling geometry. Grid navigation uses
the same view owner with its own distance interval of 32–120 and far plane of 160.

## Keyboard and text

SDL and browser adapters forward copied logical keys, modifiers and repeat state
separately from committed UTF-8. The shared UI provides:

- Tab/Shift+Tab navigation among eligible controls in the active window.
- Ctrl+F6/Ctrl+Shift+F6 navigation among ordinary visible windows, retaining each
  window's remembered focus; modal and menu scopes keep their own input authority.
- Enter/Space activation, Space checkbox toggling, arrow-key numeric adjustment,
  disclosure expansion and combo selection.
- An initial Escape press to dismiss an active popup. Repeats and releases continue
  through ordinary input routing after that popup is gone.
- F10 or an unchorded Alt tap to enter menus; arrows, Home/End, Enter/Space and Escape
  navigate their actual compact rows.

In Writer, clicking a font preset, underline command, paragraph alignment,
Undo, or Redo keeps the window's current keyboard focus. When the editor has
focus, you can type immediately after the click. From the editor, Tab wraps to
Undo at the start of the toolbar, and Shift+Tab reaches Align Right at the end.
Keep pressing Tab to go forward or Shift+Tab to go backward. Enter or Space
activates a focused toolbar button, and traversal continues from that button.

The grid and falloff editor accept pointer focus without adding inert Tab stops.
Suzanne also accepts arrow-key orbiting and committed W/S zoom. Wheel input
routes to the grid or Suzanne beneath the pointer without requiring
keyboard focus. Both viewports explicitly request `WidgetOptions::GRAB_SCROLL`;
implementing a leaf's scroll handler alone does not opt it into wheel routing.
Suzanne converts physical wheel pixels to camera distance: a 30-pixel wheel line
matches one W/S half-unit step, and smaller trackpad deltas move proportionally.
The browser demo retains the same controls and all themes, while its native-filesystem picker is
inert. [WEB.md](WEB.md) documents IME and browser input limits; component/app writers
own the synchronization obligations in [COM_AUTHORS.md](../contracts/COM_AUTHORS.md).
