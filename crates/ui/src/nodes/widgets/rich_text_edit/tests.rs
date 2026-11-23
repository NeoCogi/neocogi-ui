use super::*;

/// Constructs the default text style for range-oriented editor tests.
fn style(font: FontRole) -> TextStyle {
    TextStyle {
        font,
        foreground: TextForeground::Theme,
        underline: false,
    }
}

/// Builds a canonical single-style document.
fn uniform(text: &str) -> Document {
    let spans = [TextStyleSpan {
        end_byte: text.len() as u64,
        style: style(FontRole::Body),
    }];
    Document::read(text.as_bytes(), &spans[..usize::from(!text.is_empty())]).unwrap()
}

/// A deletion coalesces joined neighbors and restores both sides of the original span boundaries.
#[test]
fn rich_text_splice_round_trips_utf8_and_canonical_spans() {
    let body = style(FontRole::Body);
    let title = style(FontRole::Title);
    let spans = [
        TextStyleSpan { end_byte: 1, style: body },
        TextStyleSpan { end_byte: 3, style: title },
        TextStyleSpan { end_byte: 5, style: body },
        TextStyleSpan { end_byte: 7, style: title },
    ];
    let mut editor = Editor::new(Document::read("aébcΩ".as_bytes(), &spans).unwrap());
    let initial = editor.document.clone();
    let selection = TextSelection { anchor_byte: 3, caret_byte: 1 };
    editor.cursor.selection = selection;
    assert_eq!(byte_offset(&editor.document.text, 2), Err(NC_E_INVALID_ARG));
    assert_eq!(editor.replace(1..3, ""), Ok(true));
    assert_eq!(editor.document.text.as_str(), "abcΩ");
    assert_eq!(
        editor.document.spans.as_slice(),
        [TextStyleSpan { end_byte: 3, style: body }, TextStyleSpan { end_byte: 5, style: title },]
    );
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(true));
    assert_eq!(editor.document.text.as_str(), initial.text.as_str());
    assert_eq!(editor.document.spans.as_slice(), initial.spans.as_slice());
    assert_eq!(editor.cursor.selection, selection);
    assert_eq!(editor.restore(HistoryDirection::Redo), Ok(true));
    assert_eq!(editor.document.text.as_str(), "abcΩ");
}

/// The history cost of an insertion is independent of the live buffer's length.
#[test]
fn rich_text_history_owns_fragments_and_preserves_unshared_buffers() {
    let mut editor = Editor::new(uniform(&"a".repeat(200 * 1024)));
    let len = editor.document.text.len();
    Rc::make_mut(&mut editor.document.text).reserve(8);
    let allocation = editor.document.text.as_ptr();
    assert_eq!(editor.replace(len..len, "Ω"), Ok(true));
    assert_eq!(editor.document.text.as_ptr(), allocation);
    assert_eq!(editor.history.entries[0].change.payload_bytes(), "Ω".len() + size_of::<TextStyleSpan>());
    let changed = editor.revision();
    editor.cursor.selection = collapsed(0);
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(true));
    assert_eq!(editor.revision(), 0);
    assert_eq!(editor.document.text.as_ptr(), allocation);
    assert_eq!(editor.restore(HistoryDirection::Redo), Ok(true));
    assert_eq!(editor.revision(), changed);
    assert_eq!(editor.cursor.selection, collapsed(0));
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(true));
    assert_eq!(editor.replace(len..len, "Ω"), Ok(true));
    assert_ne!(editor.revision(), changed);
    assert_eq!(editor.restore(HistoryDirection::Redo), Ok(false));
}

/// Inline formatting and identical-byte replacement share retained source text.
#[test]
fn rich_text_style_edits_leave_captured_text_shared() {
    let mut editor = Editor::new(uniform("aé"));
    let captured = editor.document.clone();
    editor.cursor.selection = TextSelection { anchor_byte: 3, caret_byte: 1 };
    assert!(matches!(editor.format(TextStyleChange::SetUnderline(true)), Ok(StyleOutcome::Document)));
    assert!(Rc::ptr_eq(&editor.document.text, &captured.text));
    assert!(!Rc::ptr_eq(&editor.document.spans, &captured.spans));
    assert!(!captured.spans[0].style.underline);

    editor.cursor.typing_style = Some(style(FontRole::Heading));
    assert_eq!(editor.replace(1..3, "é"), Ok(true));
    assert!(matches!(editor.history.entries[1].change, InlineChange::Style { .. }));
    assert!(Rc::ptr_eq(&editor.document.text, &captured.text));
    assert_eq!(editor.document.spans[1].style.font, FontRole::Heading);
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(true));
    assert!(editor.document.spans[1].style.underline);
    assert_eq!(editor.cursor.selection, TextSelection { anchor_byte: 3, caret_byte: 1 });
    assert_eq!(editor.cursor.typing_style, Some(style(FontRole::Heading)));
}

/// A rejected span split preserves the edit revision and available redo branch.
#[test]
fn rich_text_span_limit_rejects_without_consuming_history() {
    let source = format!("aaa{}", "a".repeat(MAX_SPANS - 1));
    let spans: Vec<_> = (0..MAX_SPANS)
        .map(|i| TextStyleSpan {
            end_byte: (i + 3) as u64,
            style: style(if i % 2 == 0 { FontRole::Body } else { FontRole::Heading }),
        })
        .collect();
    let mut editor = Editor::new(Document::read(source.as_bytes(), &spans).unwrap());
    assert_eq!(editor.replace(0..1, "b"), Ok(true));
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(true));
    editor.cursor.selection = TextSelection { anchor_byte: 2, caret_byte: 1 };
    let cursor = editor.cursor;
    assert_eq!(editor.format(TextStyleChange::SetUnderline(true)).err(), Some(NC_E_OUT_OF_RANGE));
    assert_eq!(editor.revision(), 0);
    assert_eq!(editor.document.text.as_str(), source);
    assert_eq!(editor.document.spans.as_slice(), spans);
    assert_eq!(editor.cursor.selection, cursor.selection);
    assert_eq!(editor.restore(HistoryDirection::Redo), Ok(true));
    assert!(editor.document.text.starts_with('b'));
}

/// Byte and entry eviction leave a contiguous timeline.
#[test]
fn rich_text_history_eviction_preserves_replay_continuity() {
    let mut editor = Editor::new(uniform(""));
    for _ in 0..MAX_HISTORY_ENTRIES + 2 {
        let end = editor.document.text.len();
        editor.replace(end..end, "x").unwrap();
    }
    for _ in 0..MAX_HISTORY_ENTRIES {
        assert_eq!(editor.restore(HistoryDirection::Undo), Ok(true));
    }
    assert_eq!(editor.document.text.as_str(), "xx");
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(false));

    editor.reset(uniform(&"a".repeat(MAX_TEXT_BYTES))).unwrap();
    editor.replace(0..MAX_TEXT_BYTES, &"b".repeat(MAX_TEXT_BYTES)).unwrap();
    editor.replace(0..MAX_TEXT_BYTES, &"c".repeat(MAX_TEXT_BYTES)).unwrap();
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(true));
    assert!(editor.document.text.starts_with('b'));
    assert_eq!(editor.restore(HistoryDirection::Undo), Ok(false));
    assert_eq!(editor.restore(HistoryDirection::Redo), Ok(true));
    assert!(editor.document.text.starts_with('c'));
}
