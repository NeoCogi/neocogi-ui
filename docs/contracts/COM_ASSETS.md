# Immutable COM assets and themes

| Owner | Responsibility |
| --- | --- |
| `neocogi-platform-contracts` | Renderer-neutral geometry, images, resources and sealed generic block interfaces. |
| `neocogi-ui-contracts` | Shared widget/layout, window, popup, menu, and file-dialog protocols. |
| `neocogi-ui` | Concrete built-in widgets, containers, specialized events, and factory. |
| `neocogi_ui_contracts::gfx` / `neocogi_ui::gfx` | Portable bundle records, PNG upload, font/icon rasterization, and atlas packing. |
| `neocogi_ui::authoring` / `neocogi_ui::skin` | Typed appearance derivation and optional external S-expression themes. |
| `neocogi_ui_contracts::gfx` | Bounded portable data validation, immutable publication, and embedded expansion; no plugin identity. |
| `neocogi_ui::gfx` | Decoder, atlas, compositor and source-export implementation behind the shared UI root. |
| `neocogi_ui_contracts::appearance` | Pure typed appearance compilation shared with offline resource construction. |
| `neocogi_ui::skin` | Private style and optional S-expression-theme implementation; no plugin identity. |
| `neocogi_ui::authoring` | Concrete theme-file schema, Serde codecs, authoring state and appearance compilation. |
| `neocogi_ui::support` | Non-plugin table retention, pure geometry/text algorithms, and phase-local presentation helpers; no retained tree or concrete classes. |
| `neocogi_ui::runtime` | Core retained layout, painting, surfaces, and menu policy. |
| `neocogi_ui::nodes` | Built-in controls and standard compositions over one bound runtime resource source. |
| [Platform renderer providers](https://github.com/NeoCogi/neocogi-platform/tree/master/crates/platform/src/platform) | Pixel upload, GPU resources and ordered frame execution. |

GFX and Skin services share the static SDK package but use typed resource capabilities
without retaining a UI tree. Their shared values and ABI live in contracts. UI construction
fixtures construct canonical `AssetData` directly and pass through its GFX validator.
Runtime UI code retains the resulting `AssetTables` collection of generated NCIDL records without exporting or reimporting
a native atlas model. Full pixel copies needed to publish fixture revisions live in
explicit test setup and do not alter runtime import.

`neocogi_ui::gfx` creates `PngDecoder`; its optional `builder` feature also
creates `AssetLoader`. `PngDecoder::upload` accepts one complete, nonempty PNG at offset zero and borrows an
`ITextureFactory` for the upload. Encoded input and decoded RGBA storage each have
a 64 MiB ceiling; dimensions are checked before pixel allocation and animated PNG
is rejected. Invalid input never calls the factory. Factory errors preserve their
original status, and `IGfxDiagnostics` returns an owned failure snapshot. No
interface or temporary decoded buffer is retained after the call. Calls may reenter
diagnostics because the decoder holds no mutable borrow across the upload.

The supplied buffer is exactly one PNG: header, image data and all remaining chunks
through IEND must complete with valid chunk CRCs and a valid compressed-stream
checksum. Ancillary CRC failures are errors as well. Trailing bytes, padding and
concatenated PNGs are rejected. Legal ancillary chunks after IDAT remain accepted.
Successful pixel-frame decoding alone does not establish successful input validation.

The GFX-owned decoder finishes the PNG before either returning CPU pixels to the
builder or invoking a foreign texture factory. Its borrowed `Cursor` implements
`BufRead` directly, so the consumed position after parser completion is the actual
PNG endpoint rather than a buffering layer's read-ahead position. Failed image
admission leaves a builder's name, pixels and packing state unchanged and permits
a later valid retry. These rules share the existing encoded/decoded budgets and
do not introduce a second PNG parser in Skin, UI or upload callers.

`neocogi_ui::skin` creates `StyleCompiler`; its optional `theme-sexp` feature adds
`ThemeLoader` for external schema and appearance compilation. `StyleCompiler`
retains a narrow GFX `AssetPublisher`; `ThemeLoader` additionally retains the
optional `AssetLoader` used for external resources. Callers supply both typed
capabilities explicitly; the shared UI root has no hard provider dependencies.
Skin reads each bounded external font or PNG and submits its bytes to the loader.
GFX remains the sole owner of font rasterization, PNG decoding, atlas packing,
bundle reading, validation and publication.
After resolving its closed appearance records, Skin calls GFX once to validate
and publish the immutable revision. Native applications can therefore ship GFX
services without a S-expression/schema surface, while a S-expression-enabled Skin deployment
selects GFX as its one resource owner. Browser assemblies register the same
UI descriptor statically. The [GFX decoder implementation](../../crates/ui/src/gfx/png.rs)
produces packed RGBA directly. GFX and Skin can be enabled without the retained UI feature.

The S-expression feature uses the concrete schema in `neocogi_ui::authoring`.
[Theme decoding](../../crates/ui/src/authoring/theme.rs) and
[record codecs](../../crates/ui/src/authoring/encoding.rs) translate Serde input
into generated GFX records using explicit field and enum definitions. Theme-file
Serde models remain in authoring. The former generic Serde-to-COM
visitor bridge is removed; COM's local persistence protocol is independent of
the theme-file format. Unknown and duplicate fields and
[typed role keys](../../crates/ui/src/authoring/role_keys.rs) are rejected during decoding.

Applications supply one `IAssetBundle` through the typed `UiRuntime` factory and
bind the native window's `graphics_host()` to that runtime. `Platform::create_window`
accepts title and size; atlas preparation belongs to GFX through the bound graphics
host. Neither implementation embeds demo assets. Version 4 of `IAssetBundle`
returns a separate immutable `IRgbaImage` capability instead of inheriting pixels.
Appearance-only revisions retain exactly that image identity; resource rebuilds
publish a new image with no bundle/publication back-reference.

The UI imports and validates `AssetTables` once and samples only required white-tile
rows during validation. GFX retains the narrow image projection and private generic
texture capability, preparing a changed atlas through its graphics host before
publishing a resource revision. Native backends own the corresponding image and
device-free accounting; final rendering consumes sealed command blocks with no
atlas argument or UI metadata. An unchanged image reuses native preparation.

The generated font, glyph, icon, metric, chrome, and appearance records remain the sole UI resource
model. `AtlasHandle` adds opaque catalog-scoped IDs in canonical table order, sorted font/icon name
slots, and a scalar-sorted glyph-slot index for each unchanged font partition. It neither copies
records into native structs nor introduces randomized hash maps. `Skin` borrows metrics and chrome
directly from the snapshot and selects a generated appearance record with typed state matching;
only the short-lived renderer-facing `Visual` is projected at the call site.

GFX support separates `AssetTables` metadata from complete `AssetData`
pixel-bearing compiler output. The static SDK reexports their canonical definitions;
contract consumers can depend directly on `neocogi_ui_contracts::gfx`. `AssetData` produces the same `IAssetBundle` object from
borrowed static tables or owned builder output. Neither type contains a UI implementation,
font rasterizer, PNG decoder or S-expression parser. The static SDK's `gfx`, `skin`
and `authoring` modules implement construction. Pure appearance values live in
`neocogi_ui_contracts::appearance`. One `neocogi.ui` service root returns the
independently owned GFX and Skin factories.

```rust,ignore
let assets = neocogi_demo_assets::load_bundle(runtime)?;
let native = platform.create_window(
    NcCopyFromBufferOffset::new(0, b"Application"),
    Size { width: 800, height: 600 },
)?;
let renderer = native.query::<IRendererAbi>()?;
// runtime is passed from the application entry or acquiring host.
let library = neocogi_ui_contracts::services::library(runtime)?;
let gfx = library.gfx()?;
let runtime_factory = library.ui()?;
let mut ui_runtime = runtime_factory.create_runtime(assets.as_com_ref(), gfx.as_com_ref())?;
let node_provider = library.nodes()?;
let factory = node_provider.bind(ui_runtime.as_com_ref())?;
let graphics = native.graphics_host()?;
let surface = graphics.query::<IRenderSurfaceFactoryAbi>()?.create_surface(RenderSurfaceDesc {
    kind: RenderSurfaceKind::Framebuffer,
    size: Size::default(),
})?;
ui_runtime.set_render_host(graphics.as_com_ref(), surface.as_com_ref())?;
let mut ui = Ui::from_interfaces(ui_runtime, factory)?;
```

## Installation and ownership

UI construction takes a shareable `GfxPluginFactory`. After validating the supplied
bundle, the runtime asks that factory for a fresh compositor and keeps its mutable
capability private. Each runtime owns its resource selection, frame state, and GFX
stream storage. Applications can reuse the factory and immutable bundles across a
tools UI and multiple preview UIs; creating, editing, or closing a preview cannot
change another runtime's compositor resources. Different runtimes may also start
with unrelated asset catalogs.

Standalone GFX clients can still call `gfx.create_compositor(assets)` directly.
Cloning a compositor reference aliases one mutable session; it does not copy the
session. Draw errors preserve complete vertex/batch coverage; direct-client
continuation and frame cleanup follow the [render contract](https://github.com/NeoCogi/neocogi-platform/blob/master/docs/contracts/RENDER_SURFACES.md).
A compositor can no longer be supplied to UI construction. Migrate former
`create_runtime(assets, compositor)` calls to `create_runtime(assets, gfx)` and remove
the caller's compositor allocation. `UiPluginFactory` uses the pre-release v1 baseline, so rebuild
the application and plugins together. Shared libraries, native monoliths, and
WebAssembly all use this same factory contract; retained UI uses GFX through its contracts.

`ui.install_assets(candidate)` requires mutable access to the `Ui` because it
replaces the resource value shared by that runtime's nodes and services. The call owns
one transaction: validate and import bounded metadata, ask the private GFX compositor
to prepare the candidate image through its bound graphics host, then publish the same
catalog-compatible revision and its local lookup indices. Only success publishes the
new revision to `IWidgetHost`, the window manager, text metrics and scoped layout services.
Failed validation or upload leaves the previous UI resources and GPU atlas usable.
GFX retains the narrow image projection and its private generic texture capability;
the final renderer receives sealed command blocks, with no atlas argument or UI metadata.

After a changed revision succeeds, call `update` or `update_with_events` before
`render`. Old measurement entries, including hidden trees, are invalidated by the
shared skin revision. Installing an identical bundle does not invalidate unchanged
geometry. Appearance-only revisions sharing the same immutable image reuse that
runtime's prepared atlas. Separate runtimes own separate compositor sessions.
Event handlers may retain an immutable candidate, but install it after
`update_with_events` returns because that call still holds shared runtime access.
Installation during event dispatch, widget update, paint, layout or another
installation returns `NC_E_BUSY`. Provider callbacks may observe the old installed
bundle through an independent `IWidgetHost`; overlapping calls through the same
`UiRuntime` allocation remain excluded until preparation and publication finish.
No foreign call runs with a live resource-cell borrow.

`Ui::assets()` and `IWidgetHost::assets()` retain the current immutable revision.
Independent widget implementations can obtain the latter through their
`WidgetState::host()`. They must refresh any locally cached glyph metrics, icon
rectangles, colors or UVs when that bundle identity changes. Built-in widgets follow
this same public host boundary and keep a local cache per immutable revision;
independent widgets may share their own concrete cache. Fetch a bundle/table per
revision, not per glyph. The ordinary
`ITextMetrics::button_size` and `IPainter::text` conveniences still use body-font
button styling; custom typography uses the full bundle records and bulk triangles.
The core runtime imports these records once. A bound nodes `UiFactory` creates one
provider-local `Rc<RefCell<ImportedAssets>>` from the public host resource capability and shares
it with every built-in product and fixed internal child. Stable widget phases do not decode the
portable tables again; a phase refreshes that cache only after the host publishes a new revision.
The `RefCell` is intentional here because independent COM objects share the cache and their
generated receivers cannot borrow one factory mutably for every product's lifetime. Semantic
widget fields continue to use exclusive `&mut self` methods.

Refresh takes a short cache borrow to copy an owned `ImportedCatalog`: the
authenticated original namespace and original local names/IDs. Its clones use
local `Rc` operations, including for the retained COM identity, so acquiring the
basis invokes no foreign lifetime method. It retains no obsolete bundle/image
and copies no metadata tables. The cache borrow ends before `catalog`, `image`,
bulk getters or graphics-host preparation run. Core installation uses the same owned
basis. The core cache holds an immutable revision through a local `Rc`; host
getters clone that local owner before foreign `AddRef`, and identical-bundle
installation uses it after releasing the cache borrow. The slot and
the selected immutable value have separate lifetimes, without duplicating tables.

During lazy node refresh, a provider getter may reenter a different widget sharing
the cache. That sibling may finish and publish immediately. The outer import
rechecks the installed host identity before publication and preserves an already
published matching sibling revision. If a getter installs a third host revision,
the stale outer candidate is discarded and returns `NC_E_BUSY`; the next call
imports or reuses the current source. There is no retry loop inside the getter.
Failed candidates publish nothing and do not roll back a nested sibling commit.
Replaced or losing values are dropped after releasing the cache borrow because
provider destruction can also reenter a sibling. With a stable host, later sibling
setters, measurement and paint reuse the completed import without decoding again.

Bundle producers must keep **every** method result immutable for the allocation's
lifetime. Mutation requires a new bundle object, even when pixels alone change.
Keep bundles and catalog identities independent of UI trees, application handlers
and native renderer ownership; otherwise an application can create its own COM
reference cycle. Retaining an old bundle or a copied diagnostic is supported and
does not retain any borrowed frame or builder draft.

## Catalogs and named resources

Each independent base bundle owns an `IAssetCatalog` namespace. Derived bundles
retain that same canonical COM identity. A receiving UI preserves its local typed
IDs only after authenticating this namespace and finding every original font and
icon name. An unrelated bundle with identical names and pixels is rejected with
`UI_E_OWNER`; an incomplete revision in the right namespace is rejected before GPU
preparation. No binary-local integer resource ID crosses COM.

`AssetData::into_bundle()` creates a new namespace. `into_revision(base)` retains
the base namespace; it is the producer's obligation to preserve the meaning of
existing names. Local builder/theme helpers also validate their original catalog
before publishing derived data. Keep the initial application bundle as the base
when loading unrelated themes; deriving repeatedly from the current theme would
make its private artwork part of the next derivation's input.

Built-in named font/icon setters resolve against the **original application
catalog**. Theme-private images remain revision-local appearance inputs. They are
not additional permanent names exposed by those setters. This prevents a retained
widget from carrying an image ID into a later sibling theme that lacks it. Semantic
font roles resolve `body`, `small`, `title`, `heading`, `mono`; optional font names
fall back to `body`. Required semantic icons are `close`, `expand`, `collapse`,
`check`, `expand_down`, `open_folder`, `closed_folder`, and `file`. The separate
`white` icon is the fully opaque white tile used for solid geometry.

## Portable data rules

`AssetInfo` supplies dimensions, allocation counts and `ASSET_SCHEMA_VERSION`.
Reject a different schema before allocation. The semantic schema includes dense role
order, named appearance-state fields, and mandatory resource interpretation; changing
those rules requires a schema bump even when the C record layout is unchanged. The
ordinary neocogi-com interface signatures separately validate the actual
pointer/vtable/record ABI.

The current bulk asset schema is **6**. Schema 6 adds a dedicated combo-indicator
appearance and an optional indicator width. A zero width uses the dropdown icon's
width; a theme without a dedicated indicator appearance uses its ordinary button
artwork. A transparent indicator content color suppresses the generic dropdown glyph
when the indicator artwork contains its own mark. Schema 5 adds a typed caption-bank order to
`AssetChrome`: close is allocated first, then maximize/minimize are allocated in the
selected order from each bank's outer edge inward. The default is maximize then minimize;
the Mac OS 9 theme selects minimize then maximize. Schema 4 adds the scrollbar-arrow control role
to the dense appearance table. Schema 3 replaced source-slice rejection with proportional
shrinking and a visible diagnostic in GFX. Older semantic
schemas are rejected before table allocation. The authoring S-expression schema remains
separate and unchanged.

Window title text uses the title patch's drawable vertical content cell. A reserved
separator row is excluded before centering; an odd remaining pixel rounds toward
the bottom edge. Horizontal centering still uses the full title allocation after
reserving caption banks. A title patch with no vertical insets keeps its previous
position.

| Storage | Bound and interpretation |
| --- | --- |
| Pixels | Positive `i32` dimensions; checked `width * height * 4`, at most 64 MiB; row-major uncompressed RGBA |
| Fonts | Nonempty; distinct names, positive size and baseline spacing, checked native coordinate metrics |
| Glyphs | At most 1,048,576 records total; valid Unicode scalars, no duplicates within a font, mandatory `_` fallback |
| Icons | Nonempty; distinct names, positive rectangles wholly inside the atlas |
| Named assets | Fonts and icons combined: at most 16,384 records, including retained inherited resources |
| Names | Each nonempty UTF-8 name: at most 2,048 bytes, without terminators; total storage is bounded by the actual named-asset count times 2,048 (at most 32 MiB) |
| Visuals | One generated named-state record per dense surface/control/menu/chrome role; control pointer states remain nested under enabled and focused branches |

`ScrollbarArrow` has its own control visuals for both orientations. When a theme omits
that role, its authored `Button` visuals fill every arrow state. The scrollbar paints
the direction mark with the arrow visual's content color. The UI widget frame contract
also names `ScrollbarArrow`, so a composed scrollbar can pass this role through the
checked paint service to the same asset catalog. `ScrollbarThumb` keeps an
optional centered grip in its content color: transparent suppresses it, and a theme
can supply a visible color without changing the thumb's proportional geometry.
`TrailingButtonsProportional` places both arrows after the shaft and dims each arrow
at its range limit; a range of zero hides the thumb and uses the disabled shaft state.

Fonts partition the glyph table in declaration order. Names partition their byte
table in font-then-icon order. Gaps, overlapping ranges, arithmetic overflow,
invalid UTF-8/Unicode and duplicate keys are rejected. Glyph rectangles may be empty
but must remain nonnegative and inside the atlas; icons must be positive. Every pixel
in the white tile must be opaque white. Portable layout and slicing dimensions are
nonnegative. Oversized opposing source slices remain valid and are retained as
authored for the compositor's diagnostic rule below. Boolean bytes accept only zero or
one; unknown caption and patch tags are rejected. Image patches refer to a
bundle-local icon table position, never an opaque native handle.

Builder admission checks the name length and combined font/icon count before
source reading, decoding or packing. Derived drafts count the resources they
retain; explicitly omitted semantic replacements free their slots. Font insertion
also checks the inherited-plus-new glyph budget before rasterization. Rejected
additions preserve the draft. The name-pool ceiling is derived from the count and
per-name limits, so successful additions cannot violate a separate smaller pool
budget at publication. Final validation remains mandatory and `finish` remains
terminal, including failure due to missing required resources or other causes.

GFX partitions each source and destination axis independently. Opposing sides
that exceed an extent shrink proportionally, rounding the leading side once and
assigning the exact remainder to the trailing side. The requested sum, rounded
product and division stay in `i64`; only bounded final cells narrow to `i32`.
This applies even to two `i32::MAX` sides, without reducing the accepted domain.

When either **source** axis requires shrinking, each surviving visible image cell
is followed by a straight-alpha pink (`#FFC0CB`) overlay sampled from the validated
opaque-white tile. Opacity 0.5 is rounded to alpha byte 128 (128/255). The image's
original tint is preserved; source-over blending makes pink visible even on black
artwork. Destination-only shrinking and exact source fits receive no overlay.
Empty, hidden-center, zero-source and alpha-zero image cells remain absent; the
diagnostic covers surviving cells, including transparent pixels inside them.
It creates no missing source pixels or new stretchable center. Image and diagnostic
quads are staged and appended atomically with the existing clipping/budget rules.
Stored appearances, authored themes and direct `NinePatchDraw` operations share
this behavior; negative insets and invalid image indices still fail validation.

All copy offsets and lengths count elements of the declared type; name/pixel offsets
therefore count bytes. Producers validate the entire range before writing any
destination element, then write the exact requested count. Tables remain owned by
their binary. The GFX construction service uses `AssetData::read` when it needs
metadata and the complete RGBA allocation; Skin does not import that implementation.
The UI uses `AssetTables::read`, which copies and validates portable metadata, reads only
white-tile rows from the pixel method, and becomes the runtime's immutable metadata snapshot.
Both paths cover
duplicate keys, fallback glyphs, rectangle bounds, the white tile and resolved theme
records without depending on the UI implementation. UI installation additionally
authenticates its catalog and preserves its local resource identities.

The native builder currently rasterizes printable ASCII. Prebuilt/other producers
may supply any Unicode scalar, and runtime text substitutes `_` for a missing glyph.
This boundary does not add text shaping, font fallback chains or grapheme handling.
Text measurement and wrapping keep signed pen advance separate from glyph right
extent. Both whole-word fit and character fallback append canonical metrics to
the same horizontal run state; token ink widths are never added as spacing.
Fit comparisons use the mathematical extent before saturation, while each
reported line width equals atlas measurement of its exact UTF-8 source slice.
Wrapping preserves ASCII-space boundaries, missing-character fallback and the
editable trailing blank row. An individual oversized scalar remains indivisible.
Trials scan only the new token or scalar, keeping layout linear in text length.
Cursor hit testing uses one early-stoppable canonical glyph walk, sharing drawing's
fallback, signed advance, origin clamping and right-edge calculation. It retains
the running maximum extent of the preceding source prefix; glyph overhang is not
extra pen advance. A strict target-before-edge comparison selects the nearest
UTF-8 scalar boundary, with midpoint ties choosing the following boundary.
Nonpositive x and empty input return the leading boundary before resolving a font.
Display-line callers add their original source offset. LF/CR/CRLF retain canonical
line reset behavior; this does not add grapheme segmentation or a width cache.
The receiving GPU may impose a smaller texture dimension limit than the portable
64 MiB policy; that upload is fallible and leaves the previous atlas installed.

## Optional construction and themes

`AssetLoader::create_builder(size, white_path)` starts a native builder.
Its [implementation](../../crates/ui/src/gfx/atlas.rs) packs RGBA pixels and font
records directly into `AssetData`; it constructs no UI atlas handles or skins.
`add_icon(name, path)` and `add_font(name, path, pixels)` add distinct names;
duplicates are rejected. `add_icon_bytes` and `add_font_bytes` provide the same
bounded operations for a caller that already owns a complete encoded resource;
the builder does not retain those source bytes. Native filesystem paths retain
exact Unix bytes or Windows UTF-16. A failed edit restores the draft. `finish()`
consumes it even when final validation fails; later calls return `GFX_E_CLOSED`.
Calls reentered from a supplied path object return `GFX_E_BUSY`.
`add_artwork_bytes(png)` accepts the same complete bounded PNG but lets GFX choose
a deterministic unused icon name and returns its session-local placement. The
builder owns the full retained namespace, including application and earlier draft
icons; Skin does not invent or coordinate private keys. No prefix is reserved from
applications. In particular, a valid original `@neocogi-theme-image/0` survives
its first image-backed theme unchanged.

The current allocator selects the first unused canonical numeric suffix under
its artwork naming convention. It derives a bounded occupancy view in one pass:
with N icons, one of N+1 candidates is free. It keeps no persistent secondary name
index or counter to roll back. Existing combined font/icon admission runs before
allocation; decoding, naming and packing commit together. Malformed images and
capacity/packing failures leave a reusable draft and do not claim a name.
`IAssetBuilder` declaration revision 3 adds this operation; runtime/descriptor
discovery v1 and core ABI v1 are unchanged; the dense scrollbar-arrow role advances the
bulk asset schema to 4 (and the later caption-bank order advances it to 5). Rebuild GFX, Skin
and their consumers together through the ordinary generated contract graph.

`derive_builder(size, base, options)` copies a validated base catalog into a new
packing area. Its closed options value explicitly chooses whether the semantic
font or icon catalogs will be replaced; unrelated application resources remain.
`AssetPublisher::revise_appearance(base, revision, ...)` accepts complete metrics
and chrome plus exactly one record per fixed role, validates all resource references inside GFX,
and publishes a same-catalog revision. It exposes neither Skin's S-expression model nor
GFX's storage.

The Skin compiler converts validated S-expression into one `ThemeRecipe`: typed semantic roles,
anchored paths, output dimensions, replacement options and appearance policy. Semantic icon
names derive from their role; artwork requests contain no parallel name string. GFX returns
the placement consumed by appearance compilation. One executor reads each bounded file immediately before its GFX call, so the
recipe does not retain every encoded font and PNG simultaneously. Runtime loading uses supplied
GFX capabilities. Offline `builder` mode statically constructs those same concrete services and
reads the final immutable bundle into `AssetData`; lightweight `theme-sexp` deployments do not
link the builder, font rasterizer, or PNG implementation into Skin.

```rust,ignore
let draft = asset_loader.derive_builder(
    Size { width: 1024, height: 512 },
    assets.as_com_ref(),
    AssetDeriveOptions {
        replace_semantic_fonts: false,
        replace_semantic_icons: false,
    },
)?;
draft.add_icon(
    NcCopyFromBufferOffset::new(0, b"application-image"),
    NativePath::new(Path::new("image.png")).as_interface(),
)?;
let expanded = draft.finish()?;
ui.install_assets(expanded.as_com_ref())?;
ui.update(size)?;
```

The example's new image belongs to that revision; introduce permanent application
names in the original base instead when built-in named setters must retain them
through arbitrary later themes.

The host creates `ThemeLoader` with a typed `AssetLoader` from GFX.
`ThemeLoader::load_theme(native_path, base)` keeps S-expression and appearance processing
inside Skin, while font, PNG, and atlas operations run in GFX. The result is an
ordinary immutable bundle:

```rust,ignore
let publisher = gfx_factory.asset_publisher()?;
let theme_loader = skin_factory.theme_loader(
    asset_loader.as_com_ref(),
    publisher.as_com_ref(),
)?;
let theme = theme_loader.load_theme(
    NativePath::new(Path::new("themes/windows-95/theme.sexp")).as_interface(),
    assets.as_com_ref(),
)?;
ui.install_assets(theme.as_com_ref())?;
ui.update_with_events(size, owner.as_com_ref())?;
```

Recoverable failures return statuses. `IGfxDiagnostics` retains decoder and
packing detail; `ISkinDiagnostics` retains schema, file, and appearance compiler
detail. Argument validation may supply no additional text.
Diagnostics are immutable snapshots and remain inspectable after a consuming failed
finish. Native renderer operations return owned `RenderError` status/text; GFX
retains a failed PNG upload's text in its decoder diagnostic while preserving its status.
Compositor binding, installation and submission use per-operation outcome reports.

## Live metric and palette edits

Construct `StyleCompilerAbi` through `skin_factory.style_compiler(asset_publisher)`.
Its `derive_style` method takes an explicit base bundle, complete metrics and a
closed `PaletteEdit` value. The retained GFX capability performs the final generic
metadata copy, validation, and publication; the compiler retains no resource storage.
The publisher reads only metadata and the required white tile, then retains the
base image. Repeated color/inset/metric edits neither copy the full pixel buffer nor
make independent renderer sessions upload their unchanged atlases again.
`Preserve` retains existing appearance tables; `Flat` compiles all role/state
values using the base frame geometry and updates an enabled title backdrop.
The result retains the base catalog and does not install itself. Applications
pass it to `ui.install_assets` through the same transaction as any loaded theme.
Compilation remains usable after a UI closes because the service owns no UI state.

## Compiled resources and packaging

`neocogi_ui::gfx::export::write_rust(&data, path)` (feature `save-to-rust`)
atomically writes one self-contained source
file from validated `AssetData`. These construction features belong to the static
SDK; contracts and ordinary clients require none of them. Cargo build scripts and command-line tools call the same asset
compiler directly. `load_bundle()` creates a fresh catalog; `bundle_data()` supplies the same
tables for `into_revision(base)` when exporting a compatible theme. Both functions
return `Result`; use `bundle_data()?.into_revision(base)`. Generated code requires
`neocogi-ui-contracts/compiled-assets`, borrows names/glyphs/font/icon records, expands compressed
pixels into one owned allocation, and owns the resolved visual arrays. No generated
file exposes `AtlasHandle`, native IDs, UI implementation storage or parser APIs.

```sh
cargo run -p neocogi-asset-tools --bin neocogi-atlas-export -- --output bundle.rs
cargo build -p neocogi-demo-full
cargo build -p neocogi-demo-full --features embed-assets
```

Native Cargo compositions copy file-backed resources into executable-relative
`assets/` and `themes/` directories. GFX owns decoding and resource baking; Skin owns appearance
and external S-expression compilation. Register providers before loading a bundle.
Resource paths are independent of the working directory and source checkout.
Copy those directories with the executable when relocating a file-backed build.

`embed-assets` compiles atlases and themes and embeds the full demo's photo and
mesh. Dynamic composition keeps its selected GFX/Skin services even in this mode;
there is no assembly-specific feature overlay trimming those implementations.
Browser `webgl` explicitly enables embedding.
The shared recipe gives both modes identical resource names and font sizes.

The smoke executable's `--rebuild-assets` and `--theme themes/windows-95/theme.sexp`
options require the file package's construction interfaces. Both can be combined
with `--smoke` from another cwd.

Compiled pixels use zlib, while the COM asset contract still copies ordinary RGBA.
The generated loader validates the exact output length and shared 64 MiB limit,
checksum and stream completion before constructing a bundle. It rejects truncation,
trailing bytes and shorter/longer output. Pixel storage is freed with its last image reference;
there is no process-global decoded cache. Each fresh load or theme candidate performs
its own expansion, so applications should retain their installed bundle rather than
reloading it per frame. The complete publication/upload path remains transactional.

Build-host font/image/theme parsers remain absent from a compiled-only application
target. The optional small inflater has an activation-time and owned-memory cost;
executable bytes, every shared library, external assets, startup and loaded memory
all belong in deployment accounting. The full demo's separate sample PNG is decoded
by its GFX service and is not part of the generated pixel-stream format.


## Generated Rust and target profiles

GFX source export encodes every table, tagged appearance and compressed pixel byte
with explicit typed Rust constructors and numeric arrays. Diagnostic Debug is not
an executable data format. Target min-size stripping therefore keeps the same
metadata/pixel meaning as dev builds, without broad Debug exceptions. Existing
Naga/naga-types exceptions remain specific to that upstream compiler's executable
formatting. Export still validates data before creating its sibling temporary
file and publishes only after flush, sync and atomic persist.

Run `python3 scripts/test-asset-export.py` to execute the actual atlas CLI and an
independent nondefault Image/Flat fixture under dev and min-size, compile all emitted
sources in consumers under both profiles, compare every semantic field/pixel with
pre-export observations, and copy the published bundles through real COM calls.
All builds run sequentially in the selected Cargo target root; `--work-dir` retains
sources and compiler logs outside it. Static generated metadata needs no runtime
font, PNG, S-expression or source parser.
