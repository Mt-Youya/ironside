use std::cell::RefCell;
use std::rc::Rc;

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::{Insets, Point, Rect, Size};
use ironside_core::scene::DrawCall;
use ironside_core::style::{
    Color, FlexAlign, FlexDirection, FlexLayout, FlexWrap, GridLayout, GridTrack, LayoutMode,
    StackAlign, StackLayout, Style,
};
use ironside_core::text::TextAlign;
use ironside_engine::layout::{LayoutTree, MonospaceTextMeasurer, SceneBuilder};
use ironside_engine::runtime::{DragEventKind, DragPayload, Event, EventPropagation, Runtime};
use ironside_reactivity::Signal;

fn assert_rect_near(actual: Rect<f32>, expected: Rect<f32>, label: &str) {
    assert!(
        (actual.x - expected.x).abs() < 1e-2
            && (actual.y - expected.y).abs() < 1e-2
            && (actual.width - expected.width).abs() < 1e-2
            && (actual.height - expected.height).abs() < 1e-2,
        "{label}: expected {expected:?}, got {actual:?}"
    );
}

struct PercentAndAspectApp;

impl Component for PercentAndAspectApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::container(vec![]).with_style(Style {
                width_percent: Some(50.0),
                height_percent: Some(25.0),
                ..Style::default()
            }),
            WidgetNode::container(vec![]).with_style(Style {
                width: Some(160.0),
                aspect_ratio: Some(2.0),
                ..Style::default()
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(400.0),
            height: Some(200.0),
            ..Style::default()
        })
    }
}

#[test]
fn width_height_percent_and_aspect_ratio_layout_accurately() {
    let mut rt = Runtime::new();
    let root = rt.mount(PercentAndAspectApp);
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(400.0, 200.0), &MonospaceTextMeasurer::default());

    let children = rt.get_widget(root).unwrap().children();
    assert_rect_near(
        layout.geometry(children[0]).unwrap().rect,
        Rect::new(0.0, 0.0, 200.0, 50.0),
        "50% x 25% of 400x200",
    );
    assert_rect_near(
        layout.geometry(children[1]).unwrap().rect,
        Rect::new(0.0, 50.0, 160.0, 80.0),
        "width 160 with aspect_ratio 2.0 => height 80",
    );
}

struct FlexWrapBasisAlignApp;

impl Component for FlexWrapBasisAlignApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            // Row 1: wrap test with flex_basis
            WidgetNode::container(vec![
                WidgetNode::container(vec![]).with_style(Style {
                    flex_basis: Some(120.0),
                    height: Some(30.0),
                    ..Style::default()
                }),
                WidgetNode::container(vec![]).with_style(Style {
                    flex_basis: Some(120.0),
                    height: Some(30.0),
                    ..Style::default()
                }),
                WidgetNode::container(vec![]).with_style(Style {
                    flex_basis: Some(120.0),
                    height: Some(30.0),
                    ..Style::default()
                }),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout::row())),
                flex_wrap: Some(FlexWrap::Wrap),
                width: Some(250.0),
                ..Style::default()
            }),
            // Row 2: align_self overrides parent cross_align (Start)
            WidgetNode::container(vec![
                WidgetNode::container(vec![]).with_style(Style {
                    width: Some(40.0),
                    height: Some(20.0),
                    align_self: Some(FlexAlign::Start),
                    ..Style::default()
                }),
                WidgetNode::container(vec![]).with_style(Style {
                    width: Some(40.0),
                    height: Some(20.0),
                    align_self: Some(FlexAlign::Center),
                    ..Style::default()
                }),
                WidgetNode::container(vec![]).with_style(Style {
                    width: Some(40.0),
                    height: Some(20.0),
                    align_self: Some(FlexAlign::End),
                    ..Style::default()
                }),
                WidgetNode::container(vec![]).with_style(Style {
                    width: Some(40.0),
                    align_self: Some(FlexAlign::Stretch),
                    ..Style::default()
                }),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    main_align: FlexAlign::Start,
                    cross_align: FlexAlign::Start,
                    gap: 0.0,
                })),
                width: Some(250.0),
                height: Some(100.0),
                ..Style::default()
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(250.0),
            height: Some(200.0),
            ..Style::default()
        })
    }
}

#[test]
fn flex_wrap_flex_basis_and_align_self_compute_expected_geometry() {
    let mut rt = Runtime::new();
    let root = rt.mount(FlexWrapBasisAlignApp);
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(250.0, 200.0), &MonospaceTextMeasurer::default());

    let sections = rt.get_widget(root).unwrap().children();
    let wrap_children = rt.get_widget(sections[0]).unwrap().children();
    assert_rect_near(
        layout.geometry(wrap_children[0]).unwrap().rect,
        Rect::new(0.0, 0.0, 120.0, 30.0),
        "wrap item 0",
    );
    assert_rect_near(
        layout.geometry(wrap_children[1]).unwrap().rect,
        Rect::new(120.0, 0.0, 120.0, 30.0),
        "wrap item 1",
    );
    assert_rect_near(
        layout.geometry(wrap_children[2]).unwrap().rect,
        Rect::new(0.0, 30.0, 120.0, 30.0),
        "wrap item 2 wraps to next line",
    );

    let align_children = rt.get_widget(sections[1]).unwrap().children();
    let row_y = layout.geometry(sections[1]).unwrap().rect.y;
    assert_rect_near(
        layout.geometry(align_children[0]).unwrap().rect,
        Rect::new(0.0, row_y, 40.0, 20.0),
        "align_self Start",
    );
    assert_rect_near(
        layout.geometry(align_children[1]).unwrap().rect,
        Rect::new(40.0, row_y + 40.0, 40.0, 20.0),
        "align_self Center",
    );
    assert_rect_near(
        layout.geometry(align_children[2]).unwrap().rect,
        Rect::new(80.0, row_y + 80.0, 40.0, 20.0),
        "align_self End",
    );
    assert_rect_near(
        layout.geometry(align_children[3]).unwrap().rect,
        Rect::new(120.0, row_y, 40.0, 100.0),
        "align_self Stretch",
    );
}

struct GridSpanApp;

impl Component for GridSpanApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::container(vec![]).with_style(Style {
                grid_column_span: Some(2),
                ..Style::default()
            }),
            WidgetNode::container(vec![]).with_style(Style {
                grid_row_span: Some(2),
                ..Style::default()
            }),
            WidgetNode::container(vec![]),
            WidgetNode::container(vec![]),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Grid(GridLayout {
                columns: vec![
                    GridTrack::Px(100.0),
                    GridTrack::Px(100.0),
                    GridTrack::Px(100.0),
                ],
                rows: vec![GridTrack::Px(40.0), GridTrack::Px(40.0)],
                column_gap: 10.0,
                row_gap: 5.0,
            })),
            width: Some(320.0),
            height: Some(85.0),
            ..Style::default()
        })
    }
}

#[test]
fn grid_column_span_and_row_span_occupy_multiple_tracks() {
    let mut rt = Runtime::new();
    let root = rt.mount(GridSpanApp);
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(320.0, 85.0), &MonospaceTextMeasurer::default());

    let children = rt.get_widget(root).unwrap().children();
    // Spans 2 columns (100 + 10 + 100 = 210)
    assert_rect_near(
        layout.geometry(children[0]).unwrap().rect,
        Rect::new(0.0, 0.0, 210.0, 40.0),
        "grid_column_span 2",
    );
    // Placed in col 3, spans 2 rows (40 + 5 + 40 = 85)
    assert_rect_near(
        layout.geometry(children[1]).unwrap().rect,
        Rect::new(220.0, 0.0, 100.0, 85.0),
        "grid_row_span 2",
    );
    assert_rect_near(
        layout.geometry(children[2]).unwrap().rect,
        Rect::new(0.0, 45.0, 100.0, 40.0),
        "next row col 1",
    );
    assert_rect_near(
        layout.geometry(children[3]).unwrap().rect,
        Rect::new(110.0, 45.0, 100.0, 40.0),
        "next row col 2",
    );
}

struct ZIndexStackApp;

impl Component for ZIndexStackApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        // Overlapping boxes in a Stack:
        // [0] z=10 (red)
        // [1] z=0  (green)
        // [2] z=10 (blue)  -- ties with [0], declared later => painted AFTER [0], hit FIRST!
        // [3] z=-5 (white) -- lowest z => painted FIRST, hit LAST!
        WidgetNode::container(vec![
            WidgetNode::container(vec![]).with_style(Style {
                width: Some(100.0),
                height: Some(100.0),
                z_index: Some(10),
                background_color: Some(Color::rgb(255, 0, 0)),
                ..Style::default()
            }),
            WidgetNode::container(vec![]).with_style(Style {
                width: Some(100.0),
                height: Some(100.0),
                background_color: Some(Color::rgb(0, 255, 0)),
                ..Style::default()
            }),
            WidgetNode::container(vec![]).with_style(Style {
                width: Some(100.0),
                height: Some(100.0),
                z_index: Some(10),
                background_color: Some(Color::rgb(0, 0, 255)),
                ..Style::default()
            }),
            WidgetNode::container(vec![]).with_style(Style {
                width: Some(100.0),
                height: Some(100.0),
                z_index: Some(-5),
                background_color: Some(Color::rgb(255, 255, 255)),
                ..Style::default()
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Stack(StackLayout {
                align: StackAlign::TopStart,
            })),
            width: Some(100.0),
            height: Some(100.0),
            ..Style::default()
        })
    }
}

#[test]
fn z_index_orders_scene_painting_ascending_and_hit_testing_descending_stably() {
    let mut rt = Runtime::new();
    let root = rt.mount(ZIndexStackApp);
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(100.0, 100.0), &MonospaceTextMeasurer::default());

    let children = rt.get_widget(root).unwrap().children();
    let scene = SceneBuilder::build_for_runtime(&rt, &layout).unwrap();
    let painted_colors: Vec<Color> = scene
        .draw_calls
        .iter()
        .filter_map(|dc| match dc {
            DrawCall::Rectangle { color, .. } => Some(*color),
            _ => None,
        })
        .collect();

    // Paint order: z=-5 (white), z=0 (green), z=10 first (red), z=10 second (blue)
    assert_eq!(
        painted_colors,
        vec![
            Color::rgb(255, 255, 255),
            Color::rgb(0, 255, 0),
            Color::rgb(255, 0, 0),
            Color::rgb(0, 0, 255),
        ]
    );

    // Hit test order: topmost painted (z=10 tie later sibling = children[2]) wins!
    let hit = layout.hit_test(rt.widget_tree().unwrap(), Point::new(50.0, 50.0));
    assert_eq!(hit, Some(children[2]));
}

struct TextAlignApp;

impl Component for TextAlignApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::text("Hi").with_style(Style {
                width: Some(100.0),
                height: Some(20.0),
                padding: Some(Insets::horizontal(10.0)),
                text_align: Some(TextAlign::Left),
                ..Style::default()
            }),
            WidgetNode::text("Hi").with_style(Style {
                width: Some(100.0),
                height: Some(20.0),
                padding: Some(Insets::horizontal(10.0)),
                text_align: Some(TextAlign::Center),
                ..Style::default()
            }),
            WidgetNode::text("Hi").with_style(Style {
                width: Some(100.0),
                height: Some(20.0),
                padding: Some(Insets::horizontal(10.0)),
                text_align: Some(TextAlign::Right),
                ..Style::default()
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(100.0),
            height: Some(60.0),
            ..Style::default()
        })
    }
}

#[test]
fn text_align_left_center_right_offsets_text_position_within_inner_width() {
    let mut rt = Runtime::new();
    rt.mount(TextAlignApp);
    let measurer = MonospaceTextMeasurer::fixed(10.0, 20.0);
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(100.0, 60.0), &measurer);

    let scene = SceneBuilder::build_for_runtime_with_measurer(&rt, &layout, &measurer).unwrap();
    let xs: Vec<f32> = scene
        .draw_calls
        .iter()
        .filter_map(|dc| match dc {
            DrawCall::Text { position, .. } => Some(position.x),
            _ => None,
        })
        .collect();

    // Box width = 100, horizontal padding = 10+10 => inner_w = 80.
    // "Hi" width = 2 * 10 = 20 => slack = 60.
    // Left => 10, Center => 10 + 30 = 40, Right => 10 + 60 = 70.
    assert_eq!(xs.len(), 3);
    assert!((xs[0] - 10.0).abs() < 1e-3, "left x: {}", xs[0]);
    assert!((xs[1] - 40.0).abs() < 1e-3, "center x: {}", xs[1]);
    assert!((xs[2] - 70.0).abs() < 1e-3, "right x: {}", xs[2]);
}

#[derive(Clone)]
struct DragTile {
    name: &'static str,
    log: Rc<RefCell<Vec<String>>>,
}

impl Component for DragTile {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let name = self.name;
        let log = Rc::clone(&self.log);
        ctx.on_event(move |event| {
            if let Event::Drag(drag) = event {
                let entry = match &drag.kind {
                    DragEventKind::Start { payload, .. } => {
                        format!("{name}:Start({})", payload.data)
                    }
                    DragEventKind::Over { payload, .. } => {
                        format!("{name}:Over({})", payload.data)
                    }
                    DragEventKind::Leave => format!("{name}:Leave"),
                    DragEventKind::Drop { payload, .. } => {
                        format!("{name}:Drop({})", payload.data)
                    }
                    DragEventKind::End { dropped } => format!("{name}:End({dropped})"),
                };
                log.borrow_mut().push(entry);
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });
        WidgetNode::container(vec![]).with_style(Style {
            width: Some(100.0),
            height: Some(60.0),
            ..Style::default()
        })
    }
}

struct DndBoardApp {
    show_source: Signal<bool>,
    log: Rc<RefCell<Vec<String>>>,
}

impl Component for DndBoardApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let mut children = Vec::new();
        if self.show_source.get() {
            children.push(WidgetNode::keyed_component(
                "source",
                DragTile {
                    name: "source",
                    log: Rc::clone(&self.log),
                },
            ));
        }
        children.push(WidgetNode::keyed_component(
            "target_a",
            DragTile {
                name: "target_a",
                log: Rc::clone(&self.log),
            },
        ));
        children.push(WidgetNode::keyed_component(
            "target_b",
            DragTile {
                name: "target_b",
                log: Rc::clone(&self.log),
            },
        ));
        WidgetNode::container(children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::row())),
            width: Some(300.0),
            height: Some(60.0),
            ..Style::default()
        })
    }
}

#[test]
fn internal_drag_and_drop_lifecycle_drop_cancel_and_detach_cleanup() {
    let show_source = Signal::new(true);
    let log = Rc::new(RefCell::new(Vec::<String>::new()));

    let mut rt = Runtime::new();
    let root = rt.mount(DndBoardApp {
        show_source: show_source.clone(),
        log: Rc::clone(&log),
    });
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(300.0, 60.0), &MonospaceTextMeasurer::default());

    let children = rt.get_widget(root).unwrap().children().to_vec();
    let source_id = children[0];
    let target_a_id = children[1];
    let target_b_id = children[2];

    // 1. Full drop lifecycle: Start -> Over(A) -> Leave(A) + Over(B) -> Drop(B) + End(true)
    rt.start_drag(source_id, DragPayload::text("task-42"), (20.0, 20.0))
        .unwrap();
    let (active_src, active_payload) = rt.active_drag().expect("active drag");
    assert_eq!(active_src, source_id);
    assert_eq!(active_payload, &DragPayload::text("task-42"));

    assert_eq!(
        rt.update_drag(&layout, (150.0, 30.0)).unwrap(),
        Some(target_a_id)
    );
    assert_eq!(
        rt.update_drag(&layout, (250.0, 30.0)).unwrap(),
        Some(target_b_id)
    );
    assert!(rt.finish_drag(&layout, (250.0, 30.0)).unwrap());
    assert!(rt.active_drag().is_none());

    assert_eq!(
        *log.borrow(),
        vec![
            "source:Start(task-42)",
            "target_a:Over(task-42)",
            "target_a:Leave",
            "target_b:Over(task-42)",
            "target_b:Drop(task-42)",
            "source:End(true)",
        ]
    );

    // 2. Cancel lifecycle: Start -> Over(A) -> cancel_drag => Leave(A) + End(false)
    log.borrow_mut().clear();
    rt.start_drag(source_id, DragPayload::text("task-99"), (10.0, 10.0))
        .unwrap();
    assert_eq!(
        rt.update_drag(&layout, (150.0, 30.0)).unwrap(),
        Some(target_a_id)
    );
    rt.cancel_drag().unwrap();
    assert!(rt.active_drag().is_none());

    assert_eq!(
        *log.borrow(),
        vec![
            "source:Start(task-99)",
            "target_a:Over(task-99)",
            "target_a:Leave",
            "source:End(false)",
        ]
    );

    // 3. Drop outside all targets => Leave(A) + End(false), returns false
    log.borrow_mut().clear();
    rt.start_drag(source_id, DragPayload::text("miss"), (10.0, 10.0))
        .unwrap();
    assert_eq!(
        rt.update_drag(&layout, (150.0, 30.0)).unwrap(),
        Some(target_a_id)
    );
    assert!(!rt.finish_drag(&layout, (500.0, 500.0)).unwrap());
    assert!(rt.active_drag().is_none());
    assert_eq!(
        *log.borrow(),
        vec![
            "source:Start(miss)",
            "target_a:Over(miss)",
            "target_a:Leave",
            "source:End(false)",
        ]
    );

    // 4. Detaching the drag source widget clears active_drag automatically
    rt.start_drag(source_id, DragPayload::text("detach"), (10.0, 10.0))
        .unwrap();
    assert!(rt.active_drag().is_some());
    show_source.set(false);
    rt.update();
    assert!(rt.active_drag().is_none());

    // 5. Unmounting clears active_drag
    let remaining = rt.get_widget(root).unwrap().children().to_vec();
    rt.start_drag(remaining[0], DragPayload::text("unmount"), (10.0, 10.0))
        .unwrap();
    assert!(rt.active_drag().is_some());
    rt.unmount();
    assert!(rt.active_drag().is_none());
}
