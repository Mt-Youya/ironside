use ironside_core::geometry::{Insets, Size};
use ironside_core::style::{
    FlexAlign, FlexDirection, FlexLayout, FlexWrap, LayoutMode, StackAlign, Style,
};

use super::geometry::Constraints;
use super::taffy_map::{
    map_cross_align, map_main_align, map_stack_align, to_root_taffy_style, to_taffy_style,
};

#[test]
fn dimension_and_box_spacing_mappings_use_taffy_016_compact_types() {
    let style = Style {
        width: Some(120.0),
        height: None,
        min_width: Some(40.0),
        min_height: None,
        max_width: Some(300.0),
        max_height: Some(200.0),
        padding: Some(Insets {
            top: 4.0,
            right: 8.0,
            bottom: 12.0,
            left: 16.0,
        }),
        margin: Some(Insets::all(6.0)),
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            main_align: FlexAlign::SpaceBetween,
            cross_align: FlexAlign::Center,
            gap: 10.0,
        })),
        ..Style::empty()
    };

    let mapped = to_taffy_style(Some(&style), false);
    assert_eq!(mapped.size.width, taffy::Dimension::length(120.0));
    assert_eq!(mapped.size.height, taffy::Dimension::auto());
    assert_eq!(
        mapped.min_size.width,
        taffy::LengthPercentageAuto::length(40.0)
    );
    assert_eq!(mapped.min_size.height, taffy::LengthPercentageAuto::auto());
    assert_eq!(
        mapped.max_size.width,
        taffy::LengthPercentageAuto::length(300.0)
    );
    assert_eq!(
        mapped.max_size.height,
        taffy::LengthPercentageAuto::length(200.0)
    );
    assert_eq!(mapped.padding.left, taffy::LengthPercentage::length(16.0));
    assert_eq!(mapped.padding.top, taffy::LengthPercentage::length(4.0));
    assert_eq!(mapped.margin.left, taffy::LengthPercentageAuto::length(6.0));
    assert_eq!(mapped.gap.width, taffy::LengthPercentage::length(10.0));
    assert_eq!(mapped.gap.height, taffy::LengthPercentage::length(10.0));
}

#[test]
fn dom_style_percent_wrap_basis_align_self_aspect_and_grid_span_mappings() {
    let style = Style {
        width_percent: Some(50.0),
        height_percent: Some(25.0),
        flex_wrap: Some(FlexWrap::WrapReverse),
        flex_basis: Some(80.0),
        align_self: Some(FlexAlign::End),
        aspect_ratio: Some(2.0),
        grid_column_span: Some(3),
        grid_row_span: Some(2),
        ..Style::empty()
    };

    let mapped = to_taffy_style(Some(&style), false);
    assert_eq!(mapped.size.width, taffy::Dimension::percent(0.5));
    assert_eq!(mapped.size.height, taffy::Dimension::percent(0.25));
    assert_eq!(mapped.flex_wrap, taffy::FlexWrap::WrapReverse);
    assert_eq!(mapped.flex_basis, taffy::Dimension::length(80.0));
    assert_eq!(mapped.align_self, Some(taffy::AlignSelf::FLEX_END));
    assert_eq!(mapped.aspect_ratio, Some(2.0));
    assert_eq!(mapped.grid_column, taffy::prelude::span(3));
    assert_eq!(mapped.grid_row, taffy::prelude::span(2));

    let in_stack = to_taffy_style(Some(&style), true);
    assert_eq!(in_stack.grid_column, taffy::prelude::line(1));
    assert_eq!(in_stack.grid_row, taffy::prelude::line(1));

    let invalid_ratio = Style {
        aspect_ratio: Some(-1.0),
        ..Style::empty()
    };
    assert_eq!(
        to_taffy_style(Some(&invalid_ratio), false).aspect_ratio,
        None
    );
}

#[test]
fn flex_and_stack_alignment_mappings_preserve_semantics() {
    assert_eq!(
        map_main_align(FlexAlign::Start),
        taffy::JustifyContent::FLEX_START
    );
    assert_eq!(
        map_main_align(FlexAlign::Center),
        taffy::JustifyContent::CENTER
    );
    assert_eq!(
        map_main_align(FlexAlign::End),
        taffy::JustifyContent::FLEX_END
    );
    assert_eq!(
        map_main_align(FlexAlign::Stretch),
        taffy::JustifyContent::STRETCH
    );
    assert_eq!(
        map_main_align(FlexAlign::SpaceBetween),
        taffy::JustifyContent::SPACE_BETWEEN
    );
    assert_eq!(
        map_main_align(FlexAlign::SpaceAround),
        taffy::JustifyContent::SPACE_AROUND
    );

    assert_eq!(
        map_cross_align(FlexAlign::Start),
        taffy::AlignItems::FLEX_START
    );
    assert_eq!(
        map_cross_align(FlexAlign::Center),
        taffy::AlignItems::CENTER
    );
    assert_eq!(map_cross_align(FlexAlign::End), taffy::AlignItems::FLEX_END);
    assert_eq!(
        map_cross_align(FlexAlign::Stretch),
        taffy::AlignItems::STRETCH
    );
    assert_eq!(
        map_cross_align(FlexAlign::SpaceBetween),
        taffy::AlignItems::FLEX_START
    );
    assert_eq!(
        map_cross_align(FlexAlign::SpaceAround),
        taffy::AlignItems::FLEX_START
    );

    assert_eq!(
        map_stack_align(StackAlign::TopStart),
        (taffy::AlignItems::START, taffy::AlignItems::START)
    );
    assert_eq!(
        map_stack_align(StackAlign::Center),
        (taffy::AlignItems::CENTER, taffy::AlignItems::CENTER)
    );
    assert_eq!(
        map_stack_align(StackAlign::BottomEnd),
        (taffy::AlignItems::END, taffy::AlignItems::END)
    );
}

#[test]
fn root_constraint_merging_handles_tight_and_bounded_clamping() {
    let base = Style {
        min_width: Some(50.0),
        max_width: Some(500.0),
        min_height: Some(300.0),
        max_height: Some(600.0),
        ..Style::empty()
    };

    let tight = to_root_taffy_style(Some(&base), Constraints::tight(Size::new(200.0, 150.0)));
    assert_eq!(tight.size.width, taffy::Dimension::length(200.0));
    assert_eq!(
        tight.min_size.width,
        taffy::LengthPercentageAuto::length(200.0)
    );
    assert_eq!(
        tight.max_size.width,
        taffy::LengthPercentageAuto::length(200.0)
    );
    assert_eq!(tight.size.height, taffy::Dimension::length(150.0));

    let ranged = to_root_taffy_style(
        Some(&base),
        Constraints {
            min_width: 80.0,
            max_width: 400.0,
            min_height: 0.0,
            max_height: 250.0,
        },
    );
    assert_eq!(
        ranged.min_size.width,
        taffy::LengthPercentageAuto::length(80.0)
    );
    assert_eq!(
        ranged.max_size.width,
        taffy::LengthPercentageAuto::length(400.0)
    );
    assert_eq!(
        ranged.min_size.height,
        taffy::LengthPercentageAuto::length(250.0)
    );
    assert_eq!(
        ranged.max_size.height,
        taffy::LengthPercentageAuto::length(250.0)
    );
}
