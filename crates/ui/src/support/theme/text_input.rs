//! Representative editor backdrop for painting reversed selections.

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
            let base = fallback_backdrop(input.content_color);
            let base = window.map_or(base, |color| over_opaque(color, base));
            underlying.map_or(base, |color| over_opaque(color, base))
        });
        input_center.map_or(surface, |color| over_opaque(color, surface))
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

/// Estimates the backing color for a theme with no sampled editor surface.
pub(crate) fn fallback_backdrop(ink: Color) -> Color {
    let brightness = 54 * u32::from(ink.r) + 183 * u32::from(ink.g) + 19 * u32::from(ink.b);
    if brightness >= 128 * 256 { BLACK } else { WHITE }
}

/// Straight-alpha composition onto an opaque color, matching the renderer's ordinary blend.
pub(crate) fn over_opaque(top: Color, bottom: Color) -> Color {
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
