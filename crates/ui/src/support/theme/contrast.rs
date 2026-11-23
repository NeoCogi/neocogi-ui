//! Representative editor backdrop and paint-only contrast for authored highlights.

use neocogi_com_sdk::{ComRef, NcOutputBuffer};
use neocogi_platform_contracts::render::abi::IRgbaImageAbi;
use neocogi_ui::abi::core::IAssetBundleAbi;

use crate::support::{AtlasHandle, Color, ControlRole, ControlState, NinePatch, NinePatchCell, NinePatchContent, PointerState, Skin, SurfaceRole, SurfaceState, color};

const BLACK: Color = color(0, 0, 0, 255);
const WHITE: Color = color(255, 255, 255, 255);

/// Derives the enabled and disabled editor backdrops from the importing revision's exact source.
/// Each image-backed center uses one representative texel. Flat themes need no pixel reads.
pub(crate) fn text_input_backdrops(skin: &Skin, source: ComRef<'_, IAssetBundleAbi>) -> [Color; 2] {
    let atlas = skin.atlas();
    let image = std::cell::OnceCell::new();
    let sample = |patch: NinePatch| {
        center(patch, atlas, || image.get_or_init(|| source.image().ok()).as_ref().map(|image| image.as_com_ref()))
    };
    let panel = skin.surface(SurfaceRole::Panel, SurfaceState::Normal).patch;
    [true, false].map(|enabled| {
        let state = if enabled { ControlState::Enabled(PointerState::Normal) } else { ControlState::Disabled };
        let input = skin.control(ControlRole::TextInput, state);
        let input_center = sample(input.patch);
        if let Some(opaque) = input_center.filter(|color| color.a == 255) {
            return opaque;
        }
        let underlying = sample(panel);
        let surface = underlying.filter(|color| color.a == 255).unwrap_or_else(|| {
            let window = sample(skin.surface(SurfaceRole::Window, SurfaceState::from_enabled(enabled)).patch);
            let base = opposite(input.content_color);
            let base = window.map_or(base, |color| over(color, base));
            underlying.map_or(base, |color| over(color, base))
        });
        input_center.map_or(surface, |color| over(color, surface))
    })
}

/// Reads the flat fill or a representative pixel from the image's stretchable center.
/// An empty center or an unavailable sample lets the underlying theme surface supply the color.
fn center<'a>(patch: NinePatch, atlas: &AtlasHandle, image: impl FnOnce() -> Option<ComRef<'a, IRgbaImageAbi>>) -> Option<Color> {
    if !patch.center_visible {
        return None;
    }
    match patch.content {
        NinePatchContent::Flat { cells } => match cells.center {
            NinePatchCell::Empty => None,
            NinePatchCell::Color { color } => Some(color),
        },
        NinePatchContent::Image { image: patch } => {
            if patch.tint.a == 0 {
                return None;
            }
            let rect = atlas.get_icon_rect(patch.icon);
            let source = patch.source_insets;
            let width = rect.width.saturating_sub(source.left).saturating_sub(source.right);
            let height = rect.height.saturating_sub(source.top).saturating_sub(source.bottom);
            if width <= 0 || height <= 0 {
                return None;
            }
            let x = rect.x + source.left + width / 2;
            let y = rect.y + source.top + height / 2;
            let offset = (y as u64 * atlas.width() as u64 + x as u64) * 4;
            let mut pixel = NcOutputBuffer::<u8>::new();
            image()?.pixels(pixel.output(offset, 4)).ok()?;
            let [r, g, b, a] = <[u8; 4]>::try_from(pixel.as_slice()).ok()?;
            let tint = |value, component| ((u16::from(value) * u16::from(component) + 127) / 255) as u8;
            Some(color(tint(r, patch.tint.r), tint(g, patch.tint.g), tint(b, patch.tint.b), tint(a, patch.tint.a)))
        }
    }
}

/// Retains readable theme ink and otherwise chooses whichever of black and white has more contrast.
pub(crate) fn highlight_ink(theme: Color, highlight: Color, backdrop: Option<Color>) -> Color {
    let background = if highlight.a == 255 { highlight } else { over(highlight, backdrop.unwrap_or_else(|| opposite(theme))) };
    let background_luminance = luminance(background);
    let theme_luminance = luminance(over(theme, background));
    if contrast(background_luminance, theme_luminance) >= 4.5 { theme } else { contrasting_ink(background_luminance) }
}

/// Estimates the underlying polarity when the themed surface contains no opaque center.
fn opposite(ink: Color) -> Color {
    contrasting_ink(luminance(ink))
}

/// Straight-alpha composition onto an opaque color, matching the renderer's ordinary blend.
fn over(top: Color, bottom: Color) -> Color {
    if top.a == 255 {
        return top;
    }
    if top.a == 0 {
        return bottom;
    }
    let alpha = u16::from(top.a);
    let channel = |top, bottom| ((u16::from(top) * alpha + u16::from(bottom) * (255 - alpha) + 127) / 255) as u8;
    color(channel(top.r, bottom.r), channel(top.g, bottom.g), channel(top.b, bottom.b), 255)
}

/// Relative luminance of sRGB ink or an already composed surface.
fn luminance(value: Color) -> f32 {
    static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|channel| {
            let srgb = channel as f32 / 255.;
            if srgb <= 0.04045 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) }
        })
    });
    let channels = &*LINEAR;
    0.2126 * channels[usize::from(value.r)] + 0.7152 * channels[usize::from(value.g)] + 0.0722 * channels[usize::from(value.b)]
}

/// Orders the two luminances so the ratio is symmetric.
fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Chooses the higher-contrast opaque endpoint for the composited highlight.
fn contrasting_ink(background: f32) -> Color {
    if contrast(background, 0.) >= contrast(background, 1.) { BLACK } else { WHITE }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resolves contrast of the actual source-over result and preserves readable theme ink.
    #[test]
    fn rich_text_highlight_contrast_composes_opacity_and_keeps_readable_ink() {
        let yellow = color(255, 227, 140, 255);
        assert_eq!(highlight_ink(WHITE, yellow, None), BLACK);
        assert_eq!(highlight_ink(BLACK, color(12, 38, 80, 255), None), WHITE);
        let light_ink = color(220, 240, 255, 255);
        assert_eq!(highlight_ink(light_ink, color(255, 227, 140, 64), Some(BLACK)), light_ink);
        assert_eq!(highlight_ink(light_ink, color(255, 227, 140, 64), Some(WHITE)), BLACK);
        let dark_ink = color(10, 10, 10, 255);
        assert_eq!(highlight_ink(dark_ink, color(0, 0, 0, 128), Some(WHITE)), dark_ink);
    }
}
