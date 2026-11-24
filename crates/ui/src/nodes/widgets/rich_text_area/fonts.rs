//! Immutable custom glyph sheets resolved alongside the theme fonts.

use std::{
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use neocogi_com_sdk::{ComPtr, ComRef, NcCopyFromBufferOffset, NcOutputWriter, NcStatus, NC_E_INVALID_ARG, NC_E_OUT_OF_RANGE, NC_E_NOT_FOUND};
use neocogi_ui::abi::{
    core::{ITextureAbi, TextureRegion},
    nodes::{IRichTextFont, IRichTextFontAbi, TextFont, TextFontMetrics},
};
use neocogi_ui::gfx::abi::AssetGlyph;

pub(in super::super) type FontTable = Rc<Vec<(u64, Rc<FontSheet>)>>;
const MAX_SHEETS: usize = 32;
const MAX_RGBA_BYTES: usize = 32 * 1024 * 1024;
const MAX_EXTENT: i32 = 2048;
const MAX_GLYPHS: usize = 4096;
static NEXT_FONT_KEY: AtomicU64 = AtomicU64::new(1);

/// Never allow a valid font key from another editor to alias a local entry.
pub(super) fn allocate_key() -> Result<u64, NcStatus> {
    NEXT_FONT_KEY
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| next.checked_add(1))
        .map_err(|_| NC_E_OUT_OF_RANGE)
}

pub(super) fn sheet(fonts: &FontTable, key: u64) -> Option<&FontSheet> {
    let index = fonts.binary_search_by_key(&key, |(key, _)| *key).ok()?;
    Some(&fonts[index].1)
}

/// Per-document coordinates and metrics for one renderer-owned glyph page.
pub(in super::super) struct FontSheet {
    pub(super) texture: ComPtr<ITextureAbi>,
    pub(super) metrics: TextFontMetrics,
    glyphs: Box<[AssetGlyph]>,
    fallback: usize,
    width: i32,
    height: i32,
}

impl FontSheet {
    /// Validates the complete sheet before retaining its GPU texture or changing the editor.
    pub(super) fn read(
        fonts: &FontTable,
        texture: ComRef<'_, ITextureAbi>,
        metrics: TextFontMetrics,
        input: NcCopyFromBufferOffset<'_, AssetGlyph>,
    ) -> Result<Self, NcStatus> {
        let size = texture.size()?;
        if input.offset() != 0
            || !(1..=MAX_EXTENT).contains(&size.width)
            || !(1..=MAX_EXTENT).contains(&size.height)
            || !(1..=MAX_EXTENT).contains(&metrics.line_height)
            || !(0..=metrics.line_height).contains(&metrics.baseline)
        {
            return Err(NC_E_INVALID_ARG);
        }
        if input.len() > MAX_GLYPHS || fonts.len() == MAX_SHEETS {
            return Err(NC_E_OUT_OF_RANGE);
        }
        let bytes = (size.width * size.height * 4) as usize;
        if fonts.iter().map(|(_, font)| (font.width * font.height * 4) as usize).sum::<usize>() + bytes > MAX_RGBA_BYTES {
            return Err(NC_E_OUT_OF_RANGE);
        }
        let glyphs = input.as_slice();
        let mut previous = None;
        for glyph in glyphs {
            let rect = glyph.rect;
            if char::from_u32(glyph.scalar).is_none()
                || previous.is_some_and(|prev| prev >= glyph.scalar)
                || rect.x < 0
                || rect.y < 0
                || rect.width < 0
                || rect.height < 0
                || rect.x.saturating_add(rect.width) > size.width
                || rect.y.saturating_add(rect.height) > size.height
                || [glyph.advance_x, glyph.offset_x, glyph.offset_y]
                    .into_iter()
                    .any(|v| !(-MAX_EXTENT..=MAX_EXTENT).contains(&v))
            {
                return Err(NC_E_INVALID_ARG);
            }
            previous = Some(glyph.scalar);
        }
        let fallback = glyphs
            .binary_search_by_key(&u32::from('_'), |glyph| glyph.scalar)
            .map_err(|_| NC_E_INVALID_ARG)?;
        Ok(Self {
            texture: texture.try_add_ref()?,
            metrics,
            glyphs: glyphs.into(),
            fallback,
            width: size.width,
            height: size.height,
        })
    }

    /// Layout and paint use precisely the same lookup and fallback.
    pub(super) fn glyph(&self, scalar: char) -> AssetGlyph {
        self.glyphs[self
            .glyphs
            .binary_search_by_key(&u32::from(scalar), |glyph| glyph.scalar)
            .unwrap_or(self.fallback)]
    }

    /// Computes the exact normalized source range for a validated glyph rectangle.
    pub(super) fn region(&self, glyph: AssetGlyph) -> TextureRegion {
        let r = glyph.rect;
        TextureRegion {
            u0: r.x as f32 / self.width as f32,
            v0: r.y as f32 / self.height as f32,
            u1: (r.x + r.width) as f32 / self.width as f32,
            v1: (r.y + r.height) as f32 / self.height as f32,
        }
    }
}

/// Checks the ID in the owning document's current font namespace.
pub(in super::super) fn validate(fonts: &FontTable, font: TextFont) -> Result<(), NcStatus> {
    match font {
        TextFont::Theme(role) => crate::support::boundary::local_font_role(role).map(|_| ()),
        TextFont::Custom(key) if sheet(fonts, key).is_some() => Ok(()),
        TextFont::Custom(_) => Err(NC_E_INVALID_ARG),
    }
}

/// Immutable observation of the same sheet used by the captured document.
#[neocogi_com_sdk::com_object(interfaces(neocogi_ui::abi::nodes::IRichTextFont))]
struct FontView(Rc<FontSheet>);

impl IRichTextFont for FontView {
    fn texture(&self) -> Result<ComPtr<ITextureAbi>, NcStatus> {
        self.0.texture.as_com_ref().try_add_ref()
    }
    fn metrics(&self) -> Result<TextFontMetrics, NcStatus> {
        Ok(self.0.metrics)
    }
    fn glyph_count(&self) -> Result<u32, NcStatus> {
        Ok(self.0.glyphs.len() as u32)
    }
    fn glyphs(&self, mut output: NcOutputWriter<'_, AssetGlyph>) -> Result<(), NcStatus> {
        if output.offset() != 0 || output.capacity() != self.0.glyphs.len() {
            return Err(NC_E_INVALID_ARG);
        }
        for &glyph in &self.0.glyphs {
            output.push(glyph)?;
        }
        Ok(())
    }
}

/// Creates a readable view without taking an editor or renderer lease.
pub(super) fn observe(fonts: &FontTable, key: u64) -> Result<ComPtr<IRichTextFontAbi>, NcStatus> {
    let index = fonts.binary_search_by_key(&key, |(key, _)| *key).map_err(|_| NC_E_NOT_FOUND)?;
    Ok(FontView::from_value(FontView(fonts[index].1.clone()))
        .query()
        .expect("FontView declares IRichTextFont"))
}
