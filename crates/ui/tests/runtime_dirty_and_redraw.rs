use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ironside_core::component::{
    BuildContext, Component, Key, Modifiers, PointerButton, PointerEventKind, PointerType,
    ScrollDelta, WidgetNode,
};
use ironside_core::geometry::{Point, Size};
use ironside_core::scene::DrawCall;
use ironside_core::style::{
    Color, FlexLayout, LayoutMode, Overflow, StateStyle, Style, StyleTransition, TransitionEasing,
};
use ironside_core::text::TextEditor;
use ironside_core::widget::WidgetKind;
use ironside_reactivity::Signal;
use ironside_render_terminal::{TerminalApp, TerminalColorMode, TerminalInput};
use ironside_ui::DesktopApp;
use ironside_widget::{
    Button, CodeEditor, ComboBox, DatePicker, Dialog, DropdownMenu, MenuItem, Popover,
    SelectOption, SimpleDate, TextInput, TextInputMode, Tooltip,
};

struct HoverTransitionAndScrollHost;

impl Component for HoverTransitionAndScrollHost {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let base_bg = Color::rgb(20, 40, 60);
        let hover_bg = Color::rgb(220, 40, 60);
        let hover_box =
            WidgetNode::container(vec![WidgetNode::text("HoverTarget")]).with_style(Style {
                width: Some(120.0),
                height: Some(40.0),
                background_color: Some(base_bg),
                states: Some(Box::new(StateStyle {
                    hovered: Style {
                        background_color: Some(hover_bg),
                        ..Style::empty()
                    },
                    ..StateStyle::default()
                })),
                transition: Some(StyleTransition {
                    duration_ms: 200,
                    easing: TransitionEasing::Linear,
                }),
                ..Style::default()
            });

        let list = WidgetNode::container(
            (0..10)
                .map(|i| {
                    WidgetNode::container(vec![WidgetNode::text(format!("Row {i}"))]).with_style(
                        Style {
                            width: Some(180.0),
                            height: Some(36.0),
                            flex_shrink: Some(0.0),
                            ..Style::default()
                        },
                    )
                })
                .collect(),
        )
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(200.0),
            height: Some(100.0),
            overflow: Some(Overflow::Auto),
            ..Style::default()
        });

        WidgetNode::container(vec![hover_box, list]).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(320.0),
            height: Some(240.0),
            ..Style::default()
        })
    }
}

#[test]
fn desktop_app_redraws_on_hover_scrollbar_drag_and_transition_frames() {
    let mut app = DesktopApp::new(HoverTransitionAndScrollHost, Size::new(320.0, 240.0), 1.0);
    assert!(app.take_scene_if_needed().is_some());
    assert!(!app.needs_redraw());

    // Hover onto HoverTarget (x=30, y=20): must mark needs_redraw and start transition.
    assert!(app.handle_physical_pointer(
        PointerEventKind::Move,
        30.0,
        20.0,
        PointerButton::Left,
        PointerType::Mouse,
        Modifiers::default(),
    ));
    assert!(app.needs_redraw());
    assert!(app.take_scene_if_needed().is_some());
    assert!(app.runtime().has_active_transitions());

    // Mid-transition frame at 100ms MUST set needs_redraw = true and produce interpolated color!
    assert!(app.advance_time(Duration::from_millis(100)));
    assert!(app.needs_redraw());
    let mid_scene = app
        .take_scene_if_needed()
        .expect("mid-transition frame must not be skipped");
    assert!(mid_scene.draw_calls.iter().any(|dc| matches!(
        dc,
        DrawCall::Rectangle { color, .. } if color.r > 80 && color.r < 160
    )));

    // Completion frame at 200ms renders target hover color; later idle frame stays clean.
    assert!(app.advance_time(Duration::from_millis(200)));
    assert!(app.needs_redraw());
    let end_scene = app.take_scene_if_needed().expect("completion frame");
    assert!(end_scene.draw_calls.iter().any(|dc| matches!(
        dc,
        DrawCall::Rectangle { color, .. } if *color == Color::rgb(220, 40, 60)
    )));
    assert!(!app.advance_time(Duration::from_millis(250)));
    assert!(!app.needs_redraw());

    // Drag scrollbar on the list (located at y=40..140, width=200 -> track around x=196).
    let root_id = app.runtime().widget_tree().unwrap().root_id();
    let list_id = app.runtime().get_widget(root_id).unwrap().children()[1];
    let list_rect = app.layout().geometry(list_id).unwrap().rect;
    let bar_x = f64::from(list_rect.x + list_rect.width - 2.0);
    let bar_y = f64::from(list_rect.y + 4.0);

    assert!(app.handle_physical_pointer(
        PointerEventKind::Down,
        bar_x,
        bar_y,
        PointerButton::Left,
        PointerType::Mouse,
        Modifiers::default(),
    ));
    assert!(app.needs_redraw());
    let _ = app.take_scene_if_needed();

    assert!(app.handle_physical_pointer(
        PointerEventKind::Move,
        bar_x,
        bar_y + 45.0,
        PointerButton::Left,
        PointerType::Mouse,
        Modifiers::default(),
    ));
    assert!(app.needs_redraw());
    assert!(app.runtime().scroll_offset(list_id).y > 0.0);
    let _ = app.take_scene_if_needed();

    assert!(app.handle_physical_pointer(
        PointerEventKind::Up,
        bar_x,
        bar_y + 45.0,
        PointerButton::Left,
        PointerType::Mouse,
        Modifiers::default(),
    ));
    assert!(app.needs_redraw());
}

struct OutsideDismissHarness {
    dialog_open: Signal<bool>,
    popover_open: Signal<bool>,
    menu_open: Signal<bool>,
    combo_open: Signal<bool>,
    date_open: Signal<bool>,
    behind_clicks: Rc<RefCell<usize>>,
}

impl Component for OutsideDismissHarness {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let clicks = Rc::clone(&self.behind_clicks);
        let behind = WidgetNode::component(
            Button::new("Behind").on_click(move || *clicks.borrow_mut() += 1),
        );

        let dialog =
            WidgetNode::component(Dialog::new(self.dialog_open.clone(), "Confirm", |_| {
                WidgetNode::text("Dialog body")
            }));
        let popover = WidgetNode::component(Popover::new(
            self.popover_open.clone(),
            |_| WidgetNode::text("PopTrigger"),
            |_| WidgetNode::text("PopBody"),
        ));
        let menu = WidgetNode::component(
            DropdownMenu::new(
                self.menu_open.clone(),
                vec![MenuItem::new("a", "Alpha"), MenuItem::new("b", "Beta")],
            )
            .anchor_point(Point::new(260.0, 120.0)),
        );
        let combo = WidgetNode::component(
            ComboBox::new(
                vec![
                    SelectOption::new("rs", "Rust"),
                    SelectOption::new("go", "Go"),
                ],
                Signal::new(String::new()),
            )
            .open_signal(self.combo_open.clone()),
        );
        let picker = WidgetNode::component(
            DatePicker::new(Signal::new(SimpleDate::new(2026, 12, 24)))
                .open_signal(self.date_open.clone()),
        );

        WidgetNode::container(vec![behind, dialog, popover, menu, combo, picker]).with_style(
            Style {
                layout: Some(LayoutMode::Flex(FlexLayout::column())),
                width: Some(640.0),
                height: Some(480.0),
                ..Style::default()
            },
        )
    }
}

#[test]
fn desktop_app_outside_pointer_dismisses_dialog_popover_menu_combobox_and_datepicker() {
    let dialog_open = Signal::new(true);
    let popover_open = Signal::new(false);
    let menu_open = Signal::new(false);
    let combo_open = Signal::new(false);
    let date_open = Signal::new(false);
    let behind_clicks = Rc::new(RefCell::new(0usize));

    let mut app = DesktopApp::new(
        OutsideDismissHarness {
            dialog_open: dialog_open.clone(),
            popover_open: popover_open.clone(),
            menu_open: menu_open.clone(),
            combo_open: combo_open.clone(),
            date_open: date_open.clone(),
            behind_clicks: Rc::clone(&behind_clicks),
        },
        Size::new(640.0, 480.0),
        1.0,
    );
    let _ = app.take_scene_if_needed();

    // 1. Dialog outside click at top-left (10, 10) dismisses dialog and does NOT click Behind button.
    assert!(app.handle_physical_click(10.0, 10.0, PointerButton::Left));
    assert!(!dialog_open.get());
    assert_eq!(*behind_clicks.borrow(), 0);
    assert!(app.needs_redraw());
    let _ = app.take_scene_if_needed();

    // 2. Popover outside click at far corner (620, 460) dismisses popover.
    popover_open.set(true);
    assert!(app.flush_external_updates());
    let _ = app.take_scene_if_needed();
    assert!(app.handle_physical_click(620.0, 460.0, PointerButton::Left));
    assert!(!popover_open.get());
    assert!(app.needs_redraw());
    let _ = app.take_scene_if_needed();

    // 3. DropdownMenu outside click dismisses menu.
    menu_open.set(true);
    assert!(app.flush_external_updates());
    let _ = app.take_scene_if_needed();
    assert!(app.handle_physical_click(10.0, 460.0, PointerButton::Left));
    assert!(!menu_open.get());
    assert!(app.needs_redraw());
    let _ = app.take_scene_if_needed();

    // 4. ComboBox outside click dismisses dropdown.
    combo_open.set(true);
    assert!(app.flush_external_updates());
    let _ = app.take_scene_if_needed();
    assert!(app.handle_physical_click(620.0, 460.0, PointerButton::Left));
    assert!(!combo_open.get());
    assert!(app.needs_redraw());
    let _ = app.take_scene_if_needed();

    // 5. DatePicker outside click dismisses calendar popup.
    date_open.set(true);
    assert!(app.flush_external_updates());
    let _ = app.take_scene_if_needed();
    assert!(app.handle_physical_click(620.0, 460.0, PointerButton::Left));
    assert!(!date_open.get());
    assert!(app.needs_redraw());
}

struct CodeEditorAndButtonApp {
    code: Signal<TextEditor>,
    multiline: Signal<TextEditor>,
}

impl Component for CodeEditorAndButtonApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::component(
                CodeEditor::new(self.code.clone())
                    .tab_size(2)
                    .width(360.0)
                    .height(100.0),
            ),
            WidgetNode::component(Button::new("NextBtn")),
            WidgetNode::component(
                TextInput::new(self.multiline.clone())
                    .mode(TextInputMode::MultiLine)
                    .width(360.0)
                    .height(80.0),
            ),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(400.0),
            height: Some(320.0),
            ..Style::default()
        })
    }
}

#[test]
fn desktop_app_code_editor_consumes_tab_and_maps_scrolled_clicks_accurately() {
    let lines: String = (0..20)
        .map(|i| format!("line_{i:02}_abcdef"))
        .collect::<Vec<_>>()
        .join("\n");
    let code = Signal::new(TextEditor::with_text(lines.clone()));
    let multiline = Signal::new(TextEditor::with_text(lines));

    let mut app = DesktopApp::new(
        CodeEditorAndButtonApp {
            code: code.clone(),
            multiline: multiline.clone(),
        },
        Size::new(400.0, 320.0),
        1.0,
    );
    let _ = app.take_scene_if_needed();

    let root = app.runtime().widget_tree().unwrap().root_id();
    let root_children = app.runtime().get_widget(root).unwrap().children().to_vec();
    let editor_id = root_children[0];
    let button_id = root_children[1];
    let multiline_id = root_children[2];

    // Focus CodeEditor at byte 0 and press Tab / Shift+Tab through DesktopApp::handle_keyboard.
    app.runtime_mut().set_focus(Some(editor_id)).unwrap();
    let mut ed = code.get();
    ed.set_cursor_at_byte(0, false);
    code.set(ed);
    app.flush_external_updates();

    assert!(app.handle_keyboard(Key::Tab, Modifiers::default()));
    assert_eq!(app.runtime().focused_widget(), Some(editor_id));
    assert!(code.get().text.starts_with("  line_00"));

    assert!(app.handle_keyboard(
        Key::Tab,
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    ));
    assert_eq!(app.runtime().focused_widget(), Some(editor_id));
    assert!(code.get().text.starts_with("line_00"));

    // Ctrl+Tab is not consumed by CodeEditor -> moves focus to NextBtn.
    assert!(app.handle_keyboard(
        Key::Tab,
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    ));
    assert_eq!(app.runtime().focused_widget(), Some(button_id));

    // Scroll CodeEditor down via wheel, then click near its top viewport edge.
    let ed_rect = app.layout().geometry(editor_id).unwrap().rect;
    assert!(app.handle_physical_wheel(
        f64::from(ed_rect.x + 60.0),
        f64::from(ed_rect.y + 20.0),
        ScrollDelta::Pixels(0.0, 126.0),
        Modifiers::default(),
    ));
    assert!(app.runtime().scroll_offset(editor_id).y > 100.0);

    app.handle_physical_click(
        f64::from(ed_rect.x + 60.0),
        f64::from(ed_rect.y + 18.0),
        PointerButton::Left,
    );
    let cursor = code.get().cursor_position;
    let clicked_line = code.get().text[..cursor].matches('\n').count();
    assert!(
        clicked_line >= 5,
        "expected click on scrolled CodeEditor to land on scrolled-in line (>= 5), got line {clicked_line}"
    );

    // Same check for scrolled multiline TextInput.
    let ml_rect = app.layout().geometry(multiline_id).unwrap().rect;
    assert!(app.handle_physical_wheel(
        f64::from(ml_rect.x + 20.0),
        f64::from(ml_rect.y + 20.0),
        ScrollDelta::Pixels(0.0, 110.0),
        Modifiers::default(),
    ));
    assert!(app.runtime().scroll_offset(multiline_id).y > 80.0);

    app.handle_physical_click(
        f64::from(ml_rect.x + 20.0),
        f64::from(ml_rect.y + 14.0),
        PointerButton::Left,
    );
    let ml_cursor = multiline.get().cursor_position;
    let ml_line = multiline.get().text[..ml_cursor].matches('\n').count();
    assert!(
        ml_line >= 4,
        "expected click on scrolled multiline TextInput to land on scrolled-in line (>= 4), got line {ml_line}"
    );
}

struct TooltipDelayHost {
    visible: Signal<bool>,
}

impl Component for TooltipDelayHost {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::component(
                Tooltip::new("Delayed Hint", |_| {
                    WidgetNode::container(vec![WidgetNode::text("Trigger")]).with_style(Style {
                        width: Some(100.0),
                        height: Some(30.0),
                        ..Style::default()
                    })
                })
                .delay_ms(300)
                .visible_signal(self.visible.clone()),
            ),
            WidgetNode::container(vec![WidgetNode::text("Elsewhere")]).with_style(Style {
                width: Some(100.0),
                height: Some(30.0),
                ..Style::default()
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(300.0),
            height: Some(200.0),
            ..Style::default()
        })
    }
}

#[test]
fn desktop_app_tooltip_waits_for_hover_delay_and_cancels_on_leave() {
    let visible = Signal::new(false);
    let mut app = DesktopApp::new(
        TooltipDelayHost {
            visible: visible.clone(),
        },
        Size::new(300.0, 200.0),
        1.0,
    );
    let _ = app.take_scene_if_needed();

    // Enter trigger at t=0: must NOT pop up immediately (0ms), and must schedule a deadline.
    app.handle_physical_pointer(
        PointerEventKind::Move,
        20.0,
        15.0,
        PointerButton::Left,
        PointerType::Mouse,
        Modifiers::default(),
    );
    assert!(
        !visible.get(),
        "Tooltip must not pop up immediately on Enter"
    );
    assert_eq!(app.next_deadline(), Some(Duration::from_millis(300)));

    // At t=150ms: still hidden.
    assert!(!app.advance_time(Duration::from_millis(150)));
    assert!(!visible.get());

    // Leave trigger at t=150ms -> timer cancelled; advancing to t=500ms must keep tooltip hidden.
    app.handle_physical_pointer(
        PointerEventKind::Move,
        20.0,
        50.0,
        PointerButton::Left,
        PointerType::Mouse,
        Modifiers::default(),
    );
    assert_eq!(app.next_deadline(), None);
    assert!(!app.advance_time(Duration::from_millis(500)));
    assert!(!visible.get());

    // Re-enter at t=500ms -> deadline at t=800ms -> pops up and triggers redraw at t=800ms.
    app.handle_physical_pointer(
        PointerEventKind::Move,
        20.0,
        15.0,
        PointerButton::Left,
        PointerType::Mouse,
        Modifiers::default(),
    );
    assert!(!visible.get());
    assert_eq!(app.next_deadline(), Some(Duration::from_millis(800)));

    assert!(app.advance_time(Duration::from_millis(800)));
    assert!(visible.get());
    assert!(app.needs_redraw());
    let scene = app.take_scene_if_needed().expect("tooltip scene");
    assert!(scene.draw_calls.iter().any(|dc| matches!(
        dc,
        DrawCall::Text { text, .. } if text == "Delayed Hint"
    )));
}

struct TerminalScrollAndOverlayHost {
    pop_open: Signal<bool>,
    clicked_item: Signal<Option<usize>>,
}

impl Component for TerminalScrollAndOverlayHost {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let items: Vec<WidgetNode> = (0..10)
            .map(|i| {
                let clicked = self.clicked_item.clone();
                WidgetNode::component(
                    Button::new(format!("Item{i}")).on_click(move || clicked.set(Some(i))),
                )
                .with_style(Style {
                    height: Some(1.0),
                    padding: Some(ironside_core::geometry::Insets::all(0.0)),
                    flex_shrink: Some(0.0),
                    ..Style::empty()
                })
            })
            .collect();

        let scroll_list = WidgetNode::container(items).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(20.0),
            height: Some(4.0),
            overflow: Some(Overflow::Auto),
            ..Style::empty()
        });

        let pop = WidgetNode::component(Popover::new(
            self.pop_open.clone(),
            |_| WidgetNode::text("PopBtn"),
            |_| WidgetNode::text("PopContent"),
        ));

        WidgetNode::container(vec![scroll_list, pop]).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(30.0),
            height: Some(10.0),
            ..Style::empty()
        })
    }
}

#[test]
fn terminal_app_wheel_scrolls_hit_tests_overlays_and_dismisses_on_outside_click() {
    let pop_open = Signal::new(true);
    let clicked_item = Signal::new(None);
    let mut app = TerminalApp::new(
        TerminalScrollAndOverlayHost {
            pop_open: pop_open.clone(),
            clicked_item: clicked_item.clone(),
        },
        30,
        10,
        TerminalColorMode::TrueColor,
    );

    // Clicking outside open popover at (28, 9) must dismiss popover and re-render.
    assert!(app.handle_input(TerminalInput::Click {
        col: 28,
        row: 9,
        button: PointerButton::Left,
    }));
    assert!(!pop_open.get());
    assert!(app.runtime().overlay_stack().is_empty());

    // Scroll down 3 rows inside the 4-row scrollable list -> scroll_offset.y == 3.0.
    let root = app.runtime().widget_tree().unwrap().root_id();
    let list_id = app.runtime().get_widget(root).unwrap().children()[0];
    assert!(app.handle_input(TerminalInput::Scroll {
        col: 2,
        row: 1,
        delta_y: 3,
    }));
    assert!(
        (app.runtime().scroll_offset(list_id).y - 3.0).abs() < 1e-3,
        "expected terminal scroll_offset.y == 3.0, got {}",
        app.runtime().scroll_offset(list_id).y
    );

    // Clicking row 0 of the scrolled list must hit Item3 (not Item0!).
    assert!(app.handle_input(TerminalInput::Click {
        col: 2,
        row: 0,
        button: PointerButton::Left,
    }));
    assert_eq!(clicked_item.get(), Some(3));

    // Verify Button hover in TerminalApp triggers redraw via INTERACTION_STATE dirty flag.
    let tree = app.runtime().widget_tree().unwrap();
    let mut has_text = false;
    let mut stack = vec![tree.root_id()];
    while let Some(id) = stack.pop() {
        let w = tree.get(id).unwrap();
        if matches!(w.kind(), WidgetKind::Text(t) if t == "Item4") {
            has_text = true;
        }
        stack.extend(w.children().iter().copied());
    }
    assert!(has_text);
    assert!(app.handle_input(TerminalInput::PointerMove { col: 2, row: 1 }));
}

struct ScrollableDisabledButtonsApp;

impl Component for ScrollableDisabledButtonsApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let items: Vec<WidgetNode> = (0..6)
            .map(|i| {
                WidgetNode::component(Button::new(format!("Btn{i}"))).with_style(Style {
                    width: Some(160.0),
                    height: Some(40.0),
                    flex_shrink: Some(0.0),
                    ..Style::empty()
                })
            })
            .collect();
        WidgetNode::container(items).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(200.0),
            height: Some(90.0),
            overflow: Some(Overflow::Auto),
            ..Style::default()
        })
    }
}

#[test]
fn desktop_app_tab_skips_disabled_controls_and_scrolls_focus_into_view() {
    let mut app = DesktopApp::new(ScrollableDisabledButtonsApp, Size::new(200.0, 90.0), 1.0);
    let _ = app.take_scene_if_needed();

    let root = app.runtime().widget_tree().unwrap().root_id();
    let btns = app.runtime().get_widget(root).unwrap().children().to_vec();
    app.runtime_mut().set_disabled(btns[1], true);
    app.runtime_mut().set_disabled(btns[2], true);
    let _ = app.flush_external_updates();
    let _ = app.take_scene_if_needed();

    // First Tab -> Btn0.
    assert!(app.handle_keyboard(Key::Tab, Modifiers::default()));
    assert_eq!(app.runtime().focused_widget(), Some(btns[0]));
    assert!(app.needs_redraw());
    let _ = app.take_scene_if_needed();

    // Second Tab skips disabled Btn1 & Btn2 -> Btn3 (offscreen) and scrolls container into view.
    assert!(app.handle_keyboard(Key::Tab, Modifiers::default()));
    assert_eq!(app.runtime().focused_widget(), Some(btns[3]));
    assert!(
        app.runtime().scroll_offset(root).y > 0.0,
        "expected DesktopApp Tab focus change to scroll offscreen button into view"
    );
    assert!(app.needs_redraw());
}

#[test]
fn terminal_app_code_editor_consumes_tab_for_indentation() {
    let code = Signal::new(TextEditor::with_text("let a = 1;"));
    let mut app = TerminalApp::new(
        CodeEditor::new(code.clone()).tab_size(2),
        40,
        10,
        TerminalColorMode::TrueColor,
    );
    app.focus_next();
    let mut ed = code.get();
    ed.set_cursor_at_byte(0, false);
    code.set(ed);
    let _ = app.flush_frame();

    let outcome = app.handle_input_with_outcome(TerminalInput::Key {
        key: Key::Tab,
        modifiers: Modifiers::default(),
    });
    assert!(outcome.handled);
    assert!(outcome.rendered);
    assert_eq!(code.get().text, "  let a = 1;");
}
