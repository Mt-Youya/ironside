//! End-to-end widget glyph hit-testing, drag selection, horizontal scrolling, and visual-X
//! vertical arrow movement tests for `TextInput`, `CodeEditor`, `SelectableText`, and
//! `MarkdownView` (ADR-0036).

use std::sync::Arc;

use ironside_core::component::{
    Event, Key, KeyboardEvent, Modifiers, PointerButton, PointerEvent, PointerEventKind,
};
use ironside_core::geometry::Point;
use ironside_core::rich_text::TextSpan;
use ironside_core::style::Style;
use ironside_core::text::{
    BaseDirection, GlyphClusterBox, GlyphRunBox, LineBox, ParagraphLayout, ParagraphSpec,
    TextDirection, TextEditor, TextLayoutAffinity, TextLayoutEngine, WrapMode, base_direction,
    is_strong_ltr, is_strong_rtl, next_grapheme_boundary, with_scoped_text_layout_engine,
};
use ironside_core::types::WidgetId;
use ironside_engine::layout::{Constraints, LayoutTree, TextLayoutMeasurer};
use ironside_engine::runtime::{Keymap, Runtime};
use ironside_reactivity::{Signal, signal};
use ironside_widget::{
    CodeEditor, CodeLanguage, MarkdownView, SelectableText, TextInput, TextInputMode,
    TextSelectionState,
};

const MAX_LOGICAL_PX_ERROR: f32 = 1.0;

/// Deterministic proportional + CJK + ZWJ Emoji + BiDi [`TextLayoutEngine`] with stark advance
/// contrast (`'i'` = 4.5px, `'W'` = 18.0px, CJK/Emoji = 22.0px, Arabic/Hebrew = 11.0px RTL).
///
/// Any widget still relying on fixed `CHAR_ADVANCE_RATIO = 0.6` (`8.4px`) fails immediately by
/// tens of logical pixels against this engine.
struct ProportionalTestLayoutEngine;

impl ProportionalTestLayoutEngine {
    fn grapheme_advance(grapheme: &str, font_size: f32) -> f32 {
        let scale = font_size / 14.0;
        let first = match grapheme.chars().next() {
            Some(c) => c,
            None => return 0.0,
        };
        if grapheme.chars().any(|c| c == '\u{200D}' || c == '\u{FE0F}')
            || matches!(first as u32, 0x1F300..=0x1FAFF | 0x2E80..=0x9FFF)
        {
            return 22.0 * scale;
        }
        if is_strong_rtl(first) {
            return 11.0 * scale;
        }
        match first {
            'i' | 'l' | 'I' | '|' | '.' | ',' | '!' | ':' | ';' | '1' => 4.5 * scale,
            'W' | 'M' | 'Q' | '@' => 18.0 * scale,
            ' ' => 6.0 * scale,
            _ => 9.0 * scale,
        }
    }
}

#[derive(Clone, Copy)]
struct TestCluster {
    byte_start: usize,
    byte_end: usize,
    adv: f32,
    dir: TextDirection,
}

impl TextLayoutEngine for ProportionalTestLayoutEngine {
    fn metrics_fingerprint(&self) -> Option<u64> {
        Some(0x5052_4F50_5445_5354)
    }

    fn layout_paragraph(&self, spec: &ParagraphSpec) -> Arc<ParagraphLayout> {
        let full_text = spec.plain_text();
        let fs = spec.font_size.max(1.0);
        let lh = (fs * spec.line_height_ratio).ceil();
        let para_dir = match spec.base_direction {
            BaseDirection::Auto => base_direction(&full_text),
            BaseDirection::Ltr => TextDirection::Ltr,
            BaseDirection::Rtl => TextDirection::Rtl,
        };

        let mut lines = Vec::new();
        let mut y = 0.0_f32;
        let mut line_start = 0usize;
        let raw_lines: Vec<&str> = full_text.split('\n').collect();
        let max_w = match spec.wrap {
            WrapMode::None => None,
            _ => spec.max_width.filter(|w| w.is_finite() && *w > 0.0),
        };

        for (hard_idx, raw_line) in raw_lines.iter().enumerate() {
            let line_end = line_start + raw_line.len();
            let has_nl = hard_idx + 1 < raw_lines.len();
            let next_hard_start = if has_nl { line_end + 1 } else { line_end };

            let mut segs: Vec<Vec<TestCluster>> = vec![Vec::new()];
            let mut seg_w = 0.0_f32;
            let mut pos = 0usize;
            let mut cur_dir = para_dir;
            while pos < raw_line.len() {
                let next = next_grapheme_boundary(raw_line, pos);
                let g = &raw_line[pos..next];
                let adv = Self::grapheme_advance(g, fs);
                let dir = g
                    .chars()
                    .find_map(|c| {
                        if is_strong_rtl(c) {
                            Some(TextDirection::Rtl)
                        } else if is_strong_ltr(c) || c.is_ascii_digit() {
                            Some(TextDirection::Ltr)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(cur_dir);
                cur_dir = dir;
                if let Some(limit) = max_w
                    && !segs.last().unwrap().is_empty()
                    && seg_w + adv > limit
                {
                    segs.push(Vec::new());
                    seg_w = 0.0;
                }
                segs.last_mut().unwrap().push(TestCluster {
                    byte_start: line_start + pos,
                    byte_end: line_start + next,
                    adv,
                    dir,
                });
                seg_w += adv;
                pos = next;
            }

            let seg_count = segs.len();
            for (s_idx, seg) in segs.into_iter().enumerate() {
                if !lines.is_empty() && spec.line_gap > 0.0 {
                    y += spec.line_gap;
                }
                let is_last = s_idx + 1 == seg_count;
                let (b_start, b_end) = match (seg.first(), seg.last()) {
                    (Some(f), Some(l)) => (f.byte_start, l.byte_end),
                    _ => (line_start, line_end),
                };
                let next_byte = if is_last { next_hard_start } else { b_end };

                // Group consecutive clusters by direction and reverse RTL clusters visually.
                let mut dir_runs: Vec<(TextDirection, Vec<TestCluster>)> = Vec::new();
                for c in seg {
                    if let Some(last) = dir_runs.last_mut()
                        && last.0 == c.dir
                    {
                        last.1.push(c);
                    } else {
                        dir_runs.push((c.dir, vec![c]));
                    }
                }
                if para_dir == TextDirection::Rtl {
                    dir_runs.reverse();
                }

                let mut x = 0.0_f32;
                let mut runs = Vec::new();
                for (dir, mut cs) in dir_runs {
                    if dir == TextDirection::Rtl {
                        cs.reverse();
                    }
                    let rx0 = x;
                    let mut b_min = usize::MAX;
                    let mut b_max = 0usize;
                    let mut boxes = Vec::with_capacity(cs.len());
                    for c in cs {
                        let x0 = x;
                        let x1 = x + c.adv;
                        x = x1;
                        b_min = b_min.min(c.byte_start);
                        b_max = b_max.max(c.byte_end);
                        boxes.push(GlyphClusterBox {
                            byte_start: c.byte_start,
                            byte_end: c.byte_end,
                            x_start: x0,
                            x_end: x1,
                            direction: dir,
                        });
                    }
                    runs.push(GlyphRunBox {
                        span_index: 0,
                        byte_start: b_min,
                        byte_end: b_max,
                        direction: dir,
                        bidi_level: u8::from(dir == TextDirection::Rtl),
                        x_start: rx0,
                        x_end: x,
                        baseline_y: y + lh * 0.8,
                        font_size: fs,
                        ascent: fs * 0.8,
                        descent: fs * 0.2,
                        clusters: boxes,
                    });
                }

                lines.push(LineBox {
                    line_index: lines.len(),
                    byte_start: b_start,
                    byte_end: b_end,
                    next_line_byte_start: next_byte,
                    top: y,
                    bottom: y + lh,
                    baseline: y + lh * 0.8,
                    x_start: 0.0,
                    width: x,
                    direction: para_dir,
                    is_hard_break: is_last && has_nl,
                    runs,
                });
                y += lh;
            }
            line_start = next_hard_start;
        }

        Arc::new(ParagraphLayout::from_lines(full_text, para_dir, lh, lines))
    }
}

fn dispatch_click(rt: &mut Runtime, target: WidgetId, local: (f32, f32)) {
    let down = PointerEvent::down(target, local, PointerButton::Left).with_local_position(local);
    let mut up = down.clone();
    up.kind = PointerEventKind::Up;
    rt.dispatch_event(Event::Pointer(down)).unwrap();
    rt.dispatch_event(Event::Pointer(up)).unwrap();
    rt.update();
}

fn dispatch_drag(rt: &mut Runtime, target: WidgetId, start: (f32, f32), end: (f32, f32)) {
    let down = PointerEvent::down(target, start, PointerButton::Left).with_local_position(start);
    let mut drag = PointerEvent::down(target, end, PointerButton::Left).with_local_position(end);
    drag.kind = PointerEventKind::Move;
    let mut up = drag.clone();
    up.kind = PointerEventKind::Up;
    rt.dispatch_event(Event::Pointer(down)).unwrap();
    rt.dispatch_event(Event::Pointer(drag)).unwrap();
    rt.dispatch_event(Event::Pointer(up)).unwrap();
    rt.update();
}

fn dispatch_key(rt: &mut Runtime, target: WidgetId, key: Key, modifiers: Modifiers) {
    rt.dispatch_event(Event::Keyboard(KeyboardEvent {
        widget_id: target,
        key,
        modifiers,
    }))
    .unwrap();
    rt.update();
}

#[test]
fn text_input_click_hit_and_drag_selection_proportional_cjk_emoji_within_one_px() {
    let engine: Arc<dyn TextLayoutEngine> = Arc::new(ProportionalTestLayoutEngine);
    with_scoped_text_layout_engine(engine, || {
        let text = "iiWW世界👨‍👩‍👧‍👦end";
        let editor = signal(TextEditor::with_text(text));
        let input = TextInput::new(editor.clone())
            .width(360.0)
            .font_size(14.0)
            .keymap(Keymap::for_platform(false));
        let probe = input.clone();

        let mut rt = Runtime::new();
        let root = rt.mount(input);
        rt.set_focus(Some(root)).unwrap();
        rt.update();

        // Content origin inside TextInput is (PADDING_X + BORDER_WIDTH, PADDING_Y + BORDER_WIDTH) = (11, 7).
        let (origin_x, origin_y) = (11.0_f32, 7.0_f32);
        let para = probe.shaped_paragraph();
        let line = &para.lines()[0];
        let mid_y = origin_y + 0.5 * (line.top + line.bottom);

        let clusters: Vec<_> = line
            .runs
            .iter()
            .flat_map(|r| r.clusters.iter().copied())
            .collect();
        assert!(!clusters.is_empty());

        for c in &clusters {
            // Click left half of cluster -> lands on c.byte_start with <= 1.0px caret accuracy.
            let left_x = origin_x + c.x_start + c.width() * 0.25;
            dispatch_click(&mut rt, root, (left_x, mid_y));
            assert_eq!(
                editor.get().cursor_position,
                c.byte_start,
                "left click on cluster {c:?}"
            );
            assert!(
                (probe.caret_rect().rect.x - c.x_start).abs() <= MAX_LOGICAL_PX_ERROR,
                "caret_rect.x {:.2} vs x_start {:.2}",
                probe.caret_rect().rect.x,
                c.x_start
            );

            // Click right half of cluster -> lands on c.byte_end with <= 1.0px caret accuracy.
            let right_x = origin_x + c.x_end - c.width() * 0.25;
            dispatch_click(&mut rt, root, (right_x, mid_y));
            assert_eq!(
                editor.get().cursor_position,
                c.byte_end,
                "right click on cluster {c:?}"
            );
            assert!(
                (probe.caret_rect().rect.x - c.x_end).abs() <= MAX_LOGICAL_PX_ERROR,
                "caret_rect.x {:.2} vs x_end {:.2}",
                probe.caret_rect().rect.x,
                c.x_end
            );
        }

        // Drag across "WW世界👨‍👩‍👧‍👦".
        let ww_start = text.find("WW").unwrap();
        let emoji_end = text.find("end").unwrap();
        let start_cluster = clusters.iter().find(|c| c.byte_start == ww_start).unwrap();
        let end_cluster = clusters.iter().find(|c| c.byte_end == emoji_end).unwrap();

        dispatch_drag(
            &mut rt,
            root,
            (origin_x + start_cluster.x_start + 1.0, mid_y),
            (origin_x + end_cluster.x_end - 1.0, mid_y),
        );
        assert_eq!(editor.get().selected_text(), Some("WW世界👨‍👩‍👧‍👦"));

        let sel_rects = probe.selection_rects();
        assert_eq!(sel_rects.len(), 1);
        assert!((sel_rects[0].rect.x - start_cluster.x_start).abs() <= MAX_LOGICAL_PX_ERROR);
        assert!(
            ((sel_rects[0].rect.x + sel_rects[0].rect.width) - end_cluster.x_end).abs()
                <= MAX_LOGICAL_PX_ERROR
        );
    });
}

#[test]
fn text_input_single_line_horizontal_scroll_uses_real_glyph_widths() {
    let engine: Arc<dyn TextLayoutEngine> = Arc::new(ProportionalTestLayoutEngine);
    with_scoped_text_layout_engine(engine, || {
        // Width 120 -> inner_width = 120 - 22 = 98px.
        // 14 narrow 'i's = 63px <= 98px (no scroll); 8 wide 'W's = 144px > 98px (must scroll!).
        let narrow_ed = signal(TextEditor::with_text("iiiiiiiiiiiiii"));
        let narrow_input = TextInput::new(narrow_ed.clone()).width(120.0);
        let narrow_probe = narrow_input.clone();
        let mut rt_narrow = Runtime::new();
        let root_narrow = rt_narrow.mount(narrow_input);
        rt_narrow.set_focus(Some(root_narrow)).unwrap();
        dispatch_key(&mut rt_narrow, root_narrow, Key::End, Modifiers::default());
        assert_eq!(
            narrow_probe.scroll_x_chars(),
            0,
            "14 narrow 'i' glyphs (63px) fit inside 98px without scrolling"
        );

        let wide_ed = signal(TextEditor::with_text("WWWWWWWW"));
        let wide_input = TextInput::new(wide_ed.clone()).width(120.0);
        let wide_probe = wide_input.clone();
        let mut rt_wide = Runtime::new();
        let root_wide = rt_wide.mount(wide_input);
        rt_wide.set_focus(Some(root_wide)).unwrap();
        dispatch_key(&mut rt_wide, root_wide, Key::End, Modifiers::default());
        let scroll = wide_probe.scroll_x_chars();
        assert!(
            scroll > 0,
            "8 wide 'W' glyphs (144px) must scroll inside 98px viewport"
        );

        // Clicking the center of the 2nd visible 'W' in the scrolled viewport hits exact byte.
        let click_x = 11.0 + 18.0 + 18.0 * 0.25; // left half of visible char #1
        dispatch_click(&mut rt_wide, root_wide, (click_x, 15.0));
        assert_eq!(wide_ed.get().cursor_position, scroll + 1);
    });
}

#[test]
fn text_input_multiline_arrow_up_down_preserves_visual_x_across_proportional_lines() {
    let engine: Arc<dyn TextLayoutEngine> = Arc::new(ProportionalTestLayoutEngine);
    with_scoped_text_layout_engine(engine, || {
        let text = "WWWWWW\niiiiiiiiiiii\nW\nWWWWWW";
        let editor = signal(TextEditor::with_text(text));
        let input = TextInput::new(editor.clone())
            .mode(TextInputMode::MultiLine)
            .width(300.0)
            .height(140.0)
            .keymap(Keymap::for_platform(false));
        let probe = input.clone();

        let mut rt = Runtime::new();
        let root = rt.mount(input);
        rt.set_focus(Some(root)).unwrap();
        rt.update();

        // Click after 2nd 'W' on line 0 -> visual x = 36.0px (byte 2).
        dispatch_click(&mut rt, root, (11.0 + 36.0 - 2.0, 7.0 + 10.0));
        assert_eq!(editor.get().cursor_position, 2);
        assert!((probe.caret_rect().rect.x - 36.0).abs() <= MAX_LOGICAL_PX_ERROR);

        // ArrowDown onto "iiiiiiiiiiii": 36.0px / 4.5px = 8th 'i' (col 8, NOT char col 2!).
        dispatch_key(&mut rt, root, Key::ArrowDown, Modifiers::default());
        let line1_start = "WWWWWW\n".len();
        assert_eq!(editor.get().cursor_position, line1_start + 8);
        assert!((probe.caret_rect().rect.x - 36.0).abs() <= MAX_LOGICAL_PX_ERROR);

        // ArrowDown onto short line "W" clamps to end of line 2 while preserving preferred_x = 36.0.
        dispatch_key(&mut rt, root, Key::ArrowDown, Modifiers::default());
        let line2_end = "WWWWWW\niiiiiiiiiiii\nW".len();
        assert_eq!(editor.get().cursor_position, line2_end);

        // ArrowDown onto line 3 ("WWWWWW") jumps right back to visual x = 36.0px (after 2nd 'W')!
        dispatch_key(&mut rt, root, Key::ArrowDown, Modifiers::default());
        let line3_start = "WWWWWW\niiiiiiiiiiii\nW\n".len();
        assert_eq!(editor.get().cursor_position, line3_start + 2);
        assert!((probe.caret_rect().rect.x - 36.0).abs() <= MAX_LOGICAL_PX_ERROR);

        // Shift+ArrowUp extends selection up onto line 2 cleanly.
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        dispatch_key(&mut rt, root, Key::ArrowUp, shift);
        assert_eq!(editor.get().selected_text(), Some("\nWW"));
    });
}

#[test]
fn code_editor_click_drag_selection_and_vertical_arrow_keys_with_gutter() {
    let engine: Arc<dyn TextLayoutEngine> = Arc::new(ProportionalTestLayoutEngine);
    with_scoped_text_layout_engine(engine, || {
        let code = "WW = 1;\niiiiiiii = \"世界\";\nW = \"👨‍👩‍👧‍👦\";";
        let editor = signal(TextEditor::with_text(code));
        let widget = CodeEditor::new(editor.clone())
            .language(CodeLanguage::Rust)
            .font_size(14.0)
            .show_line_numbers(true)
            .keymap(Keymap::for_platform(false));
        let probe = widget.clone();

        let mut rt = Runtime::new();
        let root = rt.mount(widget);
        rt.set_focus(Some(root)).unwrap();
        rt.update();

        let (origin_x, origin_y) = probe.content_origin();
        let para = probe.shaped_paragraph();
        assert_eq!(para.lines().len(), 3);

        // Every cluster on every line must hit-test within <= 1.0 logical px.
        for line in para.lines() {
            let mid_y = origin_y + 0.5 * (line.top + line.bottom);
            for run in &line.runs {
                for c in &run.clusters {
                    let probe_left = origin_x + c.x_start + c.width() * 0.25;
                    dispatch_click(&mut rt, root, (probe_left, mid_y));
                    assert_eq!(editor.get().cursor_position, c.byte_start);
                    assert!((probe.caret_rect().rect.x - c.x_start).abs() <= MAX_LOGICAL_PX_ERROR);
                }
            }
        }

        // Drag from start of line 0 ("WW") into "世界" on line 1.
        let l0 = &para.lines()[0];
        let l1 = &para.lines()[1];
        let cjk_end = code.find("世界").unwrap() + "世界".len();
        let cjk_caret = para.caret_rect(cjk_end, TextLayoutAffinity::Upstream);
        dispatch_drag(
            &mut rt,
            root,
            (origin_x + 1.0, origin_y + 0.5 * (l0.top + l0.bottom)),
            (
                origin_x + cjk_caret.rect.x - 1.0,
                origin_y + 0.5 * (l1.top + l1.bottom),
            ),
        );
        assert_eq!(
            editor.get().selected_text(),
            Some("WW = 1;\niiiiiiii = \"世界")
        );
        assert_eq!(probe.selection_rects().len(), 2);

        // ArrowDown from after "WW" (visual x = 36.0) onto line 1 ("iiiiiiii...") lands at col 8!
        dispatch_click(
            &mut rt,
            root,
            (origin_x + 36.0 - 2.0, origin_y + 0.5 * (l0.top + l0.bottom)),
        );
        assert_eq!(editor.get().cursor_position, 2);
        dispatch_key(&mut rt, root, Key::ArrowDown, Modifiers::default());
        let line1_start = "WW = 1;\n".len();
        assert_eq!(editor.get().cursor_position, line1_start + 8);
    });
}

#[test]
fn selectable_text_and_markdown_view_use_shaped_paragraph_for_rich_and_bidi_geometry() {
    let engine: Arc<dyn TextLayoutEngine> = Arc::new(ProportionalTestLayoutEngine);
    with_scoped_text_layout_engine(engine, || {
        // SelectableText with rich proportional + BiDi Arabic spans.
        let sel_state = Signal::new(TextSelectionState::default());
        let selectable = SelectableText::rich(vec![
            TextSpan::plain("iiWW "),
            TextSpan::plain("مرحبا").bold(),
            TextSpan::plain(" 123"),
        ])
        .selection_signal(sel_state.clone())
        .style(Style {
            font_size: Some(14.0),
            ..Style::default()
        });
        let para = selectable.shaped_paragraph();
        let line = &para.lines()[0];
        let mid_y = 0.5 * (line.top + line.bottom);

        let full = "iiWW مرحبا 123";
        let ww_start = full.find("WW").unwrap();
        let mid_arabic = full.find("مرحبا").unwrap() + "مرح".len();
        let start_x = para
            .caret_rect(ww_start, TextLayoutAffinity::Downstream)
            .rect
            .x;
        let end_x = para
            .caret_rect(mid_arabic, TextLayoutAffinity::Upstream)
            .rect
            .x;

        let mut rt = Runtime::new();
        let root = rt.mount(selectable);
        let mut layout = LayoutTree::new();
        let measurer = TextLayoutMeasurer::active();
        layout.sync_widget_tree(rt.widget_tree().unwrap());
        layout.compute(Constraints::bounded(400.0, 100.0), &measurer);

        dispatch_drag(&mut rt, root, (start_x + 1.0, mid_y), (end_x, mid_y));
        assert_eq!(sel_state.get().range(), Some((ww_start, mid_arabic)));

        // Re-check multi-segment BiDi selection rects on the exact same ShapedParagraph.
        let sel_rects = para.selection_rects(ww_start..mid_arabic);
        assert!(
            sel_rects.len() >= 2,
            "BiDi LTR+RTL selection must split into >= 2 visual rects, got {sel_rects:?}"
        );

        // MarkdownView exposes ShapedParagraph hit testing and selection rects per block.
        let md =
            MarkdownView::new("# iiWW\n\nParagraph with **WWWW** and `iiii`.").max_width(120.0);
        let shaped_blocks = md.shaped_paragraphs();
        assert_eq!(shaped_blocks.len(), 2);

        let heading = md.shaped_block(0).expect("heading shaped paragraph");
        let h_line = &heading.lines()[0];
        let h_mid_y = 0.5 * (h_line.top + h_line.bottom);
        let w_pos = "ii".len();
        let w_caret = heading.caret_rect(w_pos, TextLayoutAffinity::Downstream);
        let hit = md
            .hit_test_block(0, Point::new(w_caret.rect.x + 2.0, h_mid_y))
            .expect("heading hit");
        assert_eq!(hit.byte_offset, w_pos);
        assert!((hit.visual_x - w_caret.rect.x).abs() <= MAX_LOGICAL_PX_ERROR);

        let p_sel = md.selection_rects_for_block(1, 0.."Paragraph".len());
        assert!(!p_sel.is_empty());
        assert!(p_sel[0].rect.width > 0.0);
    });
}
