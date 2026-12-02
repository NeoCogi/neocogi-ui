//! Standalone RGBA glyph pages with copy-only COM snapshots.
use fontdue::{Font, Metrics};
use neocogi_com_sdk::{ComPtr, NcOutputWriter, NcStatus, NC_E_INVALID_ARG, NC_E_OUT_OF_MEMORY, NC_E_OUT_OF_RANGE, com_object};
use neocogi_platform_contracts::render::abi::rgba_bytes;
use neocogi_ui_contracts::gfx::abi::*;

use super::check_output;

/// Metrics and a planned destination for one scalar, before its coverage is allocated.
struct Glyph {
    /// Unicode scalar for the resulting canonical glyph record.
    scalar: char,
    /// Exact index selected in the parsed face.
    index: u16,
    /// Metrics at the requested scale, used to verify raster bounds.
    metrics: Metrics,
    /// Destination within the packed page after placement.
    rect: Rect,
}

/// Immutable owned glyph metadata and its tightly packed straight RGBA8 pixels.
#[com_object(neocogi_ui_contracts::gfx::abi::IFontSheet)]
struct Sheet {
    /// Checked dimensions and line metrics published with this page.
    info: FontSheetInfo,
    /// Strictly ascending glyphs with page-local rectangles.
    glyphs: Vec<AssetGlyph>,
    /// Coverage in alpha with white glyph RGB and transparent gutters.
    pixels: Vec<u8>,
}

impl IFontSheet for Sheet {
    /// Returns the immutable count, dimensions, and line positioning.
    fn info(&self) -> Result<FontSheetInfo, NcStatus> {
        Ok(self.info)
    }

    /// Copies exactly the scalar-ordered glyph table.
    fn glyphs(&self, mut output: NcOutputWriter<'_, AssetGlyph>) -> Result<(), NcStatus> {
        check_output(&output, self.glyphs.len())?;
        output.extend_from_slice(&self.glyphs)
    }

    /// Copies the complete tightly packed page.
    fn pixels(&self, mut output: NcOutputWriter<'_, u8>) -> Result<(), NcStatus> {
        check_output(&output, self.pixels.len())?;
        output.extend_from_slice(&self.pixels)
    }
}

/// Builds one bounded sheet for the selected face and fractional pixel size.
pub(super) fn rasterize(font: &Font, pixels: f32) -> Result<ComPtr<IFontSheetAbi>, NcStatus> {
    let line = font.horizontal_line_metrics(pixels).ok_or(NC_E_INVALID_ARG)?;
    let line_height = (line.new_line_size.round() as i32).clamp(1, MAX_FONT_SHEET_SIDE);
    let baseline = line.ascent.round() as i32;
    if !(0..=line_height).contains(&baseline) {
        return Err(NC_E_INVALID_ARG);
    }
    let mut planned = Vec::new();
    planned.try_reserve_exact(MAX_FONT_SHEET_GLYPHS).map_err(|_| NC_E_OUT_OF_MEMORY)?;
    for scalar in (' '..='~').chain('\u{00a0}'..='\u{00ff}') {
        let index = font.lookup_glyph_index(scalar);
        if index == 0 && scalar != '_' {
            continue;
        }
        let metrics = font.metrics_indexed(index, pixels);
        let width = i32::try_from(metrics.width).map_err(|_| NC_E_OUT_OF_RANGE)?;
        let height = i32::try_from(metrics.height).map_err(|_| NC_E_OUT_OF_RANGE)?;
        planned.push(Glyph {
            scalar,
            index,
            metrics,
            rect: Rect { x: 0, y: 0, width, height },
        });
    }
    planned.sort_by_key(|glyph| std::cmp::Reverse(glyph.rect.height));
    let size = [128, 256, 512, 1024, MAX_FONT_SHEET_SIDE]
        .into_iter()
        .find_map(|width| pack(&mut planned, width))
        .ok_or(NC_E_OUT_OF_RANGE)?;
    let count = rgba_bytes(size)?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(count).map_err(|_| NC_E_OUT_OF_MEMORY)?;
    rgba.resize(count, 0);
    let mut glyphs = Vec::new();
    glyphs.try_reserve_exact(planned.len()).map_err(|_| NC_E_OUT_OF_MEMORY)?;
    for glyph in planned {
        let rect = glyph.rect;
        if rect.width > 0 && rect.height > 0 {
            let (drawn, mask) = font.rasterize_indexed(glyph.index, pixels);
            if drawn != glyph.metrics || mask.len() != (rect.width * rect.height) as usize {
                return Err(NC_E_INVALID_ARG);
            }
            for (y, row) in mask.chunks_exact(rect.width as usize).enumerate() {
                let begin = ((rect.y as usize + y) * size.width as usize + rect.x as usize) * 4;
                for (target, &alpha) in rgba[begin..].as_chunks_mut::<4>().0.iter_mut().zip(row) {
                    *target = [255, 255, 255, alpha];
                }
            }
        }
        glyphs.push(AssetGlyph {
            scalar: u32::from(glyph.scalar),
            offset_x: glyph.metrics.xmin,
            offset_y: glyph.metrics.ymin,
            advance_x: glyph.metrics.advance_width as i32,
            advance_y: 0,
            rect,
        });
    }
    glyphs.sort_by_key(|glyph| glyph.scalar);
    let info = FontSheetInfo {
        size,
        line_height,
        baseline,
        glyph_count: glyphs.len() as u32,
    };
    Sheet::from_value(Sheet { info, glyphs, pixels: rgba }).query()
}

/// Packs the height-sorted glyphs on shelves with a transparent texel around each cell.
fn pack(glyphs: &mut [Glyph], width: i32) -> Option<Size> {
    let (mut x, mut y, mut shelf) = (0, 0, 0);
    for glyph in glyphs {
        if glyph.rect.width == 0 || glyph.rect.height == 0 {
            glyph.rect.width = 0;
            glyph.rect.height = 0;
            continue;
        }
        let w = glyph.rect.width.checked_add(2)?;
        let h = glyph.rect.height.checked_add(2)?;
        if w > width || h > MAX_FONT_SHEET_SIDE {
            return None;
        }
        if x + w > width {
            y += shelf;
            x = 0;
            shelf = 0;
        }
        if y + h > MAX_FONT_SHEET_SIDE {
            return None;
        }
        glyph.rect.x = x + 1;
        glyph.rect.y = y + 1;
        x += w;
        shelf = shelf.max(h);
    }
    Some(Size { width, height: (y + shelf).max(1) })
}
