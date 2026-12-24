//! Typed layout and visual style definitions.

mod builder;
mod color;
mod layout;
#[allow(clippy::module_inception)]
mod style;

pub use crate::geometry::{Insets, Transform};
pub use color::Color;
pub use layout::{
    FlexAlign, FlexDirection, FlexLayout, FlexWrap, GridLayout, GridTrack, GridTrackMax,
    LayoutDirection, LayoutMode, MarginAuto, Overflow, Position, StackAlign, StackLayout,
};
pub use style::{
    Border, BorderSides, BorderStyle, BoxShadow, CaretShape, CornerRadii, CursorShape, FontWeight,
    LinearGradient, RadialGradient, StateStyle, Style, StyleTransition, TextModifiers,
    TextOverflow, TransitionEasing, WidgetInteractionState,
};

#[cfg(test)]
mod tests {
    use std::any::TypeId;

    use crate::text::TextAlign;

    use super::*;

    #[test]
    fn test_style_merge_covers_layout_and_visual_fields() {
        let base = Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            direction: Some(LayoutDirection::Ltr),
            position: None,
            inset: None,
            width: Some(100.0),
            height: Some(40.0),
            width_percent: Some(50.0),
            height_percent: None,
            min_width: Some(50.0),
            min_height: Some(20.0),
            min_width_percent: Some(10.0),
            min_height_percent: None,
            max_width: Some(200.0),
            max_height: Some(80.0),
            max_width_percent: Some(90.0),
            max_height_percent: None,
            aspect_ratio: Some(16.0 / 9.0),
            flex_wrap: Some(FlexWrap::NoWrap),
            flex_grow: Some(0.0),
            flex_shrink: Some(1.0),
            flex_basis: Some(80.0),
            align_self: Some(FlexAlign::Start),
            z_index: Some(1),
            grid_column_span: Some(2),
            grid_row_span: None,
            padding: Some(Insets::all(4.0)),
            padding_percent: Some(Insets::all(5.0)),
            margin: Some(Insets::horizontal(8.0)),
            margin_percent: None,
            margin_auto: Some(MarginAuto::horizontal()),
            overflow: Some(Overflow::Visible),
            overflow_x: Some(Overflow::Clip),
            overflow_y: None,
            background_color: Some(Color::rgb(255, 0, 0)),
            background_gradient: None,
            background_radial_gradient: None,
            color: Some(Color::white()),
            font_family: None,
            font_size: Some(14.0),
            font_weight: Some(FontWeight::Normal),
            text_modifiers: Some(TextModifiers::UNDERLINE),
            line_height: None,
            letter_spacing: None,
            text_overflow: None,
            text_align: Some(TextAlign::Left),
            cursor: None,
            caret_shape: None,
            border: Some(Border {
                width: 1.0,
                color: Color::black(),
                style: BorderStyle::Solid,
            }),
            border_sides: None,
            corner_radius: Some(4.0),
            corner_radii: None,
            box_shadow: None,
            inset_shadow: None,
            backdrop_blur: None,
            opacity: Some(1.0),
            opacity_group: None,
            transform: Some(Transform::translate(1.0, 2.0)),
            transition: None,
            states: None,
        };

        let override_style = Style {
            layout: Some(LayoutMode::Stack(StackLayout {
                align: StackAlign::Center,
            })),
            direction: Some(LayoutDirection::Rtl),
            position: Some(Position::Absolute),
            inset: Some(Insets::new(Some(4.0), None, None, Some(8.0))),
            width: None,
            height: Some(60.0),
            width_percent: None,
            height_percent: Some(75.0),
            min_width: None,
            min_height: Some(30.0),
            min_width_percent: None,
            min_height_percent: Some(15.0),
            max_width: Some(300.0),
            max_height: None,
            max_width_percent: None,
            max_height_percent: Some(85.0),
            aspect_ratio: None,
            flex_wrap: Some(FlexWrap::Wrap),
            flex_grow: Some(2.0),
            flex_shrink: None,
            flex_basis: None,
            align_self: Some(FlexAlign::End),
            z_index: Some(10),
            grid_column_span: None,
            grid_row_span: Some(3),
            padding: None,
            padding_percent: None,
            margin: Some(Insets::vertical(12.0)),
            margin_percent: Some(Insets::horizontal(2.0)),
            margin_auto: None,
            overflow: Some(Overflow::Clip),
            overflow_x: None,
            overflow_y: Some(Overflow::Scroll),
            background_color: None,
            background_gradient: None,
            background_radial_gradient: Some(RadialGradient::centered(
                Color::white(),
                Color::black(),
            )),
            color: Some(Color::black()),
            font_family: Some("monospace".into()),
            font_size: None,
            font_weight: Some(FontWeight::Bold),
            text_modifiers: Some(TextModifiers::ITALIC),
            line_height: Some(1.4),
            letter_spacing: Some(0.5),
            text_overflow: Some(TextOverflow::Ellipsis),
            text_align: Some(TextAlign::Center),
            cursor: Some(CursorShape::Pointer),
            caret_shape: Some(CaretShape::Bar),
            border: None,
            border_sides: None,
            corner_radius: Some(8.0),
            corner_radii: None,
            box_shadow: None,
            inset_shadow: Some(BoxShadow {
                offset_x: 0.0,
                offset_y: 2.0,
                blur_radius: 6.0,
                spread_radius: 0.0,
                color: Color::rgba(0, 0, 0, 128),
            }),
            backdrop_blur: Some(8.0),
            opacity: Some(0.5),
            opacity_group: Some(true),
            transform: Some(Transform::rotate(0.5)),
            transition: Some(StyleTransition::new(180, TransitionEasing::EaseOut)),
            states: None,
        };

        let merged = base.merge(&override_style);
        assert_eq!(
            merged.layout,
            Some(LayoutMode::Stack(StackLayout {
                align: StackAlign::Center,
            }))
        );
        assert_eq!(merged.direction, Some(LayoutDirection::Rtl));
        assert_eq!(merged.width, Some(100.0));
        assert_eq!(merged.height, Some(60.0));
        assert_eq!(merged.width_percent, Some(50.0));
        assert_eq!(merged.height_percent, Some(75.0));
        assert_eq!(merged.min_width, Some(50.0));
        assert_eq!(merged.min_height, Some(30.0));
        assert_eq!(merged.min_width_percent, Some(10.0));
        assert_eq!(merged.min_height_percent, Some(15.0));
        assert_eq!(merged.max_width, Some(300.0));
        assert_eq!(merged.max_height, Some(80.0));
        assert_eq!(merged.max_width_percent, Some(90.0));
        assert_eq!(merged.max_height_percent, Some(85.0));
        assert_eq!(merged.aspect_ratio, Some(16.0 / 9.0));
        assert_eq!(merged.flex_wrap, Some(FlexWrap::Wrap));
        assert_eq!(merged.flex_grow, Some(2.0));
        assert_eq!(merged.flex_shrink, Some(1.0));
        assert_eq!(merged.flex_basis, Some(80.0));
        assert_eq!(merged.align_self, Some(FlexAlign::End));
        assert_eq!(merged.z_index, Some(10));
        assert_eq!(merged.grid_column_span, Some(2));
        assert_eq!(merged.grid_row_span, Some(3));
        assert_eq!(merged.padding, Some(Insets::all(4.0)));
        assert_eq!(merged.padding_percent, Some(Insets::all(5.0)));
        assert_eq!(merged.margin, Some(Insets::vertical(12.0)));
        assert_eq!(merged.margin_percent, Some(Insets::horizontal(2.0)));
        assert_eq!(merged.margin_auto, Some(MarginAuto::horizontal()));
        assert_eq!(merged.overflow, Some(Overflow::Clip));
        assert_eq!(merged.overflow_x, Some(Overflow::Clip));
        assert_eq!(merged.overflow_y, Some(Overflow::Scroll));
        assert_eq!(merged.effective_overflow_x(), Overflow::Clip);
        assert_eq!(merged.effective_overflow_y(), Overflow::Scroll);
        assert_eq!(merged.background_color, Some(Color::rgb(255, 0, 0)));
        assert_eq!(merged.color, Some(Color::black()));
        assert_eq!(merged.font_size, Some(14.0));
        assert_eq!(merged.font_weight, Some(FontWeight::Bold));
        assert_eq!(
            merged.text_modifiers,
            Some(TextModifiers::UNDERLINE.union(TextModifiers::ITALIC))
        );
        assert_eq!(merged.text_align, Some(TextAlign::Center));
        assert_eq!(merged.caret_shape, Some(CaretShape::Bar));
        assert_eq!(merged.border, base.border);
        assert_eq!(merged.corner_radius, Some(8.0));
        assert_eq!(
            merged.background_radial_gradient,
            override_style.background_radial_gradient
        );
        assert_eq!(merged.inset_shadow, override_style.inset_shadow);
        assert_eq!(merged.backdrop_blur, Some(8.0));
        assert_eq!(merged.opacity, Some(0.5));
        assert_eq!(merged.opacity_group, Some(true));
        assert_eq!(merged.transform, Some(Transform::rotate(0.5)));
    }

    #[test]
    fn test_color_presets_and_layout_defaults() {
        assert_eq!(Color::black(), Color::rgba(0, 0, 0, 255));
        assert_eq!(Color::white(), Color::rgba(255, 255, 255, 255));
        assert_eq!(Color::transparent(), Color::rgba(0, 0, 0, 0));

        assert_eq!(FlexLayout::row().direction, FlexDirection::Row);
        assert_eq!(FlexLayout::column().direction, FlexDirection::Column);
        assert_eq!(
            LayoutMode::default(),
            LayoutMode::Flex(FlexLayout::column())
        );
        assert_eq!(StackLayout::new().align, StackAlign::TopStart);
        assert_eq!(Overflow::default(), Overflow::Visible);
        assert_eq!(FlexWrap::default(), FlexWrap::NoWrap);
    }

    #[test]
    fn test_geometry_types_are_reexported_identically() {
        assert_eq!(
            TypeId::of::<Insets<f32>>(),
            TypeId::of::<crate::geometry::Insets<f32>>()
        );
        assert_eq!(
            TypeId::of::<Transform>(),
            TypeId::of::<crate::geometry::Transform>()
        );
    }

    #[test]
    fn test_layout_direction_from_locale_and_overflow_fallback() {
        use crate::i18n::LocaleId;

        assert_eq!(
            LayoutDirection::from_locale(&LocaleId::new("ar-SA")),
            LayoutDirection::Rtl
        );
        assert_eq!(
            LayoutDirection::from_locale(&LocaleId::new("he-IL")),
            LayoutDirection::Rtl
        );
        assert_eq!(
            LayoutDirection::from_locale(&LocaleId::new("en-US")),
            LayoutDirection::Ltr
        );
        assert!(LayoutDirection::Rtl.is_rtl());
        assert!(!LayoutDirection::Ltr.is_rtl());

        let s = Style {
            overflow: Some(Overflow::Auto),
            overflow_x: Some(Overflow::Visible),
            ..Style::empty()
        };
        assert_eq!(s.effective_overflow_x(), Overflow::Visible);
        assert_eq!(s.effective_overflow_y(), Overflow::Auto);
    }
}
