use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderSides, FlexAlign, FlexDirection, FlexLayout, FlexWrap, GridLayout, GridTrack,
    GridTrackMax, LayoutDirection, LayoutMode, MarginAuto, Overflow, Position, StackAlign,
    StackLayout, Style,
};
use taffy::prelude as tp;

use super::geometry::Constraints;

pub(crate) fn is_stack_layout(style: Option<&Style>) -> bool {
    matches!(
        style.and_then(|s| s.layout.as_ref()),
        Some(LayoutMode::Stack(_))
    )
}

pub(crate) fn to_taffy_style(style: Option<&Style>, parent_is_stack: bool) -> taffy::Style {
    to_taffy_style_with_direction(style, parent_is_stack, LayoutDirection::Ltr)
}

pub(crate) fn to_taffy_style_with_direction(
    style: Option<&Style>,
    parent_is_stack: bool,
    inherited_direction: LayoutDirection,
) -> taffy::Style {
    let mut taffy_style = taffy::Style::default();

    let direction = style
        .and_then(|s| s.direction)
        .unwrap_or(inherited_direction);
    taffy_style.direction = match direction {
        LayoutDirection::Ltr => taffy::Direction::Ltr,
        LayoutDirection::Rtl => taffy::Direction::Rtl,
    };

    let mode = style
        .and_then(|s| s.layout.as_ref())
        .cloned()
        .unwrap_or_default();

    if let Some(s) = style {
        taffy_style.size = taffy::Size {
            width: opt_dimension_or_percent(s.width, s.width_percent),
            height: opt_dimension_or_percent(s.height, s.height_percent),
        };
        taffy_style.min_size = taffy::Size {
            width: opt_length_or_percent_auto(s.min_width, s.min_width_percent),
            height: opt_length_or_percent_auto(s.min_height, s.min_height_percent),
        };
        taffy_style.max_size = taffy::Size {
            width: opt_length_or_percent_auto(s.max_width, s.max_width_percent),
            height: opt_length_or_percent_auto(s.max_height, s.max_height_percent),
        };
        taffy_style.aspect_ratio = s.aspect_ratio.filter(|v| v.is_finite() && *v > 0.0);
        taffy_style.padding = map_padding(s.padding, s.padding_percent);
        taffy_style.margin = map_margin(s.margin, s.margin_percent, s.margin_auto);
        taffy_style.border = map_border(s.border, s.border_sides);
        if let Some(wrap) = s.flex_wrap {
            taffy_style.flex_wrap = match wrap {
                FlexWrap::NoWrap => taffy::FlexWrap::NoWrap,
                FlexWrap::Wrap => taffy::FlexWrap::Wrap,
                FlexWrap::WrapReverse => taffy::FlexWrap::WrapReverse,
            };
        }
        taffy_style.flex_grow = s.flex_grow.unwrap_or(0.0);
        taffy_style.flex_shrink = s.flex_shrink.unwrap_or(1.0);
        if let Some(basis) = s.flex_basis.filter(|v| v.is_finite()) {
            taffy_style.flex_basis = taffy::Dimension::length(basis);
        }
        if let Some(align_self) = s.align_self {
            taffy_style.align_self = Some(map_cross_align(align_self));
        }
        taffy_style.overflow = map_overflow(s.overflow, s.overflow_x, s.overflow_y);
        if let Some(pos) = s.position {
            taffy_style.position = match pos {
                Position::Relative => taffy::Position::Relative,
                Position::Absolute => taffy::Position::Absolute,
            };
        }
        if let Some(inset) = s.inset {
            taffy_style.inset = taffy::Rect {
                top: opt_length_or_percent_auto(inset.top, None),
                right: opt_length_or_percent_auto(inset.right, None),
                bottom: opt_length_or_percent_auto(inset.bottom, None),
                left: opt_length_or_percent_auto(inset.left, None),
            };
        }
    }

    match mode {
        LayoutMode::Flex(flex) => apply_flex_layout(&mut taffy_style, &flex),
        LayoutMode::Stack(stack) => apply_stack_layout(&mut taffy_style, stack),
        LayoutMode::Grid(grid) => apply_grid_layout(&mut taffy_style, &grid),
    }

    // Taffy has no Stack mode; emulate it with a 1x1 Grid and pin all children to cell (1, 1) so they overlap.
    if parent_is_stack {
        taffy_style.grid_column = tp::line(1);
        taffy_style.grid_row = tp::line(1);
    } else if let Some(s) = style {
        if let Some(span) = s.grid_column_span {
            taffy_style.grid_column = tp::span(span.max(1));
        }
        if let Some(span) = s.grid_row_span {
            taffy_style.grid_row = tp::span(span.max(1));
        }
    }

    taffy_style
}

pub(crate) fn to_root_taffy_style(style: Option<&Style>, constraints: Constraints) -> taffy::Style {
    let mut taffy_style = to_taffy_style(style, false);

    apply_axis_constraints(
        &mut taffy_style.size.width,
        &mut taffy_style.min_size.width,
        &mut taffy_style.max_size.width,
        constraints.min_width,
        constraints.max_width,
    );
    apply_axis_constraints(
        &mut taffy_style.size.height,
        &mut taffy_style.min_size.height,
        &mut taffy_style.max_size.height,
        constraints.min_height,
        constraints.max_height,
    );

    if is_stack_layout(style) {
        update_stack_tracks(&mut taffy_style);
    }

    taffy_style
}

pub(crate) fn constraints_to_available_space(
    constraints: Constraints,
) -> taffy::Size<taffy::AvailableSpace> {
    let width = if constraints.max_width.is_finite() {
        taffy::AvailableSpace::Definite(constraints.max_width.max(0.0))
    } else {
        taffy::AvailableSpace::MaxContent
    };
    let height = if constraints.max_height.is_finite() {
        taffy::AvailableSpace::Definite(constraints.max_height.max(0.0))
    } else {
        taffy::AvailableSpace::MaxContent
    };

    taffy::Size { width, height }
}

fn apply_flex_layout(taffy_style: &mut taffy::Style, flex: &FlexLayout) {
    taffy_style.display = taffy::Display::Flex;
    taffy_style.flex_direction = match flex.direction {
        FlexDirection::Row => taffy::FlexDirection::Row,
        FlexDirection::Column => taffy::FlexDirection::Column,
        FlexDirection::RowReverse => taffy::FlexDirection::RowReverse,
        FlexDirection::ColumnReverse => taffy::FlexDirection::ColumnReverse,
    };
    taffy_style.justify_content = map_main_align(flex.main_align);
    taffy_style.align_items = map_cross_align(flex.cross_align);

    let gap = flex.gap.max(0.0);
    taffy_style.gap = taffy::Size {
        width: taffy::LengthPercentage::length(gap),
        height: taffy::LengthPercentage::length(gap),
    };
}

fn apply_grid_layout(taffy_style: &mut taffy::Style, grid: &GridLayout) {
    taffy_style.display = taffy::Display::Grid;
    taffy_style.grid_template_columns = grid.columns.iter().copied().map(map_grid_track).collect();
    taffy_style.grid_template_rows = grid.rows.iter().copied().map(map_grid_track).collect();
    taffy_style.gap = taffy::Size {
        width: taffy::LengthPercentage::length(grid.column_gap.max(0.0)),
        height: taffy::LengthPercentage::length(grid.row_gap.max(0.0)),
    };
}

fn map_grid_track(track: GridTrack) -> taffy::GridTemplateComponent<String> {
    match track {
        GridTrack::Auto => tp::auto(),
        GridTrack::Px(v) => tp::length(sanitize_non_negative(v)),
        GridTrack::Fr(v) => tp::fr(sanitize_non_negative(v)),
        GridTrack::MinMax { min_px, max } => {
            let min = tp::length(sanitize_non_negative(min_px));
            let max = match max {
                GridTrackMax::Auto => tp::auto(),
                GridTrackMax::Px(v) => tp::length(sanitize_non_negative(v)),
                GridTrackMax::Fr(v) => tp::fr(sanitize_non_negative(v)),
            };
            tp::minmax(min, max)
        }
        GridTrack::AutoFit { min_px } | GridTrack::AutoFill { min_px } => {
            let count = if matches!(track, GridTrack::AutoFit { .. }) {
                taffy::RepetitionCount::AutoFit
            } else {
                taffy::RepetitionCount::AutoFill
            };
            tp::repeat(
                count,
                vec![tp::minmax(
                    tp::length(sanitize_non_negative(min_px)),
                    tp::fr(1.0_f32),
                )],
            )
        }
    }
}

fn apply_stack_layout(taffy_style: &mut taffy::Style, stack: StackLayout) {
    taffy_style.display = taffy::Display::Grid;
    taffy_style.justify_content = taffy::AlignContent::STRETCH;
    taffy_style.align_content = taffy::AlignContent::STRETCH;

    let (justify_items, align_items) = map_stack_align(stack.align);
    taffy_style.justify_items = justify_items;
    taffy_style.align_items = align_items;

    update_stack_tracks(taffy_style);
}

fn update_stack_tracks(taffy_style: &mut taffy::Style) {
    // Taffy Grid needs minmax(0, 1fr) on fixed axes so oversized children do not expand the cell
    // past the container, and auto() on auto axes to shrink-wrap the largest child and wrap text.
    let col_track = if matches!(
        taffy_style.size.width.expand(),
        taffy::ExpandedDimension::Length(_) | taffy::ExpandedDimension::Percent(_)
    ) {
        tp::minmax(tp::zero(), tp::fr(1.0_f32))
    } else {
        tp::auto()
    };
    let row_track = if matches!(
        taffy_style.size.height.expand(),
        taffy::ExpandedDimension::Length(_) | taffy::ExpandedDimension::Percent(_)
    ) {
        tp::minmax(tp::zero(), tp::fr(1.0_f32))
    } else {
        tp::auto()
    };

    taffy_style.grid_template_columns = vec![col_track];
    taffy_style.grid_template_rows = vec![row_track];
}

fn apply_axis_constraints(
    size: &mut taffy::Dimension,
    min_size: &mut taffy::LengthPercentageAuto,
    max_size: &mut taffy::LengthPercentageAuto,
    c_min: f32,
    c_max: f32,
) {
    let c_min = if c_min.is_finite() {
        c_min.max(0.0)
    } else {
        0.0
    };
    let c_max = if c_max.is_finite() {
        c_max.max(c_min)
    } else {
        f32::INFINITY
    };

    if c_max.is_finite() && (c_max - c_min).abs() <= f32::EPSILON {
        *size = taffy::Dimension::length(c_min);
        let fixed_bound = taffy::LengthPercentageAuto::length(c_min);
        *min_size = fixed_bound;
        *max_size = fixed_bound;
        return;
    }

    let style_min = length_auto_value(*min_size);
    let style_max = length_auto_value(*max_size);

    if c_min > 0.0 {
        let merged_min = style_min.map_or(c_min, |s| s.max(c_min)).min(c_max);
        *min_size = taffy::LengthPercentageAuto::length(merged_min);
    } else if let Some(s) = style_min {
        *min_size = taffy::LengthPercentageAuto::length(s.min(c_max));
    }

    if c_max.is_finite() {
        let merged_max = style_max.map_or(c_max, |s| s.min(c_max)).max(c_min);
        *max_size = taffy::LengthPercentageAuto::length(merged_max);
    }
}

fn length_auto_value(dim: taffy::LengthPercentageAuto) -> Option<f32> {
    match dim.expand() {
        taffy::ExpandedLengthPercentageAuto::Length(v) => Some(v),
        _ => None,
    }
}

fn sanitize_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn sanitize_percent_ratio(pct: f32) -> f32 {
    if pct.is_finite() { pct / 100.0 } else { 0.0 }
}

fn opt_dimension_or_percent(px: Option<f32>, percent: Option<f32>) -> taffy::Dimension {
    match (px, percent) {
        (Some(v), _) => taffy::Dimension::length(v),
        (None, Some(pct)) if pct.is_finite() => taffy::Dimension::percent(pct / 100.0),
        _ => taffy::Dimension::auto(),
    }
}

fn opt_length_or_percent_auto(
    px: Option<f32>,
    percent: Option<f32>,
) -> taffy::LengthPercentageAuto {
    match (px, percent) {
        (Some(v), _) => taffy::LengthPercentageAuto::length(v),
        (None, Some(pct)) if pct.is_finite() => taffy::LengthPercentageAuto::percent(pct / 100.0),
        _ => taffy::LengthPercentageAuto::auto(),
    }
}

fn map_padding(
    padding: Option<Insets<f32>>,
    padding_percent: Option<Insets<f32>>,
) -> taffy::Rect<taffy::LengthPercentage> {
    if let Some(p) = padding {
        taffy::Rect {
            left: taffy::LengthPercentage::length(p.left),
            right: taffy::LengthPercentage::length(p.right),
            top: taffy::LengthPercentage::length(p.top),
            bottom: taffy::LengthPercentage::length(p.bottom),
        }
    } else if let Some(p) = padding_percent {
        let pct = |v| taffy::LengthPercentage::percent(sanitize_percent_ratio(v));
        taffy::Rect {
            left: pct(p.left),
            right: pct(p.right),
            top: pct(p.top),
            bottom: pct(p.bottom),
        }
    } else {
        taffy::Rect::zero()
    }
}

fn map_margin_side(
    is_auto: bool,
    px: Option<f32>,
    pct: Option<f32>,
) -> taffy::LengthPercentageAuto {
    if is_auto {
        taffy::LengthPercentageAuto::auto()
    } else if let Some(v) = px {
        taffy::LengthPercentageAuto::length(v)
    } else if let Some(p) = pct {
        taffy::LengthPercentageAuto::percent(sanitize_percent_ratio(p))
    } else {
        tp::zero()
    }
}

fn map_margin(
    margin: Option<Insets<f32>>,
    margin_percent: Option<Insets<f32>>,
    margin_auto: Option<MarginAuto>,
) -> taffy::Rect<taffy::LengthPercentageAuto> {
    let a = margin_auto.unwrap_or_default();
    taffy::Rect {
        left: map_margin_side(
            a.left,
            margin.map(|m| m.left),
            margin_percent.map(|p| p.left),
        ),
        right: map_margin_side(
            a.right,
            margin.map(|m| m.right),
            margin_percent.map(|p| p.right),
        ),
        top: map_margin_side(a.top, margin.map(|m| m.top), margin_percent.map(|p| p.top)),
        bottom: map_margin_side(
            a.bottom,
            margin.map(|m| m.bottom),
            margin_percent.map(|p| p.bottom),
        ),
    }
}

fn map_border(
    border: Option<Border>,
    border_sides: Option<BorderSides>,
) -> taffy::Rect<taffy::LengthPercentage> {
    let base = border.map_or(0.0, |b| sanitize_non_negative(b.width));
    let side = |s: Option<Border>| {
        taffy::LengthPercentage::length(s.map_or(base, |b| sanitize_non_negative(b.width)))
    };
    let sides = border_sides.unwrap_or_default();
    taffy::Rect {
        top: side(sides.top),
        right: side(sides.right),
        bottom: side(sides.bottom),
        left: side(sides.left),
    }
}

fn map_overflow_axis(overflow: Overflow) -> taffy::Overflow {
    // Map to Taffy's Overflow::Hidden so Taffy sets automatic min-size to 0 and oversized children cannot expand clipped containers.
    match overflow {
        Overflow::Visible => taffy::Overflow::Visible,
        Overflow::Clip => taffy::Overflow::Hidden,
        Overflow::Scroll | Overflow::Auto => taffy::Overflow::Scroll,
    }
}

fn map_overflow(
    overflow: Option<Overflow>,
    overflow_x: Option<Overflow>,
    overflow_y: Option<Overflow>,
) -> taffy::Point<taffy::Overflow> {
    let fallback = overflow.unwrap_or_default();
    taffy::Point {
        x: map_overflow_axis(overflow_x.unwrap_or(fallback)),
        y: map_overflow_axis(overflow_y.unwrap_or(fallback)),
    }
}

pub(super) fn map_main_align(align: FlexAlign) -> taffy::JustifyContent {
    match align {
        FlexAlign::Start => taffy::JustifyContent::FLEX_START,
        FlexAlign::Center => taffy::JustifyContent::CENTER,
        FlexAlign::End => taffy::JustifyContent::FLEX_END,
        FlexAlign::Stretch => taffy::JustifyContent::STRETCH,
        FlexAlign::SpaceBetween => taffy::JustifyContent::SPACE_BETWEEN,
        FlexAlign::SpaceAround => taffy::JustifyContent::SPACE_AROUND,
        FlexAlign::SpaceEvenly => taffy::JustifyContent::SPACE_EVENLY,
        FlexAlign::Baseline => taffy::JustifyContent::FLEX_START,
    }
}

pub(super) fn map_cross_align(align: FlexAlign) -> taffy::AlignItems {
    match align {
        FlexAlign::Start => taffy::AlignItems::FLEX_START,
        FlexAlign::Center => taffy::AlignItems::CENTER,
        FlexAlign::End => taffy::AlignItems::FLEX_END,
        FlexAlign::Stretch => taffy::AlignItems::STRETCH,
        FlexAlign::Baseline => taffy::AlignItems::BASELINE,
        // Taffy's AlignItems has no SpaceBetween/SpaceAround/SpaceEvenly semantics; fall back to FLEX_START.
        FlexAlign::SpaceBetween | FlexAlign::SpaceAround | FlexAlign::SpaceEvenly => {
            taffy::AlignItems::FLEX_START
        }
    }
}

pub(super) fn map_stack_align(align: StackAlign) -> (taffy::AlignItems, taffy::AlignItems) {
    match align {
        StackAlign::TopStart => (taffy::AlignItems::START, taffy::AlignItems::START),
        StackAlign::TopCenter => (taffy::AlignItems::CENTER, taffy::AlignItems::START),
        StackAlign::TopEnd => (taffy::AlignItems::END, taffy::AlignItems::START),
        StackAlign::CenterStart => (taffy::AlignItems::START, taffy::AlignItems::CENTER),
        StackAlign::Center => (taffy::AlignItems::CENTER, taffy::AlignItems::CENTER),
        StackAlign::CenterEnd => (taffy::AlignItems::END, taffy::AlignItems::CENTER),
        StackAlign::BottomStart => (taffy::AlignItems::START, taffy::AlignItems::END),
        StackAlign::BottomCenter => (taffy::AlignItems::CENTER, taffy::AlignItems::END),
        StackAlign::BottomEnd => (taffy::AlignItems::END, taffy::AlignItems::END),
    }
}
