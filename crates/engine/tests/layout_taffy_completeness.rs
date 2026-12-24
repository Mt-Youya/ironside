mod common;

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use common::{assert_geom, fixed_box, flex_col, flex_row, id, measurer_10x20, stack_style};
use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::{Insets, Point, Size, Transform};
use ironside_core::i18n::LocaleId;
use ironside_core::style::{
    Border, BorderSides, BorderStyle, Color, FlexAlign, FlexDirection, FlexLayout, GridLayout,
    GridTrack, GridTrackMax, LayoutDirection, LayoutMode, MarginAuto, Overflow, StackAlign, Style,
};
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer};
use ironside_engine::runtime::Runtime;
use ironside_reactivity::signal;

fn solid_border(width: f32) -> Border {
    Border {
        width,
        color: Color::rgb(80, 90, 100),
        style: BorderStyle::Solid,
    }
}

#[test]
fn border_and_border_sides_reserve_taffy_box_model_space() {
    let measurer = measurer_10x20();

    // Uniform border + padding inside a fixed 200x100 container.
    let mut tree = LayoutTree::new();
    tree.upsert_leaf(
        id(2),
        Some(Style {
            flex_grow: Some(1.0),
            height: Some(30.0),
            ..Style::empty()
        }),
        None,
    );
    tree.upsert_container(
        id(1),
        Some(Style {
            width: Some(200.0),
            height: Some(100.0),
            padding: Some(Insets::all(10.0)),
            border: Some(solid_border(6.0)),
            ..flex_row(0.0)
        }),
        &[id(2)],
    );
    tree.set_root(Some(id(1)));
    tree.compute(Constraints::loose(), &measurer);

    assert_geom(&tree, id(1), (0.0, 0.0, 200.0, 100.0), "bordered container");
    // Child inset by border(6) + padding(10) = 16; inner width = 200 - 12 - 20 = 168.
    assert_geom(
        &tree,
        id(2),
        (16.0, 16.0, 168.0, 30.0),
        "child inset inside uniform border",
    );

    // Asymmetric per-side borders on an auto-sized container.
    let mut sides_tree = LayoutTree::new();
    sides_tree.upsert_leaf(id(2), Some(fixed_box(50.0, 20.0)), None);
    sides_tree.upsert_container(
        id(1),
        Some(Style {
            border_sides: Some(BorderSides {
                top: Some(solid_border(4.0)),
                right: Some(solid_border(8.0)),
                bottom: Some(solid_border(12.0)),
                left: Some(solid_border(16.0)),
            }),
            ..flex_col(0.0)
        }),
        &[id(2)],
    );
    sides_tree.set_root(Some(id(1)));
    sides_tree.compute(Constraints::loose(), &measurer);

    assert_geom(
        &sides_tree,
        id(1),
        (0.0, 0.0, 74.0, 36.0),
        "auto container includes asymmetric border widths",
    );
    assert_geom(
        &sides_tree,
        id(2),
        (16.0, 4.0, 50.0, 20.0),
        "child offset by left=16 top=4 borders",
    );
}

struct IndependentOverflowApp;

impl Component for IndependentOverflowApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        // Box A: clips X only, allows Y overflow.
        let clip_x_only =
            WidgetNode::container(vec![WidgetNode::container(vec![]).with_style(Style {
                flex_shrink: Some(0.0),
                ..fixed_box(160.0, 120.0)
            })])
            .with_style(Style {
                overflow_x: Some(Overflow::Clip),
                overflow_y: Some(Overflow::Visible),
                ..fixed_box(80.0, 50.0)
            });

        // Box B: Overflow::Auto clips both axes and scrolls content.
        let scroll_auto = WidgetNode::container(vec![
            WidgetNode::container(vec![]).with_style(Style {
                flex_shrink: Some(0.0),
                ..fixed_box(80.0, 50.0)
            }),
            WidgetNode::container(vec![]).with_style(Style {
                flex_shrink: Some(0.0),
                ..fixed_box(80.0, 50.0)
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            overflow: Some(Overflow::Auto),
            ..fixed_box(80.0, 50.0)
        });

        WidgetNode::container(vec![clip_x_only, scroll_auto]).with_style(Style {
            width: Some(300.0),
            height: Some(200.0),
            ..flex_row(40.0)
        })
    }
}

#[test]
fn independent_overflow_axes_and_scroll_auto_clip_subtree_bounds_and_hit_test() {
    let mut rt = Runtime::new();
    let root = rt.mount(IndependentOverflowApp);
    let tree = rt.widget_tree().expect("mounted tree");

    let children = tree.get(root).unwrap().children();
    let clip_x_box = children[0];
    let clip_x_child = tree.get(clip_x_box).unwrap().children()[0];
    let scroll_box = children[1];
    let scroll_item_0 = tree.get(scroll_box).unwrap().children()[0];
    let scroll_item_1 = tree.get(scroll_box).unwrap().children()[1];

    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(tree);
    layout.compute(Size::new(300.0, 200.0), &MonospaceTextMeasurer::default());

    // Box A is at (0, 0, 80, 50) with child (0, 0, 160, 120):
    // X overflow at (100, 25) is clipped -> hits root.
    assert_eq!(layout.hit_test(tree, Point::new(100.0, 25.0)), Some(root));
    // Y overflow at (40, 90) remains visible -> hits child!
    assert_eq!(
        layout.hit_test(tree, Point::new(40.0, 90.0)),
        Some(clip_x_child)
    );
    // Corner outside both X clip and Y bounds is clipped -> hits root.
    assert_eq!(layout.hit_test(tree, Point::new(100.0, 90.0)), Some(root));

    // Box B (Overflow::Auto) is at (120, 0, 80, 50); scroll_item_1 lies at y=50..100.
    // Outside viewport at (150, 75) MUST be clipped by SubtreeBounds & hit test -> hits root.
    assert_eq!(layout.hit_test(tree, Point::new(150.0, 75.0)), Some(root));
    // Inside viewport at scroll_y = 0 hits scroll_item_0.
    assert_eq!(
        layout.hit_test_with_scroll(tree, Point::new(150.0, 25.0), |_| (0.0, 0.0)),
        Some(scroll_item_0)
    );
    // Scrolling down 50px brings scroll_item_1 into (150, 25), while (150, 75) stays clipped.
    assert_eq!(
        layout.hit_test_with_scroll(tree, Point::new(150.0, 25.0), |w| {
            if w == scroll_box {
                (0.0, 50.0)
            } else {
                (0.0, 0.0)
            }
        }),
        Some(scroll_item_1)
    );
    assert_eq!(
        layout.hit_test_with_scroll(tree, Point::new(150.0, 75.0), |w| {
            if w == scroll_box {
                (0.0, 50.0)
            } else {
                (0.0, 0.0)
            }
        }),
        Some(root)
    );
}

#[test]
fn margin_auto_centering_and_percentage_spacing_constraints() {
    let measurer = measurer_10x20();

    // 1. Horizontal + vertical margin: auto centering inside 300x200 flex column.
    let mut tree = LayoutTree::new();
    tree.upsert_leaf(
        id(2),
        Some(Style {
            width: Some(100.0),
            height: Some(40.0),
            margin_auto: Some(MarginAuto::all()),
            ..Style::empty()
        }),
        None,
    );
    tree.upsert_container(
        id(1),
        Some(Style {
            width: Some(300.0),
            height: Some(200.0),
            ..flex_col(0.0)
        }),
        &[id(2)],
    );
    tree.set_root(Some(id(1)));
    tree.compute(Constraints::loose(), &measurer);
    assert_geom(
        &tree,
        id(2),
        (100.0, 80.0, 100.0, 40.0),
        "margin: auto centers both axes",
    );

    // 2. Mixed pixel vertical margin + horizontal margin: auto.
    let mut mixed_tree = LayoutTree::new();
    mixed_tree.upsert_leaf(
        id(2),
        Some(Style {
            width: Some(100.0),
            height: Some(40.0),
            margin: Some(Insets::vertical(12.0)),
            margin_auto: Some(MarginAuto::horizontal()),
            ..Style::empty()
        }),
        None,
    );
    mixed_tree.upsert_container(
        id(1),
        Some(Style {
            width: Some(300.0),
            height: Some(200.0),
            ..flex_col(0.0)
        }),
        &[id(2)],
    );
    mixed_tree.set_root(Some(id(1)));
    mixed_tree.compute(Constraints::loose(), &measurer);
    assert_geom(
        &mixed_tree,
        id(2),
        (100.0, 12.0, 100.0, 40.0),
        "margin: 12px auto centers horizontally with 12px top margin",
    );

    // 3. Percentage padding, margin, min_width, max_width:
    // CSS resolves percentage padding against the parent's width (400px), so place the padded
    // container inside a 400px root: 5% horizontal padding = 20px each side => inner width = 360px.
    let mut pct_tree = LayoutTree::new();
    pct_tree.upsert_leaf(
        id(3),
        Some(Style {
            min_width_percent: Some(50.0),
            height: Some(20.0),
            margin_percent: Some(Insets::new(0.0, 0.0, 0.0, 10.0)),
            ..Style::empty()
        }),
        None,
    );
    pct_tree.upsert_leaf(
        id(4),
        Some(Style {
            width: Some(300.0),
            max_width_percent: Some(25.0),
            height: Some(20.0),
            ..Style::empty()
        }),
        None,
    );
    pct_tree.upsert_container(
        id(2),
        Some(Style {
            width: Some(400.0),
            height: Some(200.0),
            padding_percent: Some(Insets::horizontal(5.0)),
            ..flex_col(0.0)
        }),
        &[id(3), id(4)],
    );
    pct_tree.upsert_container(id(1), Some(fixed_box(400.0, 200.0)), &[id(2)]);
    pct_tree.set_root(Some(id(1)));
    pct_tree.compute(Constraints::loose(), &measurer);

    // Padded box inner width = 400 - 20 - 20 = 360.
    // Child 3: left padding 20 + 10% of 360 (=36) => x=56; min_width 50% of 360 => w=180.
    assert_geom(
        &pct_tree,
        id(3),
        (56.0, 0.0, 180.0, 20.0),
        "percent padding/margin/min_width",
    );
    // Child 4: capped by max_width 25% of 360 = 90.
    assert_geom(
        &pct_tree,
        id(4),
        (20.0, 20.0, 90.0, 20.0),
        "percent max_width caps explicit width",
    );
}

#[test]
fn flex_reverse_space_evenly_baseline_and_grid_minmax_autofit_autofill() {
    let measurer = measurer_10x20();

    // RowReverse
    let mut rev_row = LayoutTree::new();
    rev_row.upsert_leaf(id(2), Some(fixed_box(40.0, 20.0)), None);
    rev_row.upsert_leaf(id(3), Some(fixed_box(60.0, 20.0)), None);
    rev_row.upsert_container(
        id(1),
        Some(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::row_reverse())),
            ..fixed_box(200.0, 40.0)
        }),
        &[id(2), id(3)],
    );
    rev_row.set_root(Some(id(1)));
    rev_row.compute(Constraints::loose(), &measurer);
    assert_geom(
        &rev_row,
        id(2),
        (160.0, 0.0, 40.0, 20.0),
        "RowReverse first",
    );
    assert_geom(
        &rev_row,
        id(3),
        (100.0, 0.0, 60.0, 20.0),
        "RowReverse second",
    );

    // ColumnReverse
    let mut rev_col = LayoutTree::new();
    rev_col.upsert_leaf(id(2), Some(fixed_box(40.0, 20.0)), None);
    rev_col.upsert_leaf(id(3), Some(fixed_box(40.0, 30.0)), None);
    rev_col.upsert_container(
        id(1),
        Some(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column_reverse())),
            ..fixed_box(100.0, 100.0)
        }),
        &[id(2), id(3)],
    );
    rev_col.set_root(Some(id(1)));
    rev_col.compute(Constraints::loose(), &measurer);
    assert_geom(
        &rev_col,
        id(2),
        (0.0, 80.0, 40.0, 20.0),
        "ColumnReverse first at bottom",
    );
    assert_geom(
        &rev_col,
        id(3),
        (0.0, 50.0, 40.0, 30.0),
        "ColumnReverse second above first",
    );

    // SpaceEvenly + Baseline
    let mut align_tree = LayoutTree::new();
    align_tree.upsert_leaf(id(2), Some(fixed_box(40.0, 60.0)), None);
    align_tree.upsert_leaf(id(3), Some(fixed_box(40.0, 20.0)), None);
    align_tree.upsert_container(
        id(1),
        Some(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                main_align: FlexAlign::SpaceEvenly,
                cross_align: FlexAlign::Baseline,
                gap: 0.0,
            })),
            ..fixed_box(200.0, 80.0)
        }),
        &[id(2), id(3)],
    );
    align_tree.set_root(Some(id(1)));
    align_tree.compute(Constraints::loose(), &measurer);
    // Remaining main space = 200 - 80 = 120, split into 3 equal gaps of 40px => x = 40, 120.
    // Baseline aligns bottom of 20px box with bottom of 60px box => y = 40.
    assert_geom(
        &align_tree,
        id(2),
        (40.0, 0.0, 40.0, 60.0),
        "SpaceEvenly + Baseline tall child",
    );
    assert_geom(
        &align_tree,
        id(3),
        (120.0, 40.0, 40.0, 20.0),
        "SpaceEvenly + Baseline short child aligned to baseline",
    );

    // Grid MinMax
    let mut minmax_tree = LayoutTree::new();
    minmax_tree.upsert_leaf(id(2), Some(Style::empty()), None);
    minmax_tree.upsert_leaf(id(3), Some(Style::empty()), None);
    minmax_tree.upsert_container(
        id(1),
        Some(Style {
            layout: Some(LayoutMode::Grid(GridLayout {
                columns: vec![
                    GridTrack::MinMax {
                        min_px: 100.0,
                        max: GridTrackMax::Px(150.0),
                    },
                    GridTrack::MinMax {
                        min_px: 80.0,
                        max: GridTrackMax::Fr(1.0),
                    },
                ],
                rows: vec![GridTrack::Px(40.0)],
                column_gap: 0.0,
                row_gap: 0.0,
            })),
            ..fixed_box(400.0, 40.0)
        }),
        &[id(2), id(3)],
    );
    minmax_tree.set_root(Some(id(1)));
    minmax_tree.compute(Constraints::loose(), &measurer);
    assert_geom(
        &minmax_tree,
        id(2),
        (0.0, 0.0, 150.0, 40.0),
        "minmax(100px, 150px) expands to 150px",
    );
    assert_geom(
        &minmax_tree,
        id(3),
        (150.0, 0.0, 250.0, 40.0),
        "minmax(80px, 1fr) absorbs remaining 250px",
    );

    // Grid AutoFill vs AutoFit in 400px container with only 2 children (min_px = 100).
    let mut autofill = LayoutTree::new();
    autofill.upsert_leaf(id(2), Some(Style::empty()), None);
    autofill.upsert_leaf(id(3), Some(Style::empty()), None);
    autofill.upsert_container(
        id(1),
        Some(Style {
            layout: Some(LayoutMode::Grid(GridLayout {
                columns: vec![GridTrack::AutoFill { min_px: 100.0 }],
                rows: vec![GridTrack::Px(40.0)],
                ..GridLayout::default()
            })),
            ..fixed_box(400.0, 40.0)
        }),
        &[id(2), id(3)],
    );
    autofill.set_root(Some(id(1)));
    autofill.compute(Constraints::loose(), &measurer);
    assert_geom(
        &autofill,
        id(2),
        (0.0, 0.0, 100.0, 40.0),
        "AutoFill preserves 4x100px tracks: item 0",
    );
    assert_geom(
        &autofill,
        id(3),
        (100.0, 0.0, 100.0, 40.0),
        "AutoFill preserves 4x100px tracks: item 1",
    );

    let mut autofit = LayoutTree::new();
    autofit.upsert_leaf(id(2), Some(Style::empty()), None);
    autofit.upsert_leaf(id(3), Some(Style::empty()), None);
    autofit.upsert_container(
        id(1),
        Some(Style {
            layout: Some(LayoutMode::Grid(GridLayout {
                columns: vec![GridTrack::AutoFit { min_px: 100.0 }],
                rows: vec![GridTrack::Px(40.0)],
                ..GridLayout::default()
            })),
            ..fixed_box(400.0, 40.0)
        }),
        &[id(2), id(3)],
    );
    autofit.set_root(Some(id(1)));
    autofit.compute(Constraints::loose(), &measurer);
    assert_geom(
        &autofit,
        id(2),
        (0.0, 0.0, 200.0, 40.0),
        "AutoFit collapses empty tracks: item 0 expands to 200px",
    );
    assert_geom(
        &autofit,
        id(3),
        (200.0, 0.0, 200.0, 40.0),
        "AutoFit collapses empty tracks: item 1 expands to 200px",
    );
}

#[test]
fn rtl_layout_direction_mirrors_flex_grid_stack_and_inherits_from_locale() {
    let measurer = measurer_10x20();
    let arabic = LocaleId::new("ar-SA");
    let english = LocaleId::new("en-US");
    assert_eq!(LayoutDirection::from_locale(&arabic), LayoutDirection::Rtl);
    assert_eq!(LayoutDirection::from_locale(&english), LayoutDirection::Ltr);

    // 1. RTL Flex Row mirrors LTR child order and start-edge alignment.
    let mut row = LayoutTree::new();
    row.upsert_leaf(id(2), Some(fixed_box(60.0, 30.0)), None);
    row.upsert_leaf(id(3), Some(fixed_box(40.0, 30.0)), None);
    row.upsert_container(
        id(1),
        Some(Style {
            direction: Some(LayoutDirection::from_locale(&arabic)),
            width: Some(200.0),
            height: Some(30.0),
            ..flex_row(10.0)
        }),
        &[id(2), id(3)],
    );
    row.set_root(Some(id(1)));
    row.compute(Constraints::loose(), &measurer);
    // First child at right edge: x = 200 - 60 = 140; second child to its left with 10px gap: x = 90.
    assert_geom(&row, id(2), (140.0, 0.0, 60.0, 30.0), "RTL row first child");
    assert_geom(&row, id(3), (90.0, 0.0, 40.0, 30.0), "RTL row second child");

    // 2. RTL Grid mirrors columns right-to-left.
    let mut grid = LayoutTree::new();
    grid.upsert_leaf(id(2), Some(Style::empty()), None);
    grid.upsert_leaf(id(3), Some(Style::empty()), None);
    grid.upsert_container(
        id(1),
        Some(Style {
            direction: Some(LayoutDirection::Rtl),
            layout: Some(LayoutMode::Grid(GridLayout {
                columns: vec![GridTrack::Px(80.0), GridTrack::Px(120.0)],
                rows: vec![GridTrack::Px(40.0)],
                ..GridLayout::default()
            })),
            ..fixed_box(200.0, 40.0)
        }),
        &[id(2), id(3)],
    );
    grid.set_root(Some(id(1)));
    grid.compute(Constraints::loose(), &measurer);
    assert_geom(
        &grid,
        id(2),
        (120.0, 0.0, 80.0, 40.0),
        "RTL grid col 0 on right",
    );
    assert_geom(
        &grid,
        id(3),
        (0.0, 0.0, 120.0, 40.0),
        "RTL grid col 1 on left",
    );

    // 3. RTL Stack aligns TopStart to top-right corner.
    let mut stack = LayoutTree::new();
    stack.upsert_leaf(id(2), Some(fixed_box(50.0, 20.0)), None);
    stack.upsert_container(
        id(1),
        Some(Style {
            direction: Some(LayoutDirection::Rtl),
            width: Some(200.0),
            height: Some(80.0),
            ..stack_style(StackAlign::TopStart)
        }),
        &[id(2)],
    );
    stack.set_root(Some(id(1)));
    stack.compute(Constraints::loose(), &measurer);
    assert_geom(
        &stack,
        id(2),
        (150.0, 0.0, 50.0, 20.0),
        "RTL stack TopStart aligns to top-right",
    );

    // 4. Direction inheritance down nested containers + local LTR override + dynamic toggle.
    struct NestedDirectionApp {
        dir: ironside_reactivity::Signal<LayoutDirection>,
    }
    impl Component for NestedDirectionApp {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            let inherited_row = WidgetNode::container(vec![
                WidgetNode::container(vec![]).with_style(fixed_box(40.0, 20.0)),
                WidgetNode::container(vec![]).with_style(fixed_box(30.0, 20.0)),
            ])
            .with_style(Style {
                width: Some(200.0),
                height: Some(20.0),
                ..flex_row(0.0)
            });

            let forced_ltr_row = WidgetNode::container(vec![
                WidgetNode::container(vec![]).with_style(fixed_box(40.0, 20.0)),
                WidgetNode::container(vec![]).with_style(fixed_box(30.0, 20.0)),
            ])
            .with_style(Style {
                direction: Some(LayoutDirection::Ltr),
                width: Some(200.0),
                height: Some(20.0),
                ..flex_row(0.0)
            });

            WidgetNode::container(vec![inherited_row, forced_ltr_row]).with_style(Style {
                direction: Some(self.dir.get()),
                width: Some(200.0),
                height: Some(40.0),
                ..flex_col(0.0)
            })
        }
    }

    let dir_sig = signal(LayoutDirection::Rtl);
    let mut rt = Runtime::new();
    let root = rt.mount(NestedDirectionApp {
        dir: dir_sig.clone(),
    });
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(200.0, 40.0), &measurer);

    let rows = rt.get_widget(root).unwrap().children().to_vec();
    let inherited_items = rt.get_widget(rows[0]).unwrap().children().to_vec();
    let forced_items = rt.get_widget(rows[1]).unwrap().children().to_vec();

    // Inherited row lays out right-to-left; forced LTR row stays left-to-right.
    assert_geom(
        &layout,
        inherited_items[0],
        (160.0, 0.0, 40.0, 20.0),
        "inherited RTL item 0",
    );
    assert_geom(
        &layout,
        inherited_items[1],
        (130.0, 0.0, 30.0, 20.0),
        "inherited RTL item 1",
    );
    assert_geom(
        &layout,
        forced_items[0],
        (0.0, 20.0, 40.0, 20.0),
        "forced LTR item 0",
    );
    assert_geom(
        &layout,
        forced_items[1],
        (40.0, 20.0, 30.0, 20.0),
        "forced LTR item 1",
    );

    // Dynamically switching root to LTR flips inherited row back to LTR.
    dir_sig.set(LayoutDirection::Ltr);
    rt.update();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(200.0, 40.0), &measurer);
    assert_geom(
        &layout,
        inherited_items[0],
        (0.0, 0.0, 40.0, 20.0),
        "toggled back to LTR item 0",
    );
}

struct TransformHitTestApp;

impl Component for TransformHitTestApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        // [0] Translated box: layout (0, 0, 40, 40) -> screen (150, 50, 40, 40)
        let translated = WidgetNode::container(vec![]).with_style(Style {
            transform: Some(Transform::translate(150.0, 50.0)),
            ..fixed_box(40.0, 40.0)
        });

        // [1] Scaled 2x box: layout (0, 40, 40, 20), center (20, 50) -> screen (0, 40) expanded to (0..40, 30..70)
        // Place with margin so center is well inside canvas: layout (60, 100, 40, 20), center (80, 110)
        // -> scaled 2x covers (40..120, 90..130).
        let scaled = WidgetNode::container(vec![]).with_style(Style {
            margin: Some(Insets::new(60.0, 0.0, 0.0, 60.0)),
            transform: Some(Transform::scale(2.0, 2.0)),
            ..fixed_box(40.0, 20.0)
        });

        // [2] Rotated 90 deg bar: layout (60, 160, 80, 20), center (100, 170)
        // -> rotated 90 deg covers (90..110, 130..210).
        let rotated_90 = WidgetNode::container(vec![]).with_style(Style {
            margin: Some(Insets::new(40.0, 0.0, 0.0, 60.0)),
            transform: Some(Transform::rotate(FRAC_PI_2)),
            ..fixed_box(80.0, 20.0)
        });

        // [3] Rotated 45 deg square: layout (200, 200, 100, 100), center (250, 250)
        // Diamond extends vertically/horizontally to 250 +/- 50*sqrt(2) ~= 250 +/- 70.71.
        let rotated_45 = WidgetNode::container(vec![]).with_style(Style {
            margin: Some(Insets::new(20.0, 0.0, 0.0, 200.0)),
            transform: Some(Transform::rotate(FRAC_PI_4)),
            ..fixed_box(100.0, 100.0)
        });

        // [4] Singular zero-scale box: never hittable, must not NaN/panic.
        let singular = WidgetNode::container(vec![]).with_style(Style {
            transform: Some(Transform::scale(0.0, 1.0)),
            ..fixed_box(40.0, 40.0)
        });

        WidgetNode::container(vec![translated, scaled, rotated_90, rotated_45, singular])
            .with_style(Style {
                width: Some(400.0),
                height: Some(400.0),
                ..flex_col(0.0)
            })
    }
}

#[test]
fn hit_test_inverts_2d_translate_scale_rotate_and_preserves_subtree_bounds() {
    let mut rt = Runtime::new();
    let root = rt.mount(TransformHitTestApp);
    let tree = rt.widget_tree().expect("tree");

    let children = tree.get(root).unwrap().children();
    let (translated, scaled, rotated_90, rotated_45, singular) = (
        children[0],
        children[1],
        children[2],
        children[3],
        children[4],
    );

    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(tree);
    layout.compute(Size::new(400.0, 400.0), &MonospaceTextMeasurer::default());

    // Translated: layout at (0, 0, 40, 40), moved to (150, 50, 40, 40).
    assert_eq!(
        layout.hit_test(tree, Point::new(170.0, 70.0)),
        Some(translated)
    );
    // Original untransformed spot now hits root instead of translated.
    assert_eq!(layout.hit_test(tree, Point::new(20.0, 20.0)), Some(root));

    // Scaled 2x around (80, 110) => covers x in [40, 120), y in [90, 130).
    assert_eq!(layout.hit_test(tree, Point::new(45.0, 95.0)), Some(scaled));
    assert_eq!(
        layout.hit_test(tree, Point::new(115.0, 125.0)),
        Some(scaled)
    );
    assert_eq!(layout.hit_test(tree, Point::new(35.0, 110.0)), Some(root));

    // Rotated 90° around (100, 170) => horizontal 80x20 bar becomes vertical 20x80 covering x:[90,110), y:[130,210).
    assert_eq!(
        layout.hit_test(tree, Point::new(100.0, 135.0)),
        Some(rotated_90)
    );
    assert_eq!(
        layout.hit_test(tree, Point::new(100.0, 205.0)),
        Some(rotated_90)
    );
    // Former left/right arms at (65, 170) and (135, 170) are now empty!
    assert_eq!(layout.hit_test(tree, Point::new(65.0, 170.0)), Some(root));
    assert_eq!(layout.hit_test(tree, Point::new(135.0, 170.0)), Some(root));

    // Rotated 45° around center (250, 250) of 100x100 square.
    // Top tip of rotated diamond is at y = 250 - 70.71 = 179.29 -> (250, 185) is OUTSIDE original [200,300] but INSIDE rotated diamond!
    assert_eq!(
        layout.hit_test(tree, Point::new(250.0, 185.0)),
        Some(rotated_45)
    );
    // Original top-left corner (205, 205) is OUTSIDE rotated diamond (|dx|+|dy| = 90 > 50*sqrt(2) ~= 70.71)!
    assert_eq!(layout.hit_test(tree, Point::new(205.0, 205.0)), Some(root));

    // Singular zero-scale box cannot be hit even at its layout origin.
    let s_rect = layout.geometry(singular).unwrap().rect;
    assert_ne!(
        layout.hit_test(tree, Point::new(s_rect.x + 10.0, s_rect.y + 10.0)),
        Some(singular)
    );
}

struct ClippedTranslatedApp;

impl Component for ClippedTranslatedApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        // Parent clip box (0, 0, 100, 100) contains child (0, 0, 60, 60) translated +70px right -> visual x in [70, 130).
        // Ancestor clip cuts off x >= 100!
        WidgetNode::container(vec![
            WidgetNode::container(vec![WidgetNode::container(vec![]).with_style(Style {
                transform: Some(Transform::translate(70.0, 0.0)),
                ..fixed_box(60.0, 60.0)
            })])
            .with_style(Style {
                overflow: Some(Overflow::Clip),
                ..fixed_box(100.0, 100.0)
            }),
        ])
        .with_style(fixed_box(200.0, 100.0))
    }
}

#[test]
fn ancestor_clip_constrains_transformed_descendant_hit_test() {
    let mut rt = Runtime::new();
    let root = rt.mount(ClippedTranslatedApp);
    let tree = rt.widget_tree().expect("tree");

    let clip_box = tree.get(root).unwrap().children()[0];
    let moved_child = tree.get(clip_box).unwrap().children()[0];

    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(tree);
    layout.compute(Size::new(200.0, 100.0), &MonospaceTextMeasurer::default());

    // Inside both clip [0,100) and translated child [70,130) -> hits moved_child.
    assert_eq!(
        layout.hit_test(tree, Point::new(85.0, 30.0)),
        Some(moved_child)
    );
    // Inside translated child [70,130) but outside ancestor clip [0,100) -> clipped, hits root!
    assert_eq!(layout.hit_test(tree, Point::new(115.0, 30.0)), Some(root));
    // Inside clip [0,100) but left of translated child -> hits clip_box.
    assert_eq!(
        layout.hit_test(tree, Point::new(30.0, 30.0)),
        Some(clip_box)
    );
}

struct NestedTransformsApp;

impl Component for NestedTransformsApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        // Parent (0, 0, 100, 100) translated by (+80, +50) -> visual (80..180, 50..150).
        // Child at local (20, 40, 60, 20), center (50, 50), rotated 90° -> local (40..60, 20..80)
        // -> screen (120..140, 70..130).
        let child = WidgetNode::container(vec![]).with_style(Style {
            margin: Some(Insets::new(40.0, 0.0, 0.0, 20.0)),
            transform: Some(Transform::rotate(FRAC_PI_2)),
            ..fixed_box(60.0, 20.0)
        });
        let parent = WidgetNode::container(vec![child]).with_style(Style {
            transform: Some(Transform::translate(80.0, 50.0)),
            ..fixed_box(100.0, 100.0)
        });
        WidgetNode::container(vec![parent]).with_style(fixed_box(300.0, 300.0))
    }
}

#[test]
fn hit_test_composes_nested_parent_and_child_2d_transforms() {
    let mut rt = Runtime::new();
    let root = rt.mount(NestedTransformsApp);
    let tree = rt.widget_tree().expect("tree");

    let parent = tree.get(root).unwrap().children()[0];
    let child = tree.get(parent).unwrap().children()[0];

    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(tree);
    layout.compute(Size::new(300.0, 300.0), &MonospaceTextMeasurer::default());

    // Screen (130, 75) -> parent local (50, 25) -> child rotated local (25, 50) -> inside child!
    assert_eq!(layout.hit_test(tree, Point::new(130.0, 75.0)), Some(child));
    // Screen (105, 100) -> parent local (25, 50) -> rotated child does NOT cover x=25 -> hits parent!
    assert_eq!(
        layout.hit_test(tree, Point::new(105.0, 100.0)),
        Some(parent)
    );
    // Screen (20, 20) -> outside translated parent -> hits root!
    assert_eq!(layout.hit_test(tree, Point::new(20.0, 20.0)), Some(root));
}

#[test]
fn rtl_column_mirrors_cross_axis_start_and_end_and_incremental_transform_sync_updates_bounds() {
    let measurer = measurer_10x20();

    // RTL Column with cross_align: Start packs children against the right edge.
    let mut col = LayoutTree::new();
    col.upsert_leaf(id(2), Some(fixed_box(60.0, 20.0)), None);
    col.upsert_leaf(
        id(3),
        Some(Style {
            align_self: Some(FlexAlign::End),
            ..fixed_box(40.0, 20.0)
        }),
        None,
    );
    col.upsert_container(
        id(1),
        Some(Style {
            direction: Some(LayoutDirection::Rtl),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                main_align: FlexAlign::Start,
                cross_align: FlexAlign::Start,
                gap: 0.0,
            })),
            ..fixed_box(200.0, 80.0)
        }),
        &[id(2), id(3)],
    );
    col.set_root(Some(id(1)));
    col.compute(Constraints::loose(), &measurer);
    assert_geom(
        &col,
        id(2),
        (140.0, 0.0, 60.0, 20.0),
        "RTL column cross_align Start aligns right",
    );
    assert_geom(
        &col,
        id(3),
        (0.0, 20.0, 40.0, 20.0),
        "RTL column align_self End aligns left",
    );

    // Incremental update of border + transform refreshes both geometry and hit-test SubtreeBounds.
    struct DynamicBoxApp {
        shifted: ironside_reactivity::Signal<bool>,
    }
    impl Component for DynamicBoxApp {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            let shifted = self.shifted.get();
            WidgetNode::container(vec![WidgetNode::container(vec![]).with_style(Style {
                transform: shifted.then_some(Transform::translate(100.0, 0.0)),
                ..fixed_box(40.0, 40.0)
            })])
            .with_style(Style {
                border: shifted.then(|| solid_border(5.0)),
                ..fixed_box(200.0, 100.0)
            })
        }
    }

    let shifted = signal(false);
    let mut rt = Runtime::new();
    let root = rt.mount(DynamicBoxApp {
        shifted: shifted.clone(),
    });
    let child = rt.get_widget(root).unwrap().children()[0];

    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(200.0, 100.0), &measurer);
    assert_geom(&layout, child, (0.0, 0.0, 40.0, 40.0), "initial child");
    assert_eq!(
        layout.hit_test(rt.widget_tree().unwrap(), Point::new(20.0, 20.0)),
        Some(child)
    );

    let last_changes = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&last_changes);
    let _sub = rt.subscribe_changes(move |c| *sink.borrow_mut() = Some(c.clone()));

    shifted.set(true);
    rt.update();
    let changes = last_changes
        .borrow_mut()
        .take()
        .expect("incremental changes");
    layout.sync_changes(rt.widget_tree().unwrap(), &changes);
    layout.compute(Size::new(200.0, 100.0), &measurer);

    // Border 5px shifts layout origin to (5, 5); translate(+100, 0) moves visual hit box to (105..145, 5..45).
    assert_geom(&layout, child, (5.0, 5.0, 40.0, 40.0), "bordered child");
    assert_eq!(
        layout.hit_test(rt.widget_tree().unwrap(), Point::new(125.0, 25.0)),
        Some(child)
    );
    assert_eq!(
        layout.hit_test(rt.widget_tree().unwrap(), Point::new(20.0, 20.0)),
        Some(root)
    );
}
