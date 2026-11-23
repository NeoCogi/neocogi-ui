//! Retained runtime coverage for generated rich text interfaces.
use super::*;
use neocogi_ui::{FontRole, TextBackground, TextForeground, TextSelection, TextStyle, TextStyleChange, TextStyleSpan};

/// Resolves a test style independently of colors and layout.
fn style(font: FontRole) -> TextStyle {
    TextStyle {
        font,
        foreground: TextForeground::Theme,
        background: TextBackground::None,
        underline: false,
    }
}

/// Reads through the immutable public snapshot and checks its dynamic string representation.
fn text(snapshot: &ComPtr<IRichTextSnapshotAbi>) -> String {
    snapshot.text().unwrap().to_string().unwrap()
}

/// Sends a full editing key transition through the production input router.
fn key(ui: &neocogi_ui::Ui, code: KeyCode, modifiers: u8) {
    for action in [KeyAction::Pressed { repeat: false }, KeyAction::Released] {
        ui.input(UiInput::Key(KeyStroke { key: code, action, modifiers }), "").unwrap();
    }
}

/// A focusable owner receives text with scrolling disabled and posts under its own identity.
#[test]
fn direct_rich_text_posts_and_keeps_snapshots_after_undo_and_drop() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let (queue, inbox) = neocogi_ui::events::channel();
    let spans = [
        TextStyleSpan {
            end_byte: 1,
            style: style(FontRole::Body),
        },
        TextStyleSpan {
            end_byte: 3,
            style: style(FontRole::Heading),
        },
    ];
    let area = ui
        .widgets()
        .rich_text_area("aé", &spans, &[], TextWrapping::WordOrCharacter, false, Some(queue.as_com_ref()))
        .unwrap();
    let handle = area.handle();
    let mut editor = handle.as_interface().clone();
    let root = area.node_interface().unwrap();
    assert_eq!(root.query::<IContainerLayoutAbi>().unwrap().children().unwrap().child_count().unwrap(), 2);
    let old = editor.snapshot().unwrap();
    let window = ui.window("Rich text", RECT, area).unwrap();
    ui.update(SIZE).unwrap();

    assert_eq!(editor.set_selection(TextSelection { anchor_byte: 2, caret_byte: 1 }), Err(NC_E_INVALID_ARG));
    editor.set_selection(TextSelection { anchor_byte: 3, caret_byte: 1 }).unwrap();
    editor.apply_style_change(TextStyleChange::SetUnderline(true)).unwrap();
    assert!(inbox.try_recv().is_err());
    let styled = editor.snapshot().unwrap();
    assert_eq!(styled.style_span_count().unwrap(), 2);
    let mut output = neocogi_com_sdk::NcOutputBuffer::new();
    assert_eq!(styled.style_spans(output.output(0, 1)), Err(NC_E_INVALID_ARG));
    assert_eq!(output.len(), 0);
    styled.style_spans(output.output(0, 2)).unwrap();
    let styles = output.into_vec();
    assert_eq!(styles[0], spans[0]);
    assert_eq!(styles[1].style, TextStyle { underline: true, ..spans[1].style });

    key(&ui, KeyCode::Tab, 0);
    ui.input(UiInput::Text, "Ω\r\n").unwrap();
    ui.update(SIZE).unwrap();
    let message = inbox.try_recv().unwrap();
    assert!(message.origin.widget::<IRichTextAreaAbi>().unwrap().unwrap().same_object(handle.as_interface()));
    let new = message.query::<IRichTextChangedEventAbi>().unwrap().unwrap().snapshot().unwrap();
    assert_eq!(text(&new), "aΩ\n");
    assert_eq!(new.selection().unwrap().caret_byte, 4);
    assert!(inbox.try_recv().is_err());

    key(&ui, KeyCode::Character('z' as u32), 2);
    ui.update(SIZE).unwrap();
    assert_eq!(text(&editor.snapshot().unwrap()), "aé");
    assert_eq!(editor.selection().unwrap(), TextSelection { anchor_byte: 3, caret_byte: 1 });
    key(&ui, KeyCode::Character('z' as u32), 6);
    ui.update(SIZE).unwrap();
    assert_eq!(text(&editor.snapshot().unwrap()), "aΩ\n");
    window.close().unwrap();
    assert_eq!(text(&old), "aé");
    assert_eq!(old.selection().unwrap().caret_byte, 3);
    assert_eq!(text(&new), "aΩ\n");
}

/// Scrollbar convergence uses wrapped content and reveal targets the final viewport.
#[test]
fn rich_text_reveals_the_last_line_with_real_scrollbars() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let body = "One two three four five six seven eight nine ten.\n".repeat(40);
    let spans = [TextStyleSpan {
        end_byte: body.len() as u64,
        style: style(FontRole::Body),
    }];
    let area = ui.widgets().rich_text_area(&body, &spans, &[], TextWrapping::WordOrCharacter, true, None).unwrap();
    let mut area_scroll = area.handle().scrolling().unwrap();
    let mut editor = area.handle().as_interface().clone();
    let window = ui.window("Rich text", RECT, area).unwrap();
    ui.update(SIZE).unwrap();
    let end = area_scroll.as_interface().info().unwrap();
    assert_eq!(end.visible_scrollbars, ScrollbarPresence::Vertical);
    assert!(end.maximum.y > 0);
    assert_eq!(end.requested.y, end.maximum.y);
    area_scroll.set_offset(Point { x: 0, y: 0 }).unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(area_scroll.as_interface().info().unwrap().requested.y, 0);
    editor.set_selection(TextSelection { anchor_byte: 0, caret_byte: 0 }).unwrap();
    ui.update(SIZE).unwrap();
    editor
        .set_selection(TextSelection {
            anchor_byte: body.len() as u64,
            caret_byte: body.len() as u64,
        })
        .unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(area_scroll.as_interface().info().unwrap().requested.y, end.maximum.y);
    let (renderer, _) = renderer();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    window.close().unwrap();
}

/// A mouse selection highlights one caret cell before and after release.
#[test]
fn rich_text_highlight_stays_inside_the_selection() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let spans = [TextStyleSpan { end_byte: 3, style: style(FontRole::Body) }];
    let area = ui.widgets().rich_text_area("aba", &spans, &[], TextWrapping::None, false, None).unwrap();
    let editor = area.handle();
    let window = ui.window("Rich text", RECT, area).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
    key(&ui, KeyCode::Tab, 0);
    ui.update(SIZE).unwrap();
    assert_ne!(ui.text_input_area().unwrap(), TextInputArea::None);

    let palette = crate::support::FlatPalette::default();
    let rgba = |color: crate::support::Color| u32::from_le_bytes([color.r, color.g, color.b, color.a]);
    let (renderer, probe) = renderer();
    let paint = || {
        ui.render(SIZE, renderer.as_com_ref()).unwrap();
        let vertices = probe.vertices.borrow();
        let document = vertices.iter().find(|vertex| vertex.rgba == rgba(palette.input)).expect("the document keeps its input fill");
        let origin = Point { x: document.x as i32, y: document.y as i32 };
        let highlight = vertices.iter().filter(|vertex| vertex.rgba == rgba(palette.selection_background)).map(|vertex| vertex.x).collect::<Vec<_>>();
        (origin, highlight)
    };
    let (origin, highlight) = paint();
    assert!(highlight.is_empty(), "a focused caret alone does not paint the accent");
    let start = Point { x: origin.x + 8, y: origin.y + 4 };
    let end = Point { x: origin.x + 16, y: start.y };
    ui.input(UiInput::Down { position: start, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Pointer(end), "").unwrap();
    ui.update(SIZE).unwrap();

    let assert_selection = || {
        assert_eq!(editor.as_interface().selection().unwrap(), TextSelection { anchor_byte: 1, caret_byte: 2 });
        let (_, highlight) = paint();
        let left = highlight.iter().copied().reduce(f32::min).expect("the selection must paint");
        let right = highlight.iter().copied().reduce(f32::max).unwrap();
        assert_eq!((left, right), (start.x as f32, end.x as f32), "only the second caret cell takes the accent");
    };
    assert_selection();
    ui.input(UiInput::Up { position: end, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_selection();
}

/// Translucent selection covers its own cells without any authored fill or ink underneath.
#[test]
fn rich_text_background_uses_style_history_and_respects_translucent_selection() {
    const INK: u32 = u32::from_le_bytes([13, 79, 191, 255]);
    const BACKGROUND: u32 = u32::from_le_bytes([241, 183, 30, 181]);
    let mut skin = crate::runtime::Skin::from_atlas(crate::runtime::test_support::test_atlas());
    let palette = crate::runtime::FlatPalette {
        selection_background: crate::runtime::color(17, 199, 130, 127),
        ..crate::runtime::FlatPalette::default()
    };
    skin.apply_flat_palette(palette);
    let assets = crate::runtime::test_support::assets::export_bundle(&crate::runtime::SkinBundle::from_skin(skin)).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(crate::runtime::test_support::runtime_from_assets(assets.as_com_ref()).unwrap()).unwrap();
    let style = TextStyle { foreground: TextForeground::Rgba(INK), underline: true, ..style(FontRole::Body) };
    let spans = [TextStyleSpan { end_byte: 3, style }];
    let area = ui.widgets().rich_text_area("aba", &spans, &[], TextWrapping::None, false, None).unwrap();
    let mut editor = area.handle().as_interface().clone();
    let window = ui.window("Background", RECT, area).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    let initial = editor.snapshot().unwrap();
    let all = TextSelection { anchor_byte: 3, caret_byte: 0 };
    editor.set_selection(all).unwrap();
    editor.apply_style_change(TextStyleChange::SetBackground(TextBackground::Rgba(BACKGROUND))).unwrap();
    let read = |snapshot: &ComPtr<IRichTextSnapshotAbi>| {
        let mut spans = neocogi_com_sdk::NcOutputBuffer::new();
        snapshot.style_spans(spans.output(0, 1)).unwrap();
        spans.into_vec()[0].style
    };
    assert_eq!(editor.undo(), Ok(true));
    assert_eq!(read(&editor.snapshot().unwrap()), style);
    assert_eq!(editor.redo(), Ok(true));
    assert_eq!(editor.selection(), Ok(all));
    assert_eq!(read(&initial), style);
    assert_eq!(read(&editor.snapshot().unwrap()), TextStyle { background: TextBackground::Rgba(BACKGROUND), ..style });

    editor.set_selection(TextSelection { anchor_byte: 2, caret_byte: 1 }).unwrap();
    ui.update(SIZE).unwrap();
    let (renderer, probe) = renderer();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    let vertices = probe.vertices.borrow();
    let accent = u32::from_le_bytes([17, 199, 130, 127]);
    let selected = vertices.iter().filter(|v| v.rgba == accent).map(|v| v.x);
    let left = selected.clone().reduce(f32::min).unwrap();
    let right = selected.reduce(f32::max).unwrap();
    assert_eq!(right - left, 8.0);
    for color in [BACKGROUND, INK] {
        let mut left_ink = false;
        let mut right_ink = false;
        for triangle in vertices.chunks_exact(3).filter(|triangle| triangle.iter().all(|v| v.rgba == color)) {
            let lo = triangle.iter().map(|v| v.x).reduce(f32::min).unwrap();
            let hi = triangle.iter().map(|v| v.x).reduce(f32::max).unwrap();
            assert!(hi <= left || lo >= right, "one triangle spans the selection");
            left_ink |= lo < left;
            right_ink |= hi > right;
        }
        assert!(left_ink && right_ink);
    }
}

/// Translucent auto ink uses the image-backed center tint and leaves explicit ink intact.
#[test]
fn rich_text_auto_highlight_uses_the_painted_image_backdrop() {
    use crate::runtime::{ControlRole, ControlState, FlatPalette, NinePatch, NinePatchImage, PointerState, Skin, SliceInsets, Visual, color};
    const CUSTOM_INK: u32 = u32::from_le_bytes([32, 110, 206, 255]);
    let atlas = crate::runtime::test_support::test_atlas();
    let mut skin = Skin::from_atlas(atlas.clone());
    skin.apply_flat_palette(FlatPalette { panel_background: color(255, 255, 255, 255), ..FlatPalette::default() });
    let white = atlas.white_icon();
    let patch = NinePatch::image(SliceInsets::ZERO, NinePatchImage::new(white, SliceInsets::ZERO, color(8, 8, 8, 255)));
    let ordinary = ControlState::Enabled(PointerState::Normal);
    // Both the panel and the fallback for dark theme ink give a light backdrop if the image is skipped.
    skin.set_control(ControlRole::TextInput, ordinary, Visual::new(patch, color(30, 30, 30, 255)));
    let assets = crate::runtime::test_support::assets::export_bundle(&crate::runtime::SkinBundle::from_skin(skin)).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(crate::runtime::test_support::runtime_from_assets(assets.as_com_ref()).unwrap()).unwrap();
    let yellow = u32::from_le_bytes([255, 227, 140, 64]);
    let automatic = TextStyle { background: TextBackground::Rgba(yellow), underline: true, ..style(FontRole::Body) };
    let spans = [
        TextStyleSpan { end_byte: 1, style: automatic },
        TextStyleSpan { end_byte: 2, style: TextStyle { foreground: TextForeground::Rgba(CUSTOM_INK), ..automatic } },
    ];
    let area = ui.widgets().rich_text_area("ab", &spans, &[], TextWrapping::None, false, None).unwrap();
    let editor = area.handle();
    let window = ui.window("Auto ink", RECT, area).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    ui.update(SIZE).unwrap();
    let (renderer, probe) = renderer();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    let vertices = probe.vertices.borrow();
    let left = vertices.iter().filter(|vertex| vertex.rgba == yellow).map(|vertex| vertex.x).reduce(f32::min).unwrap();
    let cell_has_ink = |cell: usize, rgba| {
        let x = left + cell as f32 * 8.;
        vertices.chunks_exact(3).any(|triangle| {
            triangle.iter().all(|vertex| vertex.rgba == rgba && vertex.x >= x && vertex.x <= x + 8.)
                && triangle.iter().any(|vertex| vertex.x > x && vertex.x < x + 8.)
        })
    };
    assert!(cell_has_ink(0, u32::MAX), "translucent yellow over a dark image keeps the cell dark");
    assert!(cell_has_ink(1, CUSTOM_INK));
    let snapshot = editor.as_interface().snapshot().unwrap();
    let mut output = neocogi_com_sdk::NcOutputBuffer::new();
    snapshot.style_spans(output.output(0, 2)).unwrap();
    assert_eq!(output.into_vec(), spans, "paint leaves both stored foregrounds intact");
}

/// Reads the exact alignment table through the generated bounded output writer.
fn paragraph_alignments(snapshot: &ComPtr<IRichTextSnapshotAbi>) -> Vec<ParagraphAlignment> {
    use neocogi_com_sdk::NcOutputBuffer;
    let count = snapshot.paragraph_alignment_count().unwrap() as usize;
    let mut output = NcOutputBuffer::new();
    snapshot.paragraph_alignments(output.output(0, count)).unwrap();
    output.into_vec()
}

/// Direct commands and routed shortcuts act on the same history and retain exact old snapshots.
#[test]
fn rich_text_alignment_and_history_use_real_generated_interfaces() {
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let (queue, inbox) = neocogi_ui::events::channel();
    let source = "é\nb\n";
    let spans = [TextStyleSpan { end_byte: source.len() as u64, style: style(FontRole::Body) }];
    let area = ui.widgets().rich_text_area(source, &spans, &[ParagraphAlignment::Left, ParagraphAlignment::Right, ParagraphAlignment::Center], TextWrapping::Word, true, Some(queue.as_com_ref())).unwrap();
    let mut editor = area.handle().as_interface().clone();
    let window = ui.window("Aligned", RECT, area).unwrap();
    let before = editor.snapshot().unwrap();
    assert_eq!(editor.undo(), Ok(false));
    assert_eq!(editor.redo(), Ok(false));
    let selection = TextSelection { anchor_byte: 3, caret_byte: 0 };
    editor.set_selection(selection).unwrap();
    editor.set_paragraph_alignment(ParagraphAlignment::Center).unwrap();
    assert_eq!(editor.selection(), Ok(selection));
    assert_eq!(paragraph_alignments(&editor.snapshot().unwrap()), [ParagraphAlignment::Center, ParagraphAlignment::Right, ParagraphAlignment::Center]);
    assert_eq!(editor.undo(), Ok(true));
    editor.set_paragraph_alignment(ParagraphAlignment::Left).unwrap();
    assert_eq!(editor.redo(), Ok(true));
    assert!(inbox.try_recv().is_err());

    key(&ui, KeyCode::Tab, 0);
    key(&ui, KeyCode::Character('z' as u32), 2);
    ui.update(SIZE).unwrap();
    let event = inbox.try_recv().unwrap();
    assert!(event.origin.widget::<IRichTextAreaAbi>().unwrap().unwrap().same_object(&editor));
    let undone = event.query::<IRichTextChangedEventAbi>().unwrap().unwrap().snapshot().unwrap();
    assert_eq!(text(&undone), source);
    assert_eq!(paragraph_alignments(&undone), [ParagraphAlignment::Left, ParagraphAlignment::Right, ParagraphAlignment::Center]);
    assert_eq!(undone.selection(), Ok(selection));

    let replace = |editor: &mut neocogi_com_sdk::WeakComBox<IRichTextAreaAbi>, offset, values: &[ParagraphAlignment]| {
        editor.replace_document(
            NcCopyFromBufferOffset::new(0, source.as_bytes()),
            NcCopyFromBufferOffset::new(0, &spans),
            NcCopyFromBufferOffset::new(offset, values),
        )
    };
    assert_eq!(replace(&mut editor, 1, &[ParagraphAlignment::Left, ParagraphAlignment::Right, ParagraphAlignment::Center]), Err(NC_E_INVALID_ARG));
    assert_eq!(replace(&mut editor, 0, &[ParagraphAlignment::Right]), Err(NC_E_INVALID_ARG));
    let bad_alignment = ParagraphAlignment::from_raw(u8::MAX);
    assert_eq!(replace(&mut editor, 0, &[ParagraphAlignment::Left, bad_alignment, ParagraphAlignment::Center]), Err(neocogi_com_sdk::NC_E_INVALID_TAG));
    assert_eq!(editor.set_paragraph_alignment(bad_alignment), Err(neocogi_com_sdk::NC_E_INVALID_TAG));
    assert_eq!(editor.redo(), Ok(true));

    replace(&mut editor, 0, &[]).unwrap();
    assert_eq!(editor.undo(), Ok(false));
    assert_eq!(paragraph_alignments(&editor.snapshot().unwrap()), [ParagraphAlignment::Left; 3]);
    window.close().unwrap();
    assert_eq!(editor.undo(), Err(neocogi_com_sdk::NC_E_DROPPED));
    assert_eq!(paragraph_alignments(&before), [ParagraphAlignment::Left, ParagraphAlignment::Right, ParagraphAlignment::Center]);
}

/// Generated snapshot buffers admit the largest alignment table without mounting the editor.
#[test]
fn rich_text_snapshot_round_trips_maximum_and_empty_paragraphs() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let body = "\n".repeat(256 * 1024);
    let spans = [TextStyleSpan { end_byte: body.len() as u64, style: style(FontRole::Body) }];
    let mut initial = vec![ParagraphAlignment::Center; body.len() + 1];
    *initial.last_mut().unwrap() = ParagraphAlignment::Right;
    let area = ui.widgets().rich_text_area(&body, &spans, &initial, TextWrapping::None, true, None).unwrap();
    let snapshot = area.as_interface().snapshot().unwrap();
    let mut output = neocogi_com_sdk::NcOutputBuffer::new();
    assert_eq!(snapshot.paragraph_alignments(output.output(1, initial.len())), Err(NC_E_INVALID_ARG));
    assert_eq!(snapshot.paragraph_alignments(output.output(0, initial.len() - 1)), Err(NC_E_INVALID_ARG));
    assert_eq!(output.len(), 0);
    drop(area);
    assert_eq!(paragraph_alignments(&snapshot), initial);
    let empty = ui.widgets().rich_text_area("", &[], &[ParagraphAlignment::Right], TextWrapping::None, false, None).unwrap();
    assert_eq!(paragraph_alignments(&empty.as_interface().snapshot().unwrap()), [ParagraphAlignment::Right]);
}

/// A fitting flush-right row reveals its caret and LF without scrolling an overflowing neighbor.
#[test]
fn rich_text_right_alignment_keeps_edge_caret_and_highlight_visible() {
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let source = format!("a\n{}", "b".repeat(100));
    let spans = [TextStyleSpan { end_byte: source.len() as u64, style: style(FontRole::Body) }];
    let area = ui
        .widgets()
        .rich_text_area(&source, &spans, &[ParagraphAlignment::Right, ParagraphAlignment::Left], TextWrapping::None, true, None)
        .unwrap();
    let handle = area.handle();
    let scroll = handle.scrolling().unwrap();
    let mut editor = handle.as_interface().clone();
    let window = ui.window("Aligned body", RECT, area).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
    let selection = TextSelection { anchor_byte: 2, caret_byte: 1 };
    editor.set_selection(selection).unwrap();
    key(&ui, KeyCode::Tab, 0);
    ui.update(SIZE).unwrap();
    let info = scroll.as_interface().info().unwrap();
    assert!(info.maximum.x > 0);
    assert_eq!(info.requested.x, 0);

    let palette = crate::support::FlatPalette::default();
    let rgba = |color: crate::support::Color| u32::from_le_bytes([color.r, color.g, color.b, color.a]);
    let (renderer, probe) = renderer();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    let vertices = probe.vertices.borrow();
    let right = vertices.iter().filter(|vertex| vertex.rgba == rgba(palette.input)).map(|vertex| vertex.x).reduce(f32::max).unwrap();
    let accent: Vec<_> = vertices.iter().filter(|vertex| vertex.rgba == rgba(palette.selection_background)).map(|vertex| vertex.x).collect();
    assert_eq!(accent.iter().copied().reduce(f32::min), Some(right - 1.0));
    assert_eq!(accent.into_iter().reduce(f32::max), Some(right));
    drop(vertices);
}
