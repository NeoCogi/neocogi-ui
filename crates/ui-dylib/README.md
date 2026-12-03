# NeoCogi UI dynamic library

Thin `nc_ui` shared-library entrypoint exposing the `neocogi.ui` implementation descriptor.
Features select the same static SDK services. The loader and all objects share the supplied COM runtime;
contract definitions and schema generation remain owned by `neocogi-ui-contracts`.

## Writer in the full demo

The dynamically loaded UI provides Writer’s rich-text editing, formatting toolbar, and undo and redo.

![Writer showing mixed font sizes, underlined text, colored code, and the formatting toolbar](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/4e9f2dc461e5949da5a8dff22bd9ecc446032e3a/docs/screenshots/rich-text-editor.png)

Enable the opt-in `font-dialog` feature to include the font chooser in `nc_ui`.
From the workspace, run `cargo build -p neocogi-ui-dylib --features font-dialog`.
The chooser previews the selected family, style, and point size before applying it.

![Font chooser with Open Sans Bold at 14 points and a live preview](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/4e9f2dc461e5949da5a8dff22bd9ecc446032e3a/docs/screenshots/font-chooser.png)

The color picker supports hue, saturation, opacity, and hex entry for text and highlights.

![Writer text color picker showing the color plane, opacity slider, and hex input](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/4e9f2dc461e5949da5a8dff22bd9ecc446032e3a/docs/screenshots/writer-color-picker.png)
