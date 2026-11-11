//
// Copyright 2026-Present (c) Raja Lehtihet & Wael El Oraiby
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
// this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
// this list of conditions and the following disclaimer in the documentation
// and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
// may be used to endorse or promote products derived from this software without
// specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
// AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
// LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
// CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
// SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
// INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
// CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
// ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.

#![cfg(feature = "png_source")]
//! Deterministic source generator for the bundled Mac OS 9 Platinum theme pixels.
//!
//! The output is original repository artwork assembled from primitive lines and rectangles. The
//! small generator makes every authored atlas source reproducible and reviewable without importing
//! or transforming third-party theme assets.

use std::{
    env,
    error::Error,
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
};

/// One non-premultiplied RGBA pixel used by the deterministic bitmap builder.
type Pixel = [u8; 4];

/// Fully transparent pixel used only at chamfered outer corners.
const TRANSPARENT: Pixel = [0, 0, 0, 0];
/// Deep outline color used by Platinum frames and enabled controls.
const BLACK: Pixel = [0, 0, 0, 255];
/// Bright bevel and title-stripe highlight.
const WHITE: Pixel = [255, 255, 255, 255];
/// Bright inner control highlight.
const PALE: Pixel = [241, 242, 241, 255];
/// Standard Platinum window and control fill.
const FACE: Pixel = [213, 214, 213, 255];
/// Default Platinum Lavender accent used for the scroll indicator, not its arrow buttons.
const LAVENDER: Pixel = [153, 153, 255, 255];
/// Darker Lavender center used while the scroll indicator is pressed.
const PRESSED_LAVENDER: Pixel = [119, 119, 170, 255];
/// Gray shaft visible after the proportional indicator in an enabled Mac scrollbar.
const SCROLL_TRACK: Pixel = [170, 170, 170, 255];
/// Pale shaft used when the scrollbar has no movable range.
const SCROLL_DISABLED_TRACK: Pixel = [238, 238, 238, 255];
/// Raised arrow face and its lower-right shadow in an enabled Platinum scroller.
const SCROLL_ARROW_FACE: Pixel = [221, 221, 221, 255];
const SCROLL_ARROW_SHADOW: Pixel = [187, 187, 187, 255];
/// Neutral caption-box surround from the active Mac OS 9 title.
const CAPTION_FACE: Pixel = [204, 204, 204, 255];
/// Near-black keyline and symbols sampled from the unscaled Help Center reference.
const CAPTION_INK: Pixel = [34, 34, 34, 255];
/// Thirteen source pixels per row of the blank Help Center close face, from top to bottom.
/// Digits index its nine grayscale steps: 0=34, 1=136, ... 8=255. Zoom and windowshade add
/// only their black marks to this same face, so every shared bevel pixel stays identical.
const CAPTION_REFERENCE_FACE: [&[u8; 13]; 14] = [
    b"1111111111115",
    b"1000000000008",
    b"1085555555508",
    b"1052233445108",
    b"1052334455108",
    b"1053344556108",
    b"1053445566108",
    b"1054455667108",
    b"1054556677108",
    b"1055566778108",
    b"1051111111108",
    b"1000000000008",
    b"5888888888888",
    b"5555555555555",
];
/// Native Appearance popup shell columns: two left-edge pixels, one blank center, two right-edge pixels.
/// Rows sample the unscaled Apple Platinum selector without its label or arrow button.
const COMBO_SHELL_ROWS: [&[u8; 5]; 20] = [
    b"55055", b"50605", b"16431", b"06420", b"06420", b"06420", b"06420", b"06420", b"06420", b"06420", b"06420", b"06420", b"06420", b"06420", b"06420",
    b"06420", b"06420", b"16421", b"50305", b"55055",
];
/// Inner twenty-by-sixteen paired-arrow button from the same one-pixel Appearance capture.
const COMBO_INDICATOR_ROWS: [&[u8; 20]; 16] = [
    b"23444444444444444443",
    b"23433333333333333332",
    b"23433333333333333332",
    b"23433333330333333332",
    b"23433333300033333332",
    b"23433333000003333332",
    b"23433330000000333332",
    b"23433333333333333332",
    b"23433333333333333332",
    b"23433330000000333332",
    b"23433333000003333332",
    b"23433333300033333332",
    b"23433333330333333332",
    b"23433333333333333332",
    b"23433333333333333332",
    b"23322222222222222221",
];
/// Twenty-pixel Platinum grow box, including its top/left keyline and the gray inner frame
/// continuation on the right/bottom. The black frame outline and external shadow are separate.
/// Digits: 0=black, 1=white, 2=204, 3=153, 4=119, 5=170.
const GROWBOX_ROWS: [&[u8; 20]; 20] = [
    b"00000000000000001223",
    b"01111111111111111223",
    b"01222222222222222223",
    b"01222222222222222223",
    b"01222222211222222223",
    b"01222222124222222223",
    b"01222221242112222223",
    b"01222212421242222223",
    b"01222124212421122223",
    b"01221242124212422223",
    b"01225421242124222223",
    b"01222212421242222223",
    b"01222254212422222223",
    b"01222222124222222223",
    b"01222222542222222223",
    b"01222222222222222223",
    b"11222222222222222223",
    b"22222222222222222223",
    b"22222222222222222223",
    b"33333333333333333333",
];
/// Gray diagonal band used only inside active caption faces.
const CAPTION_BAND: Pixel = [153, 153, 153, 255];
/// Dimmed caption face and band shown when a window control is unavailable.
const CAPTION_DISABLED_FACE: Pixel = [136, 136, 136, 255];
const CAPTION_DISABLED_BAND: Pixel = [102, 102, 102, 255];
/// Pressed control and menu-bar fill.
const PRESSED_FACE: Pixel = [184, 185, 184, 255];
/// Secondary bevel shadow.
const SHADOW: Pixel = [169, 169, 169, 255];
/// Native right title rail and lower body shadow before the outer black keyline.
const FRAME_SHADOW: Pixel = [153, 153, 153, 255];
/// Deep bevel shadow and active-title racing stripe.
const DARK_SHADOW: Pixel = [138, 138, 138, 255];
/// Disabled outline used instead of the enabled black edge.
const DISABLED_EDGE: Pixel = [153, 153, 153, 255];
/// Pale face used by windows that do not own top-level activation.
const INACTIVE_FACE: Pixel = [227, 228, 228, 255];
/// Restrained inactive-window perimeter and title separator.
const INACTIVE_EDGE: Pixel = [104, 104, 104, 255];
/// Structural pixels above the separately decorated Platinum title band.
const WINDOW_FRAME_TOP: i32 = 2;
/// Height shared by the title artwork and the frame's integrated title band.
const WINDOW_TITLE_HEIGHT: i32 = 20;
/// Outer edge layers that remain visible beside the separately painted title artwork.
const WINDOW_TITLE_RAIL: i32 = 2;
/// Fixed width of the leading body-frame cell.
const WINDOW_FRAME_EDGE: i32 = 6;
/// Trailing cells contain the complete six-pixel frame, ending at its single black outline.
/// The shadow is painted outside this image; the inner keyline shares the last client pixel.
const WINDOW_TRAILING_FRAME_EDGE: i32 = 6;
/// Stretchable body-side row followed by the six fixed bottom rows of period Platinum windows.
/// Digits are 0=black, 1=153, 2=204, 3=white; the stretch row has black inner and outer keylines.
const WINDOW_BODY_ROWS: [&[u8; 13]; 7] = [
    b"0322102032210",
    b"0322100032210",
    b"0322233332210",
    b"0322222222210",
    b"0322222222210",
    b"0211111111110",
    b"0000000000000",
];

/// Mutable row-major bitmap used only while exporting one PNG source image.
struct Bitmap {
    /// Pixel width written to the PNG header.
    width: u32,
    /// Pixel height written to the PNG header.
    height: u32,
    /// Contiguous non-premultiplied RGBA bytes in top-to-bottom row order.
    pixels: Vec<u8>,
}

impl Bitmap {
    /// Allocates an opaque or transparent bitmap initialized to one exact pixel value.
    fn new(width: u32, height: u32, fill: Pixel) -> Self {
        // Multiplication is performed in usize after the tiny authored dimensions are known, and
        // every destination pixel receives all four channels explicitly.
        let pixel_count = usize::try_from(width).unwrap().saturating_mul(usize::try_from(height).unwrap());
        let mut pixels = Vec::with_capacity(pixel_count.saturating_mul(4));
        for _ in 0..pixel_count {
            pixels.extend_from_slice(&fill);
        }
        Self { width, height, pixels }
    }

    /// Replaces one in-bounds pixel and ignores coordinates outside this authored bitmap.
    fn set(&mut self, x: i32, y: i32, pixel: Pixel) {
        // Bounds checks keep the drawing helpers total while they describe compact diagonal and
        // chamfer geometry near an edge.
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let index = (usize::try_from(y).unwrap() * usize::try_from(self.width).unwrap() + usize::try_from(x).unwrap()) * 4;
        self.pixels[index..index + 4].copy_from_slice(&pixel);
    }

    /// Draws an inclusive horizontal pixel run.
    fn horizontal(&mut self, x0: i32, x1: i32, y: i32, pixel: Pixel) {
        // Inclusive endpoints make the authored coordinates correspond directly to visible source
        // pixels and let `set` handle the occasional clipped endpoint.
        for x in x0..=x1 {
            self.set(x, y, pixel);
        }
    }

    /// Draws an inclusive vertical pixel run.
    fn vertical(&mut self, x: i32, y0: i32, y1: i32, pixel: Pixel) {
        // This mirrors `horizontal`, keeping all primitive artwork integer-aligned.
        for y in y0..=y1 {
            self.set(x, y, pixel);
        }
    }

    /// Draws one complete rectangular one-pixel outline at `inset`.
    fn outline(&mut self, inset: i32, pixel: Pixel) {
        // A single helper keeps each nested Platinum frame symmetric and exposes its complete
        // layer order directly at the call site instead of repeating four unrelated line calls.
        let right = self.width as i32 - inset - 1;
        let bottom = self.height as i32 - inset - 1;
        self.horizontal(inset, right, inset, pixel);
        self.horizontal(inset, right, bottom, pixel);
        self.vertical(inset, inset, bottom, pixel);
        self.vertical(right, inset, bottom, pixel);
    }

    /// Encodes this bitmap as an eight-bit RGBA PNG at `path`.
    fn write_png(&self, path: &Path) -> Result<(), Box<dyn Error>> {
        // A buffered writer keeps the generator deterministic while avoiding small filesystem
        // writes. The PNG crate receives the exact row-major byte array without color conversion.
        let file = File::create(path)?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        Ok(())
    }
}

/// Interaction treatment applied while drawing one raised Platinum control source.
#[derive(Copy, Clone)]
enum ControlTreatment {
    /// Ordinary enabled raised control.
    Raised,
    /// Pointer-over control, intentionally restrained like the period interface.
    Hovered,
    /// Sunken control with reversed highlights.
    Pressed,
    /// Default or focused control with a doubled dark perimeter.
    Focused,
    /// Focused control while actively pressed.
    PressedFocused,
    /// Unavailable control with softened edge contrast.
    Disabled,
}

/// Caption mark embedded into one complete compact title-control face.
#[derive(Copy, Clone)]
enum CaptionMark {
    /// Empty leading close box used by the classic Mac title bar.
    Close,
    /// Horizontal windowshade mark represented by two short rules.
    WindowShade,
    /// Single inset zoom rectangle.
    Zoom,
    /// Overlapping rectangles shown while maximized.
    Restore,
}

/// Complete face treatment for one caption mark in the theme's authored state set.
#[derive(Copy, Clone)]
enum CaptionTreatment {
    /// Raised active box; hovered and focused states share this artwork.
    Normal,
    /// Sunken face while the pointer owns a press.
    Pressed,
    /// Darkened face for an unavailable title control.
    Disabled,
}

/// Parses `--output-dir` and regenerates every bundled Mac OS 9 source image.
fn main() -> Result<(), Box<dyn Error>> {
    // Keeping argument parsing and export separate makes the filesystem boundary small and lets
    // the artwork functions remain deterministic pure constructors.
    let output_dir = parse_output_dir()?;
    export_theme(&output_dir)
}

/// Extracts the required output directory from the generator's deliberately small CLI.
fn parse_output_dir() -> Result<PathBuf, Box<dyn Error>> {
    let mut args = env::args().skip(1);
    while let Some(argument) = args.next() {
        if argument == "--output-dir" {
            // Report the precise missing option rather than accepting an implicit working
            // directory that could overwrite unrelated PNG files.
            return args.next().map(PathBuf::from).ok_or_else(|| "--output-dir requires a path".into());
        }
    }
    Err("missing --output-dir <path>".into())
}

/// Writes the complete, named set of original Platinum source images.
fn export_theme(output_dir: &Path) -> Result<(), Box<dyn Error>> {
    // The destination is an existing version-controlled theme directory; refusing to create it
    // catches misspellings instead of scattering generated files elsewhere.
    if !output_dir.is_dir() {
        return Err(format!("theme output directory does not exist: {}", output_dir.display()).into());
    }

    let images = [
        ("raised.png", raised_control(ControlTreatment::Raised)),
        ("raised-hovered.png", raised_control(ControlTreatment::Hovered)),
        ("pressed.png", raised_control(ControlTreatment::Pressed)),
        ("focused.png", raised_control(ControlTreatment::Focused)),
        ("pressed-focused.png", raised_control(ControlTreatment::PressedFocused)),
        ("disabled.png", raised_control(ControlTreatment::Disabled)),
        ("recessed.png", recessed_control(false)),
        ("recessed-focused.png", recessed_control(true)),
        ("checkbox.png", checkbox_control(ControlTreatment::Raised)),
        ("checkbox-pressed.png", checkbox_control(ControlTreatment::Pressed)),
        ("checkbox-focused.png", checkbox_control(ControlTreatment::Focused)),
        ("checkbox-pressed-focused.png", checkbox_control(ControlTreatment::PressedFocused)),
        ("checkbox-disabled.png", checkbox_control(ControlTreatment::Disabled)),
        ("resize-grip.png", resize_grip()),
        ("scroll-corner-inactive.png", inactive_scroll_corner()),
        ("title-active.png", title_strip(true)),
        ("title-normal.png", title_strip(false)),
        ("window-frame-active.png", window_frame(true)),
        ("window-frame.png", window_frame(false)),
        ("caption-close.png", caption_button(CaptionMark::Close, CaptionTreatment::Normal)),
        ("caption-close-pressed.png", caption_button(CaptionMark::Close, CaptionTreatment::Pressed)),
        ("caption-close-disabled.png", caption_button(CaptionMark::Close, CaptionTreatment::Disabled)),
        ("caption-minimize.png", caption_button(CaptionMark::WindowShade, CaptionTreatment::Normal)),
        (
            "caption-minimize-pressed.png",
            caption_button(CaptionMark::WindowShade, CaptionTreatment::Pressed),
        ),
        (
            "caption-minimize-disabled.png",
            caption_button(CaptionMark::WindowShade, CaptionTreatment::Disabled),
        ),
        ("caption-maximize.png", caption_button(CaptionMark::Zoom, CaptionTreatment::Normal)),
        ("caption-maximize-pressed.png", caption_button(CaptionMark::Zoom, CaptionTreatment::Pressed)),
        ("caption-maximize-disabled.png", caption_button(CaptionMark::Zoom, CaptionTreatment::Disabled)),
        ("caption-restore.png", caption_button(CaptionMark::Restore, CaptionTreatment::Normal)),
        ("caption-restore-pressed.png", caption_button(CaptionMark::Restore, CaptionTreatment::Pressed)),
        ("caption-restore-disabled.png", caption_button(CaptionMark::Restore, CaptionTreatment::Disabled)),
        ("combo-shell.png", combo_shell()),
        ("combo-indicator.png", combo_indicator(ControlTreatment::Raised)),
        ("combo-indicator-pressed.png", combo_indicator(ControlTreatment::Pressed)),
        ("combo-indicator-disabled.png", combo_indicator(ControlTreatment::Disabled)),
        ("scrollbar-thumb.png", scrollbar_thumb(false)),
        ("scrollbar-thumb-pressed.png", scrollbar_thumb(true)),
        ("scrollbar-track.png", scrollbar_track(false)),
        ("scrollbar-track-disabled.png", scrollbar_track(true)),
        ("scrollbar-arrow.png", scrollbar_arrow(ControlTreatment::Raised)),
        ("scrollbar-arrow-pressed.png", scrollbar_arrow(ControlTreatment::Pressed)),
        ("scrollbar-arrow-disabled.png", scrollbar_arrow(ControlTreatment::Disabled)),
        ("menu-bar.png", menu_bar()),
        ("menu-popup.png", menu_popup()),
        ("menu-selection.png", Bitmap::new(1, 1, BLACK)),
        ("icon-close.png", close_icon()),
        ("icon-expand.png", expand_icon()),
        ("icon-collapse.png", collapse_icon()),
        ("icon-check.png", check_icon()),
        ("icon-expand-down.png", collapse_icon()),
        ("icon-open-folder.png", open_folder_icon()),
        ("icon-closed-folder.png", closed_folder_icon()),
        ("icon-file.png", file_icon()),
    ];
    for (name, bitmap) in images {
        // Each stable filename is also the JSON texture-cache key, so regeneration preserves the
        // theme definition while replacing every source pixel atomically per file.
        bitmap.write_png(&output_dir.join(name))?;
    }
    Ok(())
}

/// Builds a seventeen-pixel chamfered raised, pressed, focused, or disabled control source.
fn raised_control(treatment: ControlTreatment) -> Bitmap {
    let pressed = matches!(treatment, ControlTreatment::Pressed | ControlTreatment::PressedFocused);
    let focused = matches!(treatment, ControlTreatment::Focused | ControlTreatment::PressedFocused);
    let disabled = matches!(treatment, ControlTreatment::Disabled);
    let fill = if pressed { PRESSED_FACE } else { FACE };
    let outline = if disabled { DISABLED_EDGE } else { BLACK };
    let mut bitmap = Bitmap::new(17, 17, fill);

    // Transparent corner pixels and diagonal joins produce the clipped rectangular outline seen on
    // Platinum push buttons without requiring curved or antialiased source pixels.
    for (x, y) in [
        (0, 0),
        (1, 0),
        (0, 1),
        (15, 0),
        (16, 0),
        (16, 1),
        (0, 15),
        (0, 16),
        (1, 16),
        (16, 15),
        (15, 16),
        (16, 16),
    ] {
        bitmap.set(x, y, TRANSPARENT);
    }
    bitmap.horizontal(2, 14, 0, outline);
    bitmap.horizontal(2, 14, 16, outline);
    bitmap.vertical(0, 2, 14, outline);
    bitmap.vertical(16, 2, 14, outline);
    for (x, y) in [(1, 1), (15, 1), (1, 15), (15, 15)] {
        bitmap.set(x, y, outline);
    }

    let upper = if pressed { DARK_SHADOW } else { WHITE };
    let lower = if pressed { WHITE } else { DARK_SHADOW };
    bitmap.horizontal(2, 14, 1, upper);
    bitmap.vertical(1, 2, 14, upper);
    bitmap.horizontal(2, 14, 15, lower);
    bitmap.vertical(15, 2, 14, lower);
    bitmap.horizontal(2, 13, 2, if disabled { PALE } else { upper });
    bitmap.vertical(2, 2, 13, if disabled { PALE } else { upper });
    bitmap.horizontal(3, 13, 14, SHADOW);
    bitmap.vertical(14, 3, 13, SHADOW);

    if focused {
        // A second dark keyline marks the default or keyboard-focused button without changing its
        // outer bounds or replacing the raised face with an unrelated state treatment.
        bitmap.outline(4, BLACK);
    }
    bitmap
}

/// Builds a nine-pixel inset text field, panel, or track source.
fn recessed_control(focused: bool) -> Bitmap {
    let mut bitmap = Bitmap::new(9, 9, WHITE);
    // The upper and leading shadow sinks the white field while the lower and trailing highlight
    // preserves the raised outer-window lighting direction.
    bitmap.horizontal(0, 8, 0, BLACK);
    bitmap.vertical(0, 0, 8, BLACK);
    bitmap.horizontal(1, 8, 8, WHITE);
    bitmap.vertical(8, 1, 8, WHITE);
    bitmap.horizontal(1, 7, 1, DARK_SHADOW);
    bitmap.vertical(1, 1, 7, DARK_SHADOW);
    bitmap.horizontal(2, 7, 7, PALE);
    bitmap.vertical(7, 2, 7, PALE);
    if focused {
        // Platinum uses a black inner focus keyline rather than recoloring the entire input field.
        bitmap.outline(2, BLACK);
    }
    bitmap
}

/// Builds the dedicated square checkbox face for one meaningful interaction treatment.
fn checkbox_control(treatment: ControlTreatment) -> Bitmap {
    let pressed = matches!(treatment, ControlTreatment::Pressed | ControlTreatment::PressedFocused);
    let focused = matches!(treatment, ControlTreatment::Focused | ControlTreatment::PressedFocused);
    let disabled = matches!(treatment, ControlTreatment::Disabled);
    let mut bitmap = Bitmap::new(
        13,
        13,
        if disabled {
            INACTIVE_FACE
        } else if pressed {
            PRESSED_FACE
        } else {
            WHITE
        },
    );
    let outer = if disabled { DISABLED_EDGE } else { BLACK };
    bitmap.outline(0, outer);
    let upper = if pressed { DARK_SHADOW } else { WHITE };
    let lower = if pressed { WHITE } else { SHADOW };
    bitmap.horizontal(1, 11, 1, upper);
    bitmap.vertical(1, 1, 11, upper);
    bitmap.horizontal(1, 11, 11, lower);
    bitmap.vertical(11, 1, 11, lower);
    if focused {
        // The inner keyline is independent of the check mark, which is still supplied by the
        // semantic icon according to persistent checkbox value.
        bitmap.outline(2, BLACK);
    }
    bitmap
}

/// Builds the active racing-stripe title source or the restrained inactive title source.
fn title_strip(active: bool) -> Bitmap {
    let mut bitmap = Bitmap::new(8, WINDOW_TITLE_HEIGHT as u32, if active { FACE } else { INACTIVE_FACE });
    if active {
        // Alternating one-pixel highlights and shadows form the six racing-stripe pairs around the
        // centered title backdrop. Neutral rows above and below keep the bar from looking striped
        // edge-to-edge.
        for y in (2..14).step_by(2) {
            bitmap.horizontal(0, 7, y, WHITE);
            bitmap.horizontal(0, 7, y + 1, DARK_SHADOW);
        }
    }
    // The title owns the separator below itself because the outer frame surrounds the complete
    // root and cannot otherwise divide title chrome from a menu bar or application body.
    bitmap.horizontal(0, 7, WINDOW_TITLE_HEIGHT - 2, if active { SHADOW } else { INACTIVE_FACE });
    bitmap.horizontal(0, 7, WINDOW_TITLE_HEIGHT - 1, if active { BLACK } else { INACTIVE_EDGE });
    bitmap
}

/// Builds one frame containing a rail-bounded title band above the layered body perimeter.
fn window_frame(active: bool) -> Bitmap {
    let title_bottom = WINDOW_FRAME_TOP + WINDOW_TITLE_HEIGHT;
    let width = WINDOW_FRAME_EDGE + 1 + WINDOW_TRAILING_FRAME_EDGE;
    let height = title_bottom + 1 + WINDOW_TRAILING_FRAME_EDGE;
    let title_fill = if active { CAPTION_FACE } else { INACTIVE_FACE };
    let mut bitmap = Bitmap::new(width as u32, height as u32, title_fill);

    // Draw the complete body perimeter first. The single row after `title_bottom` supplies the
    // vertically stretchable side cells, and the final six rows retain the fixed lower corners.
    let layers = if active {
        [BLACK, WHITE, CAPTION_FACE, CAPTION_FACE, FRAME_SHADOW, BLACK]
    } else {
        [INACTIVE_EDGE, INACTIVE_FACE, INACTIVE_FACE, INACTIVE_FACE, INACTIVE_FACE, INACTIVE_EDGE]
    };
    for (inset, pixel) in layers.into_iter().enumerate() {
        bitmap.outline(inset as i32, pixel);
    }

    // Clear the four body-only layers from the title band while retaining Platinum's directional
    // outer rails. The separately painted title begins at the six-pixel client edge, so these
    // fixed corner pixels are what delimit its stripes from the outside of the window.
    if active {
        for y in WINDOW_FRAME_TOP..title_bottom - 2 {
            bitmap.horizontal(WINDOW_TITLE_RAIL, width - WINDOW_TITLE_RAIL - 1, y, FACE);
        }
        bitmap.vertical(0, WINDOW_FRAME_TOP, title_bottom - 2, BLACK);
        bitmap.vertical(1, 1, title_bottom - 2, WHITE);
        bitmap.set(width - 2, 1, CAPTION_FACE);
        bitmap.vertical(width - 2, WINDOW_FRAME_TOP, title_bottom - 2, FRAME_SHADOW);
        bitmap.vertical(width - 1, WINDOW_FRAME_TOP, title_bottom - 2, BLACK);

        // The shadow rule reaches into each fixed corner without cutting across either outer rail.
        // These six-pixel crops match Platinum9's top-left and top-right title terminators.
        bitmap.horizontal(WINDOW_TITLE_RAIL, width - WINDOW_TITLE_RAIL - 1, title_bottom - 2, CAPTION_FACE);
        bitmap.horizontal(4, 7, title_bottom - 2, FRAME_SHADOW);
        bitmap.set(0, title_bottom - 2, BLACK);
        bitmap.set(1, title_bottom - 2, WHITE);
        bitmap.set(width - 2, title_bottom - 2, FRAME_SHADOW);
        bitmap.set(width - 1, title_bottom - 2, BLACK);

        // The black lower rule occupies the stretchable center while both fixed corners transition
        // to the ordinary six-layer body profile on the same row.
        let junction = grayscale_rows(&[WINDOW_BODY_ROWS[1]], &[0, 153, 204, 255]);
        for x in 0..width {
            let index = x as usize * 4;
            bitmap.set(x, title_bottom - 1, junction.pixels[index..index + 4].try_into().unwrap());
        }
    } else {
        for y in WINDOW_FRAME_TOP..title_bottom - 1 {
            bitmap.horizontal(1, width - 2, y, INACTIVE_FACE);
        }
        // Inactive title chrome keeps a dark outer rail on each side and uses the same dark lower
        // rule between its pale fixed corner transitions.
        bitmap.vertical(0, WINDOW_FRAME_TOP, title_bottom - 2, INACTIVE_EDGE);
        bitmap.vertical(width - 1, WINDOW_FRAME_TOP, title_bottom - 2, INACTIVE_EDGE);
        bitmap.set(WINDOW_FRAME_EDGE, title_bottom - 1, INACTIVE_EDGE);
    }
    // Both states share the border geometry. The inactive body must retain the same full-RGBA
    // face and outline as its title rail; copying the active grayscale colors here creates a
    // visible seam at the title/body junction. The shadow remains outside both source images.
    let body = grayscale_rows(&WINDOW_BODY_ROWS, &[0, 153, 204, 255]);
    for y in 0..body.height as i32 {
        for x in 0..body.width as i32 {
            let index = ((y * body.width as i32 + x) * 4) as usize;
            let pixel = if active {
                body.pixels[index..index + 4].try_into().unwrap()
            } else if WINDOW_BODY_ROWS[y as usize][x as usize] == b'0' {
                INACTIVE_EDGE
            } else {
                INACTIVE_FACE
            };
            bitmap.set(x, title_bottom + y, pixel);
        }
    }
    bitmap
}

/// Expands a small authored grayscale matrix without interpolation or external image transforms.
fn grayscale_rows<const WIDTH: usize, const HEIGHT: usize>(rows: &[&[u8; WIDTH]; HEIGHT], shades: &[u8]) -> Bitmap {
    let mut bitmap = Bitmap::new(WIDTH as u32, HEIGHT as u32, TRANSPARENT);
    for (y, row) in rows.iter().enumerate() {
        for (x, digit) in row.iter().enumerate() {
            let index = usize::from(digit.saturating_sub(b'0'));
            let gray = *shades.get(index).expect("the authored bitmap uses only declared shades");
            bitmap.set(x as i32, y as i32, [gray, gray, gray, 255]);
        }
    }
    bitmap
}

/// Generates the shell's outer border and neutral field from the native selector columns.
fn combo_shell() -> Bitmap {
    grayscale_rows(&COMBO_SHELL_ROWS, &[0, 34, 119, 170, 221, 238, 255])
}

/// Keeps the native paired-arrow geometry in all states; only face contrast changes on interaction.
fn combo_indicator(treatment: ControlTreatment) -> Bitmap {
    let mut bitmap = grayscale_rows(&COMBO_INDICATOR_ROWS, &[0, 119, 170, 221, 255]);
    for pixel in bitmap.pixels.chunks_exact_mut(4) {
        let gray = match treatment {
            ControlTreatment::Raised | ControlTreatment::Hovered | ControlTreatment::Focused => pixel[0],
            ControlTreatment::Pressed | ControlTreatment::PressedFocused => match pixel[0] {
                0 => 0,
                119 | 170 => 119,
                221 => 170,
                255 => 221,
                _ => unreachable!("the authored indicator uses only its declared shades"),
            },
            ControlTreatment::Disabled => match pixel[0] {
                0 => 119,
                119 => 170,
                170 => 221,
                221 => 238,
                255 => 255,
                _ => unreachable!("the authored indicator uses only its declared shades"),
            },
        };
        pixel[..3].fill(gray);
    }
    bitmap
}

/// Builds a thirteen-pixel caption face inside its fourteen-pixel layout allocation.
fn caption_button(mark: CaptionMark, treatment: CaptionTreatment) -> Bitmap {
    let pressed = matches!(treatment, CaptionTreatment::Pressed);
    let disabled = matches!(treatment, CaptionTreatment::Disabled);
    let fill = match treatment {
        CaptionTreatment::Normal => CAPTION_FACE,
        CaptionTreatment::Pressed => PRESSED_FACE,
        CaptionTreatment::Disabled => CAPTION_DISABLED_FACE,
    };
    let mut bitmap = Bitmap::new(13, 14, fill);
    // Caption boxes use a dense square keyline rather than the chamfered button shape. The spare
    // bottom row blends into the title while the upper thirteen rows carry the complete face.
    bitmap.horizontal(0, 11, 0, SHADOW);
    bitmap.vertical(0, 0, 11, SHADOW);
    bitmap.horizontal(0, 11, 12, WHITE);
    bitmap.vertical(12, 0, 12, WHITE);
    bitmap.outline(1, CAPTION_INK);
    let upper = if disabled {
        SHADOW
    } else if pressed {
        DARK_SHADOW
    } else {
        WHITE
    };
    let lower = if disabled {
        DARK_SHADOW
    } else if pressed {
        WHITE
    } else {
        DARK_SHADOW
    };
    bitmap.horizontal(2, 10, 2, upper);
    bitmap.vertical(2, 2, 10, upper);
    bitmap.horizontal(2, 10, 10, lower);
    bitmap.vertical(10, 2, 10, lower);

    // Period active boxes have a dark diagonal band through the upper-left half and a pale
    // lower-right reflection. Keep that treatment inside the raised keyline in every caption role.
    for y in 3..10 {
        for x in 3..10 {
            let shade = match x + y {
                0..=7 => CAPTION_FACE,
                8..=10 => CAPTION_BAND,
                11..=12 => SHADOW,
                13..=14 => SCROLL_ARROW_SHADOW,
                15..=16 => SCROLL_ARROW_FACE,
                _ => SCROLL_DISABLED_TRACK,
            };
            let disabled_shade = if x + y <= 11 { CAPTION_DISABLED_BAND } else { CAPTION_DISABLED_FACE };
            bitmap.set(
                x,
                y,
                if disabled {
                    disabled_shade
                } else if pressed {
                    PRESSED_FACE
                } else {
                    shade
                },
            );
        }
    }

    if matches!(treatment, CaptionTreatment::Normal) {
        // The user's Help Center crop has native one-pixel steps. Reconstruct the blank face
        // exactly; the synthetic diagonal and bevel above remain for pressed/disabled states.
        for (y, row) in CAPTION_REFERENCE_FACE.iter().enumerate() {
            for (x, shade) in row.iter().enumerate() {
                let level = match *shade {
                    b'0' => 34,
                    b'1' => 136,
                    b'2' => 153,
                    b'3' => 170,
                    b'4' => 187,
                    b'5' => 204,
                    b'6' => 221,
                    b'7' => 238,
                    b'8' => 255,
                    _ => unreachable!("the authored caption face uses only its declared shades"),
                };
                bitmap.set(x as i32, y as i32, [level, level, level, 255]);
            }
        }
    }

    let offset = i32::from(pressed);
    match mark {
        CaptionMark::Close => {
            // Classic Mac OS close boxes are intentionally blank until interaction or document
            // state supplies meaning; the beveled face itself is the complete mark.
        }
        CaptionMark::WindowShade => {
            bitmap.horizontal(2 + offset, 10 + offset, 5 + offset, CAPTION_INK);
            bitmap.horizontal(2 + offset, 10 + offset, 7 + offset, CAPTION_INK);
        }
        CaptionMark::Zoom => {
            // The outer face supplies the other two sides of the overlapping zoom windows.
            bitmap.vertical(7 + offset, 2 + offset, 7 + offset, CAPTION_INK);
            bitmap.horizontal(2 + offset, 7 + offset, 7 + offset, CAPTION_INK);
        }
        CaptionMark::Restore => {
            bitmap.horizontal(7 + offset, 7 + offset, 3 + offset, BLACK);
            bitmap.vertical(7 + offset, 3 + offset, 7 + offset, BLACK);
            bitmap.horizontal(3 + offset, 8 + offset, 7 + offset, BLACK);
            bitmap.horizontal(3 + offset, 8 + offset, 9 + offset, BLACK);
        }
    }
    // The title layout allocates a fourteen-pixel square. Supplying a thirteen-pixel PNG made
    // nine-patch expand its center column and fatten the embedded marks. Retain the period face
    // at its authored width and put one neutral spacing pixel on the inner side of each bank.
    let left_padding = i32::from(!matches!(mark, CaptionMark::Close));
    let mut padded = Bitmap::new(14, 14, CAPTION_FACE);
    for y in 0..14 {
        for x in 0..13 {
            let index = ((y * 13 + x) * 4) as usize;
            let pixel = bitmap.pixels[index..index + 4].try_into().expect("one complete RGBA source pixel");
            padded.set(x + left_padding, y, pixel);
        }
    }
    padded
}

/// Builds a proportional scroll indicator with fixed thin edges and a stretchable accent center.
fn scrollbar_thumb(pressed: bool) -> Bitmap {
    let accent = if pressed { PRESSED_LAVENDER } else { LAVENDER };
    let mut bitmap = Bitmap::new(17, 17, accent);
    bitmap.outline(0, BLACK);
    bitmap.horizontal(1, 15, 1, if pressed { SHADOW } else { WHITE });
    bitmap.vertical(1, 1, 15, if pressed { SHADOW } else { WHITE });
    bitmap.horizontal(1, 15, 15, if pressed { WHITE } else { DARK_SHADOW });
    bitmap.vertical(15, 1, 15, if pressed { WHITE } else { DARK_SHADOW });
    bitmap
}

/// Builds an axis-neutral one-pixel shaft whose center stretches behind the scroll indicator.
fn scrollbar_track(disabled: bool) -> Bitmap {
    let mut bitmap = Bitmap::new(3, 3, if disabled { SCROLL_DISABLED_TRACK } else { SCROLL_TRACK });
    bitmap.outline(0, BLACK);
    bitmap
}

/// Builds a flat, axis-neutral Platinum scroll-arrow face; the scrollbar paints its direction.
fn scrollbar_arrow(treatment: ControlTreatment) -> Bitmap {
    let pressed = matches!(treatment, ControlTreatment::Pressed);
    let disabled = matches!(treatment, ControlTreatment::Disabled);
    let fill = if disabled {
        SCROLL_DISABLED_TRACK
    } else if pressed {
        SCROLL_ARROW_SHADOW
    } else {
        SCROLL_ARROW_FACE
    };
    let mut bitmap = Bitmap::new(17, 17, fill);
    bitmap.vertical(0, 0, 16, BLACK);
    bitmap.vertical(16, 0, 16, BLACK);
    bitmap.horizontal(1, 15, 0, if disabled { DARK_SHADOW } else { BLACK });
    bitmap.horizontal(1, 15, 16, if disabled { DARK_SHADOW } else { BLACK });
    if !disabled {
        bitmap.horizontal(1, 15, 1, if pressed { SCROLL_ARROW_SHADOW } else { WHITE });
        bitmap.vertical(1, 1, 15, if pressed { SCROLL_ARROW_SHADOW } else { WHITE });
        bitmap.horizontal(1, 15, 15, if pressed { WHITE } else { SCROLL_ARROW_SHADOW });
        bitmap.vertical(15, 1, 15, if pressed { WHITE } else { SCROLL_ARROW_SHADOW });
    }
    bitmap
}

/// Builds the stretchable menu-bar background with its lower divider rule.
fn menu_bar() -> Bitmap {
    let mut bitmap = Bitmap::new(3, 3, FACE);
    // A single black lower rule separates the global-style menu strip from the window content while
    // the remaining source center stretches without introducing a raised button frame.
    bitmap.horizontal(0, 2, 2, BLACK);
    bitmap
}

/// Builds a crisp black popup perimeter with a compact Platinum inner bevel.
fn menu_popup() -> Bitmap {
    let mut bitmap = Bitmap::new(7, 7, FACE);
    // One black perimeter and one directional bevel match the compact popup panel without making
    // every menu row look as though it sits inside a doubled window frame.
    bitmap.horizontal(0, 6, 0, BLACK);
    bitmap.horizontal(0, 6, 6, BLACK);
    bitmap.vertical(0, 0, 6, BLACK);
    bitmap.vertical(6, 0, 6, BLACK);
    bitmap.horizontal(1, 5, 1, WHITE);
    bitmap.vertical(1, 1, 5, WHITE);
    bitmap.horizontal(1, 5, 5, SHADOW);
    bitmap.vertical(5, 1, 5, SHADOW);
    bitmap
}

/// Builds a compact mask for the manager's separately painted close glyph.
fn close_icon() -> Bitmap {
    let mut bitmap = Bitmap::new(9, 9, TRANSPARENT);
    // Semantic icons are opaque-white masks because widget paint supplies the state-dependent
    // content color. Two-pixel diagonals retain a crisp X when the icon is centered or clipped.
    for coordinate in 2..=6 {
        bitmap.set(coordinate, coordinate, WHITE);
        bitmap.set(coordinate + 1, coordinate, WHITE);
        bitmap.set(8 - coordinate, coordinate, WHITE);
        bitmap.set(7 - coordinate, coordinate, WHITE);
    }
    bitmap
}

/// Builds the right-facing disclosure and submenu triangle used by collapsed branches.
fn expand_icon() -> Bitmap {
    let mut bitmap = Bitmap::new(9, 9, TRANSPARENT);
    // A stepped one-bit triangle matches Platinum's compact disclosure language and remains
    // legible in either black normal text or white selected-menu text.
    for (y, right) in [(1, 2), (2, 3), (3, 5), (4, 7), (5, 5), (6, 3), (7, 2)] {
        bitmap.horizontal(2, right, y, WHITE);
    }
    bitmap
}

/// Builds the downward disclosure and combo indicator used by expanded branches.
fn collapse_icon() -> Bitmap {
    let mut bitmap = Bitmap::new(9, 9, TRANSPARENT);
    // The broad top and centered point are the vertical counterpart of `expand_icon`; sharing this
    // source with combo boxes keeps identical semantic arrows identical in the final atlas.
    for (y, left, right) in [(2, 1, 7), (3, 2, 6), (4, 3, 5), (5, 4, 4)] {
        bitmap.horizontal(left, right, y, WHITE);
    }
    bitmap
}

/// Builds the angled one-bit check used by checkboxes and checked menu rows.
fn check_icon() -> Bitmap {
    let mut bitmap = Bitmap::new(11, 11, TRANSPARENT);
    // The short rising arm and longer falling arm are deliberately doubled rather than
    // antialiased, preserving the dense small-scale mark of the original interface.
    for (x, y) in [(1, 5), (2, 6), (3, 7), (4, 6), (5, 5), (6, 4), (7, 3), (8, 2), (9, 1)] {
        bitmap.set(x, y, WHITE);
        bitmap.set(x, y + 1, WHITE);
    }
    bitmap
}

/// Builds a closed-folder outline that remains recognizable under the widget content tint.
fn closed_folder_icon() -> Bitmap {
    let mut bitmap = Bitmap::new(16, 16, TRANSPARENT);
    // Semantic icons currently paint as tinted masks, so the folder uses a strong period outline
    // instead of embedding colors that the widget could not preserve across selection states.
    bitmap.horizontal(1, 6, 3, WHITE);
    bitmap.horizontal(1, 14, 5, WHITE);
    bitmap.horizontal(1, 14, 13, WHITE);
    bitmap.vertical(1, 3, 13, WHITE);
    bitmap.vertical(6, 3, 5, WHITE);
    bitmap.vertical(14, 5, 13, WHITE);
    bitmap
}

/// Builds an open-folder outline with the front leaf lowered toward the viewer.
fn open_folder_icon() -> Bitmap {
    let mut bitmap = closed_folder_icon();
    // Overlay the characteristic open leaf: a sloped upper edge, a lower baseline, and short side
    // joins. The retained back-tab makes open and closed states related rather than unrelated art.
    bitmap.horizontal(3, 14, 7, WHITE);
    bitmap.horizontal(2, 13, 14, WHITE);
    bitmap.set(2, 8, WHITE);
    bitmap.set(2, 9, WHITE);
    bitmap.set(1, 10, WHITE);
    bitmap.set(1, 11, WHITE);
    bitmap.set(1, 12, WHITE);
    bitmap.set(1, 13, WHITE);
    bitmap.set(14, 8, WHITE);
    bitmap.set(14, 9, WHITE);
    bitmap.set(13, 10, WHITE);
    bitmap.set(13, 11, WHITE);
    bitmap.set(13, 12, WHITE);
    bitmap.set(13, 13, WHITE);
    bitmap
}

/// Builds the outlined document page used by ordinary file-dialog rows.
fn file_icon() -> Bitmap {
    let mut bitmap = Bitmap::new(16, 16, TRANSPARENT);
    // The clipped upper-right corner and its two-pixel fold distinguish a document from a folder
    // without relying on color, gradients, or any pixels imported from the reference project.
    bitmap.horizontal(3, 9, 1, WHITE);
    bitmap.vertical(3, 1, 14, WHITE);
    bitmap.horizontal(3, 12, 14, WHITE);
    bitmap.vertical(12, 4, 14, WHITE);
    bitmap.set(10, 2, WHITE);
    bitmap.set(11, 3, WHITE);
    bitmap.horizontal(9, 12, 4, WHITE);
    bitmap.vertical(9, 1, 4, WHITE);
    bitmap.horizontal(5, 10, 7, WHITE);
    bitmap.horizontal(5, 10, 10, WHITE);
    bitmap
}

/// Builds the twenty-pixel corner piece whose frame-facing edges join a Platinum window.
fn resize_grip() -> Bitmap {
    grayscale_rows(&GROWBOX_ROWS, &[0, 255, 204, 153, 119, 170])
}

/// Flat inactive corner for a scrolling window: retain its muted inner keyline and frame join,
/// with no diagonal resize marks or active bevel. Non-scrolling windows use their ordinary frame.
fn inactive_scroll_corner() -> Bitmap {
    let mut bitmap = Bitmap::new(20, 20, INACTIVE_FACE);
    bitmap.horizontal(0, 15, 0, INACTIVE_EDGE);
    bitmap.vertical(0, 0, 15, INACTIVE_EDGE);
    bitmap
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads one generated pixel without exposing bitmap internals to the exporter itself.
    fn pixel(bitmap: &Bitmap, x: i32, y: i32) -> Pixel {
        let index = (usize::try_from(y).unwrap() * usize::try_from(bitmap.width).unwrap() + usize::try_from(x).unwrap()) * 4;
        bitmap.pixels[index..index + 4].try_into().unwrap()
    }

    #[test]
    fn window_title_band_retains_platinum_side_rails_and_body_transitions() {
        let active = window_frame(true);
        assert_eq!((active.width, active.height), (13, 29));
        assert_eq!(pixel(&active, 11, 1), CAPTION_FACE);
        for y in WINDOW_FRAME_TOP..=WINDOW_FRAME_TOP + WINDOW_TITLE_HEIGHT - 2 {
            assert_eq!(pixel(&active, 0, y), BLACK);
            assert_eq!(pixel(&active, 1, y), WHITE);
            assert_eq!(pixel(&active, 11, y), FRAME_SHADOW);
            assert_eq!(pixel(&active, 12, y), BLACK);
        }
        assert_eq!(
            (0..6).map(|x| pixel(&active, x, 20)).collect::<Vec<_>>(),
            vec![BLACK, WHITE, CAPTION_FACE, CAPTION_FACE, FRAME_SHADOW, FRAME_SHADOW]
        );
        assert_eq!(
            (7..13).map(|x| pixel(&active, x, 20)).collect::<Vec<_>>(),
            vec![FRAME_SHADOW, CAPTION_FACE, CAPTION_FACE, CAPTION_FACE, FRAME_SHADOW, BLACK]
        );
        let body_side = vec![BLACK, WHITE, CAPTION_FACE, CAPTION_FACE, FRAME_SHADOW, BLACK];
        assert_eq!((0..6).map(|x| pixel(&active, x, 21)).collect::<Vec<_>>(), body_side);
        let trailing_side = vec![BLACK, WHITE, CAPTION_FACE, CAPTION_FACE, FRAME_SHADOW, BLACK];
        assert_eq!((7..13).map(|x| pixel(&active, x, 21)).collect::<Vec<_>>(), trailing_side);
        assert_eq!(pixel(&active, WINDOW_FRAME_EDGE, 21), BLACK);
        assert_eq!((7..13).map(|x| pixel(&active, x, 22)).collect::<Vec<_>>(), trailing_side);

        let inactive = window_frame(false);
        for y in WINDOW_FRAME_TOP..=WINDOW_FRAME_TOP + WINDOW_TITLE_HEIGHT - 2 {
            assert_eq!(pixel(&inactive, 0, y), INACTIVE_EDGE);
            assert_eq!(pixel(&inactive, 12, y), INACTIVE_EDGE);
        }
        assert_eq!(pixel(&inactive, WINDOW_FRAME_EDGE, 21), INACTIVE_EDGE);
    }

    #[test]
    fn window_bottom_corners_keep_full_frame_without_baked_shadow() {
        let frame = window_frame(true);
        let bottom = frame.height as i32 - WINDOW_TRAILING_FRAME_EDGE;
        let row = |y| (0..13).map(|x| pixel(&frame, x, y)[0]).collect::<Vec<_>>();
        assert_eq!(row(bottom), [0, 255, 204, 204, 153, 0, 0, 0, 255, 204, 204, 153, 0]);
        assert_eq!(row(bottom + 1), [0, 255, 204, 204, 204, 255, 255, 255, 255, 204, 204, 153, 0]);
        assert_eq!(row(bottom + 4), [0, 204, 153, 153, 153, 153, 153, 153, 153, 153, 153, 153, 0]);
        assert_eq!(row(bottom + 5), [0; 13]);
        assert_eq!(pixel(&frame, 0, bottom - 1), BLACK);
        assert_eq!(pixel(&frame, 11, bottom - 1), FRAME_SHADOW);
        assert_eq!(pixel(&frame, 12, bottom - 1), BLACK);
        assert_eq!(row(bottom - 1), [0, 255, 204, 204, 153, 0, 204, 0, 255, 204, 204, 153, 0]);
    }

    /// Inactive rails cannot switch to the active black/white/gray palette below the title.
    /// Compare full RGBA values because the inactive face has slightly unequal RGB channels.
    #[test]
    fn inactive_title_and_body_borders_share_one_continuous_palette() {
        let frame = window_frame(false);
        for y in 0..frame.height as i32 {
            for x in 0..frame.width as i32 {
                let color = pixel(&frame, x, y);
                assert!(
                    color == INACTIVE_FACE || color == INACTIVE_EDGE,
                    "unexpected inactive color at ({x}, {y}): {color:?}"
                );
            }
        }
        for x in [0, 1, 2, 3, 4, 8, 9, 10, 11, 12] {
            assert_eq!(pixel(&frame, x, 20), pixel(&frame, x, 22), "rail changes color below title at column {x}");
        }
        for x in [0, 5, 7, 12] {
            assert_eq!(pixel(&frame, x, 22), INACTIVE_EDGE);
        }
        for x in [1, 2, 3, 4, 8, 9, 10, 11] {
            assert_eq!(pixel(&frame, x, 22), INACTIVE_FACE);
        }
    }

    #[test]
    fn raised_caption_light_and_accent_scroll_indicator_follow_platinum_roles() {
        let close = caption_button(CaptionMark::Close, CaptionTreatment::Normal);
        assert_eq!(pixel(&close, 0, 0), [136, 136, 136, 255]);
        assert_eq!(pixel(&close, 3, 3), CAPTION_BAND);
        assert_eq!(pixel(&close, 9, 9), WHITE);
        assert_eq!(pixel(&close, 1, 6), CAPTION_INK, "the close box retains its reference keyline");

        let neutral_button = raised_control(ControlTreatment::Raised);
        let thumb = scrollbar_thumb(false);
        let pressed = scrollbar_thumb(true);
        assert_eq!(pixel(&neutral_button, 8, 8), FACE);
        assert_eq!(pixel(&thumb, 8, 8), LAVENDER);
        assert_eq!(pixel(&pressed, 8, 8), PRESSED_LAVENDER);
        assert_eq!(pixel(&thumb, 8, 0), BLACK);
        assert_eq!(pixel(&thumb, 8, 1), WHITE);
        assert_eq!(pixel(&scrollbar_track(false), 1, 1), SCROLL_TRACK);
        assert_eq!(pixel(&scrollbar_track(true), 1, 1), SCROLL_DISABLED_TRACK);
        let arrow = scrollbar_arrow(ControlTreatment::Raised);
        let pressed_arrow = scrollbar_arrow(ControlTreatment::Pressed);
        let disabled_arrow = scrollbar_arrow(ControlTreatment::Disabled);
        assert_eq!(pixel(&arrow, 8, 8), SCROLL_ARROW_FACE);
        assert_eq!(pixel(&pressed_arrow, 8, 8), SCROLL_ARROW_SHADOW);
        assert_eq!(pixel(&disabled_arrow, 8, 8), SCROLL_DISABLED_TRACK);
        assert_eq!(pixel(&disabled_arrow, 0, 8), BLACK);
        assert_ne!(pixel(&arrow, 8, 8), pixel(&disabled_arrow, 8, 8));
    }

    /// Inactive scrolling windows keep a flat face and muted keylines without active grip marks.
    #[test]
    fn inactive_scroll_corner_is_flat_and_joins_the_inactive_frame() {
        let corner = inactive_scroll_corner();
        assert_eq!((corner.width, corner.height), (20, 20));
        for y in 1..20 {
            for x in 1..20 {
                assert_eq!(pixel(&corner, x, y), INACTIVE_FACE);
            }
        }
        for position in 0..16 {
            assert_eq!(pixel(&corner, position, 0), INACTIVE_EDGE);
            assert_eq!(pixel(&corner, 0, position), INACTIVE_EDGE);
        }
        assert_eq!(pixel(&corner, 16, 0), INACTIVE_FACE);
        assert_eq!(pixel(&corner, 0, 16), INACTIVE_FACE);
        let frame = window_frame(false);
        assert_eq!(pixel(&corner, 15, 0), pixel(&frame, 7, 22));
        assert_eq!(pixel(&corner, 0, 15), pixel(&frame, 6, 23));
    }

    /// The grow box covers the inner frame but leaves its outside black shadow untouched.
    #[test]
    fn grow_box_has_integrated_frame_edges_and_gray_outer_join() {
        let grip = resize_grip();
        assert_eq!((grip.width, grip.height), (20, 20));
        assert_eq!(pixel(&grip, 0, 0), BLACK);
        assert_eq!(pixel(&grip, 1, 1), WHITE);
        assert_eq!(pixel(&grip, 8, 7), [119, 119, 119, 255]);
        assert_eq!(pixel(&grip, 19, 10), [153, 153, 153, 255]);
        assert_eq!(pixel(&grip, 10, 19), [153, 153, 153, 255]);
    }

    /// Compose the real fixed border cells and grow-box source at their window-relative positions.
    /// The inner keylines must meet the notch at both ends without a white gap, while the two
    /// frame outline remains continuous; the drop shadow is painted outside that outline.
    #[test]
    fn grow_box_joins_both_window_inner_keylines() {
        let frame = window_frame(true);
        let grip = resize_grip();
        let mut corner = Bitmap::new(32, 32, WHITE);
        for y in 0..32 {
            for x in 0..32 {
                if x >= 26 || y >= 26 {
                    let source_x = if x >= 26 { frame.width as i32 - 6 + x - 26 } else { 6 };
                    let source_y = if y >= 26 { frame.height as i32 - 6 + y - 26 } else { 22 };
                    corner.set(x, y, pixel(&frame, source_x, source_y));
                }
            }
        }
        // The five-pixel structural inset shares the inner keyline of the six-pixel frame.
        // Twenty-pixel grow-box art ends just before the black outline, leaving every frame layer.
        for y in 0..20 {
            for x in 0..20 {
                corner.set(11 + x, 11 + y, pixel(&grip, x, y));
            }
        }
        for (x, y) in [(26, 10), (26, 11), (10, 26), (11, 26)] {
            assert_eq!(pixel(&corner, x, y), BLACK, "disconnected inner border at ({x}, {y})");
        }
        for coordinate in 0..32 {
            assert_eq!(pixel(&corner, 31, coordinate), BLACK);
            assert_eq!(pixel(&corner, coordinate, 31), BLACK);
        }
        assert_eq!(pixel(&corner, 30, 10), FRAME_SHADOW, "outer shade must not be replaced by the drop shadow");
        assert_eq!(pixel(&corner, 10, 30), FRAME_SHADOW, "bottom shade must remain inside the outline");
    }

    #[test]
    fn every_caption_mark_has_distinct_normal_pressed_and_disabled_faces() {
        for mark in [CaptionMark::Close, CaptionMark::WindowShade, CaptionMark::Zoom, CaptionMark::Restore] {
            let normal = caption_button(mark, CaptionTreatment::Normal);
            let pressed = caption_button(mark, CaptionTreatment::Pressed);
            let disabled = caption_button(mark, CaptionTreatment::Disabled);
            let offset = i32::from(!matches!(mark, CaptionMark::Close));
            assert_eq!(normal.width, 14);
            assert_eq!(normal.height, 14);
            assert_eq!(pixel(&normal, 1 + offset, 6), CAPTION_INK);
            assert_eq!(pixel(&disabled, 1 + offset, 6), CAPTION_INK);
            assert_eq!(pixel(&normal, 9 + offset, 3), CAPTION_FACE);
            assert_eq!(pixel(&pressed, 9 + offset, 3), PRESSED_FACE);
            assert_eq!(pixel(&disabled, 9 + offset, 3), CAPTION_DISABLED_FACE);
            assert_eq!(pixel(&normal, if offset == 0 { 13 } else { 0 }, 6), CAPTION_FACE);
            assert_ne!(normal.pixels, pressed.pixels);
            assert_ne!(normal.pixels, disabled.pixels);
        }
    }

    #[test]
    fn zoom_and_windowshade_marks_keep_their_period_shapes() {
        let zoom = caption_button(CaptionMark::Zoom, CaptionTreatment::Normal);
        for y in 2..=7 {
            assert_eq!(pixel(&zoom, 8, y), CAPTION_INK);
        }
        for x in 3..=8 {
            assert_eq!(pixel(&zoom, x, 7), CAPTION_INK);
        }
        assert_ne!(pixel(&zoom, 4, 3), CAPTION_INK, "zoom uses the face as the other two sides of its L");
        let shade = caption_button(CaptionMark::WindowShade, CaptionTreatment::Normal);
        for x in 3..=11 {
            assert_eq!(pixel(&shade, x, 5), CAPTION_INK);
            assert_eq!(pixel(&shade, x, 7), CAPTION_INK);
        }
        assert_ne!(pixel(&shade, 6, 6), CAPTION_INK);
    }

    #[test]
    fn combo_artwork_keeps_native_twenty_pixel_shell_and_paired_arrows() {
        let shell = combo_shell();
        let normal = combo_indicator(ControlTreatment::Raised);
        let pressed = combo_indicator(ControlTreatment::Pressed);
        let disabled = combo_indicator(ControlTreatment::Disabled);
        assert_eq!((shell.width, shell.height), (5, 20));
        assert_eq!((normal.width, normal.height), (20, 16));
        assert_eq!(pixel(&shell, 2, 10), [221, 221, 221, 255]);
        assert_eq!(pixel(&normal, 9, 5), BLACK, "the upper arrow is black");
        assert_eq!(pixel(&normal, 9, 10), BLACK, "the lower arrow is black");
        assert_eq!(pixel(&normal, 9, 7), [221, 221, 221, 255], "the arrows remain separate");
        assert_ne!(normal.pixels, pressed.pixels);
        assert_ne!(normal.pixels, disabled.pixels);
    }
}
