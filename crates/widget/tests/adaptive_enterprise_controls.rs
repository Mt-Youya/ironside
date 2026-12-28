use std::sync::Arc;

use ironside_core::component::{
    Event, Key, KeyboardEvent, Modifiers, PointerButton, PointerEvent, PointerEventKind,
    ScrollDelta, WheelEvent, WidgetNode,
};
use ironside_core::geometry::Size;
use ironside_core::scene::DrawCall;
use ironside_core::semantic::{SemanticKey, SemanticRole};
use ironside_core::style::CursorShape;
use ironside_core::text::TextEditor;
use ironside_core::types::WidgetId;
use ironside_core::viewport::{InputModality, ViewportClass, ViewportEnvironment};
use ironside_core::widget::{WidgetKind, WidgetTree};
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer, SceneBuilder};
use ironside_engine::runtime::Runtime;
use ironside_reactivity::signal;
use ironside_widget::{
    AdaptiveDestination, AdaptiveNavForm, AdaptiveScaffold, AdaptiveSheet, AdaptiveSheetMode,
    CodeEditor, ColumnPin, DockLayoutState, DockNode, DockPanelSpec, DockSplitAxis, DockWorkspace,
    HighlightSpan, HighlightTokenKind, PinnedColumnDef, PinnedVirtualTable, SelectionMode,
    SelectionModel, StreamingBlock, StreamingMarkdownState, StreamingMarkdownView,
    SyntaxHighlighter, compute_dual_axis_window, text,
};

fn all_widget_ids(tree: &WidgetTree) -> Vec<WidgetId> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_id()];
    while let Some(id) = stack.pop() {
        out.push(id);
        if let Some(w) = tree.get(id) {
            stack.extend(w.children().iter().copied());
        }
    }
    out
}

#[test]
fn adaptive_scaffold_and_sheet_switch_across_all_four_viewports_and_enforce_44lp_touch_targets() {
    let dests = vec![
        AdaptiveDestination::new("inbox", "Inbox", "I"),
        AdaptiveDestination::new("tasks", "Tasks", "T"),
        AdaptiveDestination::new("settings", "Settings", "S"),
    ];

    for (w, modality, expected_form, expected_sheet, expected_key) in [
        (
            390.0,
            InputModality::Touch,
            AdaptiveNavForm::BottomBar,
            AdaptiveSheetMode::BottomSheet,
            "adaptive/bottom_bar",
        ),
        (
            720.0,
            InputModality::Touch,
            AdaptiveNavForm::NavigationRail,
            AdaptiveSheetMode::BottomSheet,
            "adaptive/nav_rail",
        ),
        (
            1024.0,
            InputModality::Pointer,
            AdaptiveNavForm::Sidebar,
            AdaptiveSheetMode::ModalDialog,
            "adaptive/sidebar",
        ),
        (
            1440.0,
            InputModality::Keyboard,
            AdaptiveNavForm::Sidebar,
            AdaptiveSheetMode::ModalDialog,
            "adaptive/sidebar",
        ),
    ] {
        let env = ViewportEnvironment::from_size(Size::new(w, 800.0), modality);
        assert_eq!(
            AdaptiveNavForm::for_viewport(env.viewport_class),
            expected_form
        );
        assert_eq!(AdaptiveSheetMode::for_environment(env), expected_sheet);

        let active = signal("inbox".to_string());
        let mut rt = Runtime::new();
        rt.mount(
            AdaptiveScaffold::new(dests.clone(), active, |id, _| text(format!("Page: {id}")))
                .environment(env)
                .auxiliary_pane(|id, _| text(format!("Detail: {id}"))),
        );
        let mut layout = LayoutTree::new();
        layout.sync_widget_tree(rt.widget_tree().unwrap());
        layout.compute(
            Constraints::tight(Size::new(w, 800.0)),
            &MonospaceTextMeasurer::default(),
        );

        let tree = rt.widget_tree().unwrap();
        let mut found_nav = false;
        let mut min_tab_dim = f32::INFINITY;
        for id in all_widget_ids(tree) {
            if let Some(sem) = tree.get(id).and_then(|w| w.semantics()) {
                if sem.key.as_str() == expected_key {
                    found_nav = true;
                }
                if sem.role == SemanticRole::Tab
                    && let Some(g) = layout.geometry(id)
                {
                    min_tab_dim = min_tab_dim.min(g.rect.width.min(g.rect.height));
                }
            }
        }
        assert!(found_nav, "expected `{expected_key}` at width {w}");
        if modality == InputModality::Touch {
            assert!(
                min_tab_dim >= 44.0,
                "Touch modality nav target {min_tab_dim}lp must be >= 44lp"
            );
        }

        // AdaptiveSheet switches between BottomSheet and ModalDialog cleanly.
        let open = signal(true);
        let mut s_rt = Runtime::new();
        s_rt.mount(AdaptiveSheet::new("Inspect", open, |_| text("Sheet content")).environment(env));
        let sheet_dbg = format!("{:?}", s_rt.widget_tree().unwrap());
        match expected_sheet {
            AdaptiveSheetMode::BottomSheet => assert!(sheet_dbg.contains("adaptive/bottom_sheet")),
            AdaptiveSheetMode::ModalDialog => assert!(sheet_dbg.contains("adaptive/modal_dialog")),
        }
    }
    assert_eq!(ViewportClass::from_width(1440.0), ViewportClass::Large);
}

#[test]
fn selection_model_multiselect_reorder_and_pinned_dual_axis_virtual_table() {
    let mut sel = SelectionModel::new(SelectionMode::Multi);
    sel.select_single(1);
    sel.extend_range(4);
    assert_eq!(sel.len(), 4);
    sel.toggle_disjoint(2);
    assert!(!sel.is_selected(2));
    // Focus moved to 2 on toggle_disjoint(2); Shift+Down extends to 3.
    sel.move_focus(1, 10, true);
    assert!(sel.is_selected(3));

    // Drag reorder remaps selected indices alongside moved data rows.
    let mut items: Vec<&str> = vec!["a", "b", "c", "d", "e", "f"];
    sel.select_single(1); // "b"
    assert!(sel.drag_reorder(&mut items, 1, 4));
    assert_eq!(items[4], "b");
    assert!(sel.is_selected(4));

    sel.select_all(items.len());
    assert_eq!(sel.len(), items.len());

    // Pinned left + right columns with 100 center columns and 10,000 rows: dual-axis windowing
    // mounts only visible center columns and visible rows.
    let mut cols = vec![PinnedColumnDef::new("id", "ID", 80.0).pin(ColumnPin::Left)];
    for i in 0..100 {
        cols.push(PinnedColumnDef::new(
            format!("c{i}"),
            format!("Col {i}"),
            100.0,
        ));
    }
    cols.push(PinnedColumnDef::new("act", "Action", 90.0).pin(ColumnPin::Right));

    let win = compute_dual_axis_window(&cols, 10_000, 30.0, 600.0, 300.0, 2500.0, 6000.0, 2, 1);
    assert_eq!(win.left_pinned, vec![0]);
    assert_eq!(win.right_pinned, vec![101]);
    assert!(
        win.visible_center.len() <= 8,
        "center columns must virtualize horizontally"
    );
    assert!(
        win.visible_rows.len() <= 16,
        "rows must virtualize vertically"
    );

    // Mount PinnedVirtualTable and verify total node count stays tiny for 10,000 x 102 cells.
    let mut rt = Runtime::new();
    rt.mount(PinnedVirtualTable::new(
        cols,
        10_000,
        30.0,
        600.0,
        300.0,
        signal(2500.0),
        signal(6000.0),
        signal(sel),
        |r, c| format!("{r}:{c}"),
    ));
    assert!(
        rt.widget_tree().unwrap().len() < 500,
        "dual-axis virtualized table should mount only visible cells"
    );
}

struct SqlPluginHighlighter;

impl SyntaxHighlighter for SqlPluginHighlighter {
    fn language_id(&self) -> &str {
        "sql"
    }

    fn highlight_line(&self, _line_index: usize, line: &str) -> Vec<HighlightSpan> {
        let mut out = Vec::new();
        for kw in ["SELECT", "FROM", "WHERE"] {
            if let Some(pos) = line.find(kw) {
                out.push(HighlightSpan::new(
                    pos..pos + kw.len(),
                    HighlightTokenKind::Keyword,
                ));
            }
        }
        out
    }
}

#[test]
fn pluggable_syntax_highlighter_injects_custom_sql_grammar_into_code_editor() {
    let mut ed = TextEditor::new();
    ed.insert("SELECT id FROM orders WHERE total > 10");
    let mut rt = Runtime::new();
    rt.mount(
        CodeEditor::new(signal(ed))
            .highlighter(Arc::new(SqlPluginHighlighter))
            .show_line_numbers(true),
    );
    let tree_dbg = format!("{:?}", rt.widget_tree().unwrap());
    assert!(tree_dbg.contains("SELECT"));
    assert!(tree_dbg.contains("FROM"));
}

#[test]
fn streaming_markdown_appends_incrementally_without_quadratic_blowup_and_renders_inline_approval() {
    let mut md = StreamingMarkdownState::new();
    md.push_chunk("# Agent Plan\n\n");
    md.push_chunk("| Task | Status |\n| --- | --- |\n| Build | Ready |\n\n");
    md.push_chunk("- [x] Compile workspace\n- [ ] Deploy release\n\n");
    md.push_chunk("```rust\nfn main() { println!(\"hi\"); }\n```\n");
    md.push_chunk("[[slot:approval_42]]\n");

    // Stress-stream 2,000 incremental paragraphs and prove reparse bytes stay linear O(N), not O(N^2).
    let mut total_input = 0usize;
    for i in 0..2_000 {
        let chunk = format!("Streamed paragraph line #{i}.\n\n");
        total_input += chunk.len();
        md.push_chunk(&chunk);
    }
    md.finish();
    assert!(
        md.total_reparse_bytes() <= total_input * 3,
        "streaming markdown must stay O(N) incremental, reparsed {} vs input {}",
        md.total_reparse_bytes(),
        total_input
    );

    let blocks = md.blocks();
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, StreamingBlock::Table { .. }))
    );
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, StreamingBlock::TaskList(_)))
    );
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, StreamingBlock::CodeBlock { .. }))
    );
    assert!(
        blocks.iter().any(
            |b| matches!(b, StreamingBlock::InlineSlot { slot_id } if slot_id == "approval_42")
        )
    );

    // Render smaller interactive stream with copy-code callback and embedded Approval card button.
    let mut small = StreamingMarkdownState::new();
    small.push_chunk("```rust\nlet ok = true;\n```\n[[slot:approval_42]]\n");
    small.finish();

    let copied = signal(String::new());
    let copied_cb = copied;
    let approved = signal(false);
    let approved_cb = approved;

    let mut rt = Runtime::new();
    rt.mount(
        StreamingMarkdownView::new(signal(small))
            .on_copy_code(move |code| copied_cb.set(code.to_string()))
            .slot_renderer(move |slot_id, _| {
                if slot_id == "approval_42" {
                    WidgetNode::component(
                        ironside_widget::Button::new("Approve Action")
                            .semantic_key(SemanticKey::new("inline/approve_42").unwrap())
                            .on_click(approved_cb.setter(true)),
                    )
                } else {
                    text("unknown")
                }
            }),
    );

    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(
        Constraints::bounded(480.0, 600.0),
        &MonospaceTextMeasurer::default(),
    );

    // Click both the copy-code button and the embedded inline Approval button!
    let tree = rt.widget_tree().unwrap();
    let all_ids = all_widget_ids(tree);
    let copy_id = all_ids
        .iter()
        .copied()
        .find(|&id| {
            tree.get(id)
                .and_then(|w| w.semantics())
                .is_some_and(|s| s.key.as_str().ends_with("/copy"))
        })
        .expect("copy code button present");
    let approve_id = all_ids
        .iter()
        .copied()
        .find(|&id| {
            tree.get(id)
                .and_then(|w| w.semantics())
                .is_some_and(|s| s.key.as_str() == "inline/approve_42")
        })
        .expect("inline approval button present");

    for target_id in [copy_id, approve_id] {
        let g = layout.geometry(target_id).unwrap().rect;
        let p = (g.x + g.width * 0.5, g.y + g.height * 0.5);
        rt.dispatch_pointer(
            Some(target_id),
            PointerEvent::down(target_id, p, PointerButton::Left),
        )
        .unwrap();
    }
    assert_eq!(copied.get(), "let ok = true;");
    assert!(approved.get());
}

#[test]
fn pinned_virtual_table_scrolls_dual_axis_with_wheel_and_keys_and_renders_spacers() {
    let mut cols = vec![PinnedColumnDef::new("id", "ID", 80.0).pin(ColumnPin::Left)];
    for i in 0..98 {
        cols.push(PinnedColumnDef::new(
            format!("c{i}"),
            format!("Col {i}"),
            100.0,
        ));
    }
    cols.push(PinnedColumnDef::new("act", "Action", 90.0).pin(ColumnPin::Right));

    let scroll_x = signal(0.0f32);
    let scroll_y = signal(0.0f32);
    let selection = signal(SelectionModel::new(SelectionMode::Multi));

    let mut rt = Runtime::new();
    let root = rt.mount(PinnedVirtualTable::new(
        cols.clone(),
        500,
        30.0,
        600.0,
        300.0,
        scroll_x,
        scroll_y,
        selection,
        |r, c| format!("R{r}C{c}"),
    ));

    // Initial window starts at row 0 and first center columns.
    let init_dbg = format!("{:?}", rt.widget_tree().unwrap());
    assert!(init_dbg.contains("R0C0"));
    assert!(init_dbg.contains("R0C1"));
    assert!(!init_dbg.contains("R100C0"));

    // Vertical wheel scroll shifts scroll_y and visible row window.
    rt.dispatch_event(Event::Wheel(WheelEvent {
        widget_id: root,
        delta: ScrollDelta::Pixels(0.0, 3000.0),
        position: (120.0, 120.0),
        modifiers: Modifiers::default(),
    }))
    .unwrap();
    rt.update();
    assert!((scroll_y.get() - 3000.0).abs() < 1e-3);

    // Horizontal wheel scroll + Shift+vertical wheel both drive scroll_x.
    rt.dispatch_event(Event::Wheel(WheelEvent {
        widget_id: root,
        delta: ScrollDelta::Pixels(1500.0, 0.0),
        position: (120.0, 120.0),
        modifiers: Modifiers::default(),
    }))
    .unwrap();
    rt.dispatch_event(Event::Wheel(WheelEvent {
        widget_id: root,
        delta: ScrollDelta::Pixels(0.0, 500.0),
        position: (120.0, 120.0),
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    }))
    .unwrap();
    rt.update();
    assert!((scroll_x.get() - 2000.0).abs() < 1e-3);

    let expected_win =
        compute_dual_axis_window(&cols, 500, 30.0, 600.0, 300.0, 2000.0, 3000.0, 2, 1);
    assert!(expected_win.top_spacer_px > 0.0);
    assert!(expected_win.bottom_spacer_px > 0.0);
    assert!(expected_win.left_spacer_px > 0.0);
    assert!(expected_win.right_spacer_px > 0.0);

    let tree = rt.widget_tree().unwrap();
    let scrolled_dbg = format!("{tree:?}");
    assert!(scrolled_dbg.contains("R100C0"), "left pinned cell visible");
    assert!(
        scrolled_dbg.contains("R100C99"),
        "right pinned cell visible"
    );
    assert!(
        scrolled_dbg.contains("R100C21"),
        "scrolled center col visible"
    );
    assert!(
        !scrolled_dbg.contains("R0C0"),
        "offscreen top row unmounted"
    );
    assert!(
        !scrolled_dbg.contains("R100C1"),
        "offscreen left col unmounted"
    );

    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(tree);
    let measurer = MonospaceTextMeasurer::default();
    layout.compute(Constraints::bounded(600.0, 400.0), &measurer);

    // Assert real non-zero top/bottom/left/right spacers exist in the laid-out widget tree.
    let ids = all_widget_ids(tree);
    let has_top_spacer = ids.iter().any(|&id| {
        tree.get(id).is_some_and(|w| w.children().is_empty())
            && layout
                .geometry(id)
                .is_some_and(|g| (g.rect.height - expected_win.top_spacer_px).abs() < 0.5)
    });
    let has_bottom_spacer = ids.iter().any(|&id| {
        tree.get(id).is_some_and(|w| w.children().is_empty())
            && layout
                .geometry(id)
                .is_some_and(|g| (g.rect.height - expected_win.bottom_spacer_px).abs() < 0.5)
    });
    let has_left_spacer = ids.iter().any(|&id| {
        tree.get(id).is_some_and(|w| w.children().is_empty())
            && layout
                .geometry(id)
                .is_some_and(|g| (g.rect.width - expected_win.left_spacer_px).abs() < 0.5)
    });
    let has_right_spacer = ids.iter().any(|&id| {
        tree.get(id).is_some_and(|w| w.children().is_empty())
            && layout
                .geometry(id)
                .is_some_and(|g| (g.rect.width - expected_win.right_spacer_px).abs() < 0.5)
    });
    assert!(
        has_top_spacer,
        "top_spacer_px must be present in layout tree"
    );
    assert!(
        has_bottom_spacer,
        "bottom_spacer_px must be present in layout tree"
    );
    assert!(
        has_left_spacer,
        "left_spacer_px must be present in layout tree"
    );
    assert!(
        has_right_spacer,
        "right_spacer_px must be present in layout tree"
    );

    // Verify RenderScene keeps left pinned column on left and right pinned column on right.
    let scene = SceneBuilder::build(tree, &layout);
    let left_pinned_x = scene.draw_calls.iter().find_map(|dc| match dc {
        DrawCall::Text { text, position, .. } if text == "R100C0" => Some(position.x),
        _ => None,
    });
    let right_pinned_x = scene.draw_calls.iter().find_map(|dc| match dc {
        DrawCall::Text { text, position, .. } if text == "R100C99" => Some(position.x),
        _ => None,
    });
    assert!(
        left_pinned_x.is_some_and(|x| x < 80.0),
        "left pinned column must stay pinned at left edge, got {left_pinned_x:?}"
    );
    assert!(
        right_pinned_x.is_some_and(|x| x >= 500.0),
        "right pinned column must stay pinned at right edge, got {right_pinned_x:?}"
    );

    // Keyboard navigation: ArrowRight scrolls X; ArrowDown + Shift+ArrowDown multi-selects rows.
    rt.set_focus(Some(root)).unwrap();
    rt.dispatch_event(Event::Keyboard(KeyboardEvent {
        widget_id: root,
        key: Key::ArrowRight,
        modifiers: Modifiers::default(),
    }))
    .unwrap();
    assert!(scroll_x.get() > 2000.0);

    rt.dispatch_event(Event::Keyboard(KeyboardEvent {
        widget_id: root,
        key: Key::ArrowDown,
        modifiers: Modifiers::default(),
    }))
    .unwrap();
    rt.dispatch_event(Event::Keyboard(KeyboardEvent {
        widget_id: root,
        key: Key::ArrowDown,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    }))
    .unwrap();
    assert_eq!(selection.get().len(), 2);

    // Wheel scroll clamping at [0, max_scroll].
    rt.dispatch_event(Event::Wheel(WheelEvent {
        widget_id: root,
        delta: ScrollDelta::Pixels(-999_999.0, -999_999.0),
        position: (120.0, 120.0),
        modifiers: Modifiers::default(),
    }))
    .unwrap();
    assert_eq!(scroll_x.get(), 0.0);
    assert_eq!(scroll_y.get(), 0.0);

    let max_x = 98.0 * 100.0 - (600.0 - 80.0 - 90.0);
    let max_y = 500.0 * 30.0 - 300.0;
    rt.dispatch_event(Event::Wheel(WheelEvent {
        widget_id: root,
        delta: ScrollDelta::Pixels(999_999.0, 999_999.0),
        position: (120.0, 120.0),
        modifiers: Modifiers::default(),
    }))
    .unwrap();
    assert!((scroll_x.get() - max_x).abs() < 1e-2);
    assert!((scroll_y.get() - max_y).abs() < 1e-2);
}

#[test]
fn streaming_markdown_renders_inline_bold_italic_code_and_strikethrough_spans() {
    let md_state = signal(StreamingMarkdownState::new());
    md_state.update(|md| {
        md.push_chunk("Use **bold**, *italic*, `code_fn()`, and ~~old~~.\n\n");
        md.push_chunk("- Bullet with **strong** and `cli`\n\n");
        md.push_chunk("- [x] Task with *emphasis* and `ok`\n\n");
        md.push_chunk("| Col | Spec |\n| --- | --- |\n| **Key** | `val` |\n\n");
        md.finish();
    });

    let mut rt = Runtime::new();
    rt.mount(StreamingMarkdownView::new(md_state));
    let tree = rt.widget_tree().unwrap();

    let mut all_spans = Vec::new();
    for id in all_widget_ids(tree) {
        if let Some(w) = tree.get(id)
            && let WidgetKind::RichText(spans) = w.kind()
        {
            all_spans.extend(spans.iter().cloned());
        }
    }
    assert!(
        all_spans.iter().any(|s| s.text == "bold" && s.style.bold),
        "paragraph bold span missing: {all_spans:?}"
    );
    assert!(
        all_spans
            .iter()
            .any(|s| s.text == "italic" && s.style.italic),
        "paragraph italic span missing"
    );
    assert!(
        all_spans.iter().any(|s| s.text == "code_fn()"
            && s.style.monospace
            && s.style.background_color.is_some()),
        "paragraph inline code span missing"
    );
    assert!(
        all_spans
            .iter()
            .any(|s| s.text == "old" && s.style.strikethrough),
        "paragraph strikethrough span missing"
    );
    assert!(all_spans.iter().any(|s| s.text == "strong" && s.style.bold));
    assert!(
        all_spans
            .iter()
            .any(|s| s.text == "cli" && s.style.monospace)
    );
    assert!(
        all_spans
            .iter()
            .any(|s| s.text == "emphasis" && s.style.italic)
    );
    assert!(
        all_spans
            .iter()
            .any(|s| s.text == "val" && s.style.monospace)
    );

    // No raw inline Markdown delimiters leak into rendered spans.
    for span in &all_spans {
        assert!(
            !span.text.contains("**"),
            "raw ** leaked in {:?}",
            span.text
        );
        assert!(!span.text.contains('`'), "raw ` leaked in {:?}", span.text);
        assert!(
            !span.text.contains("~~"),
            "raw ~~ leaked in {:?}",
            span.text
        );
    }

    // Verify RenderScene carries Bold/Italic modifiers and Monospace font_family + code bg rect.
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(tree);
    let measurer = MonospaceTextMeasurer::default();
    layout.compute(Constraints::bounded(500.0, 600.0), &measurer);
    let scene = SceneBuilder::build(tree, &layout);

    let find_text_idx = |needle: &str| {
        scene
            .draw_calls
            .iter()
            .position(|dc| matches!(dc, DrawCall::Text { text, .. } if text == needle))
    };
    let bold_idx = find_text_idx("bold").expect("bold draw call");
    let italic_idx = find_text_idx("italic").expect("italic draw call");
    let code_idx = find_text_idx("code_fn()").expect("code draw call");
    let strike_idx = find_text_idx("old").expect("strike draw call");

    assert!(
        scene
            .text_modifiers
            .iter()
            .any(|(i, m)| *i == bold_idx && m.bold)
    );
    assert!(
        scene
            .text_modifiers
            .iter()
            .any(|(i, m)| *i == italic_idx && m.italic)
    );
    assert!(
        scene
            .text_modifiers
            .iter()
            .any(|(i, m)| *i == strike_idx && m.strikethrough)
    );
    assert!(
        scene
            .text_styles
            .iter()
            .any(|(i, st)| { *i == code_idx && st.font_family.as_deref() == Some("monospace") })
    );
    // Code span emits a background Rectangle immediately before its Text draw call.
    assert!(
        code_idx > 0 && matches!(scene.draw_calls[code_idx - 1], DrawCall::Rectangle { .. }),
        "inline code span must paint background rectangle"
    );
}

fn find_split_ratio(node: &DockNode, target: &str) -> Option<f32> {
    match node {
        DockNode::Tabs { .. } => None,
        DockNode::Split {
            split_id,
            ratio,
            first,
            second,
            ..
        } => {
            if split_id == target {
                Some(*ratio)
            } else {
                find_split_ratio(first, target).or_else(|| find_split_ratio(second, target))
            }
        }
    }
}

#[test]
fn dock_workspace_split_handle_drag_resizes_horizontal_and_vertical_panes() {
    let measurer = MonospaceTextMeasurer::default();

    // 1. Horizontal split drag resize.
    let h_state = signal(DockLayoutState::new(DockNode::split(
        "main_h",
        DockSplitAxis::Horizontal,
        0.5,
        DockNode::tabs("left", vec![DockPanelSpec::new("files", "Files")]),
        DockNode::tabs("right", vec![DockPanelSpec::new("editor", "Editor")]),
    )));
    let last_cb = signal(Option::<(String, f32)>::None);

    let mut rt = Runtime::new();
    rt.mount(
        DockWorkspace::new(h_state, |id, _| text(format!("Panel {id}")))
            .on_split_resize(move |sid, r| last_cb.set(Some((sid.to_string(), r)))),
    );
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Constraints::tight(Size::new(800.0, 600.0)), &measurer);

    let tree = rt.widget_tree().unwrap();
    let handle_id = all_widget_ids(tree)
        .into_iter()
        .find(|&id| {
            tree.get(id)
                .and_then(|w| w.semantics())
                .is_some_and(|s| s.key.as_str() == "dock/split/main_h/handle")
        })
        .expect("horizontal split handle present");
    let handle_widget = tree.get(handle_id).unwrap();
    assert_eq!(
        handle_widget.semantics().unwrap().role,
        SemanticRole::Separator
    );
    assert_eq!(
        handle_widget.style().and_then(|s| s.cursor),
        Some(CursorShape::ColResize)
    );

    let split_container_id = handle_widget.parent().expect("split container parent");
    let split_children = tree.get(split_container_id).unwrap().children().to_vec();
    assert_eq!(split_children.len(), 3);
    let first_w_before = layout.geometry(split_children[0]).unwrap().rect.width;
    let second_w_before = layout.geometry(split_children[2]).unwrap().rect.width;
    assert!((first_w_before - second_w_before).abs() < 1.0);

    let handle_rect = layout.geometry(handle_id).unwrap().rect;
    let start_x = handle_rect.x + handle_rect.width * 0.5;
    let start_y = handle_rect.y + handle_rect.height * 0.5;
    let drag_dx = 158.8; // +0.20 of 794px usable width

    rt.dispatch_pointer_with_layout(
        &layout,
        Some(handle_id),
        PointerEvent::down(handle_id, (start_x, start_y), PointerButton::Left),
    )
    .unwrap();
    let mut move_ev =
        PointerEvent::down(handle_id, (start_x + drag_dx, start_y), PointerButton::Left);
    move_ev.kind = PointerEventKind::Move;
    rt.dispatch_pointer_with_layout(&layout, None, move_ev)
        .unwrap();
    let mut up_ev =
        PointerEvent::down(handle_id, (start_x + drag_dx, start_y), PointerButton::Left);
    up_ev.kind = PointerEventKind::Up;
    rt.dispatch_pointer_with_layout(&layout, None, up_ev)
        .unwrap();
    rt.update();

    let new_ratio = find_split_ratio(&h_state.get().root, "main_h").unwrap();
    assert!(
        (new_ratio - 0.70).abs() < 0.02,
        "expected horizontal split ratio ~0.70, got {new_ratio}"
    );
    assert!(
        last_cb
            .get()
            .is_some_and(|(sid, r)| sid == "main_h" && (r - new_ratio).abs() < 1e-4)
    );

    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Constraints::tight(Size::new(800.0, 600.0)), &measurer);
    let tree_after = rt.widget_tree().unwrap();
    let children_after = tree_after.get(split_container_id).unwrap().children();
    let first_w_after = layout.geometry(children_after[0]).unwrap().rect.width;
    let second_w_after = layout.geometry(children_after[2]).unwrap().rect.width;
    assert!(
        first_w_after > first_w_before + 140.0,
        "first pane width must grow after drag: {first_w_before} -> {first_w_after}"
    );
    assert!(
        second_w_after < second_w_before - 140.0,
        "second pane width must shrink after drag: {second_w_before} -> {second_w_after}"
    );

    // Extreme drag clamps ratio to [0.15, 0.85].
    let hr2 = layout.geometry(handle_id).unwrap().rect;
    let sx2 = hr2.x + hr2.width * 0.5;
    let sy2 = hr2.y + hr2.height * 0.5;
    rt.dispatch_pointer_with_layout(
        &layout,
        Some(handle_id),
        PointerEvent::down(handle_id, (sx2, sy2), PointerButton::Left),
    )
    .unwrap();
    let mut clamp_hi = PointerEvent::down(handle_id, (sx2 + 2000.0, sy2), PointerButton::Left);
    clamp_hi.kind = PointerEventKind::Move;
    rt.dispatch_pointer_with_layout(&layout, None, clamp_hi)
        .unwrap();
    assert!((find_split_ratio(&h_state.get().root, "main_h").unwrap() - 0.85).abs() < 1e-4);

    let mut clamp_lo = PointerEvent::down(handle_id, (sx2 - 2000.0, sy2), PointerButton::Left);
    clamp_lo.kind = PointerEventKind::Move;
    rt.dispatch_pointer_with_layout(&layout, None, clamp_lo)
        .unwrap();
    assert!((find_split_ratio(&h_state.get().root, "main_h").unwrap() - 0.15).abs() < 1e-4);

    let mut up2 = PointerEvent::down(handle_id, (sx2 - 2000.0, sy2), PointerButton::Left);
    up2.kind = PointerEventKind::Up;
    rt.dispatch_pointer_with_layout(&layout, None, up2).unwrap();

    // 2. Vertical split drag resize.
    let v_state = signal(DockLayoutState::new(DockNode::split(
        "main_v",
        DockSplitAxis::Vertical,
        0.5,
        DockNode::tabs("top", vec![DockPanelSpec::new("code", "Code")]),
        DockNode::tabs("bottom", vec![DockPanelSpec::new("term", "Terminal")]),
    )));
    let mut v_rt = Runtime::new();
    v_rt.mount(DockWorkspace::new(v_state, |id, _| {
        text(format!("Pane {id}"))
    }));
    let mut v_layout = LayoutTree::new();
    v_layout.sync_widget_tree(v_rt.widget_tree().unwrap());
    v_layout.compute(Constraints::tight(Size::new(800.0, 600.0)), &measurer);

    let v_tree = v_rt.widget_tree().unwrap();
    let v_handle_id = all_widget_ids(v_tree)
        .into_iter()
        .find(|&id| {
            v_tree
                .get(id)
                .and_then(|w| w.semantics())
                .is_some_and(|s| s.key.as_str() == "dock/split/main_v/handle")
        })
        .expect("vertical split handle present");
    assert_eq!(
        v_tree
            .get(v_handle_id)
            .unwrap()
            .style()
            .and_then(|s| s.cursor),
        Some(CursorShape::RowResize)
    );
    let v_container_id = v_tree.get(v_handle_id).unwrap().parent().unwrap();
    let v_children = v_tree.get(v_container_id).unwrap().children().to_vec();
    let top_h_before = v_layout.geometry(v_children[0]).unwrap().rect.height;
    let bot_h_before = v_layout.geometry(v_children[2]).unwrap().rect.height;

    let vhr = v_layout.geometry(v_handle_id).unwrap().rect;
    let vx = vhr.x + vhr.width * 0.5;
    let vy = vhr.y + vhr.height * 0.5;
    v_rt.dispatch_pointer_with_layout(
        &v_layout,
        Some(v_handle_id),
        PointerEvent::down(v_handle_id, (vx, vy), PointerButton::Left),
    )
    .unwrap();
    let mut v_move = PointerEvent::down(v_handle_id, (vx, vy + 118.8), PointerButton::Left);
    v_move.kind = PointerEventKind::Move;
    v_rt.dispatch_pointer_with_layout(&v_layout, None, v_move)
        .unwrap();
    let mut v_up = PointerEvent::down(v_handle_id, (vx, vy + 118.8), PointerButton::Left);
    v_up.kind = PointerEventKind::Up;
    v_rt.dispatch_pointer_with_layout(&v_layout, None, v_up)
        .unwrap();
    v_rt.update();

    let v_ratio = find_split_ratio(&v_state.get().root, "main_v").unwrap();
    assert!(
        (v_ratio - 0.70).abs() < 0.02,
        "expected vertical split ratio ~0.70, got {v_ratio}"
    );
    v_layout.sync_widget_tree(v_rt.widget_tree().unwrap());
    v_layout.compute(Constraints::tight(Size::new(800.0, 600.0)), &measurer);
    let v_children_after = v_rt
        .widget_tree()
        .unwrap()
        .get(v_container_id)
        .unwrap()
        .children();
    let top_h_after = v_layout.geometry(v_children_after[0]).unwrap().rect.height;
    let bot_h_after = v_layout.geometry(v_children_after[2]).unwrap().rect.height;
    assert!(top_h_after > top_h_before + 100.0);
    assert!(bot_h_after < bot_h_before - 100.0);
}
