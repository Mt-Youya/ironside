use std::sync::Arc;

use ironside_core::component::{PointerButton, PointerEvent, WidgetNode};
use ironside_core::geometry::Size;
use ironside_core::semantic::{SemanticKey, SemanticRole};
use ironside_core::text::TextEditor;
use ironside_core::types::WidgetId;
use ironside_core::viewport::{InputModality, ViewportClass, ViewportEnvironment};
use ironside_core::widget::WidgetTree;
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer};
use ironside_engine::runtime::Runtime;
use ironside_reactivity::signal;
use ironside_widget::{
    AdaptiveDestination, AdaptiveNavForm, AdaptiveScaffold, AdaptiveSheet, AdaptiveSheetMode,
    CodeEditor, ColumnPin, HighlightSpan, HighlightTokenKind, PinnedColumnDef, PinnedVirtualTable,
    SelectionMode, SelectionModel, StreamingBlock, StreamingMarkdownState, StreamingMarkdownView,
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
    let copied_cb = copied.clone();
    let approved = signal(false);
    let approved_cb = approved.clone();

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
