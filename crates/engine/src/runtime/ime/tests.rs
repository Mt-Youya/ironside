use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::Size;
use ironside_core::rich_text::{TextSpan, TextSpanStyle};
use ironside_core::style::{
    CaretShape, Color, FlexDirection, FlexLayout, LayoutMode, Overflow, Style, TextModifiers,
};
use ironside_core::theme::ThemeTokens;

use crate::layout::{LayoutTree, MonospaceTextMeasurer};
use crate::runtime::{Runtime, ScrollOffset};

struct MultiLineCaretWidget;

impl Component for MultiLineCaretWidget {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        ctx.set_focusable(true);
        let sel_bg = Color::rgba(59, 130, 246, 110);
        let line0 = WidgetNode::rich_text(vec![
            TextSpan {
                text: "hel".into(),
                style: TextSpanStyle::default(),
            },
            TextSpan {
                text: "lo".into(),
                style: TextSpanStyle {
                    background_color: Some(sel_bg),
                    ..TextSpanStyle::default()
                },
            },
        ])
        .with_style(Style {
            font_size: Some(14.0),
            ..Style::default()
        });

        let caret = WidgetNode::container(vec![]).with_style(Style {
            width: Some(1.0),
            height: Some(20.0),
            caret_shape: Some(CaretShape::Bar),
            background_color: Some(Color::white()),
            ..Style::default()
        });

        let line1 = WidgetNode::container(vec![
            WidgetNode::rich_text(vec![TextSpan {
                text: "wor".into(),
                style: TextSpanStyle {
                    background_color: Some(sel_bg),
                    ..TextSpanStyle::default()
                },
            }])
            .with_style(Style {
                font_size: Some(14.0),
                ..Style::default()
            }),
            caret,
            WidgetNode::text("ld😀").with_style(Style {
                font_size: Some(14.0),
                ..Style::default()
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                ..FlexLayout::default()
            })),
            ..Style::default()
        });

        WidgetNode::container(vec![line0, line1]).with_style(Style {
            width: Some(240.0),
            height: Some(80.0),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}

struct ScrollHost;

impl Component for ScrollHost {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::container(vec![]).with_style(Style {
                width: Some(240.0),
                height: Some(100.0),
                flex_shrink: Some(0.0),
                ..Style::default()
            }),
            WidgetNode::component(MultiLineCaretWidget),
        ])
        .with_style(Style {
            width: Some(300.0),
            height: Some(120.0),
            overflow: Some(Overflow::Scroll),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}

#[test]
fn ime_snapshot_computes_multiline_selection_utf16_scroll_and_viewport_offset() {
    let mut rt = Runtime::new();
    let root_id = rt.mount(ScrollHost);
    let measurer = MonospaceTextMeasurer::default();
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(300.0, 200.0), &measurer);

    assert!(rt.ime_snapshot(&layout, &measurer).is_none());
    assert!(rt.focus_next().is_some());

    let base = rt
        .ime_snapshot(&layout, &measurer)
        .expect("focused snapshot");
    assert_eq!(base.text_before, "hello\nwor");
    assert_eq!(base.text_after, "ld😀");
    assert_eq!(base.selected_text(), Some("lo\nwor"));
    assert_eq!(base.text_before_cursor(5), "o\nwor");
    assert_eq!(base.text_after_cursor(3), "ld😀");
    assert_eq!(base.cursor_utf16_offset(), 9);
    assert_eq!(base.selection_utf16_range(), (3, 9));
    assert_eq!(base.selection_rects.len(), 2);

    rt.set_scroll_offset(root_id, ScrollOffset { x: 0.0, y: 35.0 });
    rt.set_viewport_offset((12.0, 44.0));
    let shifted = rt
        .ime_snapshot(&layout, &measurer)
        .expect("shifted snapshot");
    assert!((shifted.caret_rect.x - (base.caret_rect.x + 12.0)).abs() < 1e-3);
    assert!((shifted.caret_rect.y - (base.caret_rect.y - 35.0 + 44.0)).abs() < 1e-3);
    assert_eq!(shifted.selection_rects.len(), 2);
    assert!((shifted.selection_rects[0].x - (base.selection_rects[0].x + 12.0)).abs() < 1e-3);
    assert!(
        (shifted.selection_rects[0].y - (base.selection_rects[0].y - 35.0 + 44.0)).abs() < 1e-3
    );
}

struct CaretAtStartWidget {
    text: &'static str,
    text_color: Color,
    dim: bool,
}

impl Component for CaretAtStartWidget {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        ctx.set_focusable(true);
        let caret = WidgetNode::container(vec![]).with_style(Style {
            width: Some(1.0),
            height: Some(20.0),
            caret_shape: Some(CaretShape::Bar),
            // Accent caret color distinct from normal body text color.
            background_color: Some(Color::rgb(59, 130, 246)),
            ..Style::default()
        });
        let trailing = WidgetNode::text(self.text).with_style(Style {
            color: Some(self.text_color),
            font_size: Some(14.0),
            text_modifiers: self.dim.then_some(TextModifiers::DIM),
            ..Style::default()
        });
        WidgetNode::container(vec![caret, trailing]).with_style(Style {
            width: Some(240.0),
            height: Some(36.0),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}

#[test]
fn caret_at_index_zero_with_accent_caret_preserves_normal_text_and_skips_muted_placeholder() {
    let measurer = MonospaceTextMeasurer::default();

    // Caret at index 0 with accent color and regular body text color MUST NOT drop content.
    let mut rt_content = Runtime::new();
    rt_content.mount(CaretAtStartWidget {
        text: "Hello 中文内容",
        text_color: Color::rgb(248, 250, 252),
        dim: false,
    });
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt_content.widget_tree().unwrap());
    layout.compute(Size::new(300.0, 100.0), &measurer);
    assert!(rt_content.focus_next().is_some());
    let snap = rt_content
        .ime_snapshot(&layout, &measurer)
        .expect("focused snapshot with content after caret");
    assert_eq!(snap.text_before, "");
    assert_eq!(snap.text_after, "Hello 中文内容");
    assert_eq!(snap.cursor_utf16_offset(), 0);

    // Explicit muted placeholder color or dim modifier is still excluded.
    let mut rt_muted = Runtime::new();
    rt_muted.mount(CaretAtStartWidget {
        text: "Type here...",
        text_color: ThemeTokens::dark().text_muted,
        dim: false,
    });
    let mut layout_muted = LayoutTree::new();
    layout_muted.sync_widget_tree(rt_muted.widget_tree().unwrap());
    layout_muted.compute(Size::new(300.0, 100.0), &measurer);
    assert!(rt_muted.focus_next().is_some());
    let snap_muted = rt_muted
        .ime_snapshot(&layout_muted, &measurer)
        .expect("focused snapshot with muted placeholder");
    assert_eq!(snap_muted.text_before, "");
    assert_eq!(snap_muted.text_after, "");

    let mut rt_dim = Runtime::new();
    rt_dim.mount(CaretAtStartWidget {
        text: "输入待办...",
        text_color: Color::rgb(120, 130, 145),
        dim: true,
    });
    let mut layout_dim = LayoutTree::new();
    layout_dim.sync_widget_tree(rt_dim.widget_tree().unwrap());
    layout_dim.compute(Size::new(300.0, 100.0), &measurer);
    assert!(rt_dim.focus_next().is_some());
    let snap_dim = rt_dim
        .ime_snapshot(&layout_dim, &measurer)
        .expect("focused snapshot with dim placeholder");
    assert_eq!(snap_dim.text_before, "");
    assert_eq!(snap_dim.text_after, "");
}
