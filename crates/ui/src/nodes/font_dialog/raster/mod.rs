//! Private CPU font parsing and rasterization used by the chooser's worker.
use fontdue::{Font, FontSettings};
use neocogi_com_sdk::{NC_E_INVALID_ARG, NcStatus};

pub(super) mod preview;
pub(super) mod sheet;

pub(super) use neocogi_ui_contracts::abi::nodes::FONT_DIALOG_MAX_SOURCE_BYTES as MAX_FONT_SOURCE_BYTES;
/// Minimum useful pane extent in drawable pixels.
pub(super) const MIN_FONT_PREVIEW_SIDE: i32 = 16;
/// Maximum drawable pane width.
pub(super) const MAX_FONT_PREVIEW_WIDTH: i32 = 512;
/// Maximum drawable pane height.
pub(super) const MAX_FONT_PREVIEW_HEIGHT: i32 = 128;
/// Limit for either dimension of a standalone glyph page.
const MAX_FONT_SHEET_SIDE: i32 = 2048;
/// Printable ASCII and Latin-1 cover at most 191 distinct scalars.
const MAX_FONT_SHEET_GLYPHS: usize = 191;
/// Largest chooser choice expressed in drawable pixels.
const MAX_PIXELS: f32 = 512. * 96. / 72.;

/// Parses the requested collection member without applying substitutions.
pub(super) fn load(bytes: &[u8], face: u32, pixels: f32) -> Result<Font, NcStatus> {
    if bytes.is_empty() || bytes.len() > MAX_FONT_SOURCE_BYTES || !pixels.is_finite() || pixels <= 0. || pixels > MAX_PIXELS {
        return Err(NC_E_INVALID_ARG);
    }
    Font::from_bytes(
        bytes,
        FontSettings {
            collection_index: face,
            load_substitutions: false,
            ..Default::default()
        },
    )
    .map_err(|_| NC_E_INVALID_ARG)
}

#[cfg(test)]
mod tests;
