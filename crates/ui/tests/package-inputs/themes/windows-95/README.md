# Windows 95 example theme

This bundled theme translates the compact rectangular controls, gray raised and recessed bevels,
navy active-window accent, muted base title, and plain window corners associated with
Windows 95 into neocogi-ui's typed appearance roles. Its S-expression deliberately supplies PNGs for
disabled controls and for normal, hovered, and pressed pointer states nested beneath enabled and
focused controls while
leaving ordinary tree-row and title colors on the schema's flat fallbacks. Window activation changes
only the active/base chrome states and never disables the retained client hierarchy.

The visual research reference was the
[Chicago95 GTK/Xfce theme](https://github.com/grassmunk/Chicago95). That repository is a reference
only: no source image, CSS, or other file was copied or transformed. Every tiny PNG in this
directory is original, deterministic pixel artwork authored for this repository and is distributed
under the repository's BSD-3-Clause terms.
The caption clearance was cross-checked against Figure 6.1 of Microsoft's
[1995 Windows Interface Guidelines](https://www.aoisnow.net/blog/wp-content/uploads/2019/10/Microsoft_WindowsGuidelines.pdf).

`skin.metrics.window_border` reserves four structural pixels on every side. Its right and bottom
values define the four-pixel one-axis resize hit regions. All resize-grip appearance states are
transparent: the window uses its ordinary frame corner without drawing an interior grip. The
shared runtime consequently confines resizing to the four-pixel right/bottom border; its down
scrollbar button cannot be intercepted by an invisible interior resize target. The
raised and recessed assets use independent two- or three-pixel source slices; destination insets
stay role-specific so focus artwork does not reflow a control.
The minimize button keeps the window visible with a two-pixel-high application-content strip,
configured explicitly by this theme.
Caption buttons retain two pixels of the active title field both above and below their faces.
The title-centered placement adds two side pixels beyond the four-pixel structural frame, giving
the sixteen-pixel close face the same six-pixel outer clearance at the top and right.
Their symbols use black control text on the gray raised faces; the title label independently
uses white text on the navy active field. Disabled symbols use the disabled control-text gray.
Scrollbars reserve a sixteen-pixel arrow button at each end while their scroll box stays
proportional to the visible content fraction.

Combo headers have a white recessed field and a separate sixteen-pixel gray button. Focus and
hover preserve that field/button separation; the pressed button has its own sunken face and the
disabled arrow uses control-text gray. The filled down triangle is a native 7x4 white mask whose
final color comes from the indicator state. Regenerate it with:

```sh
cargo run -p neocogi-asset-tools --bin neocogi-windows-95-combo-export -- --output-dir themes/windows-95
```

The combo choice popup has a white center and a one-pixel black outline in every panel state.
Its dedicated row role supplies white normal/disabled rows and navy hovered, pressed, focused,
and open rows, independently of command-menu backgrounds. Header text padding is `2/1/2/1`
and row text padding is `1/0/1/0` (left/top/right/bottom); the font is unchanged. These values and
the button width are editable in Skin Metrics without changing global control padding.
