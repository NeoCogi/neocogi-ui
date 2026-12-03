# NeoCogi UI static SDK

`neocogi-ui` reexports canonical `neocogi-ui-contracts` clients and provides the optional implementations.

## Writer in the full demo

Writer supports mixed fonts, colors, and underline in one document, with paragraph alignment and undo and redo.

![Writer showing mixed font sizes, underlined text, colored code, and the formatting toolbar](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/4e9f2dc461e5949da5a8dff22bd9ecc446032e3a/docs/screenshots/rich-text-editor.png)

Enable `font-dialog` to preview and apply a selected font family, style, and point size.

![Font chooser with Open Sans Bold at 14 points and a live preview](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/4e9f2dc461e5949da5a8dff22bd9ecc446032e3a/docs/screenshots/font-chooser.png)

The color picker supports hue, saturation, opacity, and hex entry for text and highlights.

![Writer text color picker showing the color plane, opacity slider, and hex input](https://raw.githubusercontent.com/NeoCogi/neocogi-ui/4e9f2dc461e5949da5a8dff22bd9ecc446032e3a/docs/screenshots/writer-color-picker.png)

## Features

Enable `ui` for retained runtime and built-in nodes, `gfx` for graphics services, `builder` for atlas/font construction,
`font-dialog` for the standard font chooser and its preview worker, `skin` for appearance compilation,
`theme-json` for external themes and `document` for UI documents.
Empty defaults keep implementation modules unlinked. `plugin_descriptor()` supplies one `neocogi.ui` root;
its typed service getters return `NC_E_NOT_FOUND` when their implementation feature is disabled.

The same code is linked by `neocogi-ui-dylib`. No implementation module owns a separate plugin identity.

`neocogi_ui::json` uses the published COM JSON provider for owned document values,
bounded sessions and diagnostics. UI owns no text parser, writer or Serde bridge.
It is available without runtime features; see [the format contract](docs/json.md).
