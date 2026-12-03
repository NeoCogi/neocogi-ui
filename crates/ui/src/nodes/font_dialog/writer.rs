//! Glyph sheet preparation for the Writer font command.

use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcStatus};
use neocogi_platform_contracts::render::{abi::ITextureFactoryAbi, source::initial_bytes};
use neocogi_ui_contracts::{ITextureAbi, RichTextAreaWidget, Size, TextFontMetrics, gfx::abi::AssetGlyph};

use super::{FontChoice, catalog::FontRevision, points_to_pixels, raster};

/// One CPU sheet and the exact metrics used by the editor after upload.
pub(super) struct Sheet {
    /// Checked extent of the packed page.
    pub(super) size: Size,
    /// Complete pixels ready for renderer upload.
    pub(super) pixels: Vec<u8>,
    /// Baseline and line height from the same sheet as the glyphs.
    pub(super) metrics: TextFontMetrics,
    /// Owned scalar records for the editor's custom font registration.
    pub(super) glyphs: Vec<AssetGlyph>,
}

/// A prepared Writer sheet and the exact revision and size that may reuse it later.
pub(super) struct Prepared {
    /// Content and collection face that produced the glyph sheet.
    pub(super) revision: FontRevision,
    /// Exact point size supplied to the rasterizer.
    pub(super) points: u16,
    /// CPU payload for the renderer, discarded when the editor already owns this key.
    pub(super) sheet: Sheet,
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
    pub(super) fn upload(self, textures: &ComPtr<ITextureFactoryAbi>) -> Result<ReadyFont, NcStatus> {
        let texture = textures
            .create_texture(self.size, initial_bytes(self.pixels).borrow()?)
            .map_err(|error| error.status)?;
        Ok(ReadyFont {
            texture,
            metrics: self.metrics,
            glyphs: self.glyphs,
        })
    }
}

/// Packs the exact selection into one owned CPU page for the render thread.
pub(super) fn rasterize(choice: FontChoice) -> Option<Prepared> {
    let snapshot = match choice.previewed {
        Some(previewed) => previewed,
        None => choice.source.snapshot().ok()?,
    };
    let pixels = points_to_pixels(choice.points);
    let font = raster::load(&snapshot.bytes, snapshot.index, pixels).ok()?;
    let sheet = raster::sheet::rasterize(&font, pixels).ok()?;
    Some(Prepared { revision: snapshot.revision(), points: choice.points, sheet })
}
