//! Industrial Graphite & Emerald theme tokens and layout primitives for `task-runner`.

use ironside_core::component::{OverlaySpec, WidgetNode};
use ironside_core::geometry::Insets;
use ironside_core::semantic::SemanticKey;
use ironside_core::style::{
    Border, BorderStyle, Color, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Overflow, Style,
};
use ironside_widget::{
    Button, ThemeMode, ThemePalette, ThemeTokens, current_theme_tokens, set_custom_theme_palette,
    set_theme_mode,
};

pub fn key(raw: &str) -> SemanticKey {
    SemanticKey::new(raw).expect("valid static semantic key")
}

pub fn install_runner_theme(mode: ThemeMode) {
    let light = ThemeTokens {
        surface_canvas: Color::rgb(244, 247, 246),
        surface_panel: Color::rgb(255, 255, 255),
        surface_control: Color::rgb(235, 241, 239),
        surface_popup: Color::rgb(255, 255, 255),
        text_primary: Color::rgb(17, 24, 28),
        text_muted: Color::rgb(92, 107, 102),
        text_title: Color::rgb(9, 18, 16),
        text_on_accent: Color::rgb(255, 255, 255),
        border_normal: Color::rgb(212, 224, 220),
        border_focus: Color::rgb(5, 150, 105),
        accent_primary: Color::rgb(5, 150, 105),
        accent_hover: Color::rgb(4, 120, 87),
        accent_active: Color::rgb(6, 95, 70),
        status_success: Color::rgb(22, 163, 74),
        status_warning: Color::rgb(217, 119, 6),
        status_danger: Color::rgb(220, 38, 38),
        disabled_bg: Color::rgb(222, 229, 226),
    };
    let dark = ThemeTokens {
        surface_canvas: Color::rgb(14, 17, 21),
        surface_panel: Color::rgb(21, 26, 33),
        surface_control: Color::rgb(31, 39, 49),
        surface_popup: Color::rgb(24, 30, 38),
        text_primary: Color::rgb(236, 243, 240),
        text_muted: Color::rgb(142, 158, 165),
        text_title: Color::rgb(255, 255, 255),
        text_on_accent: Color::rgb(8, 22, 18),
        border_normal: Color::rgb(48, 58, 70),
        border_focus: Color::rgb(16, 185, 129),
        accent_primary: Color::rgb(16, 185, 129),
        accent_hover: Color::rgb(52, 211, 153),
        accent_active: Color::rgb(5, 150, 105),
        status_success: Color::rgb(52, 211, 153),
        status_warning: Color::rgb(251, 191, 36),
        status_danger: Color::rgb(248, 113, 113),
        disabled_bg: Color::rgb(44, 52, 62),
    };
    set_custom_theme_palette(ThemePalette::new(light, dark));
    set_theme_mode(mode);
}

pub fn hstack(children: Vec<WidgetNode>, gap: f32) -> WidgetNode {
    WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            main_align: FlexAlign::Start,
            cross_align: FlexAlign::Center,
            gap,
        })),
        ..Style::default()
    })
}

pub fn hstack_stretch(children: Vec<WidgetNode>, gap: f32) -> WidgetNode {
    WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            main_align: FlexAlign::Start,
            cross_align: FlexAlign::Stretch,
            gap,
        })),
        flex_grow: Some(1.0),
        ..Style::default()
    })
}

pub fn vstack(children: Vec<WidgetNode>, gap: f32) -> WidgetNode {
    WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            main_align: FlexAlign::Start,
            cross_align: FlexAlign::Stretch,
            gap,
        })),
        ..Style::default()
    })
}

pub fn card(children: Vec<WidgetNode>, gap: f32) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            main_align: FlexAlign::Start,
            cross_align: FlexAlign::Stretch,
            gap,
        })),
        padding: Some(Insets::all(11.0)),
        background_color: Some(t.surface_panel),
        corner_radius: Some(8.0),
        border: Some(Border {
            width: 1.0,
            color: t.border_normal,
            style: BorderStyle::Solid,
        }),
        ..Style::default()
    })
}

pub fn title(text: impl Into<String>, size: f32) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::text(text).with_style(Style {
        color: Some(t.text_title),
        font_size: Some(size),
        ..Style::empty()
    })
}

pub fn body(text: impl Into<String>) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::text(text).with_style(Style {
        color: Some(t.text_primary),
        font_size: Some(13.0),
        ..Style::empty()
    })
}

pub fn muted(text: impl Into<String>) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::text(text).with_style(Style {
        color: Some(t.text_muted),
        font_size: Some(12.0),
        ..Style::empty()
    })
}

pub fn badge(text: impl Into<String>, fg: Color) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::container(vec![WidgetNode::text(text).with_style(Style {
        color: Some(fg),
        font_size: Some(11.0),
        ..Style::empty()
    })])
    .with_style(Style {
        padding: Some(Insets::new(2.0, 8.0, 2.0, 8.0)),
        background_color: Some(t.surface_control),
        corner_radius: Some(999.0),
        border: Some(Border {
            width: 1.0,
            color: t.border_normal,
            style: BorderStyle::Solid,
        }),
        ..Style::default()
    })
}

pub fn divider() -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::container(Vec::new()).with_style(Style {
        height: Some(1.0),
        background_color: Some(t.border_normal),
        ..Style::default()
    })
}

pub fn subtle_button(
    label: impl Into<String>,
    sem: &str,
    on_click: impl Fn() + 'static,
) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::component(
        Button::new(label)
            .semantic_key(key(sem))
            .style(Style {
                background_color: Some(t.surface_control),
                color: Some(t.text_primary),
                border: Some(Border {
                    width: 1.0,
                    color: t.border_normal,
                    style: BorderStyle::Solid,
                }),
                ..Style::empty()
            })
            .on_click(on_click),
    )
}

pub fn nav_button(
    label: impl Into<String>,
    sem: &str,
    active: bool,
    on_click: impl Fn() + 'static,
) -> WidgetNode {
    let t = current_theme_tokens();
    let style = if active {
        Style {
            background_color: Some(t.accent_primary),
            color: Some(t.text_on_accent),
            ..Style::empty()
        }
    } else {
        Style {
            background_color: Some(t.surface_control),
            color: Some(t.text_primary),
            border: Some(Border {
                width: 1.0,
                color: t.border_normal,
                style: BorderStyle::Solid,
            }),
            ..Style::empty()
        }
    };
    WidgetNode::component(
        Button::new(label)
            .semantic_key(key(sem))
            .style(style)
            .on_click(on_click),
    )
}

pub fn danger_button(
    label: impl Into<String>,
    sem: &str,
    on_click: impl Fn() + 'static,
) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::component(
        Button::new(label)
            .semantic_key(key(sem))
            .style(Style {
                background_color: Some(t.status_danger),
                color: Some(Color::white()),
                ..Style::empty()
            })
            .on_click(on_click),
    )
}

pub fn modal(title_text: impl Into<String>, width: f32, body_nodes: Vec<WidgetNode>) -> WidgetNode {
    let t = current_theme_tokens();
    let mut children = Vec::with_capacity(body_nodes.len() + 2);
    children.push(title(title_text, 15.5));
    children.push(divider());
    children.extend(body_nodes);
    let panel = WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 10.0,
            ..FlexLayout::default()
        })),
        width: Some(width),
        max_height: Some(540.0),
        overflow: Some(Overflow::Auto),
        padding: Some(Insets::all(18.0)),
        background_color: Some(t.surface_popup),
        corner_radius: Some(10.0),
        border: Some(Border {
            width: 1.0,
            color: t.border_normal,
            style: BorderStyle::Solid,
        }),
        ..Style::default()
    });
    WidgetNode::overlay(OverlaySpec::modal(), panel)
}
