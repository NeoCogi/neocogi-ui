# Mac OS 9 example theme

This bundled theme reconstructs the late Mac OS 9 Platinum visual language through the crate's
typed appearance catalog. Active windows use centered labels over interrupted horizontal racing
stripes, a blank leading close box, compact trailing zoom and windowshade boxes (left to right), and a four-pixel
unstriped field between each caption bank and the stripes. Minimizing preserves the window and
reduces its application-content height to the theme's configured two pixels. Windows
without activation use a pale title and frame state without caption boxes or resize-grip artwork.
The existing `show_without_activation` setting hides the active grip marks. Inactive windows with
visible window scrollbars retain a flat corner in the inactive frame palette; those without bars
keep the ordinary continuous frame. The window paints that corner from the `window_scroll_corner`
chrome role using actual committed scrollbar visibility.
The surrounding chrome
uses one continuous geometry: a two-pixel top edge, a twenty-pixel title band delimited by the
directional black/white and gray/black side rails, a shared horizontal junction, and only then the
six-layer vertical body frame. Thirteen-pixel metallic caption faces in fourteen-pixel allocations,
sixteen-pixel scrollbars, and
a twenty-pixel grow box complete the window decoration. Its artwork covers four inner frame pixels
on the right and bottom, joining the gray window corner without a white seam and leaving the
frame's black outer outline intact. The complete corner is a two-axis resize target, including when
the window has no scrollbars. The skin's `window_scroll_layout: "integrated"` policy tells
WindowScrollArea to join its content to the window frame: the redundant panel frame is omitted and
either scrollbar stops before the actual resize corner. Nested scroll areas retain independent
frames. Applications use WindowScrollArea in every theme, without mode switches or theme-specific setup.

Ordinary window content has a four-pixel margin on every side. Integrated scrolling roots place
those same four `window_content_insets` inside the viewport, so scrollbar tracks and the grow box
keep their shared frame edges. The live Skin Metrics editor exposes the policy as “Integrate
window scrollbars” and retains the four independent content-margin controls.
Popup menus use a crisp one-pixel black perimeter, a directional inner bevel, and black selections
with white text.
Each caption face retains three title pixels above and below it.
Both frame states retain all six body-border pixels. Active frames use a black inner keyline,
white and gray bevel layers, a gray outer shade, and a single black outline. Inactive frames use
the title's pale fill and muted outline throughout their side and bottom borders, with no switch
to the active palette below the title. `chrome.window_shadow` adds a black
shadow at `shadow_offset: { "x": 1, "y": 1 }` only for active windows. This shadow sits outside the
complete frame and is transparent for inactive and disabled windows, rather than replacing chrome
pixels. The six-pixel right and bottom artwork cells share their inner keyline with the last
client pixel; their structural inset is five pixels. This keeps the grow box and scrollbars joined
to the full border. The active title rail retains the reference's 204-gray field and 153-gray shade.
The title label centers within the eighteen drawable rows above the two-row separator.
Each source PNG includes one neutral spacing column inside its caption bank so nine-patch
renders the embedded mark at its authored width.
Its normal face and mark pixels follow the unscaled [Mac OS 9 Help Center screenshot](https://guidebookgallery.org/pics/gui/system/features/help/macos90-1-1.png):
the zoom divider shares the outer box's top and left edges, and windowshade has two full-width bars.
The interior carries the darker diagonal band and pale lower-right reflection. Each caption role has
normal, pressed, and darkened disabled artwork; hovered and focused controls reuse the normal face.

Controls use seventeen-pixel chamfered push-button sources, dedicated thirteen-pixel checkbox
faces, compact nine-pixel recessed white fields, black focus keylines, reversed pressed bevels, and
softened disabled edges. Combo boxes use a twenty-pixel-high gray shell and a dedicated
twenty-pixel-wide paired-arrow indicator sampled at native resolution from the
[Mac OS 9 Appearance panel](https://guidebookgallery.org/screenshots/macos90/). The indicator
has separate pressed and disabled artwork; its embedded arrows suppress the generic dropdown
glyph. Disabled and nested
enabled/focused pointer sources remain independent S-expression states even where period Mac OS
intentionally gives two states the same restrained appearance. Open Sans Bold supplies the dense
body, menu, title, and heading typography while Fixedsys Excelsior supplies the compact monospaced
role. Both are already licensed repository assets and approximate the proprietary Charcoal and
Monaco faces without redistributing either font. All five semantic font roles and their sizes are
declared by this theme. The theme also owns all eight semantic icon roles through original one-bit
mask artwork, so disclosure triangles, checks, and file-dialog symbols no longer
inherit the application's default icon set.

The visual research references were the
[Apple Mac OS 8 Human Interface Guidelines](https://dev.os9.ca/techpubs/mac/pdf/HIGOS8Guidelines.pdf),
[GUIdebook's Mac OS 9.0 screenshots](https://guidebookgallery.org/screenshots/macos90/),
[WinWorld's Mac OS 9.2 capture](https://winworldpc.com/screenshot/316cc2bf-c39c-24c5-bd11-c3a4e284a2ef/896ea2ea-5c95-11e9-9db4-fa163e9022f0),
[Platinum9 GTK and XFWM theme](https://github.com/grassmunk/Platinum9),
the [Platinum GTK reconstruction](https://github.com/eyaltoledano/platinum), and the
[classic-stylesheets Mac OS 9 theme](https://github.com/nielssp/classic-stylesheets). These sources
were used only to cross-check composition, palette, and integer geometry. No source PNG, CSS, SVG,
font, or other third-party theme file was copied, transformed, or bundled.

Every PNG in this directory is original BSD-3-Clause project artwork generated by
`tools/assets/src/bin/mac-os-9-theme-export.rs`. Regenerate the complete source set from the repository root with:

```sh
cargo run -p neocogi-asset-tools --bin neocogi-mac-os-9-theme-export -- --output-dir themes/mac-os-9
```

The deterministic generator draws only integer-aligned primitive pixels. Semantic icons are
opaque-white masks whose final color comes from the selected role state. Control sources use
five-pixel fixed 3x3 spans, recessed sources use four-pixel spans, and caption faces use four-pixel
spans. Window-frame sources use six-pixel body-side and bottom spans plus a twenty-two-pixel top
span containing the outer edge, the title's two-pixel side rails, and the title/body junction.
`skin.metrics.window_border` independently reserves six structural pixels on the sides and bottom,
but only two above the integrated title. The active title source is 8x20 pixels with a two-pixel fixed
bottom span, so its bands repeat across the title allocation while its shadow and black lower rule
remain continuous beneath the centered label backdrop.
Scrollbars use the Mac OS 8.5/9 Smart Scrolling layout: both sixteen-pixel arrows sit at the bottom
of a vertical bar or the right of a horizontal bar, after a proportional shaft. The scroll box has
its own bright Lavender accent face with thin fixed edges, a centered three-line grip, and a darker
pressed state. The open shaft is gray; a bar with no range has a pale shaft and no indicator. The
paired arrows use separate neutral faces for normal, pressed, and disabled states; arrows at a
scroll limit dim independently. Lavender is the theme's authored Appearance accent choice; a
different system accent would require different theme art.
