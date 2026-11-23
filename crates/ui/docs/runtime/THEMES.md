# JSON themes

Enable `theme-json` on `neocogi-ui` to compile strict, versioned JSON
into portable resource tables. It is optional; the retained runtime does not read theme files itself. Native applications construct `ThemeLoader` with an
explicit GFX `AssetLoader` and `AssetPublisher`, then pass an explicit original
base bundle. Skin reads and validates the document while GFX alone bakes referenced fonts and PNGs, copies
the base resource bundle, validates references, and publishes the revision. Build
tools call `neocogi_ui::authoring::theme::load` or `load_bytes`; the latter reads referenced
assets through an explicit `AssetSource` implementation. Their offline `LoadedTheme`
contains a display name and validated `AssetData`, with no native UI skin or resource IDs.
Both forms resolve the document into one private typed `ThemeRecipe` and execute it through
`AssetLoader` and `AssetPublisher`. Offline builds instantiate the same GFX implementation
statically instead of maintaining a second native construction algorithm inside Skin.

Loading prepares an immutable candidate. Through a mutable `Ui` reference,
`Ui::install_assets` validates its catalog and resources, asks the renderer to upload
its pixels, then publishes the complete revision. Loading alone never changes a UI,
so applications can prepare several choices before selection.

All PNG paths are relative to the JSON file. Repeated state entries that resolve to the same path
share one decoded atlas region; their source insets, destination insets, and tints remain
independent typed patch metadata. UI submits that complete metadata as one operation; GFX resolves
the referenced icon, slices all visible cells, clips them, and joins their output with text, icons,
and flat fills in the ordinary atlas vertex batch. External textures remain reserved for
application-owned images.
A failed load leaves the active renderer and its external textures untouched.

## Bundled example themes

The repository includes [`themes/windows-3.11/theme.json`](../../../../themes/windows-3.11/theme.json),
[`themes/windows-95/theme.json`](../../../../themes/windows-95/theme.json), and
[`themes/mac-os-9/theme.json`](../../../../themes/mac-os-9/theme.json). All use original BSD-licensed pixel
artwork authored for this project; their directory READMEs identify the GTK, platform-guideline,
and gallery references used for visual research and explicitly document that no third-party theme
files were copied.

The full demo loads the Default Skin and every bundled file once at startup. Choose them from
`View > Theme`; each selection installs a pristine editable copy, so the existing Skin Editor can
modify it without changing the stored base theme. Native file packages enable the
skin plugin's `theme-json` feature and stage the theme directories beside the
executable. Embedded and browser packages compile
those same themes on Cargo's host and ship resolved tables.

## Minimal schema

```json
{
  "schema_version": 3,
  "name": "Example",
  "skin": {
    "metrics": {
      "padding": 4,
      "spacing": 4,
      "title_height": 20
    },
    "palette": {
      "text": {
        "r": 0,
        "g": 0,
        "b": 0,
        "a": 255
      },
      "button": {
        "r": 192,
        "g": 192,
        "b": 192,
        "a": 255
      },
      "selection_background": {
        "r": 0,
        "g": 0,
        "b": 128,
        "a": 255
      }
    }
  }
}
```

The source uses the [COM JSON provider](../json.md). Records have named fields,
options use `null` or `{"$some": value}`, and enum cases use `{"$case": "Name"}`
with a typed `$value` payload when present. Appearance maps use `$map` key/value
pairs with generated canonical role names. Generated colors have `r`, `g`, `b`,
`a` fields; generated numerical enums retain their declared integer representation.

```json
{
  "patch": {
    "$some": {
      "$case": "Image",
      "$value": {
        "path": "button-normal.png",
        "tint": {
          "$some": {
            "r": 255,
            "g": 255,
            "b": 255,
            "a": 160
          }
        }
      }
    }
  }
}
```

A state stores that visual as `"normal": {"$some": ...}`. Caption cases use
`{"$case":"TitleCentered"}` and other declared Rust case names. Numerical IDL
metrics use their declared integer values. Complete bundled recipes demonstrate
the optional font/icon sections and named appearance maps.

Theme schema 3 uses the COM JSON provider. Earlier file schemas and the UI's
S-expression codec are removed. Input and encoded output retain the 64 MiB
ceiling, with finite SDK collection, value and syntax budgets. Serialization
borrows immutable sections and never clones the document before encoding.


The optional `fonts` object is all-or-nothing. When present, it declares atlas texture dimensions
and requires file/size recipes for `body`, `small`, `title`, `heading`, and `mono`.
An optional `document_title` recipe supplies the document title font. When omitted,
the DocumentTitle role uses Heading. The optional `icons` object is all-or-nothing and supplies the eight closed
`IconRole` recipes: `close`, `expand`, `collapse`, `check`, `expand_down`, `open_folder`,
`closed_folder`, and `file`. All paths are relative to the JSON file. Loading copies application
resources that are not being replaced into a fresh atlas, preserves their catalog
names, then rasterizes fonts and packs semantic icons and unique image sources.
The UI assigns or preserves its local IDs when it imports the resulting revision.
Without a font recipe, an artwork-bearing theme reuses the application resource catalog's atlas
dimensions and repacks its baked glyphs. Without an icon recipe, it preserves every base icon. A
flat palette-only theme retains the source pixels and metadata without decoding or
repacking files. Pass the original application bundle to each independent theme
load so previously selected theme-private artwork is not accumulated. The
bundled classic themes all provide explicit font recipes and dimensions.

Local `FontId` and `IconId` values belong to the UI consumer. Semantic font roles
select a baked variant from the active theme; named resource references preserve
the same local identity when a compatible revision retains their catalog names.
Custom rendering code that caches UVs must refresh them after installing a new
revision. No native ID is transferred between plugins.

An appearance or state may be omitted. Every omitted state keeps its own flat-color fallback; it
does not borrow another state's patch. A state may set `content_color` without a patch to recolor
its text and semantic glyphs over that fallback. Conversely, a patch may omit `content_color` and
retain the fallback color. This makes partial themes predictable and lets a theme use images only
where they add value.

The optional `patch` is a tagged, closed record. `(record (type "solid") (color (0 0 0 255)))`
supplies a flat RGBA patch; `(record (type "framed") (border (0 0 0 255)) (center (255 255 255 255)))`
supplies a resource-free three-by-three patch. The `image` record shown above supplies atlas-backed
artwork; its optional `source_insets` is `(some (record (left 2) (top 2) (right 2) (bottom 2)))`. A framed patch paints `border` into
all eight fixed cells and `center` into the stretchable middle cell using the role's destination
`insets`. `source_insets` and `tint` exist only on the image variant, so the schema cannot represent
an image path without an image patch or attach slicing metadata to a color patch. Image paths are
relative to the JSON file; omitted image tint is opaque white, and omitted source insets reuse the
role's destination `insets`.

`skin.metrics.window_scroll_layout` is `independent` by default. `integrated` tells an explicitly
constructed `WindowScrollArea` to reuse the window frame, apply content insets inside its viewport,
and reserve the actual resize corner. Ordinary ScrollArea/TextArea roots and nested widgets remain
independent. The component is used across themes; applications need no theme-name checks or per-widget
mode switches. The live Skin Metrics editor exposes this policy.
`appearances.chrome.window_scroll_corner` supplies optional base, active, and disabled corner
artwork. It is transparent by default. WindowScrollArea chooses its corner layers from actual visible
scrollbars, activation, and resize availability, while the window supplies the common draw/hit rectangle.

`insets` controls destination layout and stretching. `source_insets` divides the PNG and defaults to
the role's destination insets. Source insets must be nonnegative. If opposing
source slices exceed the PNG, GFX shrinks them proportionally and overlays the
surviving image cells with pink (`#FFC0CB`) at 0.5 opacity, represented by alpha
byte 128. The compiler retains the original slices so the diagnostic survives
publication. Destination insets may also exceed a runtime control; GFX reduces
those sides proportionally without pink when the source slices fit. Exact fits
remain untinted, negative slices are errors, and hidden/empty cells stay absent.

## Skin fields

The optional `skin.metrics` object compiles into the generated `AssetMetrics` record and accepts:

- `default_cell_width`
- `padding`
- `window_content_insets` (`left`, `top`, `right`, and `bottom` application-body insets)
- `spacing`
- `indent`
- `title_height`
- `window_border` (`left`, `top`, `right`, and `bottom` structural edge thicknesses)
- `scrollbar_size`
- `scrollbar_mode` (`plain`, `end_buttons_fixed`, or `end_buttons_proportional`; end buttons are square and use `scrollbar_size`)
- `thumb_size`
- `combo_indicator_width` (zero uses the dropdown icon width)
- `combo_indicator_spacing` (equal clearance above, below, and to the right of the button)
- `combo_padding` (`left`, `top`, `right`, `bottom` around header text inside its frame)
- `combo_row_padding` (`left`, `top`, `right`, `bottom` around choice-row text)

`plain` keeps the existing uninterrupted, proportional shaft and centers the thumb on a shaft
click. Both `end_buttons_*` modes reserve one square arrow at each end of either axis; arrow clicks
advance one owner-defined step and shaft clicks advance one viewport page. `end_buttons_fixed`
keeps a scrollable thumb at `thumb_size`, while `end_buttons_proportional` grows it with the visible
fraction and still respects `thumb_size` as its minimum. A non-scrollable range fills the remaining
shaft with an inert thumb in either mode.

The optional `skin.fallback_frame_insets` value supplies `left`, `top`, `right`, and `bottom`
destination geometry while constructing flat fallback patches. The optional `skin.palette` object
is the concrete `FlatPalette` and accepts RGBA byte arrays under these keys:

- `text`, `border`, `window_background`, `title_background`, `title_foreground`
- `disabled_foreground`, `disabled_background`, `disabled_title_foreground`
- `panel_background`, `button`, `button_hovered`, `input`, `input_hovered`
- `scrollbar_track`, `scrollbar_thumb`, `control_focus`
- `selection_background`, `selection_foreground`, `window_active`
- `menu_foreground`, `menu_background`

These colors construct the canonical generated family records before any per-state patch or
`content_color` override is installed. Each role/state field is one `AssetVisual`; runtime paint
projects its patch and content color together, and no erased, string-keyed, or parallel native
catalog participates.

The optional `skin.window_chrome` object is an asset-document recipe compiled directly into the
IDL-generated `AssetChrome` transfer record. It accepts
`title_alignment` (`leading` or `centered`), `minimized_content_height`, `shadow_offset` (`x`/`y` signed pixels), a `captions` object containing `close_side`,
`minimize_side`, `maximize_side`, `placement`, `edge_spacing`, `minimum_extent`, `inner_spacing`, and
`show_without_activation`, and an optional `active_title_backdrop` containing `color` and
`horizontal_padding`. Omitted fields produce the conventional generated `AssetChrome` values
shared by compiler and runtime; there is no runtime-only chrome record to synchronize.
`placement` defaults to `outer_equal`. In that mode `edge_spacing` is the desired clearance from
the outer window top and selected side, and from the bottom of the title. The runtime accounts for
the structural frame when sizing and placing square caption controls. It raises the effective
clearance to at least the relevant frame thickness, and `minimum_extent` or a title too small to
hold the control can prevent exact equality. `title_centered` retains the classic layout:
`edge_spacing` title pixels above and below each caption, with caption banks flush to the title
side. The bundled classic themes select `title_centered` to preserve their source artwork.

The authoring library reads and writes COM JSON schema 3. Each theme is one
self-contained document. An `extends` field is rejected. Optional fields select
built-in fallbacks or resources from the supplied base bundle.

Each state can override `insets`, `center_visible`, `content_color`, and `patch`.
Omitted state insets use the role geometry. An image without `source_insets`
uses its resolved destination insets. The `Flat` patch case takes nine color
records in row-major order from top-left to bottom-right. Setting
`center_visible` to false hides the center and retains its color or image pixels.

`neocogi_ui::authoring::theme::ThemeDocument` provides typed mutable document
fields, `from_bytes`, `to_bytes`, and compilation through supplied GFX services.
Parsing retains relative resource paths; only a disposable compilation snapshot
anchors them to the document location. Tools must compile/validate edits before
installing or saving them. Serialization itself performs no resource I/O.

The loader rejects unknown document fields, unknown skin/palette fields, unknown appearance
categories or role keys, unknown state fields, unsupported schema versions, and invalid names
before constructing an atlas. Family and role keys deserialize directly into concrete enums.
Compilation checks authored insets, metrics, caption geometry, and font and atlas dimensions
before opening referenced assets or starting an atlas build. Inset diagnostics identify the
authored field and values. Oversized nonnegative image insets remain valid and are drawn
with the GFX proportional shrink diagnostic.

## Loading and selecting

Runtime theme construction is provided by the optional skin plugin. Its typed loader
retains the GFX `AssetLoader` explicitly supplied by the application, reads a
native-path document, and produces a complete immutable `IAssetBundle`. Skin owns
schema and appearance policy; GFX owns the transactional atlas draft. The app
installs that bundle through `Ui::install_assets`; CPU validation and GPU upload must
succeed before the resource revision is published. Keep the original bundle interface
when a selector needs to restore the initial theme.

For programmatic changes, copy the current AssetMetrics, edit explicit fields, derive a
revision with the skin plugin's `StyleCompiler::derive_style`, then install it. Stable named font/icon identities belong
to the bundle catalog; a derived revision cannot reinterpret existing resource meanings.
See [asset authoring and export](../../../../docs/contracts/COM_ASSETS.md) and the full demo style editor.
The palette editor is enabled only for the flat theme, while image-backed themes retain
metric editing; multicolor image pixels are not inferred to be named palette fields.

## Appearance roles

The `appearances` object accepts four exact family objects, each with its own closed role-key
vocabulary:

- `surface`: `window`, `generic_frame`, `panel`, `tooltip`, `text_selection`
- `control`: `button`, `checkbox`, `text_input`, `item`, `combo`, `slider_track`,
  `slider_thumb`, `scrollbar_track`, `scrollbar_thumb`, `close_button`, `minimize_button`,
  `maximize_button`, `restore_button`, `resize_grip`
- `menu`: `bar`, `title`, `popup`, `item`, `choice_popup`, `choice_item`
- `chrome`: `window_frame`, `dialog_frame`, `title`, `window_shadow`

Category qualification makes local names such as `control.item` and `menu.item` unambiguous while
keeping widget implementation types out of the loader. Unknown categories, role names, and fields
are errors, so a misspelled state or control name cannot silently fall back to a flat appearance.

Each family accepts only states meaningful to it:

- surface roles contain `normal` and `disabled`;
- control roles contain `disabled`, plus `enabled` and `focused` objects whose nested fields are
  `normal`, `hovered`, and `pressed`;
- menu roles contain `normal`, `hovered`, `pressed`, `focused`, `open`, and `disabled`;
- chrome roles contain `base`, `active`, and `disabled`.

Nesting pointer state under the two available control branches makes disabled-hovered and
disabled-pressed combinations unrepresentable. Window activation and menu ownership stay in their
own domains rather than being encoded as duplicate role names.

`surface.window`, `surface.panel`, and container-owned `surface.generic_frame` are noninteractive
structure: their body and border resolve the normal appearance while the pointer moves across
them. Ordinary windows and modal dialogs intentionally share `surface.window`; they retain
independent `chrome.window_frame` and `chrome.dialog_frame` decorations. Losing
top-level activation selects the `base` state of `chrome.window_frame`, `chrome.dialog_frame`, and
`chrome.title` but does not rewrite enabled child widgets. A disabled widget or subtree
resolves `disabled` independently of activation; its content color uses `disabled_foreground` (or
`disabled_title_foreground` for chrome), and omitted patch states use
`disabled_background` as their flat fallback. The window surface remains in its normal state when
activation changes and selects disabled only when the complete root is disabled. Interactive
descendants, resize borders, caption controls, and the title remain free to resolve their own hover
and pressed states while enabled.

`WindowOption::DISABLED` is the explicit whole-window counterpart. It keeps the root visible and
keeps its retained update traversal running, but resolves the disabled frame/title states, intrinsic
menu bar, caption controls, and complete widget tree through `disabled`. It also rejects pointer,
keyboard, popup, move, resize, and caption input while retaining focus for later re-enabling. A
structural child window inherits a disabled structural parent; an owned modal dialog remains an
independent root so it can stay enabled above a deliberately disabled owner. This policy is
separate from ordinary activation: selecting another window never disables the former window's
children.

## Window borders and caption controls

`skin.window_border` is the window's structural border thickness. Its four values drive client
layout and the right/bottom one-axis resize hit regions. `chrome.window_frame.insets` and
`chrome.dialog_frame.insets` instead control the fixed visual corner span for their respective
three-by-three artwork; each active state is normalized to its corresponding base state's visual
authority. Keeping the values separate permits a four-pixel Windows 3.11 edge to carry a 23-pixel
L-shaped ordinary-window corner while a modal dialog uses a uniform four-pixel outline, without
reserving 23 pixels around either client. Themes declaring visible `control.resize_grip` artwork
retain a larger bottom-right two-axis resize region. When every grip state is transparent, resizing
uses only the outer right/bottom border and their intersection; an invisible grip cannot intercept
client widgets such as the scrollbar down button. Presence is determined across all enabled,
focused and disabled appearances, so hiding an inactive Mac grip never changes its mouse geometry.
A flat patch with no visible cells or an image with zero tint alpha declares no artwork; a nonzero-
tinted image declares artwork without scanning or retaining its PNG pixels in UI metadata. Corner
painting stays independent: an integrated window scrollbar can still paint its flat corner. Frame patches contribute only their eight outer cells; their center is
never a second background source. `surface.window` fills the complete root below that decoration,
including transparent frame pixels and any space exposed by `window_content_insets`.

`chrome.window_shadow` is an optional appearance painted behind a framed window or dialog at
`skin.window_chrome.shadow_offset`. It follows the usual base, active, and disabled chrome states,
and defaults to transparent. A zero offset records no shadow. Displacement affects painting only:
the shadow can extend outside the full frame, remains clipped to the inherited viewport, and
never reserves client space, changes the outer window rectangle, or captures input. Popup shadows
remain part of their separate popup appearance.

`skin.window_chrome.captions.show_without_activation` also controls resize-grip visibility.
When false, inactive windows paint their ordinary frame without caption faces or grip artwork;
active enabled windows retain each control's pointer state. Disabled windows omit the grip.
This presentation policy does not change the window's resize regions or application content.

`skin.window_content_insets` is a separate four-edge inset around the application body. Root
geometry applies it after the frame, title, and menu bar have been allocated, so it never narrows
the menubar and never changes ordinary widget padding. The Windows 3.11 theme uses a two-pixel
margin, Mac OS 9 uses four pixels, Windows 95 uses zero, and the default flat Skin retains five pixels.
`WindowOption::NO_PADDING` overrides the metric with zero for an individual root.
The full demo's Skin Metrics editor exposes these four values as `Content left`, `Content top`,
`Content right`, and `Content bottom` sliders, each ranging from 0 to 16 pixels.

Application-authored widget popup windows use the `menu.popup` appearance for both their structural
client inset and outer frame paint. Combo choices instead occupy a compact manager-owned menu
surface. Its shell uses `menu.choice_popup` for both structural insets and paint, and every leaf or
branch uses `menu.choice_item` for its complete normal, hovered, pressed, focused, open, and disabled
appearance. Command menus continue to use `menu.popup` and `menu.item`. Neither path borrows ordinary
window L-corners or `skin.window_border` for its popup outline.

`combo_padding` and `combo_row_padding` are independent of global `padding`. Both default to
`{ left: 5, top: 2, right: 5, bottom: 2 }`. Their nonnegative values participate in measurement and
baseline alignment using the same four-edge record. Header text excludes the indicator button
and its trailing clearance. `combo_indicator_spacing` defaults to two pixels between the button
and the inner field edges above, below, and on its right. Each bundled classic theme uses zero
for its full-height button artwork. Measurement reserves the trailing clearance and the taller
of the padded label and the icon with its vertical clearance. In a constrained field, the three
gaps shrink together to keep the face inside the field. The width setting only controls the
button width. Choice-row padding also controls intrinsic width, row
height, visible-row fitting, and the matching pointer geometry. Bundled Mac OS 9 and Windows 3.11
explicitly retain their previous four/two-pixel text spacing and popup artwork. Windows 95 uses
header insets `2/1/2/1`, row insets `1/0/1/0`, a white one-pixel black-bordered choice shell and navy
selection. The current font remains unchanged.

Skin Metrics exposes `Combo button width` (0–128), four `Combo text` edge sliders, and four
`Choice text` edge sliders (0–16). Edits publish the same immutable asset revision as other metrics.
Bulk asset schema 10 adds the two menu roles and the two padding records; old compiled asset tables
must be rebuilt. Theme authoring emits schema version 3; omitted fields retain their defined defaults.

Bulk asset schema 11 adds `surface.tooltip`. This appearance controls the background, border, and
text color of plain-text tooltips independently of menu colors. Themes without an override use a
light tint of their menu background with dark text. The bundled Windows 95 theme uses pale yellow,
Windows 3.11 uses white, and Mac OS 9 uses a warm off-white. Rebuild compiled asset tables with the
new surface role. Existing schema-version 3 theme recipes may omit the override.

Bulk asset schema 12 adds `surface.text_selection` for rich text that uses the
editor's default colors. Set `center_visible` to true to use the palette's
selection background and foreground. Themes can also supply a center fill and
matching `content_color`. The bundled Windows 3.11 and Windows 95 themes use
their respective blues with white ink. Omitted
appearances and spans with explicit visible colors use the displayed colors in
reverse. Theme JSON remains at schema version 3. Rebuild compiled asset tables
for the new role.

Bulk asset schema 13 adds `skin.metrics.combo_indicator_spacing`. Rebuild compiled asset tables
for the new metric. Theme JSON stays at schema version 3.

Window caption controls are enabled explicitly through `WindowOption::MINIMIZE_BUTTON` and
`WindowOption::MAXIMIZE_BUTTON`. The close button remains enabled unless `WindowOption::NO_CLOSE`
is present. Caption and resize controls receive nested enabled/hovered and enabled/pressed states
from manager-owned pointer capture just like widgets. A press dragged away from its originating
caption button is no longer painted pressed and does not activate on release.

The manager draws each caption control's close, minimize, maximize, or restore symbol using that
control state's `content_color`. Image-backed caption faces that already contain their complete symbol
set `content_color` alpha to zero. There are no separate caption-glyph roles or window-chrome switch,
so the same role/state visual fully describes each control without special handling in the loader.

`skin.window_chrome` supplies exact platform geometry without a loader-owned preset enum. The
skin plugin emits `AssetChrome`; the UI runtime retains and consumes that generated record
directly. A
conventional theme may omit it and receive leading text with trailing caption buttons. The bundled
Mac theme directly selects centered text, a compact leading close box, trailing
zoom/windowshade controls, and an active-title backdrop. Its caption PNGs are complete faces, so
these states use a transparent content color and do not show an additional manager-owned symbol. The
manager consumes only its concrete `AssetChrome` fields and never branches on a theme or
platform mode.

Minimize keeps the retained window visible, saves its expanded height, reduces its application body
to `minimized_content_height`, and emits `IWindowMinimizedEvent`. Activating minimize again restores
the saved height and emits `IWindowRestoredEvent`. Maximize saves the exact normal outer rectangle,
tracks the complete inherited viewport, and emits `IWindowMaximizedEvent`. Activating the same
caption position while maximized uses `control.restore_button`, restores the saved rectangle, and
emits `IWindowRestoredEvent`.

## Compatibility with retained application resources

`Ui::install_assets` authenticates the candidate's catalog identity and verifies
that every original application font and icon is still present before requesting
GPU work. An unrelated bundle with identical names is rejected with `UI_E_OWNER`;
a missing required resource is rejected with `NC_E_INVALID_ARG`. Failed validation
or upload preserves the previous UI resources and GPU image.

`AssetLoader::derive_builder`, `AssetPublisher::revise_appearance`, and
`ThemeLoader::load_theme` publish in the base bundle's catalog.
`StyleCompiler::derive_style` changes metrics or compiles a flat palette in that
same namespace through its explicit GFX publisher. Build tools publish `AssetData::into_revision(base)`
when producing a compatible replacement. These services do not install their output.

The UI preserves typed local IDs for original application resources. Theme-private
artwork may disappear when another theme is selected; application references or
cached UVs for that artwork must change with its owning revision. Installation
protects the original catalog and does not inspect arbitrary application fields
to discover private dependencies. See [COM assets](../../../../docs/contracts/COM_ASSETS.md) for
the complete validation and publication contract.
