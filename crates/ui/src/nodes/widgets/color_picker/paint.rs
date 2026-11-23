//! RGBA gradients submitted as ordinary colored triangle geometry.

use neocogi_ui::abi::core::ColoredVertex;

use crate::nodes::{Color, FontRole, Recti, SurfaceRole, SurfaceState, Vec2i, WidgetPaintCtx};
use crate::support::math::RectExt;
use super::{Draft, PickerGeometry, selection::hue_rgb};

const BLACK: u32 = 0xff00_0000;
const WHITE: u32 = 0xffff_ffff;
const HUE_STOPS: [u32; 7] = [0xff00_00ff, 0xff00_ffff, 0xff00_ff00, 0xffff_ff00, 0xffff_0000, 0xffff_00ff, 0xff00_00ff];

/// Paints the live committed draft. The ordinary Textbox paints itself above this layer.
pub(super) fn picker(ctx: &mut WidgetPaintCtx<'_>, geometry: &PickerGeometry, draft: Draft) {
    let [plane, hue, opacity] = geometry.tracks;
    if plane.has_positive_area() {
        let channel = hue_rgb(draft.hue).map(|channel| (channel * 255.).round() as u8);
        let color = u32::from_le_bytes([channel[0], channel[1], channel[2], 255]);
        // The source-over black ramp multiplies the interpolated saturation by value.
        let mut triangles = [vertex(0., 0., 0); 12];
        triangles[..6].copy_from_slice(&rectangle(plane, [WHITE, color, color, WHITE]));
        triangles[6..].copy_from_slice(&rectangle(plane, [0, 0, BLACK, BLACK]));
        ctx.draw_colored_triangles(&triangles);
        if plane.width > 10 && plane.height > 10 {
            // Keep the whole cursor visible at the extrema while clicks still reach the exact endpoints.
            let x = mark(plane.x, plane.width, draft.saturation).clamp(plane.x + 5, plane.x + plane.width - 5);
            let y = mark(plane.y, plane.height, 1. - draft.value).clamp(plane.y + 5, plane.y + plane.height - 5);
            let center = Vec2i::new(x, y);
            ring(ctx, center, 5., 2.5, BLACK);
            ring(ctx, center, 4., 3., WHITE);
        }
    }
    if hue.has_positive_area() {
        let mut triangles = [vertex(0., 0., 0); 36];
        for (sector, vertices) in triangles.chunks_exact_mut(6).enumerate() {
            let top = hue.y as f32 + hue.height as f32 * sector as f32 / 6.;
            let bottom = hue.y as f32 + hue.height as f32 * (sector + 1) as f32 / 6.;
            vertices.copy_from_slice(&quad(hue.x as f32, top, (hue.x + hue.width) as f32, bottom, [HUE_STOPS[sector], HUE_STOPS[sector], HUE_STOPS[sector + 1], HUE_STOPS[sector + 1]]));
        }
        ctx.draw_colored_triangles(&triangles);
        let marker = mark(hue.y, hue.height, draft.hue);
        ctx.with_clip(hue, |ctx| {
            ctx.draw_rect(Recti::new(hue.x, marker - 1, hue.width, 3), rgba(BLACK));
            ctx.draw_rect(Recti::new(hue.x + 1, marker, (hue.width - 2).max(0), 1), rgba(WHITE));
        });
    }
    if opacity.has_positive_area() {
        checker(ctx, opacity, 16);
        let color = u32::from_le_bytes(draft.rgba);
        let transparent = color & 0x00ff_ffff;
        let opaque = transparent | 0xff00_0000;
        ctx.draw_colored_triangles(&rectangle(opacity, [transparent, opaque, opaque, transparent]));
        let marker = mark(opacity.x, opacity.width, f32::from(draft.rgba[3]) / 255.);
        ctx.with_clip(opacity, |ctx| {
            ctx.draw_rect(Recti::new(marker - 2, opacity.y, 5, opacity.height), rgba(BLACK));
            ctx.draw_rect(Recti::new(marker - 1, opacity.y + 1, 3, (opacity.height - 2).max(0)), rgba(WHITE));
        });
    }
    if geometry.preview.has_positive_area() {
        checker(ctx, geometry.preview, 4);
        ctx.draw_rect(geometry.preview, rgba(u32::from_le_bytes(draft.rgba)));
    }
    let font = ctx.skin().resolve_font_role(ctx.atlas(), FontRole::Body);
    let ink = ctx.skin().surface(SurfaceRole::GenericFrame, SurfaceState::from_enabled(ctx.enabled())).content_color;
    let row = geometry.hex.height;
    let percent = (u32::from(draft.rgba[3]) * 100 + 127) / 255;
    ctx.draw_text(font, "Opacity", Vec2i::new(0, opacity.y + 1), ink);
    let digits = [b'0' + (percent / 100) as u8, b'0' + ((percent / 10) % 10) as u8, b'0' + (percent % 10) as u8, b'%'];
    let start = if percent == 100 { 0 } else if percent >= 10 { 1 } else { 2 };
    let label = std::str::from_utf8(&digits[start..]).expect("ASCII digits");
    ctx.draw_text(font, label, Vec2i::new(opacity.x + opacity.width + super::GAP, opacity.y + 1), ink);
    ctx.draw_text(font, "Hex", Vec2i::new(0, geometry.hex.y + row / 4), ink);
    ctx.draw_text(font, "Preview", Vec2i::new(geometry.preview.x + geometry.preview.width + super::GAP, geometry.hex.y + row / 4), ink);
    if !draft.valid_hex {
        ctx.draw_text(font, "Use #RRGGBB or #RRGGBBAA", Vec2i::new(0, geometry.status_y), ink);
    }
}

/// Marks keyboard focus inside the assigned surface without affecting hit geometry.
pub(super) fn focus(ctx: &mut WidgetPaintCtx<'_>) {
    let rect = ctx.local_rect();
    if ctx.focused() && rect.width > 3 && rect.height > 3 {
        let ink = rgba(WHITE);
        let shadow = rgba(BLACK);
        for (offset, color) in [(0, shadow), (1, ink)] {
            let width = rect.width - 2 * offset;
            let height = rect.height - 2 * offset;
            ctx.draw_rect(Recti::new(rect.x + offset, rect.y + offset, width, 1), color);
            ctx.draw_rect(Recti::new(rect.x + offset, rect.y + rect.height - 1 - offset, width, 1), color);
            ctx.draw_rect(Recti::new(rect.x + offset, rect.y + offset, 1, height), color);
            ctx.draw_rect(Recti::new(rect.x + rect.width - 1 - offset, rect.y + offset, 1, height), color);
        }
    }
}

/// Packs one vertex in the ordinary untextured triangle format.
fn vertex(x: f32, y: f32, rgba: u32) -> ColoredVertex { ColoredVertex { x, y, rgba } }

/// Orders four clockwise corner colors into two triangles with a common diagonal.
fn quad(left: f32, top: f32, right: f32, bottom: f32, colors: [u32; 4]) -> [ColoredVertex; 6] {
    let [tl, tr, br, bl] = colors;
    let [a,b,c,d] = [vertex(left, top, tl), vertex(right, top, tr), vertex(right, bottom, br), vertex(left, bottom, bl)];
    [a, b, c, a, c, d]
}

/// Uses logical pixel edges for one gradient rectangle.
fn rectangle(rect: Recti, colors: [u32; 4]) -> [ColoredVertex; 6] {
    quad(rect.x as f32, rect.y as f32, (rect.x + rect.width) as f32, (rect.y + rect.height) as f32, colors)
}

/// Tracks exactly the same first and last usable pixels as pointer normalization.
fn mark(origin: i32, extent: i32, fraction: f32) -> i32 {
    origin + (fraction * (extent - 1).max(0) as f32).round() as i32
}

/// Bounded checkerboard with no texture or variable allocation.
fn checker(ctx: &mut WidgetPaintCtx<'_>, rect: Recti, columns: i32) {
    ctx.draw_rect(rect, rgba(0xffd0_d0d0));
    for row in 0..2 {
        let top = row * rect.height / 2;
        let bottom = (row + 1) * rect.height / 2;
        for col in (row..columns).step_by(2) {
            let left = col * rect.width / columns;
            let right = (col + 1) * rect.width / columns;
            ctx.draw_rect(Recti::new(rect.x + left, rect.y + top, right - left, bottom - top), rgba(0xff90_9090));
        }
    }
}

/// Small bounded outline that remains legible over both white and black.
fn ring(ctx: &mut WidgetPaintCtx<'_>, center: Vec2i, outer: f32, inner: f32, color: u32) {
    const STEPS: [(f32, f32); 8] = [(0., -1.), (0.707, -0.707), (1., 0.), (0.707, 0.707), (0., 1.), (-0.707, 0.707), (-1., 0.), (-0.707, -0.707)];
    let mut triangles = [vertex(0., 0., 0); 48];
    let corner = |index, radius: f32| {
        let (x, y) = STEPS[index];
        vertex(center.x as f32 + x * radius, center.y as f32 + y * radius, color)
    };
    for (index, band) in triangles.chunks_exact_mut(6).enumerate() {
        let next = (index + 1) % 8;
        let [a, b, c, d] = [corner(index, outer), corner(next, outer), corner(next, inner), corner(index, inner)];
        band.copy_from_slice(&[a, b, c, a, c, d]);
    }
    ctx.draw_colored_triangles(&triangles);
}

/// Uses the renderer's shared packed RGBA conversion.
fn rgba(value: u32) -> Color { crate::nodes::render::contract_color(value) }
