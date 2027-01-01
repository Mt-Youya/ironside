//! WPT-style conformance & regression tests for `docs/W3C-WIDGET-CONTRACT.md`.

use ironside_core::component::{
    BuildContext, Component, Event, ImeEvent, ImeEventKind, Key, Modifiers, PointerButton,
    PointerEvent, PointerEventKind, WidgetNode,
};
use ironside_core::geometry::{Point, Rect, Size};
use ironside_core::style::{
    Border, BorderStyle, CaretShape, Color, FlexAlign, FlexDirection, FlexLayout, LayoutMode,
    StateStyle, Style,
};
use ironside_core::text::TextEditor;
use ironside_core::types::WidgetId;
use ironside_core::widget::{WidgetKind, WidgetTree};
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer};
use ironside_engine::runtime::Runtime;
use ironside_reactivity::{Signal, signal};
use ironside_widget::test_seam::UiTestHarness;
use ironside_widget::{
    Button, ButtonVariant, Checkbox, CodeEditor, CodeLanguage, DatePicker, FormRow, FormSection,
    NumberInput, Select, SelectOption, SimpleDate, Slider, TextInput, current_theme_tokens,
};

fn walk_ids(tree: &WidgetTree) -> Vec<WidgetId> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_id()];
    while let Some(id) = stack.pop() {
        out.push(id);
        if let Some(w) = tree.get(id) {
            for &child in w.children().iter().rev() {
                stack.push(child);
            }
        }
    }
    out
}

fn find_widget_by_text(h: &UiTestHarness, label: &str) -> WidgetId {
    let tree = h.runtime().widget_tree().expect("widget tree");
    walk_ids(tree)
        .into_iter()
        .find(
            |&id| matches!(tree.get(id).map(|w| w.kind()), Some(WidgetKind::Text(t)) if t == label),
        )
        .unwrap_or_else(|| panic!("text widget '{label}' not found"))
}

fn parent_of(h: &UiTestHarness, id: WidgetId) -> WidgetId {
    h.runtime()
        .widget_tree()
        .expect("widget tree")
        .get(id)
        .and_then(|w| w.parent())
        .expect("parent widget")
}

struct ToolbarRow {
    num: Signal<f64>,
}

impl Component for ToolbarRow {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::component(Button::new("Neutral")),
            WidgetNode::component(Button::primary("Save")),
            WidgetNode::component(Button::destructive("Delete")),
            WidgetNode::component(NumberInput::new(self.num, 0.0, 999.0)),
            WidgetNode::text("Sibling"),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                cross_align: FlexAlign::Center,
                gap: 8.0,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}

#[test]
fn button_variants_match_w3c_defaults_and_state_transitions_cause_zero_layout_shift() {
    let num = signal(32.0_f64);
    let mut h = UiTestHarness::mount(ToolbarRow { num }, Size::new(640.0, 120.0));
    let tokens = current_theme_tokens();

    let neutral_text = find_widget_by_text(&h, "Neutral");
    let neutral_btn = parent_of(&h, neutral_text);
    let primary_btn = parent_of(&h, find_widget_by_text(&h, "Save"));
    let destructive_btn = parent_of(&h, find_widget_by_text(&h, "Delete"));
    let sibling_text = find_widget_by_text(&h, "Sibling");

    let tree = h.runtime().widget_tree().expect("tree");
    let neutral_style = tree
        .get(neutral_btn)
        .expect("neutral")
        .style()
        .expect("style");
    assert_eq!(neutral_style.background_color, Some(tokens.surface_control));
    assert_eq!(neutral_style.color, Some(tokens.text_primary));
    assert_eq!(neutral_style.flex_shrink, Some(0.0));

    let primary_style = tree
        .get(primary_btn)
        .expect("primary")
        .style()
        .expect("style");
    assert_eq!(primary_style.background_color, Some(tokens.accent_primary));
    assert_eq!(primary_style.color, Some(tokens.text_on_accent));

    let destructive_style = tree
        .get(destructive_btn)
        .expect("destructive")
        .style()
        .expect("style");
    assert_eq!(
        destructive_style.background_color,
        Some(tokens.status_danger)
    );
    assert_eq!(destructive_style.color, Some(tokens.text_on_accent));
    assert_eq!(ButtonVariant::default(), ButtonVariant::Default);

    let baseline_btn = h.layout().geometry(neutral_btn).expect("btn geom").rect;
    let baseline_primary = h.layout().geometry(primary_btn).expect("primary geom").rect;
    let baseline_sibling = h
        .layout()
        .geometry(sibling_text)
        .expect("sibling geom")
        .rect;

    // 1. Focus transition via Tab.
    h.press_key(Key::Tab, Modifiers::default()).unwrap();
    assert_eq!(
        h.layout().geometry(neutral_btn).unwrap().rect,
        baseline_btn,
        "focus must not shift target Button rect"
    );
    assert_eq!(
        h.layout().geometry(primary_btn).unwrap().rect,
        baseline_primary,
        "focus must not shift sibling Primary Button rect"
    );
    assert_eq!(
        h.layout().geometry(sibling_text).unwrap().rect,
        baseline_sibling,
        "focus must not shift sibling text rect"
    );

    // 2. Hover transition.
    let center = (
        baseline_btn.x + baseline_btn.width * 0.5,
        baseline_btn.y + baseline_btn.height * 0.5,
    );
    let mut hover = PointerEvent::down(neutral_btn, center, PointerButton::Left);
    hover.kind = PointerEventKind::Move;
    h.runtime_mut()
        .dispatch_pointer(Some(neutral_btn), hover)
        .unwrap();
    h.update();
    assert_eq!(
        h.layout().geometry(neutral_btn).unwrap().rect,
        baseline_btn,
        "hover must not shift target Button rect"
    );
    assert_eq!(
        h.layout().geometry(sibling_text).unwrap().rect,
        baseline_sibling,
        "hover must not shift sibling rect"
    );

    // 3. Active (pointer down) and release (pointer up) transitions.
    let down = PointerEvent::down(neutral_btn, center, PointerButton::Left);
    h.runtime_mut()
        .dispatch_pointer(Some(neutral_btn), down)
        .unwrap();
    h.update();
    assert_eq!(
        h.layout().geometry(neutral_btn).unwrap().rect,
        baseline_btn,
        "pressed state must not shift target Button rect"
    );
    assert_eq!(
        h.layout().geometry(sibling_text).unwrap().rect,
        baseline_sibling,
        "pressed state must not shift sibling rect"
    );

    let mut up = PointerEvent::down(neutral_btn, center, PointerButton::Left);
    up.kind = PointerEventKind::Up;
    h.runtime_mut()
        .dispatch_pointer(Some(neutral_btn), up)
        .unwrap();
    h.update();
    assert_eq!(
        h.layout().geometry(sibling_text).unwrap().rect,
        baseline_sibling,
        "pointer up must not shift sibling rect"
    );
}

struct NarrowContainerStress {
    num: Signal<f64>,
}

impl Component for NarrowContainerStress {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::text("Long competing toolbar title").with_style(Style {
                flex_grow: Some(1.0),
                min_width: Some(0.0),
                ..Style::default()
            }),
            WidgetNode::component(NumberInput::new(self.num, 0.0, 999.0)),
            WidgetNode::component(Button::new("Apply")),
        ])
        .with_style(Style {
            width: Some(180.0),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                cross_align: FlexAlign::Center,
                gap: 6.0,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}

#[test]
fn narrow_container_never_crushes_number_input_or_button_labels() {
    let num = signal(32.0_f64);
    let h = UiTestHarness::mount(NarrowContainerStress { num }, Size::new(180.0, 120.0));

    let num_text = find_widget_by_text(&h, "32");
    let num_rect = h.layout().geometry(num_text).expect("number rect").rect;
    assert!(
        num_rect.width >= 36.0,
        "NumberInput value slot must preserve min_width >= 36.0, got {:.2}",
        num_rect.width
    );
    assert!(
        num_rect.height <= 30.0,
        "NumberInput value '32' must stay single-line, got height {:.2}",
        num_rect.height
    );

    let btn_text = find_widget_by_text(&h, "Apply");
    let btn_id = parent_of(&h, btn_text);
    let btn_rect = h.layout().geometry(btn_id).expect("btn rect").rect;
    let btn_text_rect = h.layout().geometry(btn_text).expect("btn text rect").rect;
    assert!(
        btn_text_rect.height <= 30.0,
        "Button label 'Apply' must not crush into vertical stack, btn_rect={btn_rect:?}, btn_text_rect={btn_text_rect:?}"
    );
}

struct CodeHost {
    editor: Signal<TextEditor>,
}

impl Component for CodeHost {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::component(
            CodeEditor::new(self.editor)
                .language(CodeLanguage::Rust)
                .width(420.0)
                .height(160.0),
        )
    }
}

fn find_caret_id(h: &UiTestHarness) -> WidgetId {
    let tree = h.runtime().widget_tree().expect("tree");
    walk_ids(tree)
        .into_iter()
        .find(|&id| {
            tree.get(id)
                .and_then(|w| w.style())
                .and_then(|s| s.caret_shape)
                == Some(CaretShape::Bar)
        })
        .expect("caret widget")
}

#[test]
fn code_editor_caret_movement_never_splits_or_shifts_text_layout() {
    let editor = signal(TextEditor::with_text(
        "let value = 42;\nprintln!(\"{value}\");",
    ));
    let mut h = UiTestHarness::mount(CodeHost { editor }, Size::new(480.0, 220.0));
    h.press_key(Key::Tab, Modifiers::default()).unwrap();

    let capture = |h: &UiTestHarness| -> (usize, Rect<f32>, f32) {
        let caret_id = find_caret_id(h);
        let tree = h.runtime().widget_tree().expect("tree");
        let row = tree
            .get(caret_id)
            .and_then(|w| w.parent())
            .expect("code cell");
        let mut rich_count = 0usize;
        let mut rich_rect = None;
        for &cid in tree.get(row).expect("row").children() {
            if matches!(
                tree.get(cid).map(|w| w.kind()),
                Some(WidgetKind::RichText(_))
            ) {
                rich_count += 1;
                rich_rect = h.layout().geometry(cid).map(|g| g.rect);
            }
        }
        let caret_x = h.layout().geometry(caret_id).expect("caret geom").rect.x;
        (rich_count, rich_rect.expect("rich rect"), caret_x)
    };

    editor.update(|ed| ed.set_cursor_at_byte(0, false));
    h.update();
    let (count_0, rect_0, x_0) = capture(&h);
    assert_eq!(
        count_0, 1,
        "focused code line must remain a single unsplit node"
    );

    editor.update(|ed| ed.set_cursor_at_byte(9, false));
    h.update();
    let (count_mid, rect_mid, x_mid) = capture(&h);
    assert_eq!(
        count_mid, 1,
        "caret at mid-line must not split syntax-highlighted run"
    );
    assert_eq!(
        rect_mid, rect_0,
        "moving CodeEditor caret must cause zero text layout shift"
    );
    assert!(x_mid > x_0, "caret overlay must advance horizontally");

    editor.update(|ed| ed.set_cursor_at_byte(15, false));
    h.update();
    let (count_end, rect_end, x_end) = capture(&h);
    assert_eq!(count_end, 1);
    assert_eq!(rect_end, rect_0);
    assert!(x_end > x_mid);
}

struct CaptureHost {
    editor: Signal<TextEditor>,
    code: Signal<TextEditor>,
    slider: Signal<f32>,
}

impl Component for CaptureHost {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::component(TextInput::new(self.editor).width(220.0)),
            WidgetNode::component(CodeEditor::new(self.code).width(220.0).height(60.0)),
            WidgetNode::component(Slider::new(self.slider, 0.0, 100.0).width(200.0)),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 12.0,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}

#[test]
fn pointer_capture_retains_drag_outside_bounds_for_text_input_code_editor_and_slider() {
    let editor = signal(TextEditor::with_text("hello pointer capture"));
    let code = signal(TextEditor::with_text("let captured = true;"));
    let slider = signal(10.0_f32);

    let mut rt = Runtime::new();
    let root = rt.mount(CaptureHost {
        editor,
        code,
        slider,
    });
    let mut layout = LayoutTree::new();
    let measurer = MonospaceTextMeasurer::default();
    let sync_layout = |rt: &Runtime, layout: &mut LayoutTree| {
        if let Some(tree) = rt.widget_tree() {
            layout.sync_widget_tree(tree);
            layout.compute(Constraints::tight(Size::new(320.0, 260.0)), &measurer);
        }
    };
    sync_layout(&rt, &mut layout);

    let children = rt
        .widget_tree()
        .unwrap()
        .get(root)
        .unwrap()
        .children()
        .to_vec();
    let (input_id, code_id, slider_id) = (children[0], children[1], children[2]);

    // 1. TextInput drag outside bounds.
    let input_rect = layout.geometry(input_id).unwrap().rect;
    let start = Point::new(input_rect.x + 14.0, input_rect.y + 14.0);
    rt.dispatch_pointer_with_layout(
        &layout,
        Some(input_id),
        PointerEvent::down(input_id, (start.x, start.y), PointerButton::Left),
    )
    .unwrap();
    assert_eq!(rt.pointer_capture(0), Some(input_id));

    let mut move_outside = PointerEvent::down(
        root,
        (input_rect.x + 500.0, input_rect.y + 200.0),
        PointerButton::Left,
    );
    move_outside.kind = PointerEventKind::Move;
    rt.dispatch_pointer_with_layout(&layout, Some(root), move_outside)
        .unwrap();
    assert!(
        editor.get().has_selection(),
        "dragging pointer outside TextInput must extend selection via pointer capture"
    );

    let mut up = PointerEvent::down(
        root,
        (input_rect.x + 500.0, input_rect.y + 200.0),
        PointerButton::Left,
    );
    up.kind = PointerEventKind::Up;
    rt.dispatch_pointer_with_layout(&layout, Some(root), up)
        .unwrap();
    assert_eq!(rt.pointer_capture(0), None);

    // 2. CodeEditor drag outside bounds.
    let code_rect = layout.geometry(code_id).unwrap().rect;
    rt.dispatch_pointer_with_layout(
        &layout,
        Some(code_id),
        PointerEvent::down(
            code_id,
            (code_rect.x + 40.0, code_rect.y + 16.0),
            PointerButton::Left,
        ),
    )
    .unwrap();
    assert_eq!(rt.pointer_capture(0), Some(code_id));

    let mut code_move = PointerEvent::down(
        root,
        (code_rect.x + 500.0, code_rect.y + 200.0),
        PointerButton::Left,
    );
    code_move.kind = PointerEventKind::Move;
    rt.dispatch_pointer_with_layout(&layout, Some(root), code_move)
        .unwrap();
    assert!(
        code.get().has_selection(),
        "dragging pointer outside CodeEditor must extend selection via pointer capture"
    );
    let mut code_up = PointerEvent::down(
        root,
        (code_rect.x + 500.0, code_rect.y + 200.0),
        PointerButton::Left,
    );
    code_up.kind = PointerEventKind::Up;
    rt.dispatch_pointer_with_layout(&layout, Some(root), code_up)
        .unwrap();
    assert_eq!(rt.pointer_capture(0), None);

    // 3. Slider drag outside bounds.
    let slider_rect = layout.geometry(slider_id).unwrap().rect;
    rt.dispatch_pointer_with_layout(
        &layout,
        Some(slider_id),
        PointerEvent::down(
            slider_id,
            (slider_rect.x + 20.0, slider_rect.y + 6.0),
            PointerButton::Left,
        ),
    )
    .unwrap();
    assert_eq!(rt.pointer_capture(0), Some(slider_id));

    let mut slider_move = PointerEvent::down(
        root,
        (slider_rect.x + 400.0, slider_rect.y + 150.0),
        PointerButton::Left,
    );
    slider_move.kind = PointerEventKind::Move;
    rt.dispatch_pointer_with_layout(&layout, Some(root), slider_move)
        .unwrap();
    assert!(
        (slider.get() - 100.0).abs() < 1e-3,
        "dragging slider outside bounds must clamp to max via pointer capture, got {}",
        slider.get()
    );
    let mut slider_up = PointerEvent::down(
        root,
        (slider_rect.x + 400.0, slider_rect.y + 150.0),
        PointerButton::Left,
    );
    slider_up.kind = PointerEventKind::Up;
    rt.dispatch_pointer_with_layout(&layout, Some(root), slider_up)
        .unwrap();
    assert_eq!(rt.pointer_capture(0), None);
}

#[test]
fn text_input_ime_preedit_blocks_submit_and_clamps_non_boundary_cursor() {
    let editor = signal(TextEditor::with_text("hello"));
    let submitted = signal(0_usize);

    struct SubmitHost {
        editor: Signal<TextEditor>,
        submitted: Signal<usize>,
    }
    impl Component for SubmitHost {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            let sub = self.submitted;
            WidgetNode::component(
                TextInput::new(self.editor)
                    .width(200.0)
                    .on_submit(move |_| sub.update(|n| *n += 1)),
            )
        }
    }

    let mut h = UiTestHarness::mount(SubmitHost { editor, submitted }, Size::new(300.0, 120.0));
    let input_id = h
        .runtime()
        .widget_tree()
        .unwrap()
        .get(h.root_id())
        .unwrap()
        .children()[0];
    let _ = h.runtime_mut().set_focus(Some(input_id));
    h.update();

    // Mid-UTF-8 byte offset (e.g. byte 1 inside 3-byte '中') must clamp cleanly.
    editor.update(|ed| ed.set_preedit("中文".into(), Some((1, 4))));
    let pre_cursor = editor.get().preedit_cursor;
    assert_eq!(pre_cursor, Some((0, 3)));

    h.runtime_mut()
        .dispatch_event(Event::Ime(ImeEvent {
            widget_id: input_id,
            kind: ImeEventKind::Preedit {
                text: "中文".into(),
                cursor: Some((6, 6)),
            },
        }))
        .unwrap();
    h.update();

    h.press_key(Key::Enter, Modifiers::default()).unwrap();
    h.update();
    assert_eq!(
        submitted.get(),
        0,
        "Enter during active IME preedit must not trigger on_submit"
    );

    h.commit_ime("中文").unwrap();
    h.update();
    h.press_key(Key::Enter, Modifiers::default()).unwrap();
    h.update();
    assert_eq!(
        submitted.get(),
        1,
        "Enter after Commit must trigger on_submit"
    );
}

#[test]
fn code_editor_ime_preedit_renders_underline_without_splitting_line() {
    let editor = signal(TextEditor::with_text("let x = 1;"));
    struct CodeHost {
        editor: Signal<TextEditor>,
    }
    impl Component for CodeHost {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::component(
                CodeEditor::new(self.editor)
                    .language(CodeLanguage::Rust)
                    .width(360.0)
                    .height(100.0),
            )
        }
    }

    let mut h = UiTestHarness::mount(CodeHost { editor }, Size::new(400.0, 140.0));
    let code_id = h
        .runtime()
        .widget_tree()
        .unwrap()
        .get(h.root_id())
        .unwrap()
        .children()[0];
    let _ = h.runtime_mut().set_focus(Some(code_id));
    h.update();

    h.runtime_mut()
        .dispatch_event(Event::Ime(ImeEvent {
            widget_id: code_id,
            kind: ImeEventKind::Preedit {
                text: "nihao".into(),
                cursor: Some((5, 5)),
            },
        }))
        .unwrap();
    h.update();

    let tree = h.runtime().widget_tree().expect("widget tree");
    let rich_nodes: Vec<WidgetId> = walk_ids(tree)
        .into_iter()
        .filter(|&id| {
            matches!(
                tree.get(id).map(|w| w.kind()),
                Some(WidgetKind::RichText(_))
            )
        })
        .collect();
    assert_eq!(
        rich_nodes.len(),
        1,
        "IME preedit must remain inside the single unsplit RichText line node"
    );
    let has_underlined_preedit = rich_nodes.into_iter().any(|id| {
        matches!(
            tree.get(id).map(|w| w.kind()),
            Some(WidgetKind::RichText(spans))
                if spans.iter().any(|s| s.text.contains("nihao") && s.style.underline)
        )
    });
    assert!(
        has_underlined_preedit,
        "CodeEditor must render active IME preedit spans with underline: true"
    );
}

#[test]
fn form_controls_transient_focus_and_hover_cause_zero_sibling_layout_shift() {
    struct FormControlsHost {
        text: Signal<TextEditor>,
        num: Signal<f64>,
        sel: Signal<String>,
        chk: Signal<bool>,
    }
    impl Component for FormControlsHost {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::container(vec![
                WidgetNode::component(TextInput::new(self.text).width(160.0)),
                WidgetNode::component(NumberInput::new(self.num, 0.0, 100.0)),
                WidgetNode::component(
                    Select::new(
                        vec![
                            SelectOption::new("a", "Alpha"),
                            SelectOption::new("b", "Beta"),
                        ],
                        self.sel,
                    )
                    .width(120.0),
                ),
                WidgetNode::component(Checkbox::new("Enable", self.chk)),
                WidgetNode::text("trailing-anchor"),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    cross_align: FlexAlign::Center,
                    gap: 8.0,
                    ..FlexLayout::default()
                })),
                ..Style::default()
            })
        }
    }

    let mut h = UiTestHarness::mount(
        FormControlsHost {
            text: signal(TextEditor::with_text("abc")),
            num: signal(42.0),
            sel: signal("a".into()),
            chk: signal(false),
        },
        Size::new(720.0, 120.0),
    );

    let anchor_id = find_widget_by_text(&h, "trailing-anchor");
    let baseline = h.layout().geometry(anchor_id).expect("anchor rect").rect;
    let controls: Vec<WidgetId> = h
        .runtime()
        .widget_tree()
        .unwrap()
        .get(h.root_id())
        .unwrap()
        .children()[..4]
        .to_vec();

    for id in controls {
        let _ = h.runtime_mut().set_focus(Some(id));
        h.update();
        let rect = h.layout().geometry(anchor_id).expect("anchor rect").rect;
        assert_eq!(
            rect, baseline,
            "focusing form control {id:?} shifted sibling layout"
        );
        let r = h.layout().geometry(id).unwrap().rect;
        let center = Point::new(r.x + r.width * 0.5, r.y + r.height * 0.5);
        let mut mv = PointerEvent::down(id, (center.x, center.y), PointerButton::Left);
        mv.kind = PointerEventKind::Move;
        let _ = h.runtime_mut().dispatch_event(Event::Pointer(mv));
        h.update();
        let rect_hover = h.layout().geometry(anchor_id).expect("anchor rect").rect;
        assert_eq!(
            rect_hover, baseline,
            "hovering form control {id:?} shifted sibling layout"
        );
    }
}

#[test]
fn button_style_override_covers_background_border_and_state_styles() {
    let custom_bg = Color::rgb(12, 34, 56);
    let custom_hover = Color::rgb(78, 90, 12);
    let custom_border = Color::rgb(200, 100, 50);
    let custom_fg = Color::rgb(240, 241, 242);

    struct StyledButtonHost {
        custom_bg: Color,
        custom_hover: Color,
        custom_border: Color,
        custom_fg: Color,
    }
    impl Component for StyledButtonHost {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::component(Button::new("Custom").style(Style {
                background_color: Some(self.custom_bg),
                color: Some(self.custom_fg),
                border: Some(Border {
                    width: 2.0,
                    color: self.custom_border,
                    style: BorderStyle::Solid,
                }),
                states: Some(Box::new(StateStyle {
                    hovered: Style {
                        background_color: Some(self.custom_hover),
                        ..Style::empty()
                    },
                    ..StateStyle::default()
                })),
                ..Style::default()
            }))
        }
    }

    let h = UiTestHarness::mount(
        StyledButtonHost {
            custom_bg,
            custom_hover,
            custom_border,
            custom_fg,
        },
        Size::new(240.0, 80.0),
    );
    let tree = h.runtime().widget_tree().unwrap();
    let label_id = find_widget_by_text(&h, "Custom");
    let btn_id = parent_of(&h, label_id);
    let btn_style = tree.get(btn_id).unwrap().style().unwrap();
    let label_style = tree.get(label_id).unwrap().style().unwrap();

    assert_eq!(btn_style.background_color, Some(custom_bg));
    assert_eq!(
        btn_style.border.map(|b| (b.width, b.color)),
        Some((2.0, custom_border))
    );
    assert_eq!(
        btn_style
            .states
            .as_ref()
            .and_then(|s| s.hovered.background_color),
        Some(custom_hover)
    );
    assert_eq!(label_style.color, Some(custom_fg));
}

#[test]
fn responsive_form_section_uses_grid_auto_fit_with_zero_min_width() {
    struct ResponsiveFormHost;
    impl Component for ResponsiveFormHost {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::component(
                FormSection::new()
                    .responsive_columns(160.0)
                    .row(FormRow::new("First", |_| WidgetNode::text("A")))
                    .row(FormRow::new("Second", |_| WidgetNode::text("B"))),
            )
        }
    }

    let h = UiTestHarness::mount(ResponsiveFormHost, Size::new(400.0, 200.0));
    let first_id = find_widget_by_text(&h, "First");
    let second_id = find_widget_by_text(&h, "Second");
    let y_wide_1 = h.layout().geometry(first_id).unwrap().rect.y;
    let y_wide_2 = h.layout().geometry(second_id).unwrap().rect.y;
    assert_eq!(
        y_wide_1, y_wide_2,
        "400px viewport with 160px auto-fit tracks must place two FormRows side by side"
    );

    let h_narrow = UiTestHarness::mount(ResponsiveFormHost, Size::new(200.0, 200.0));
    let first_narrow = find_widget_by_text(&h_narrow, "First");
    let second_narrow = find_widget_by_text(&h_narrow, "Second");
    let y_narrow_1 = h_narrow.layout().geometry(first_narrow).unwrap().rect.y;
    let y_narrow_2 = h_narrow.layout().geometry(second_narrow).unwrap().rect.y;
    assert!(
        y_narrow_2 > y_narrow_1,
        "200px viewport with 160px auto-fit tracks must wrap second FormRow onto next row"
    );
}

#[test]
fn date_picker_calendar_day_focus_keeps_zero_layout_shift() {
    struct PickerHost {
        date: Signal<SimpleDate>,
        open: Signal<bool>,
    }
    impl Component for PickerHost {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::component(
                DatePicker::new(self.date)
                    .open_signal(self.open)
                    .width(200.0),
            )
        }
    }

    let mut h = UiTestHarness::mount(
        PickerHost {
            date: signal(SimpleDate::new(2027, 1, 15)),
            open: signal(true),
        },
        Size::new(360.0, 360.0),
    );

    let day_15_btn = parent_of(&h, find_widget_by_text(&h, "15"));
    let day_16_btn = parent_of(&h, find_widget_by_text(&h, "16"));
    let baseline_16 = h.layout().geometry(day_16_btn).unwrap().rect;

    let _ = h.runtime_mut().set_focus(Some(day_15_btn));
    h.update();
    assert_eq!(
        h.layout().geometry(day_16_btn).unwrap().rect,
        baseline_16,
        "focusing CalendarDayButton must keep constant border width and zero sibling shift"
    );

    let _ = h.runtime_mut().set_focus(Some(day_16_btn));
    h.update();
    assert_eq!(
        h.layout().geometry(day_16_btn).unwrap().rect,
        baseline_16,
        "focusing target CalendarDayButton itself must preserve identical Rect"
    );
}
