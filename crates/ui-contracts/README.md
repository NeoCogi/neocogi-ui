# NeoCogi UI contracts

Canonical UI, node, document, GFX and Skin declarations, typed caller conveniences and shared bounded values.
This crate contains no retained runtime, concrete widget implementation, image decoder or font rasterizer.
Enable `build-support` in build dependencies for consumer-owned NCIDL generation using packaged schemas.
Native and browser implementations live in `neocogi-ui`; `neocogi-ui-dylib` owns only the final native export.

The NCIDL files keep one public namespace while grouping related contracts:

- `ui/core/widgets.ncidl`: widget policy, lifecycle, text, and dispatch capabilities.
- `ui/core/layout.ncidl`: constraints, measurement, child ownership, and scoped layout.
- `ui/core/scrolling.ncidl`: committed scrolling observations and requests.
- `ui/core/window_content.ncidl`: the explicit window-content layout boundary and corner presentation.
- `ui/core/rendering.ncidl`: paint values and the scoped painter.
- `ui/core/runtime.ncidl`: window, popup, runtime, and host services.
- `ui/nodes/widgets.ncidl` and `layout.ncidl`: concrete widget and container contracts.
- `ui/nodes/rich_text.ncidl`: styled editor, immutable snapshots, and change events.
- `ui/nodes/factory.ncidl`: construction methods; `window_scroll_area.ncidl` declares the specialized class.

`build_support/mod.rs` registers every shipped source for generation. Moving a declaration between
files in the same namespace preserves its interface definition; file paths describe organization,
not a second API or compatibility layer.
