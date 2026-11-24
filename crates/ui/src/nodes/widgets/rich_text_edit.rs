//! UTF-8 document, inline formatting, and reversible edits for the rich text editor.

use std::{collections::VecDeque, ops::Range, rc::Rc};

use neocogi_com_sdk::{NC_E_INVALID_ARG, NC_E_OUT_OF_RANGE, NcStatus};
use neocogi_ui::FontRole;
use neocogi_ui::abi::nodes::{ParagraphAlignment, TextBackground, TextFont, TextForeground, TextSelection, TextStyle, TextStyleChange, TextStyleSpan};
use super::rich_text_area::fonts::{self, FontTable};

/// Maximum stored UTF-8 bytes, independent of the history budget.
const MAX_TEXT_BYTES: usize = 256 * 1024;
/// Maximum number of input or retained canonical style spans.
const MAX_SPANS: usize = 4_096;
/// Maximum number of entries on both sides of the history cursor.
const MAX_HISTORY_ENTRIES: usize = 64;
/// Maximum total fragment payload. Fixed entry headers are bounded by count.
const MAX_HISTORY_BYTES: usize = 1024 * 1024;

/// A clone captures the buffers independently. Edits make only changed buffers writable.
#[derive(Clone)]
pub(super) struct Document {
    /// Append-only sheet slots shared with captured document versions and history.
    pub(super) fonts: FontTable,
    /// LF-normalized source. All offsets are UTF-8 byte positions.
    pub(super) text: Rc<String>,
    /// Canonical inline styles, covering all bytes including LF.
    pub(super) spans: Rc<Vec<TextStyleSpan>>,
    /// One value per LF-delimited paragraph, including a final empty paragraph.
    pub(super) alignments: Rc<Vec<ParagraphAlignment>>,
}

impl Document {
    /// Validates complete coverage and coalesces adjacent identical styles.
    #[cfg(test)]
    pub(super) fn read(text: &[u8], spans: &[TextStyleSpan], alignments: &[ParagraphAlignment]) -> Result<Self, NcStatus> {
        Self::read_with_fonts(text, spans, alignments, FontTable::default())
    }

    pub(super) fn read_with_fonts(text: &[u8], spans: &[TextStyleSpan], alignments: &[ParagraphAlignment], fonts: FontTable) -> Result<Self, NcStatus> {
        if text.len() > MAX_TEXT_BYTES || spans.len() > MAX_SPANS {
            return Err(NC_E_OUT_OF_RANGE);
        }
        let text = std::str::from_utf8(text).map_err(|_| NC_E_INVALID_ARG)?;
        if text.contains('\r') {
            return Err(NC_E_INVALID_ARG);
        }
        let paragraph_count = count_lf(text.as_bytes()) + 1;
        if !alignments.is_empty() && (alignments.len() != paragraph_count || alignments.iter().any(|alignment| !alignment.is_known())) {
            return Err(NC_E_INVALID_ARG);
        }
        let mut normalized = Vec::with_capacity(spans.len());
        let mut start = 0;
        for &span in spans {
            fonts::validate(&fonts, span.style.font)?;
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
        Ok(Self {
            fonts,
            text: Rc::new(text.to_owned()),
            spans: Rc::new(normalized),
            alignments: Rc::new(if alignments.is_empty() {
                vec![ParagraphAlignment::Left; paragraph_count]
            } else {
                alignments.to_vec()
            }),
        })
    }

    /// Style inherited when replacing selected bytes or typing at a collapsed caret.
    fn inherited_style(&self, range: &Range<usize>) -> TextStyle {
        let byte = if range.is_empty() { range.start.saturating_sub(1) } else { range.start };
        self.spans.get(self.span_after(byte)).map_or(
            TextStyle {
                font: TextFont::Theme(FontRole::Body),
                foreground: TextForeground::Theme,
                background: TextBackground::None,
                underline: false,
            },
            |span| span.style,
        )
    }

    /// Index of the first span extending past this source offset.
    fn span_after(&self, byte: usize) -> usize {
        self.spans.partition_point(|span| span.end_byte <= byte as u64)
    }

    /// Clips styles to a source range and translates them into destination coordinates.
    fn append_styles(&self, output: &mut Vec<TextStyleSpan>, range: Range<usize>, destination: usize) {
        if range.is_empty() {
            return;
        }
        for span in &self.spans[self.span_after(range.start)..] {
            let end = span.end_byte as usize;
            push_span(output, destination + (end.min(range.end) - range.start), span.style);
            if end >= range.end {
                break;
            }
        }
    }

    /// Extracts canonical style spans relative to a replacement or formatting range.
    fn styles(&self, range: Range<usize>) -> Box<[TextStyleSpan]> {
        let mut output = Vec::new();
        self.append_styles(&mut output, range, 0);
        output.into_boxed_slice()
    }

    /// Counts the LF boundaries before a source byte. The byte may be inside a UTF-8 scalar.
    fn paragraph_at(&self, byte: usize) -> usize {
        count_lf(&self.text.as_bytes()[..byte])
    }

    /// Captures the alignment slice when replacement changes paragraph boundaries or inheritance.
    fn replacement_alignments(&self, range: Range<usize>, text: &str) -> Option<ParagraphChange> {
        let removed = count_lf(&self.text.as_bytes()[range.clone()]);
        let inserted = count_lf(text.as_bytes());
        if removed == 0 && inserted == 0 {
            return None;
        }
        let first = self.paragraph_at(range.start);
        self.alignment_change(first, removed + 1, inserted + 1, self.alignments[first])
    }

    /// Builds a paragraph splice only when its resulting values differ.
    fn alignment_change(&self, first: usize, remove: usize, insert: usize, alignment: ParagraphAlignment) -> Option<ParagraphChange> {
        let before = &self.alignments[first..first + remove];
        if remove == insert && before.iter().all(|value| *value == alignment) {
            return None;
        }
        Some(ParagraphChange {
            first,
            before: before.into(),
            after: vec![alignment; insert].into_boxed_slice(),
        })
    }

    /// Validates source and destination limits before copying affected fragments.
    fn replacement(&self, range: Range<usize>, text: &str, style: TextStyle) -> Result<Option<InlineChange>, NcStatus> {
        let selected = self.text.get(range.clone()).ok_or(NC_E_INVALID_ARG)?;
        if text.len() > MAX_TEXT_BYTES - (self.text.len() - selected.len()) {
            return Err(NC_E_OUT_OF_RANGE);
        }
        let before = self.styles(range.clone());
        let after: Box<[_]> = if text.is_empty() {
            Box::new([])
        } else {
            Box::new([TextStyleSpan { end_byte: text.len() as u64, style }])
        };
        if selected == text {
            return Ok((before != after).then_some(InlineChange::Style { range, before, after }));
        }
        Ok(Some(InlineChange::Replace {
            start: range.start,
            before: StyledFragment { text: selected.into(), spans: before },
            after: StyledFragment { text: text.into(), spans: after },
        }))
    }

    /// Captures only the affected style spans, returning no edit when they are equal.
    fn formatting(&self, range: Range<usize>, change: TextStyleChange) -> Option<InlineChange> {
        let before = self.styles(range.clone());
        let mut after = Vec::with_capacity(before.len());
        for span in &before {
            push_span(&mut after, span.end_byte as usize, apply_change(span.style, change));
        }
        (before.as_ref() != after.as_slice()).then(|| InlineChange::Style {
            range,
            before,
            after: after.into_boxed_slice(),
        })
    }

    /// Stages the affected span window and returns the new suffix origin.
    fn prepare_spans(&self, range: Range<usize>, new_spans: &[TextStyleSpan], end: usize) -> Result<SpanSplice, NcStatus> {
        // Include a surviving span on either side so canonical merging ends inside the window.
        let left = self.span_after(range.start).saturating_sub(1);
        let right = (self.span_after(range.end) + 1).min(self.spans.len());
        let window_start = if left == 0 { 0 } else { self.spans[left - 1].end_byte as usize };
        let window_end = if right == 0 { 0 } else { self.spans[right - 1].end_byte as usize };
        let mut inserted = Vec::new();
        self.append_styles(&mut inserted, window_start..range.start, window_start);
        for span in new_spans {
            push_span(&mut inserted, range.start + span.end_byte as usize, span.style);
        }
        self.append_styles(&mut inserted, range.end..window_end, end);
        let replaced = left..right;
        if self.spans.len() - replaced.len() + inserted.len() > MAX_SPANS {
            return Err(NC_E_OUT_OF_RANGE);
        }
        Ok(SpanSplice {
            replaced,
            inserted,
            old_end: range.end,
            new_end: end,
        })
    }

    /// Applies the inline data before the infallible alignment splice at the same revision.
    fn apply(&mut self, edit: &DocumentEdit, direction: HistoryDirection) -> Result<(), NcStatus> {
        if let Some(inline) = &edit.inline {
            self.apply_inline(inline.parts(direction))?;
        }
        if let Some(paragraphs) = &edit.paragraphs {
            paragraphs.apply(Rc::make_mut(&mut self.alignments), direction);
        }
        Ok(())
    }

    /// Checks the resulting style count before mutating and only makes changed storage writable.
    fn apply_inline(&mut self, parts: EditParts<'_>) -> Result<(), NcStatus> {
        let end = parts.range.start + parts.after.last().map_or(0, |span| span.end_byte as usize);
        let spans = if parts.before != parts.after {
            Some(self.prepare_spans(parts.range.clone(), parts.after, end)?)
        } else {
            None
        };
        if let Some(text) = parts.text {
            Rc::make_mut(&mut self.text).replace_range(parts.range, text);
        }
        if let Some(spans) = spans {
            spans.apply(Rc::make_mut(&mut self.spans));
        }
        Ok(())
    }
}

/// A staged local span window, including the byte mapping of any untouched suffix.
struct SpanSplice {
    replaced: Range<usize>,
    inserted: Vec<TextStyleSpan>,
    old_end: usize,
    new_end: usize,
}

impl SpanSplice {
    /// Installs already validated spans and rebases only the suffix outside the window.
    fn apply(self, spans: &mut Vec<TextStyleSpan>) {
        let suffix = self.replaced.start + self.inserted.len();
        spans.splice(self.replaced, self.inserted);
        if self.old_end != self.new_end {
            for span in &mut spans[suffix..] {
                span.end_byte = (self.new_end + (span.end_byte as usize - self.old_end)) as u64;
            }
        }
    }
}

/// UTF-8 LF never appears in a multibyte scalar.
fn count_lf(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&byte| byte == b'\n').count()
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

/// Creates a caret at an already validated boundary.
pub(super) fn collapsed(byte: u64) -> TextSelection {
    TextSelection { anchor_byte: byte, caret_byte: byte }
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
fn apply_change(mut style: TextStyle, change: TextStyleChange) -> TextStyle {
    match change {
        TextStyleChange::SetFont(font) => style.font = TextFont::Theme(font),
        TextStyleChange::SetCustomFont(index) => style.font = TextFont::Custom(index),
        TextStyleChange::SetForeground(foreground) => style.foreground = foreground,
        TextStyleChange::SetUnderline(underline) => style.underline = underline,
        TextStyleChange::SetBackground(background) => style.background = background,
    }
    style
}

/// Relative inline coverage of one UTF-8 replacement fragment.
struct StyledFragment {
    text: Box<str>,
    spans: Box<[TextStyleSpan]>,
}

/// Reversible inline edit. A Style entry owns only the changed range's formatting.
enum InlineChange {
    Replace {
        start: usize,
        before: StyledFragment,
        after: StyledFragment,
    },
    Style {
        range: Range<usize>,
        before: Box<[TextStyleSpan]>,
        after: Box<[TextStyleSpan]>,
    },
}

/// Before and after values for the consecutive paragraphs touched by one edit.
struct ParagraphChange {
    /// Ordinal of the first touched paragraph in both versions.
    first: usize,
    /// Original alignments, including any paragraphs removed by a join.
    before: Box<[ParagraphAlignment]>,
    /// Replacement alignments, including any empty paragraphs created by a split.
    after: Box<[ParagraphAlignment]>,
}

impl ParagraphChange {
    /// Replays admitted values directly in either direction, without recalculating inheritance.
    fn apply(&self, alignments: &mut Vec<ParagraphAlignment>, direction: HistoryDirection) {
        let (before, after) = match direction {
            HistoryDirection::Undo => (&self.after, &self.before),
            HistoryDirection::Redo => (&self.before, &self.after),
        };
        alignments.splice(self.first..self.first + before.len(), after.iter().copied());
    }
}

/// One committed change. Paste can change both inline data and paragraph alignments.
struct DocumentEdit {
    /// Text replacement or formatting over the affected bytes.
    inline: Option<InlineChange>,
    /// Alignment changes over the affected paragraph ordinals.
    paragraphs: Option<ParagraphChange>,
}

impl DocumentEdit {
    /// Charges the exact retained fragment payload of both directions.
    fn payload_bytes(&self) -> usize {
        self.inline.as_ref().map_or(0, InlineChange::payload_bytes)
            + self
                .paragraphs
                .as_ref()
                .map_or(0, |change| size_of_val(&*change.before) + size_of_val(&*change.after))
    }
}

/// Selects the new or prior side of the same already-admitted edit.
#[derive(Clone, Copy)]
pub(super) enum HistoryDirection {
    Undo,
    Redo,
}

/// Borrowed source and destination covering one operation in the chosen direction.
struct EditParts<'a> {
    range: Range<usize>,
    text: Option<&'a str>,
    before: &'a [TextStyleSpan],
    after: &'a [TextStyleSpan],
}

impl InlineChange {
    /// Exposes the prevalidated fragments in application order.
    fn parts(&self, direction: HistoryDirection) -> EditParts<'_> {
        match self {
            Self::Replace { start, before, after } => {
                let (before, after) = match direction {
                    HistoryDirection::Undo => (after, before),
                    HistoryDirection::Redo => (before, after),
                };
                EditParts {
                    range: *start..*start + before.text.len(),
                    text: Some(&after.text),
                    before: &before.spans,
                    after: &after.spans,
                }
            }
            Self::Style { range, before, after } => {
                let (before, after) = match direction {
                    HistoryDirection::Undo => (after, before),
                    HistoryDirection::Redo => (before, after),
                };
                EditParts {
                    range: range.clone(),
                    text: None,
                    before,
                    after,
                }
            }
        }
    }

    /// Both sides are charged once. Moving across the entry has constant cost.
    fn payload_bytes(&self) -> usize {
        match self {
            Self::Replace { before, after, .. } => before.text.len() + after.text.len() + size_of_val(&*before.spans) + size_of_val(&*after.spans),
            Self::Style { before, after, .. } => size_of_val(&**before) + size_of_val(&**after),
        }
    }
}

/// Caret state travels over an edit separately from the edited data.
#[derive(Clone, Copy)]
pub(super) struct CursorState {
    /// Directed selection in the current document.
    pub(super) selection: TextSelection,
    /// Explicit inline formatting for subsequent typing.
    pub(super) typing_style: Option<TextStyle>,
    /// Choose the earlier display row when it shares a boundary with the next.
    pub(super) end_of_wrapped_line: bool,
}

impl CursorState {
    /// Opens a document with its caret at EOF and no inherited editing state.
    fn at_end(document: &Document) -> Self {
        Self {
            selection: collapsed(document.text.len() as u64),
            typing_style: None,
            end_of_wrapped_line: false,
        }
    }
}

/// One edge between two logical document revisions.
struct HistoryEntry {
    change: DocumentEdit,
    before: u64,
    after: u64,
    /// State at the opposite side of the history cursor, swapped on each step.
    other_cursor: CursorState,
}

/// One ordered history. Entries before the cursor are applied, and later entries can be redone.
#[derive(Default)]
struct History {
    entries: VecDeque<HistoryEntry>,
    applied: usize,
}

impl History {
    /// A new edit closes the old redo branch and evicts the oldest entries under either cap.
    fn record(&mut self, entry: HistoryEntry) {
        self.entries.truncate(self.applied);
        let mut bytes = entry.change.payload_bytes() + self.entries.iter().map(|entry| entry.change.payload_bytes()).sum::<usize>();
        self.entries.push_back(entry);
        while bytes > MAX_HISTORY_BYTES || self.entries.len() > MAX_HISTORY_ENTRIES {
            bytes -= self.entries.pop_front().expect("history exceeds budget").change.payload_bytes();
        }
        self.applied = self.entries.len();
    }
}

/// Viewport-independent editor state. The widget manages input routing and geometry invalidation.
pub(super) struct Editor {
    pub(super) document: Document,
    pub(super) cursor: CursorState,
    /// Restored by history and compared at the routed update boundary.
    revision: u64,
    /// Never moves back during Undo or reset, so a fresh branch gets distinct revisions.
    latest: u64,
    history: History,
}

/// Direct style commands can change typing style without changing the document.
pub(super) enum StyleOutcome {
    Unchanged,
    Typing,
    Document,
}

impl Editor {
    /// Starts one document and a fresh local edit timeline.
    pub(super) fn new(document: Document) -> Self {
        Self {
            cursor: CursorState::at_end(&document),
            document,
            revision: 0,
            latest: 0,
            history: History::default(),
        }
    }

    /// Cheap identity for the final-document event rule, independent of snapshot sharing.
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    /// Validated replacement starts an independent history and drops the old timeline.
    pub(super) fn reset(&mut self, document: Document) -> Result<(), NcStatus> {
        let next = self.latest.checked_add(1).ok_or(NC_E_OUT_OF_RANGE)?;
        self.cursor = CursorState::at_end(&document);
        self.document = document;
        self.history = History::default();
        self.latest = next;
        self.revision = next;
        Ok(())
    }

    /// Replaces a validated range with LF-normalized input using the current typing style.
    pub(super) fn replace(&mut self, range: Range<usize>, text: &str) -> Result<bool, NcStatus> {
        let style = self.cursor.typing_style.unwrap_or_else(|| self.document.inherited_style(&range));
        let inline = self.document.replacement(range.clone(), text, style)?;
        let end = range.start + text.len();
        let paragraphs = self.document.replacement_alignments(range, text);
        if inline.is_none() && paragraphs.is_none() {
            return Ok(false);
        }
        self.commit(
            DocumentEdit { inline, paragraphs },
            CursorState {
                selection: collapsed(end as u64),
                end_of_wrapped_line: false,
                ..self.cursor
            },
        )?;
        Ok(true)
    }

    /// Updates just the typing preference at a caret, or records formatting for selected bytes.
    pub(super) fn format(&mut self, change: TextStyleChange) -> Result<StyleOutcome, NcStatus> {
        match change {
            TextStyleChange::SetFont(role) => fonts::validate(&self.document.fonts, TextFont::Theme(role))?,
            TextStyleChange::SetCustomFont(index) => fonts::validate(&self.document.fonts, TextFont::Custom(index))?,
            _ => {}
        }
        let range = selected(self.cursor.selection);
        if range.is_empty() {
            let current = self.cursor.typing_style.unwrap_or_else(|| self.document.inherited_style(&range));
            let next = apply_change(current, change);
            // Explicitly choosing the inherited font also pins it at this caret, even if the
            // character from which it was inherited is subsequently deleted.
            let pins_font = matches!(change, TextStyleChange::SetFont(_) | TextStyleChange::SetCustomFont(_));
            if next == current && (self.cursor.typing_style.is_some() || !pins_font) {
                return Ok(StyleOutcome::Unchanged);
            }
            self.cursor.typing_style = Some(next);
            return Ok(StyleOutcome::Typing);
        }
        let Some(change) = self.document.formatting(range, change) else {
            return Ok(StyleOutcome::Unchanged);
        };
        self.commit(
            DocumentEdit { inline: Some(change), paragraphs: None },
            CursorState { typing_style: None, ..self.cursor },
        )?;
        Ok(StyleOutcome::Document)
    }

    /// Formats all paragraphs touched by the directed selection as a single history entry.
    pub(super) fn align(&mut self, alignment: ParagraphAlignment) -> Result<bool, NcStatus> {
        if !alignment.is_known() {
            return Err(NC_E_INVALID_ARG);
        }
        let range = selected(self.cursor.selection);
        let first = self.document.paragraph_at(range.start);
        let last = self.document.paragraph_at(if range.is_empty() { range.start } else { range.end - 1 });
        let count = last - first + 1;
        let Some(change) = self.document.alignment_change(first, count, count, alignment) else {
            return Ok(false);
        };
        self.commit(DocumentEdit { inline: None, paragraphs: Some(change) }, self.cursor)?;
        Ok(true)
    }

    /// Validates and installs one edit before publishing its new history edge.
    fn commit(&mut self, change: DocumentEdit, cursor: CursorState) -> Result<(), NcStatus> {
        let next = self.latest.checked_add(1).ok_or(NC_E_OUT_OF_RANGE)?;
        self.document.apply(&change, HistoryDirection::Redo)?;
        self.history.record(HistoryEntry {
            change,
            before: self.revision,
            after: next,
            other_cursor: std::mem::replace(&mut self.cursor, cursor),
        });
        self.latest = next;
        self.revision = next;
        Ok(())
    }

    /// Applies a stored fragment without inserting another history entry.
    pub(super) fn restore(&mut self, direction: HistoryDirection) -> Result<bool, NcStatus> {
        let index = match direction {
            HistoryDirection::Undo => {
                let Some(index) = self.history.applied.checked_sub(1) else { return Ok(false) };
                index
            }
            HistoryDirection::Redo => self.history.applied,
        };
        let Some(entry) = self.history.entries.get_mut(index) else { return Ok(false) };
        let (source, target, applied) = match direction {
            HistoryDirection::Undo => (entry.after, entry.before, index),
            HistoryDirection::Redo => (entry.before, entry.after, index + 1),
        };
        debug_assert_eq!(self.revision, source);
        self.document.apply(&entry.change, direction)?;
        std::mem::swap(&mut self.cursor, &mut entry.other_cursor);
        self.revision = target;
        self.history.applied = applied;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
