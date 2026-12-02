//! Fits one caller-supplied specimen into a bounded coverage plane.
use fontdue::{
    Font,
    layout::{CoordinateSystem, HorizontalAlign, Layout, LayoutSettings, TextStyle, VerticalAlign},
};
use neocogi_ui_contracts::{Point, Size};

/// Bound per-glyph scratch independently of the pane's extent.
const MAX_GLYPH_PIXELS: usize = 1024 * 1024;

/// Coverage for the bounded preview pane or one glyph on the worker.
struct Mask {
    /// Positive pane or glyph extent.
    size: Size,
    /// One tightly packed coverage byte per pixel in row order.
    coverage: Vec<u8>,
}

impl Mask {
    /// Composites the visible part of a glyph scanline by scanline.
    fn blend(&mut self, glyph: &Self, origin: Point) {
        let Point { x, y } = origin;
        let (min_x, min_y) = (x.max(0), y.max(0));
        let max_x = x.saturating_add(glyph.size.width).min(self.size.width);
        let max_y = y.saturating_add(glyph.size.height).min(self.size.height);
        if min_x >= max_x || min_y >= max_y {
            return;
        }
        for row in min_y..max_y {
            let input = ((row - y) * glyph.size.width + (min_x - x)) as usize;
            let output = (row * self.size.width + min_x) as usize;
            let count = (max_x - min_x) as usize;
            for (target, &alpha) in self.coverage[output..output + count].iter_mut().zip(&glyph.coverage[input..input + count]) {
                let combined = u16::from(alpha) + (u16::from(*target) * (255 - u16::from(alpha)) + 127) / 255;
                *target = combined as u8;
            }
        }
    }
}

/// Lays out the exact mapped glyphs and clips their coverage to the pane.
pub(in crate::nodes::font_dialog) fn rasterize(font: &Font, pixels: f32, size: Size, text: &str) -> Option<Vec<u8>> {
    let (width, height) = (size.width, size.height);
    // Specimen coverage must match the selected face even when its source changed.
    if text.chars().any(|scalar| font.lookup_glyph_index(scalar) == 0) {
        return None;
    }
    let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
    layout.reset(&LayoutSettings {
        x: 6.,
        y: 4.,
        max_width: Some((width - 12) as f32),
        max_height: Some((height - 8) as f32),
        horizontal_align: HorizontalAlign::Center,
        vertical_align: VerticalAlign::Middle,
        ..Default::default()
    });
    layout.append(&[font], &TextStyle::new(text, pixels, 0));
    let mut output = Mask {
        size,
        coverage: vec![0; width as usize * height as usize],
    };
    for glyph in layout.glyphs() {
        let origin = Point { x: glyph.x as i32, y: glyph.y as i32 };
        // Avoid raster scratch for glyphs wholly outside the pane.
        if origin.x >= width || origin.y >= height || origin.x.saturating_add(glyph.width as i32) <= 0 || origin.y.saturating_add(glyph.height as i32) <= 0 {
            continue;
        }
        if let Some(bitmap) = raster_glyph(font, glyph.key.glyph_index, glyph.key.px, glyph.width, glyph.height) {
            output.blend(&bitmap, origin);
        }
    }
    if output.coverage.iter().any(|&alpha| alpha != 0) {
        return Some(output.coverage);
    }

    // A wrapped specimen can miss the entire pane at very large sizes. Crop one glyph at
    // the actual requested size around a covered pixel so the pane still shows real ink.
    for scalar in text.chars().filter(|scalar| !scalar.is_whitespace()) {
        let index = font.lookup_glyph_index(scalar);
        let metrics = font.metrics_indexed(index, pixels);
        let Some(bitmap) = raster_glyph(font, index, pixels, metrics.width, metrics.height) else {
            continue;
        };
        let Some((anchor, _)) = bitmap
            .coverage
            .iter()
            .enumerate()
            .filter(|(_, alpha)| **alpha != 0)
            .max_by_key(|(_, alpha)| **alpha)
        else {
            continue;
        };
        let x = cropped_origin(width, bitmap.size.width, anchor as i32 % bitmap.size.width);
        let y = cropped_origin(height, bitmap.size.height, anchor as i32 / bitmap.size.width);
        output.blend(&bitmap, Point { x, y });
        return Some(output.coverage);
    }
    None
}

/// Centers a glyph that fits and anchors an oversized crop on an actual covered pixel.
fn cropped_origin(pane: i32, glyph: i32, anchor: i32) -> i32 {
    if glyph <= pane { (pane - glyph) / 2 } else { pane / 2 - anchor }
}

/// Rasterizes one bounded glyph at its exact scale.
fn raster_glyph(font: &Font, index: u16, pixels: f32, width: usize, height: usize) -> Option<Mask> {
    let area = width.checked_mul(height).filter(|area| (1..=MAX_GLYPH_PIXELS).contains(area))?;
    let (metrics, coverage) = font.rasterize_indexed(index, pixels);
    if (metrics.width, metrics.height) != (width, height) || coverage.len() != area {
        return None;
    }
    Some(Mask {
        size: Size {
            width: width as i32,
            height: height as i32,
        },
        coverage,
    })
}
