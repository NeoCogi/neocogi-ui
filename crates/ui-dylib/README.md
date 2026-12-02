# NeoCogi UI dynamic library

Thin `nc_ui` shared-library entrypoint exposing the `neocogi.ui` implementation descriptor.
Features select the same static SDK services. The loader and all objects share the supplied COM runtime;
contract definitions and schema generation remain owned by `neocogi-ui-contracts`.

## Writer in the full demo

The dynamically loaded UI provides Writer’s rich-text editing, formatting toolbar, and undo and redo.

![Writer showing mixed font sizes, underlined text, colored code, and the formatting toolbar](../../docs/screenshots/rich-text-editor.png)

The font chooser previews the selected family, style, and point size before applying it.

![Font chooser with Open Sans Bold at 14 points and a live preview](../../docs/screenshots/font-chooser.png)

The color picker supports hue, saturation, opacity, and hex entry for text and highlights.

![Writer text color picker showing the color plane, opacity slider, and hex input](../../docs/screenshots/writer-color-picker.png)
