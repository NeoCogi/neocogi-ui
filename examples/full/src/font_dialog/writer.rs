//! Glyph sheet preparation for the Writer font command.

use fontdue::{Font, FontSettings, Metrics};
use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcStatus};
use neocogi_demo_host::Host;
use neocogi_platform_contracts::render::{abi::ITextureFactoryAbi, source::initial_bytes};
use neocogi_ui_contracts::{ITextureAbi, Rect, RichTextAreaWidget, Size, TextFontMetrics, gfx::abi::AssetGlyph};

use super::FontChoice;

const MAX_SIDE: i32 = 2048;

/// One CPU sheet and the exact metrics used by the editor after upload.
pub(super) struct Sheet {
    size: Size,
    pixels: Vec<u8>,
    metrics: TextFontMetrics,
    glyphs: Vec<AssetGlyph>,
}

/// Metrics and a planned destination for one scalar, before any glyph is rasterized.
struct Glyph {
    scalar: char,
    index: u16,
    metrics: Metrics,
    rect: Rect,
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

/// Builds a bounded sheet for the selected collection index and point size.
/// Use the same Latin glyph repertoire for the face's whole lifetime, including future typing.
pub(super) fn rasterize(choice: &FontChoice) -> Option<Sheet> {
    let (bytes, collection_index) = choice.face.source.read().ok()?;
    let font = Font::from_bytes(
        bytes.as_ref(),
        FontSettings {
            collection_index,
            load_substitutions: false,
            ..Default::default()
        },
    )
    .ok()?;
    let pixels = f32::from(choice.points) * 96. / 72.;
    let line = font.horizontal_line_metrics(pixels)?;
    let metrics = TextFontMetrics {
        line_height: (line.new_line_size.round() as i32).clamp(1, MAX_SIDE),
        baseline: line.ascent.round() as i32,
    };
    if !(0..=metrics.line_height).contains(&metrics.baseline) {
        return None;
    }
    let scalars = (' '..='~').chain('\u{00a0}'..='\u{00ff}');
    let mut planned = scalars
        .filter_map(|scalar| {
            let index = font.lookup_glyph_index(scalar);
            if index == 0 && scalar != '_' {
                return None;
            }
            let metrics = font.metrics_indexed(index, pixels);
            let width = i32::try_from(metrics.width).ok()?;
            let height = i32::try_from(metrics.height).ok()?;
            Some(Glyph {
                scalar,
                index,
                metrics,
                rect: Rect { x: 0, y: 0, width, height },
            })
        })
        .collect::<Vec<_>>();
    planned.sort_by_key(|glyph| std::cmp::Reverse(glyph.rect.height));
    let size = [128, 256, 512, 1024, MAX_SIDE].into_iter().find_map(|width| pack(&mut planned, width))?;
    let mut rgba = vec![0; (size.width * size.height * 4) as usize];
    let mut glyphs = Vec::with_capacity(planned.len());
    for glyph in planned {
        let rect = glyph.rect;
        if rect.width > 0 && rect.height > 0 {
            let (drawn, mask) = font.rasterize_indexed(glyph.index, pixels);
            if drawn != glyph.metrics || mask.len() != (rect.width * rect.height) as usize {
                return None;
            }
            for (y, row) in mask.chunks_exact(rect.width as usize).enumerate() {
                let begin = ((rect.y as usize + y) * size.width as usize + rect.x as usize) * 4;
                for (target, &alpha) in rgba[begin..].chunks_exact_mut(4).zip(row) {
                    target.copy_from_slice(&[255, 255, 255, alpha]);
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
    Some(Sheet { size, pixels: rgba, metrics, glyphs })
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
        if w > width || h > MAX_SIDE {
            return None;
        }
        if x + w > width {
            y += shelf;
            x = 0;
            shelf = 0;
        }
        if y + h > MAX_SIDE {
            return None;
        }
        glyph.rect.x = x + 1;
        glyph.rect.y = y + 1;
        x += w;
        shelf = shelf.max(h);
    }
    Some(Size { width, height: (y + shelf).max(1) })
}
