//! Glyph sheet preparation for the Writer font command.

use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcOutputBuffer, NcStatus};
use neocogi_demo_host::Host;
use neocogi_platform_contracts::render::{abi::{ITextureFactoryAbi, rgba_bytes}, source::initial_bytes};
use neocogi_ui_contracts::{ITextureAbi, RichTextAreaWidget, Size, TextFontMetrics, gfx::abi::{AssetGlyph, MAX_FONT_SHEET_GLYPHS, MAX_FONT_SHEET_SIDE}};

use super::{FontChoice, Rasterizer, points_to_pixels};

/// One CPU sheet and the exact metrics used by the editor after upload.
pub(super) struct Sheet {
    /// Checked extent declared by the sheet capability.
    size: Size,
    /// Complete copied pixels ready for renderer upload.
    pixels: Vec<u8>,
    /// Baseline and line height from the same sheet as the glyphs.
    metrics: TextFontMetrics,
    /// Owned scalar records for the editor's custom font registration.
    glyphs: Vec<AssetGlyph>,
}

/// A renderer-owned page waiting for the application's editing boundary.
pub(super) struct ReadyFont {
    texture: ComPtr<ITextureAbi>,
    metrics: TextFontMetrics,
    glyphs: Vec<AssetGlyph>,
}

impl ReadyFont {
    /// Installs the exact page and applies it as one formatting command.
    pub(super) fn apply(self, editor: &mut RichTextAreaWidget) -> Result<u64, NcStatus> {
        editor
            .as_interface_mut()
            .apply_custom_font(self.texture.as_com_ref(), self.metrics, NcCopyFromBufferOffset::new(0, &self.glyphs))
    }
}

impl Sheet {
    /// Copies one complete sheet to the UI's renderer and retains the matching metrics.
    pub(super) fn upload(self, host: &Host) -> Result<ReadyFont, NcStatus> {
        let factory = host.renderer.query::<ITextureFactoryAbi>()?;
        let texture = factory
            .create_texture(self.size, initial_bytes(self.pixels).borrow()?)
            .map_err(|error| error.status)?;
        Ok(ReadyFont {
            texture,
            metrics: self.metrics,
            glyphs: self.glyphs,
        })
    }
}

/// Copies the selected GFX sheet into worker-owned buffers for the render thread.
pub(super) fn rasterize(rasterizer: &Rasterizer, choice: &FontChoice) -> Option<Sheet> {
    let (bytes, index) = choice.face.source.read().ok()?;
    let sheet = rasterizer.latin_sheet(
        NcCopyFromBufferOffset::new(0, bytes.as_ref()),
        index,
        points_to_pixels(choice.points),
    ).ok()?;
    let info = sheet.info().ok()?;
    let glyph_count = info.glyph_count as usize;
    if !(1..=MAX_FONT_SHEET_SIDE).contains(&info.size.width)
        || !(1..=MAX_FONT_SHEET_SIDE).contains(&info.size.height)
        || !(1..=MAX_FONT_SHEET_GLYPHS).contains(&glyph_count)
    {
        return None;
    }
    let pixel_count = rgba_bytes(info.size).ok()?;
    let mut glyphs = NcOutputBuffer::new();
    let mut pixels = NcOutputBuffer::new();
    sheet.glyphs(glyphs.output(0, glyph_count)).ok()?;
    sheet.pixels(pixels.output(0, pixel_count)).ok()?;
    if glyphs.len() != glyph_count || pixels.len() != pixel_count {
        return None;
    }
    Some(Sheet {
        size: info.size,
        pixels: pixels.into_vec(),
        metrics: TextFontMetrics { line_height: info.line_height, baseline: info.baseline },
        glyphs: glyphs.into_vec(),
    })
}
