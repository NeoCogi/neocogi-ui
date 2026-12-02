//! Retained runtime coverage for generated rich text interfaces.
use super::*;
use neocogi_ui::{FontRole, TextBackground, TextFont, TextFontMetrics, TextForeground, TextSelection, TextStyle, TextStyleChange, TextStyleSpan};

/// Resolves a test style independently of colors and layout.
fn style(font: FontRole) -> TextStyle {
    TextStyle {
        font: neocogi_ui::TextFont::Theme(font),
        foreground: TextForeground::Theme,
        background: TextBackground::None,
        underline: false,
    }
}

/// Returns full-height body-row fill bounds, excluding fixture glyphs, underlines and frames.
fn body_fill_bounds(vertices: &[RenderVertex], color: u32) -> impl Iterator<Item = (f32, f32)> + '_ {
    vertices.as_chunks::<3>().0.iter().filter(move |triangle| triangle.iter().all(|vertex| vertex.rgba == color)).filter_map(|triangle| {
        let min_y = triangle.iter().map(|vertex| vertex.y).reduce(f32::min).unwrap();
        let max_y = triangle.iter().map(|vertex| vertex.y).reduce(f32::max).unwrap();
        (max_y - min_y == 10.).then(|| {
            let left = triangle.iter().map(|vertex| vertex.x).reduce(f32::min).unwrap();
            let right = triangle.iter().map(|vertex| vertex.x).reduce(f32::max).unwrap();
            (left, right)
        })
    })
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

/// A real formatted command and text queued in one update share the editor's caret.
#[test]
fn pointer_focus_opt_out_formats_the_next_text_at_the_current_caret() {
    use neocogi_ui::support::test_support::events::TestApp;

    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let (queue, messages) = neocogi_ui::events::channel();
    let mut root = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let mut underline = ui.widgets().button_with_queue("Underline", Some(queue.as_com_ref())).unwrap();
    underline.set_flags(WidgetOptions::NO_POINTER_FOCUS).unwrap();
    let button = underline.node_interface().unwrap();
    root.insert(0, underline, LinearEdge::new(LayoutTrack::Fixed { extent: 30 })).unwrap();
    let original = style(FontRole::Body);
    let spans = [TextStyleSpan { end_byte: 2, style: original }];
    let area = ui.widgets().rich_text_area("ab", &spans, &[], TextWrapping::Word, false, None).unwrap();
    let editor_ref = area.node_interface().unwrap();
    let mut editor = area.handle();
    root.insert(1, area, LinearEdge::new(LayoutTrack::Fixed { extent: 60 })).unwrap();
    let window = ui.window("Writer", RECT, root).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    let app = TestApp::new((editor.clone(), 0), messages, |(editor, count), message| {
        assert!(message.query::<neocogi_ui::IActivatedEventAbi>()?.is_some());
        *count += 1;
        editor.as_interface_mut().apply_style_change(TextStyleChange::SetUnderline(true))
    });

    let caret = TextSelection { anchor_byte: 1, caret_byte: 1 };
    editor.as_interface_mut().set_selection(caret).unwrap();
    app.update(&ui, SIZE).unwrap();
    window.focus_widget(editor_ref.as_com_ref()).unwrap();
    let point = Point { x: RECT.x + 10, y: RECT.y + 10 };
    ui.input(UiInput::Down { position: point, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Up { position: point, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Text, "Ω").unwrap();
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().1, 1);
    let snapshot = editor.as_interface().snapshot().unwrap();
    assert_eq!(text(&snapshot), "aΩb");
    assert_eq!(snapshot.selection().unwrap(), TextSelection { anchor_byte: 3, caret_byte: 3 });
    let mut output = neocogi_com_sdk::NcOutputBuffer::new();
    snapshot.style_spans(output.output(0, 3)).unwrap();
    assert_eq!(output.into_vec(), [
        TextStyleSpan { end_byte: 1, style: original },
        TextStyleSpan { end_byte: 3, style: TextStyle { underline: true, ..original } },
        TextStyleSpan { end_byte: 4, style: original },
    ]);

    // The flagged button remains a Tab stop and both keyboard commands activate it once.
    key(&ui, KeyCode::Tab, 0);
    key(&ui, KeyCode::Enter, 0);
    key(&ui, KeyCode::Tab, 4);
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().1, 2);
    assert!(matches!(ui.text_input_area(), Ok(TextInputArea::Area(_))));
    window.focus_widget(button.as_com_ref()).unwrap();
    key(&ui, KeyCode::Space, 0);
    app.update(&ui, SIZE).unwrap();
    assert_eq!(app.state().1, 3);
    assert_eq!(ui.text_input_area(), Ok(TextInputArea::None));
}

/// Registered resources survive history and snapshots and cannot alias another editor's face.
#[test]
fn custom_font_captures_its_sheet_and_rejects_foreign_keys() {
    use neocogi_ui::gfx::abi::AssetGlyph;
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
    let span = TextStyleSpan { end_byte: 1, style: style(FontRole::Body) };
    let make = || ui.widgets().rich_text_area("a", &[span], &[], TextWrapping::Word, false, None).unwrap();
    let mut first = make();
    let mut second = make();
    let image = crate::support::test_support::test_image(16, 16);
    let metrics = TextFontMetrics { line_height: 28, baseline: 21 };
    let glyphs = [AssetGlyph { scalar: u32::from('_'), offset_x: 0, offset_y: 0, advance_x: 14, advance_y: 0, rect: Rect { x: 1, y: 1, width: 5, height: 7 } }];
    let selection = TextSelection { anchor_byte: 1, caret_byte: 0 };
    let register = |editor: &mut neocogi_ui::OwnedWidget<IRichTextAreaAbi>| {
        editor.as_interface_mut().set_selection(selection).unwrap();
        editor.as_interface_mut().apply_custom_font(image.as_interface(), metrics, NcCopyFromBufferOffset::new(0, &glyphs)).unwrap()
    };
    let key = register(&mut first);
    let second_key = register(&mut second);
    assert_ne!(key, second_key);
    assert_eq!(second.as_interface_mut().apply_style_change(TextStyleChange::SetCustomFont(key)), Err(NC_E_INVALID_ARG));
    let snapshot = first.as_interface().snapshot().unwrap();
    let mut spans = neocogi_com_sdk::NcOutputBuffer::new();
    snapshot.style_spans(spans.output(0, 1)).unwrap();
    assert_eq!(spans.into_vec()[0].style.font, TextFont::Custom(key));
    assert_eq!(snapshot.selection().unwrap(), selection);
    assert!(first.as_interface_mut().undo().unwrap());
    assert!(first.as_interface_mut().redo().unwrap());
    drop(first);
    let captured = snapshot.custom_font(key).unwrap();
    assert_eq!(captured.metrics().unwrap(), metrics);
    assert_eq!(captured.texture().unwrap().size().unwrap(), image.size());
    assert_eq!(captured.glyph_count().unwrap(), 1);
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
fn rich_text_reverse_video_stays_inside_the_selection() {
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
        let highlight = body_fill_bounds(&vertices, rgba(palette.text)).filter(|(left, right)| right - left > 1.).collect::<Vec<_>>();
        (origin, highlight)
    };
    let (origin, highlight) = paint();
    assert!(highlight.is_empty(), "a focused caret alone does not paint reversed cells");
    let start = Point { x: origin.x + 8, y: origin.y + 4 };
    let end = Point { x: origin.x + 16, y: start.y };
    ui.input(UiInput::Down { position: start, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    ui.input(UiInput::Pointer(end), "").unwrap();
    ui.update(SIZE).unwrap();

    let assert_selection = || {
        assert_eq!(editor.as_interface().selection().unwrap(), TextSelection { anchor_byte: 1, caret_byte: 2 });
        let (_, highlight) = paint();
        assert_eq!(highlight, vec![(start.x as f32, end.x as f32); 2], "only the second cell reverses");
    };
    assert_selection();
    ui.input(UiInput::Up { position: end, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_selection();
}

/// A themed selection colors default spans and reverses spans with either authored color.
#[test]
fn rich_text_themed_selection_uses_default_colors_only() {
    use crate::runtime::{NinePatch, Skin, SurfaceRole, SurfaceState, Visual, color};
    const BLUE: u32 = u32::from_le_bytes([0, 0, 128, 255]);
    const CUSTOM_INK: u32 = u32::from_le_bytes([53, 89, 124, 255]);
    const YELLOW: u32 = u32::from_le_bytes([255, 227, 140, 255]);
    const THEME_INK: u32 = u32::from_le_bytes([230, 230, 230, 255]);
    let mut skin = Skin::from_atlas(crate::runtime::test_support::test_atlas());
    skin.set_surface(SurfaceRole::TextSelection, SurfaceState::Normal, Visual::new(NinePatch::solid(color(0, 0, 128, 255)), color(255, 255, 255, 255)));
    let assets = crate::runtime::test_support::assets::export_bundle(&crate::runtime::SkinBundle::from_skin(skin)).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(crate::runtime::test_support::runtime_from_assets(assets.as_com_ref()).unwrap()).unwrap();
    let body = TextStyle { underline: true, ..style(FontRole::Body) };
    let spans = [
        TextStyleSpan { end_byte: 1, style: body },
        TextStyleSpan { end_byte: 2, style: TextStyle { foreground: TextForeground::Rgba(CUSTOM_INK), ..body } },
        TextStyleSpan { end_byte: 3, style: TextStyle { background: TextBackground::Rgba(YELLOW), ..body } },
        TextStyleSpan { end_byte: 4, style: TextStyle { background: TextBackground::Rgba(57), ..body } },
    ];
    let area = ui.widgets().rich_text_area("abab", &spans, &[], TextWrapping::None, false, None).unwrap();
    let mut editor = area.handle().as_interface().clone();
    let window = ui.window("Theme selection", RECT, area).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    editor.set_selection(TextSelection { anchor_byte: 0, caret_byte: 4 }).unwrap();
    ui.update(SIZE).unwrap();
    let (renderer, probe) = renderer();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    let vertices = probe.vertices.borrow();
    let blue = body_fill_bounds(&vertices, BLUE).collect::<Vec<_>>();
    let left = blue[0].0;
    assert_eq!(blue, [(left, left + 8.), (left, left + 8.), (left + 24., left + 32.), (left + 24., left + 32.)]);
    assert_eq!(body_fill_bounds(&vertices, CUSTOM_INK).collect::<Vec<_>>(), [(left + 8., left + 16.); 2]);
    assert_eq!(body_fill_bounds(&vertices, THEME_INK).collect::<Vec<_>>(), [(left + 16., left + 24.); 2]);
    let has_ink = |start, rgba| vertices.as_chunks::<3>().0.iter().any(|triangle| {
        triangle.iter().all(|vertex| vertex.rgba == rgba && vertex.x >= start && vertex.x <= start + 8.)
    });
    assert!(has_ink(left, u32::MAX));
    assert!(has_ink(left + 24., u32::MAX));
    assert!(has_ink(left + 16., YELLOW));
}

/// Reversing translucent highlights changes only painting and preserves style history.
#[test]
fn rich_text_background_uses_style_history_with_reversed_selection() {
    const INK: u32 = u32::from_le_bytes([13, 79, 191, 255]);
    const BACKGROUND: u32 = u32::from_le_bytes([241, 183, 30, 181]);
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime()).unwrap();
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
    let (left, right) = body_fill_bounds(&vertices, INK).next().expect("selected fill uses original ink");
    assert_eq!(right - left, 8.);
    assert_eq!(body_fill_bounds(&vertices, BACKGROUND).collect::<Vec<_>>(), vec![(left - 8., left), (left - 8., left), (right, right + 8.), (right, right + 8.)]);
    let selected_ink = u32::from_le_bytes([180, 139, 30, 255]);
    assert!(vertices.as_chunks::<3>().0.iter().any(|triangle| {
        triangle.iter().all(|vertex| vertex.rgba == selected_ink && vertex.x >= left && vertex.x <= right)
    }), "selected glyph uses the highlight composited over the editor");
}

/// Mixed selection swaps each displayed pair using the image-backed center and preserves stored RGBA.
#[test]
fn rich_text_reverse_video_uses_image_backdrop_and_keeps_highlight_ink() {
    use crate::runtime::{ControlRole, ControlState, FlatPalette, NinePatch, NinePatchImage, PointerState, Skin, SliceInsets, Visual, color};
    const INK: u32 = u32::from_le_bytes([230, 230, 230, 255]);
    const CUSTOM_INK: u32 = u32::from_le_bytes([32, 110, 206, 128]);
    const DARK: u32 = u32::from_le_bytes([8, 8, 8, 255]);
    const YELLOW: u32 = u32::from_le_bytes([255, 227, 140, 255]);
    const TRANSLUCENT_YELLOW: u32 = u32::from_le_bytes([255, 227, 140, 64]);
    let atlas = crate::runtime::test_support::test_atlas();
    let mut skin = Skin::from_atlas(atlas.clone());
    skin.apply_flat_palette(FlatPalette { panel_background: color(255, 255, 255, 255), ..FlatPalette::default() });
    let patch = NinePatch::image(SliceInsets::ZERO, NinePatchImage::new(atlas.white_icon(), SliceInsets::ZERO, color(8, 8, 8, 255)));
    let ordinary = ControlState::Enabled(PointerState::Normal);
    skin.set_control(ControlRole::TextInput, ordinary, Visual::new(patch, color(230, 230, 230, 255)));
    let assets = crate::runtime::test_support::assets::export_bundle(&crate::runtime::SkinBundle::from_skin(skin)).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(crate::runtime::test_support::runtime_from_assets(assets.as_com_ref()).unwrap()).unwrap();
    let body = TextStyle { underline: true, ..style(FontRole::Body) };
    let spans = [
        TextStyleSpan { end_byte: 1, style: TextStyle { background: TextBackground::Rgba(YELLOW), ..body } },
        TextStyleSpan { end_byte: 2, style: TextStyle { background: TextBackground::Rgba(TRANSLUCENT_YELLOW), ..body } },
        TextStyleSpan { end_byte: 3, style: TextStyle { foreground: TextForeground::Rgba(CUSTOM_INK), ..body } },
    ];
    let area = ui.widgets().rich_text_area("aba", &spans, &[], TextWrapping::None, false, None).unwrap();
    let mut editor = area.handle().as_interface().clone();
    let window = ui.window("Reverse video", RECT, area).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING).unwrap();
    key(&ui, KeyCode::Tab, 0);
    editor.set_selection(TextSelection { anchor_byte: 3, caret_byte: 1 }).unwrap();
    ui.update(SIZE).unwrap();
    let (renderer, probe) = renderer();
    ui.render(SIZE, renderer.as_com_ref()).unwrap();
    let vertices = probe.vertices.borrow();
    let (left, _) = body_fill_bounds(&vertices, YELLOW).next().expect("ordinary authored highlight");
    assert_eq!(body_fill_bounds(&vertices, INK).collect::<Vec<_>>(), vec![(left + 8., left + 16.); 2]);
    assert_eq!(body_fill_bounds(&vertices, u32::from_le_bytes([20, 59, 107, 255])).collect::<Vec<_>>(), vec![(left + 16., left + 24.); 2]);
    let cell_has_glyph = |cell: usize, rgba| {
        let x = left + cell as f32 * 8.;
        vertices.as_chunks::<3>().0.iter().any(|triangle| {
            triangle.iter().all(|vertex| vertex.rgba == rgba && vertex.x >= x && vertex.x <= x + 1.)
                && triangle.iter().map(|vertex| vertex.y).reduce(f32::max).unwrap()
                    - triangle.iter().map(|vertex| vertex.y).reduce(f32::min).unwrap() == 1.
        })
    };
    assert!(cell_has_glyph(0, INK), "authored highlights keep even light theme ink");
    assert!(cell_has_glyph(1, u32::from_le_bytes([70, 63, 41, 255])));
    assert!(cell_has_glyph(2, DARK));
    let snapshot = editor.snapshot().unwrap();
    let mut output = neocogi_com_sdk::NcOutputBuffer::new();
    snapshot.style_spans(output.output(0, 3)).unwrap();
    assert_eq!(output.into_vec(), spans, "paint leaves the stored styles intact");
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
    const LF_INK: u32 = u32::from_le_bytes([85, 203, 41, 255]);
    let body = style(FontRole::Body);
    let spans = [
        TextStyleSpan { end_byte: 1, style: body },
        TextStyleSpan { end_byte: 2, style: TextStyle { foreground: TextForeground::Rgba(LF_INK), ..body } },
        TextStyleSpan { end_byte: source.len() as u64, style: body },
    ];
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
    assert_eq!(body_fill_bounds(&vertices, LF_INK).collect::<Vec<_>>(), vec![(right - 1., right); 2]);
    assert!(!body_fill_bounds(&vertices, rgba(palette.input)).any(|bounds| bounds == (right - 1., right)), "caret yields the final pixel to the selected LF");
}
