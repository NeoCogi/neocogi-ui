//! Owned UTF-8 and its ordered inline formatting.

use std::{collections::VecDeque, ops::Range, rc::Rc};

use neocogi_com_sdk::{NC_E_INVALID_ARG, NC_E_OUT_OF_RANGE, NcCopyFromBufferOffset, NcStatus};
use neocogi_ui::FontRole;
use neocogi_ui::abi::nodes::{TextForeground, TextSelection, TextStyle, TextStyleChange, TextStyleSpan};

/// Maximum stored UTF-8 bytes in one editor.
const MAX_TEXT_BYTES: usize = 256 * 1024;
/// Maximum number of admitted style boundaries.
const MAX_SPANS: usize = 4_096;
/// Maximum saved states across undo and redo.
const MAX_HISTORY_STATES: usize = 64;
/// Total charge for saved text and style spans, exclusive of independent snapshots.
const MAX_HISTORY_BYTES: usize = 1024 * 1024;

/// One immutable version with complete scalar-aligned style coverage.
#[derive(PartialEq)]
pub(super) struct Document {
    /// UTF-8 with LF line endings.
    pub text: String,
    /// Contiguous in source order. Adjacent entries always differ in style.
    pub spans: Vec<TextStyleSpan>,
}

impl Document {
    /// Copies and normalizes span boundaries after checking the complete input.
    pub fn read(text: NcCopyFromBufferOffset<'_, u8>, spans: NcCopyFromBufferOffset<'_, TextStyleSpan>) -> Result<Self, NcStatus> {
        if text.offset() != 0 || spans.offset() != 0 {
            return Err(NC_E_INVALID_ARG);
        }
        if text.as_slice().len() > MAX_TEXT_BYTES || spans.as_slice().len() > MAX_SPANS {
            return Err(NC_E_OUT_OF_RANGE);
        }
        let text = std::str::from_utf8(text.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
        if text.contains('\r') {
            return Err(NC_E_INVALID_ARG);
        }
        let mut normalized = Vec::with_capacity(spans.as_slice().len());
        let mut start = 0;
        for &span in spans.as_slice() {
            crate::nodes::widget_object::local_font_role(span.style.font)?;
            let end = byte_offset(text, span.end_byte)?;
            if end <= start {
                return Err(NC_E_INVALID_ARG);
            }
            push_span(&mut normalized, end, span.style);
            start = end;
        }
        if start != text.len() {
            return Err(NC_E_INVALID_ARG);
        }
        Ok(Self { text: text.to_owned(), spans: normalized })
    }

    /// Style to inherit when replacing bytes or typing at a boundary.
    pub fn inherited_style(&self, range: &Range<usize>) -> TextStyle {
        let byte = if range.is_empty() { range.start.saturating_sub(1) } else { range.start };
        self.spans.get(self.spans.partition_point(|span| span.end_byte <= byte as u64)).map_or(
            TextStyle {
                font: FontRole::Body,
                foreground: TextForeground::Theme,
                underline: false,
            },
            |span| span.style,
        )
    }

    /// Makes one candidate replacement from the old prefix, insertion, and old suffix.
    pub fn replace(&self, range: Range<usize>, text: &str, style: TextStyle) -> Result<Self, NcStatus> {
        let prefix_end = range.start + text.len();
        let new_len = prefix_end + self.text.len() - range.end;
        if new_len > MAX_TEXT_BYTES {
            return Err(NC_E_OUT_OF_RANGE);
        }
        let mut spans = Vec::with_capacity(self.spans.len());
        self.append_styles(&mut spans, 0..range.start, 0, None);
        if !text.is_empty() {
            push_span(&mut spans, prefix_end, style);
        }
        self.append_styles(&mut spans, range.end..self.text.len(), prefix_end, None);
        check_span_budget(&spans)?;
        let mut new_text = String::with_capacity(new_len);
        new_text.push_str(&self.text[..range.start]);
        new_text.push_str(text);
        new_text.push_str(&self.text[range.end..]);
        Ok(Self { text: new_text, spans })
    }

    /// Makes one candidate formatting transaction preserving all unselected attributes.
    pub fn format(&self, range: Range<usize>, change: TextStyleChange) -> Result<Self, NcStatus> {
        let mut spans = Vec::with_capacity(self.spans.len());
        self.append_styles(&mut spans, 0..range.start, 0, None);
        self.append_styles(&mut spans, range.clone(), range.start, Some(change));
        self.append_styles(&mut spans, range.end..self.text.len(), range.end, None);
        check_span_budget(&spans)?;
        Ok(Self { text: self.text.clone(), spans })
    }

    /// Projects an interval of source spans onto a destination byte offset.
    fn append_styles(&self, spans: &mut Vec<TextStyleSpan>, range: Range<usize>, dest: usize, change: Option<TextStyleChange>) {
        if range.is_empty() {
            return;
        }
        let first = self.spans.partition_point(|span| span.end_byte <= range.start as u64);
        for span in &self.spans[first..] {
            let end = span.end_byte as usize;
            let style = change.map_or(span.style, |change| apply_change(span.style, change));
            push_span(spans, dest + (end.min(range.end) - range.start), style);
            if end >= range.end {
                break;
            }
        }
    }

    /// Bytes charged to history while this version is retained.
    fn history_bytes(&self) -> usize {
        self.text.capacity() + self.spans.capacity() * size_of::<TextStyleSpan>()
    }
}

/// Checks a caller-supplied scalar boundary without clamping it.
pub(super) fn byte_offset(text: &str, byte: u64) -> Result<usize, NcStatus> {
    let offset = usize::try_from(byte).map_err(|_| NC_E_INVALID_ARG)?;
    if !text.is_char_boundary(offset) {
        return Err(NC_E_INVALID_ARG);
    }
    Ok(offset)
}

/// A selection range for slicing, independent of drag direction.
pub(super) fn selected(selection: TextSelection) -> Range<usize> {
    let anchor = selection.anchor_byte as usize;
    let caret = selection.caret_byte as usize;
    anchor.min(caret)..anchor.max(caret)
}

/// Checks the normalized span count before installing a candidate.
fn check_span_budget(spans: &[TextStyleSpan]) -> Result<(), NcStatus> {
    if spans.len() > MAX_SPANS { Err(NC_E_OUT_OF_RANGE) } else { Ok(()) }
}

/// Appends one nonempty interval or extends its equal predecessor.
fn push_span(spans: &mut Vec<TextStyleSpan>, end: usize, style: TextStyle) {
    let end_byte = end as u64;
    if let Some(last) = spans.last_mut().filter(|last| last.style == style) {
        last.end_byte = end_byte;
    } else {
        spans.push(TextStyleSpan { end_byte, style });
    }
}

/// Applies one formatting attribute without overwriting the rest.
pub(super) fn apply_change(mut style: TextStyle, change: TextStyleChange) -> TextStyle {
    match change {
        TextStyleChange::SetFont(font) => style.font = font,
        TextStyleChange::SetForeground(foreground) => style.foreground = foreground,
        TextStyleChange::SetUnderline(underline) => style.underline = underline,
    }
    style
}

/// Undo and redo restore exactly the version and typing preferences they replaced.
#[derive(Clone)]
pub(super) struct EditState {
    /// Shared with read-only snapshots and change events.
    pub document: Rc<Document>,
    /// Directed selection at the point this state was saved.
    pub selection: TextSelection,
    /// Explicit typing override, if formatting was applied at a collapsed caret.
    pub typing_style: Option<TextStyle>,
    /// Selects the earlier display line when two lines share this byte offset.
    pub end_of_wrapped_line: bool,
}

/// A bounded, bidirectional history of document changes.
#[derive(Default)]
pub(super) struct History {
    /// Oldest to newest past state.
    undo: VecDeque<EditState>,
    /// Furthest to nearest future state.
    redo: VecDeque<EditState>,
}

impl History {
    /// Records a new branch in history and discards stale redo states.
    pub fn record(&mut self, previous: EditState) {
        self.redo.clear();
        self.undo.push_back(previous);
        self.trim();
    }

    /// Swaps the current state with the nearest state in the requested direction.
    pub fn restore(&mut self, current: &mut EditState, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some(next) = from.pop_back() else { return false };
        to.push_back(std::mem::replace(current, next));
        self.trim();
        true
    }

    /// Drops old undo states first, then the furthest redo states.
    fn trim(&mut self) {
        let mut bytes: usize = self.undo.iter().chain(&self.redo).map(|state| state.document.history_bytes()).sum();
        while bytes > MAX_HISTORY_BYTES || self.undo.len() + self.redo.len() > MAX_HISTORY_STATES {
            let evicted = self.undo.pop_front().or_else(|| self.redo.pop_front()).expect("budget exceeded");
            bytes -= evicted.document.history_bytes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Splits on scalar boundaries and merges styles while preserving unrelated attributes.
    #[test]
    fn styled_splice_and_format() {
        let body = TextStyle {
            font: FontRole::Body,
            foreground: TextForeground::Theme,
            underline: false,
        };
        let title = TextStyle { font: FontRole::Title, ..body };
        let spans = [
            TextStyleSpan { end_byte: 2, style: body },
            TextStyleSpan { end_byte: 4, style: title },
            TextStyleSpan { end_byte: 7, style: body },
        ];
        let document = Document::read(NcCopyFromBufferOffset::new(0, "abé\ncd".as_bytes()), NcCopyFromBufferOffset::new(0, &spans)).unwrap();
        assert!(byte_offset(&document.text, 3).is_err());
        let replaced = document.replace(2..4, "Q", title).unwrap();
        assert_eq!(replaced.text, "abQ\ncd");
        let formatted = replaced.format(1..3, TextStyleChange::SetUnderline(true)).unwrap();
        assert_eq!(formatted.spans.iter().map(|span| span.end_byte).collect::<Vec<_>>(), [1, 2, 3, 6]);
        assert_eq!(formatted.spans[2].style.font, FontRole::Title);
        assert!(formatted.spans[2].style.underline);
        let merged = formatted.format(1..3, TextStyleChange::SetUnderline(false)).unwrap();
        assert!(merged == replaced);
        assert_eq!(document.spans[1].end_byte, 4);
    }
}
