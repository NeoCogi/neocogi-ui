//! Wrapped lines and positioned baked text derived from one document version.

use std::ops::Range;

use crate::nodes::{AtlasHandle, Dimensioni, FontId, FontRole, Recti, Skin};
use crate::support::TextWrap;
use crate::support::atlas::TextRun;
use neocogi_ui::gfx::abi::AssetGlyph;
use neocogi_ui::abi::nodes::TextStyle;

use super::document::Document;

/// Metadata for one scalar used only while building lines.
struct Scalar {
    /// Exclusive byte offset in the source document.
    end: usize,
    /// Source style span index.
    span: usize,
    /// Canonical atlas metrics, including fallback.
    glyph: AssetGlyph,
    /// Ends a wrap token according to the plain editor's ASCII-space rule.
    space: bool,
}

/// A drawable substring with one font and style on a single visual line.
pub(super) struct PositionedText {
    /// UTF-8 source bytes, excluding LF.
    pub bytes: Range<usize>,
    /// Baked font in the current atlas.
    pub font: FontId,
    /// Horizontal origin before scrolling, keeping signed advances.
    pub x: i64,
    /// Source font's baseline offset, subtracted when aligning it to the line.
    pub font_baseline: i32,
    /// Foreground and underline for this substring.
    pub style: TextStyle,
}

/// A hit-test position at a Unicode scalar boundary.
#[derive(Clone, Copy)]
pub(super) struct CaretStop {
    /// Byte offset in the LF-normalized source.
    pub byte: usize,
    /// Prefix right extent in document pixels.
    pub x: i32,
}

/// One visual row, including empty logical lines.
pub(super) struct Line {
    /// Source bytes covered by the row, excluding newline.
    pub bytes: Range<usize>,
    /// Space advance used for an explicitly selected LF, or zero at a soft break.
    pub newline_width: i32,
    /// Top in unscrolled document pixels.
    pub top: i32,
    /// Baseline in unscrolled document pixels.
    pub baseline: i64,
    /// Height including nominal font metrics and ink overhang.
    pub height: i32,
    /// Indices into Layout::stops, sorted by byte and nondecreasing x.
    pub stops: Range<usize>,
    /// Indices into Layout::text, in paint order.
    pub text: Range<usize>,
}

/// Cached geometry and paint data for one width, wrap policy and atlas selection.
pub(super) struct Layout {
    /// Width constraint in viewport pixels, or None for intrinsic measurement.
    pub width: Option<i32>,
    /// Theme revision resolving the baked fonts and metrics.
    pub skin: crate::support::theme::SkinRevision,
    /// Total document dimensions before viewport clipping.
    pub size: Dimensioni,
    /// All visual rows from top to bottom.
    pub lines: Vec<Line>,
    /// All caret stops grouped by row.
    pub stops: Vec<CaretStop>,
    /// Styled paint spans grouped by row.
    pub text: Vec<PositionedText>,
}

impl Layout {
    /// Build wrapped geometry once, then use it for both display and input.
    pub fn new(doc: &Document, skin: &Skin, atlas: &AtlasHandle, wrap: TextWrap, width: Option<i32>) -> Self {
        let mut layout = Self {
            width,
            skin: skin.revision(),
            size: Dimensioni::new(1, 0),
            lines: Vec::new(),
            stops: Vec::new(),
            text: Vec::new(),
        };
        let fonts: Vec<_> = doc
            .spans
            .iter()
            .map(|span| {
                skin.resolve_font_role(
                    atlas,
                    crate::nodes::widget_object::local_font_role(span.style.font).expect("validated font role"),
                )
            })
            .collect();
        let glyphs: Vec<_> = fonts.iter().map(|font| atlas.text_glyphs(*font)).collect();
        let body = skin.resolve_font_role(atlas, FontRole::Body);
        let mut scalars = Vec::new();
        let mut byte = 0;
        let mut style = 0;
        for paragraph in doc.text.split('\n') {
            scalars.clear();
            for (offset, scalar) in paragraph.char_indices() {
                while doc.spans[style].end_byte <= (byte + offset) as u64 {
                    style += 1;
                }
                scalars.push(Scalar {
                    end: byte + offset + scalar.len_utf8(),
                    span: style,
                    glyph: glyphs[style](scalar),
                    space: scalar == ' ',
                });
            }
            layout.wrap_paragraph(byte, &scalars, doc, &fonts, body, atlas, wrap);
            byte += paragraph.len() + 1;
        }
        layout
    }

    /// Measure whole tokens before falling back to scalar boundaries for oversized tokens.
    fn wrap_paragraph(
        &mut self,
        mut start_byte: usize,
        paragraph: &[Scalar],
        doc: &Document,
        fonts: &[FontId],
        body: FontId,
        atlas: &AtlasHandle,
        wrap: TextWrap,
    ) {
        let Some(limit) = self.width.filter(|_| wrap != TextWrap::None) else {
            self.push_line(start_byte, paragraph, doc, fonts, body, atlas);
            return;
        };
        let limit = limit.max(1);
        let mut start = 0;
        let mut end = 0;
        let mut measured = TextRun::default();
        for word in paragraph.split_inclusive(|scalar| scalar.space) {
            let mut candidate = measure(measured, word);
            if start < end && !candidate.fits(limit) {
                self.push_line(start_byte, &paragraph[start..end], doc, fonts, body, atlas);
                start_byte = paragraph[end - 1].end;
                start = end;
                measured = TextRun::default();
                candidate = measure(measured, word);
            }
            if wrap == TextWrap::WordOrCharacter && !candidate.fits(limit) {
                for scalar in word {
                    let mut candidate = measured;
                    candidate.push(&scalar.glyph);
                    if start < end && !candidate.fits(limit) {
                        self.push_line(start_byte, &paragraph[start..end], doc, fonts, body, atlas);
                        start_byte = paragraph[end - 1].end;
                        start = end;
                        candidate = TextRun::default();
                        candidate.push(&scalar.glyph);
                    }
                    measured = candidate;
                    end += 1;
                }
            } else {
                measured = candidate;
                end += word.len();
            }
        }
        self.push_line(start_byte, &paragraph[start..], doc, fonts, body, atlas);
    }

    /// Place compatible fonts on a shared baseline and keep each scalar's prefix width.
    fn push_line(&mut self, start: usize, scalars: &[Scalar], doc: &Document, fonts: &[FontId], body: FontId, atlas: &AtlasHandle) {
        let first_stop = self.stops.len();
        let first_text = self.text.len();
        let mut metrics = TextRun::default();
        let mut byte = start;
        let mut above = 0_i64;
        let mut below = 0_i64;
        self.stops.push(CaretStop { byte, x: 0 });
        for span in scalars.chunk_by(|a, b| a.span == b.span) {
            let style = span[0].span;
            let font = fonts[style];
            let baseline = atlas.get_font_baseline(font);
            above = above.max(i64::from(baseline));
            below = below.max(atlas.get_font_height(font) as i64 - i64::from(baseline));
            let end = span[span.len() - 1].end;
            self.text.push(PositionedText {
                bytes: byte..end,
                font,
                x: metrics.pen_x(),
                font_baseline: baseline,
                style: doc.spans[style].style,
            });
            for scalar in span {
                let glyph = &scalar.glyph;
                if glyph.rect.width > 0 && glyph.rect.height > 0 {
                    above = above.max(i64::from(glyph.offset_y) + i64::from(glyph.rect.height));
                    below = below.max(-i64::from(glyph.offset_y));
                }
                metrics.push(glyph);
                self.stops.push(CaretStop { byte: scalar.end, x: metrics.width() });
            }
            byte = end;
        }
        if scalars.is_empty() {
            let baseline = i64::from(atlas.get_font_baseline(body));
            above = above.max(baseline);
            below = below.max(atlas.get_font_height(body) as i64 - baseline);
        }
        let top = self.size.height;
        let height = i32::try_from((above + below).max(1)).unwrap_or(i32::MAX);
        let newline_width = if doc.text.as_bytes().get(byte) == Some(&b'\n') {
            let span = doc.spans.partition_point(|span| span.end_byte <= byte as u64);
            atlas.get_text_size(fonts[span], " ").width.max(1)
        } else {
            0
        };
        self.lines.push(Line {
            bytes: start..byte,
            newline_width,
            top,
            baseline: i64::from(top) + above,
            height,
            stops: first_stop..self.stops.len(),
            text: first_text..self.text.len(),
        });
        self.size.width = self.size.width.max(metrics.width());
        self.size.height = top.saturating_add(height);
    }

    /// Find the row at a byte offset, choosing its earlier side at a wrap boundary.
    pub fn line_for_byte(&self, byte: usize, earlier: bool) -> usize {
        let later = self.lines.partition_point(|line| line.bytes.start <= byte).saturating_sub(1);
        if earlier && later > 0 && self.lines[later - 1].bytes.end == byte {
            later - 1
        } else {
            later
        }
    }

    /// Find the row covering y and clamp clicks beyond the document to an endpoint.
    pub fn line_at_y(&self, y: i32) -> usize {
        self.lines.partition_point(|line| line.top <= y).saturating_sub(1)
    }

    /// Return the nearest scalar boundary on a row, breaking ties toward the following one.
    pub fn byte_at_x(&self, row: usize, x: i32) -> usize {
        let stops = &self.stops[self.lines[row].stops.clone()];
        if x <= 0 {
            return stops[0].byte;
        }
        let next = stops.partition_point(|stop| stop.x <= x);
        let Some(right) = stops.get(next) else { return stops[stops.len() - 1].byte };
        let left = stops[next - 1];
        let midpoint = (i64::from(left.x) + i64::from(right.x)) / 2;
        if i64::from(x) < midpoint { left.byte } else { right.byte }
    }

    /// Return the x coordinate of a previously validated byte offset on this row.
    pub fn x_for_byte(&self, row: usize, byte: usize) -> i32 {
        let stops = &self.stops[self.lines[row].stops.clone()];
        let index = stops.partition_point(|stop| stop.byte < byte).min(stops.len() - 1);
        stops[index].x
    }

    /// Return the document-local caret rectangle after selecting the correct wrap side.
    pub fn caret(&self, byte: usize, earlier: bool) -> Recti {
        let row = self.line_for_byte(byte, earlier);
        let line = &self.lines[row];
        Recti::new(self.x_for_byte(row, byte), line.top, 1, line.height)
    }
}

/// Trial a token while preserving real signed advances separately from ink extent.
fn measure(mut metrics: TextRun, scalars: &[Scalar]) -> TextRun {
    for scalar in scalars {
        metrics.push(&scalar.glyph);
    }
    metrics
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use neocogi_ui::{TextForeground, TextStyleSpan};

    /// Keeps mixed sizes on one baseline and the same source geometry at odd midpoints.
    #[test]
    fn rich_layout_preserves_mixed_baselines_and_exact_caret_stops() {
        let mut data = crate::support::test_support::test_asset_data_with_font_sizes(&[("body", 10), ("heading", 20)]);
        data.tables.glyphs.to_mut()[1].advance_x = 5;
        let atlas = AtlasHandle::from_validated_data(data, None).unwrap();
        let bundle = crate::support::SkinBundle::from_atlas(atlas);
        let body = TextStyle {
            font: neocogi_ui::FontRole::Body,
            foreground: TextForeground::Theme,
            underline: false,
        };
        let doc = Document {
            text: "ab\n".into(),
            spans: vec![
                TextStyleSpan { end_byte: 1, style: body },
                TextStyleSpan {
                    end_byte: 3,
                    style: TextStyle {
                        font: neocogi_ui::FontRole::Heading,
                        ..body
                    },
                },
            ],
        };
        let layout = Layout::new(&doc, bundle.skin(), bundle.atlas(), TextWrap::WordOrCharacter, Some(40));
        assert_eq!(layout.lines.len(), 2);
        assert_eq!(layout.lines[0].baseline, 16);
        assert_eq!(layout.lines[0].height, 20);
        assert_eq!(layout.lines[0].newline_width, 8);
        assert_eq!(layout.lines[1].height, 10);
        assert_eq!(layout.text[0].font_baseline, 8);
        assert_eq!(layout.text[1].font_baseline, 16);
        assert_eq!(layout.text[1].x, 5);
        assert_eq!(layout.byte_at_x(0, 1), 0);
        assert_eq!(layout.byte_at_x(0, 2), 1);
        assert_eq!(layout.caret(2, false).x, 13);

        let layout = Layout::new(&doc, bundle.skin(), bundle.atlas(), TextWrap::WordOrCharacter, Some(5));
        assert_eq!(layout.lines[0].bytes, 0..1);
        assert_eq!(layout.lines[1].bytes, 1..2);
        assert_eq!(layout.line_for_byte(1, true), 0);
        assert_eq!(layout.line_for_byte(1, false), 1);
    }
}
