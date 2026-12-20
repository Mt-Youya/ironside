//! Custom dual light/dark palette and reusable UI kit primitives for `workspace-pilot`.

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

pub fn install_pilot_theme(mode: ThemeMode) {
    let light = ThemeTokens {
        surface_canvas: Color::rgb(246, 248, 252),
        surface_panel: Color::rgb(255, 255, 255),
        surface_control: Color::rgb(238, 242, 248),
        surface_popup: Color::rgb(255, 255, 255),
        text_primary: Color::rgb(17, 24, 39),
        text_muted: Color::rgb(96, 109, 128),
        text_title: Color::rgb(11, 18, 32),
        text_on_accent: Color::rgb(255, 255, 255),
        border_normal: Color::rgb(216, 224, 236),
        border_focus: Color::rgb(37, 99, 235),
        accent_primary: Color::rgb(37, 99, 235),
        accent_hover: Color::rgb(29, 78, 216),
        accent_active: Color::rgb(30, 64, 175),
        status_success: Color::rgb(22, 163, 74),
        status_warning: Color::rgb(217, 119, 6),
        status_danger: Color::rgb(220, 38, 38),
        disabled_bg: Color::rgb(226, 232, 240),
    };
    let dark = ThemeTokens {
        surface_canvas: Color::rgb(13, 18, 28),
        surface_panel: Color::rgb(20, 27, 41),
        surface_control: Color::rgb(30, 41, 59),
        surface_popup: Color::rgb(24, 32, 48),
        text_primary: Color::rgb(238, 242, 249),
        text_muted: Color::rgb(148, 163, 184),
        text_title: Color::rgb(255, 255, 255),
        text_on_accent: Color::rgb(12, 18, 28),
        border_normal: Color::rgb(46, 59, 82),
        border_focus: Color::rgb(245, 158, 11),
        accent_primary: Color::rgb(245, 158, 11),
        accent_hover: Color::rgb(217, 119, 6),
        accent_active: Color::rgb(180, 83, 9),
        status_success: Color::rgb(52, 211, 153),
        status_warning: Color::rgb(251, 191, 36),
        status_danger: Color::rgb(248, 113, 113),
        disabled_bg: Color::rgb(45, 55, 72),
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
        padding: Some(Insets::all(12.0)),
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

pub fn kpi_card(title: &str, value: String, subtitle: String, accent: Color) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::container(vec![
        muted(title),
        WidgetNode::text(value).with_style(Style {
            color: Some(accent),
            font_size: Some(18.0),
            ..Style::empty()
        }),
        WidgetNode::text(subtitle).with_style(Style {
            color: Some(t.text_muted),
            font_size: Some(11.0),
            ..Style::empty()
        }),
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 3.0,
            ..FlexLayout::default()
        })),
        padding: Some(Insets::new(10.0, 12.0, 10.0, 12.0)),
        background_color: Some(t.surface_panel),
        corner_radius: Some(8.0),
        border: Some(Border {
            width: 1.0,
            color: t.border_normal,
            style: BorderStyle::Solid,
        }),
        flex_grow: Some(1.0),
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
    children.push(title(title_text, 16.0));
    children.push(divider());
    children.extend(body_nodes);

    let panel = WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 10.0,
            ..FlexLayout::default()
        })),
        width: Some(width),
        max_height: Some(580.0),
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
