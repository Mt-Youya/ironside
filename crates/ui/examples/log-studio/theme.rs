//! Obsidian-Violet & Coral forensic theme tokens and reusable layout primitives for `log-studio`.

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

pub fn install_studio_theme(mode: ThemeMode) {
    let light = ThemeTokens {
        surface_canvas: Color::rgb(248, 247, 252),
        surface_panel: Color::rgb(255, 255, 255),
        surface_control: Color::rgb(240, 238, 248),
        surface_popup: Color::rgb(255, 255, 255),
        text_primary: Color::rgb(24, 20, 38),
        text_muted: Color::rgb(104, 98, 128),
        text_title: Color::rgb(16, 12, 30),
        text_on_accent: Color::rgb(255, 255, 255),
        border_normal: Color::rgb(222, 217, 238),
        border_focus: Color::rgb(124, 58, 237),
        accent_primary: Color::rgb(124, 58, 237),
        accent_hover: Color::rgb(109, 40, 217),
        accent_active: Color::rgb(91, 33, 182),
        status_success: Color::rgb(22, 163, 74),
        status_warning: Color::rgb(217, 119, 6),
        status_danger: Color::rgb(225, 29, 72),
        disabled_bg: Color::rgb(229, 226, 238),
    };
    let dark = ThemeTokens {
        surface_canvas: Color::rgb(15, 13, 24),
        surface_panel: Color::rgb(23, 20, 36),
        surface_control: Color::rgb(35, 31, 54),
        surface_popup: Color::rgb(27, 24, 42),
        text_primary: Color::rgb(240, 238, 250),
        text_muted: Color::rgb(156, 150, 184),
        text_title: Color::rgb(255, 255, 255),
        text_on_accent: Color::rgb(255, 255, 255),
        border_normal: Color::rgb(54, 48, 82),
        border_focus: Color::rgb(167, 139, 250),
        accent_primary: Color::rgb(139, 92, 246),
        accent_hover: Color::rgb(167, 139, 250),
        accent_active: Color::rgb(124, 58, 237),
        status_success: Color::rgb(52, 211, 153),
        status_warning: Color::rgb(251, 191, 36),
        status_danger: Color::rgb(251, 113, 133),
        disabled_bg: Color::rgb(46, 42, 66),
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
        max_height: Some(560.0),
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
