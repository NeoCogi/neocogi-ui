//! Shared CPU rasterization for bounded preview masks and standalone font sheets.
use fontdue::{Font, FontSettings};
use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcOutputWriter, NcStatus, ThreadSafe, NC_E_INVALID_ARG, com_object};
use neocogi_ui_contracts::gfx::abi::*;

mod preview;
mod sheet;

/// Maximum scale accepted by the rasterizer, corresponding to 512 points at 96 DPI.
const MAX_PIXELS: f32 = 512. * 96. / 72.;

/// A stateless COM service. Every call owns its parsed font and raster scratch.
#[com_object(neocogi_ui_contracts::gfx::abi::IFontRasterizer)]
pub(super) struct FontRasterizer;

impl FontRasterizer {
    /// Publishes shared ownership so a caller can move the capability to a worker thread.
    pub(super) fn acquire() -> Result<ComPtr<IFontRasterizerAbi, ThreadSafe>, NcStatus> {
        Self::from_value(Self).query()
    }
}

impl IFontRasterizer for FontRasterizer {
    /// Validates the bounded pane, specimen, and full output before decoding the selected face.
    fn preview(
        &self,
        font: NcCopyFromBufferOffset<'_, u8>,
        face: u32,
        pixels: f32,
        size: Size,
        text: NcCopyFromBufferOffset<'_, u8>,
        mut output: NcOutputWriter<'_, u8>,
    ) -> Result<(), NcStatus> {
        if !(MIN_FONT_PREVIEW_SIDE..=MAX_FONT_PREVIEW_WIDTH).contains(&size.width)
            || !(MIN_FONT_PREVIEW_SIDE..=MAX_FONT_PREVIEW_HEIGHT).contains(&size.height)
            || text.offset() != 0
            || text.is_empty()
            || text.len() > 512
        {
            return Err(NC_E_INVALID_ARG);
        }
        check_output(&output, (size.width * size.height) as usize)?;
        let text = std::str::from_utf8(text.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
        let font = load(font, face, pixels)?;
        let coverage = preview::rasterize(&font, pixels, size, text).ok_or(NC_E_INVALID_ARG)?;
        output.extend_from_slice(&coverage)
    }

    /// Returns an owned immutable page after its bounds, glyph records and pixels are complete.
    fn latin_sheet(&self, font: NcCopyFromBufferOffset<'_, u8>, face: u32, pixels: f32) -> Result<ComPtr<IFontSheetAbi>, NcStatus> {
        let font = load(font, face, pixels)?;
        sheet::rasterize(&font, pixels)
    }
}

/// Parses exactly the requested face and bounds font input before fontdue reads its outlines.
fn load(font: NcCopyFromBufferOffset<'_, u8>, face: u32, pixels: f32) -> Result<Font, NcStatus> {
    if font.offset() != 0 || font.is_empty() || font.len() > MAX_FONT_SOURCE_BYTES || !pixels.is_finite() || pixels <= 0. || pixels > MAX_PIXELS {
        return Err(NC_E_INVALID_ARG);
    }
    Font::from_bytes(
        font.as_slice(),
        FontSettings {
            collection_index: face,
            load_substitutions: false,
            ..Default::default()
        },
    )
    .map_err(|_| NC_E_INVALID_ARG)
}

/// Requires room for the complete result before allowing any output to be published.
fn check_output<T: neocogi_com_sdk::ComInlineValue>(output: &NcOutputWriter<'_, T>, count: usize) -> Result<(), NcStatus> {
    if output.offset() != 0 || output.capacity() != count {
        return Err(NC_E_INVALID_ARG);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
