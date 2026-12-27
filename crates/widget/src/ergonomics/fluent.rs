//! Zero-macro fluent declarative style and theme-token modifiers directly on [`WidgetNode`]
//! (ADR-0038 §1).
//!
//! Compiles with zero wrapper overhead into the exact same [`WidgetNode`] and [`Style`] types
//! produced by manual builders or the `ui!` macro.

use ironside_core::component::{Event, EventPropagation, WidgetNode};
use ironside_core::semantic::{SemanticKey, SemanticRole};
use ironside_core::style::{Border, BorderStyle, Color, CursorShape, FlexAlign, FontWeight, Style};

use crate::controls::Button;
use crate::ergonomics::{Interactive, on_click, on_event};
use crate::theme::current_theme_tokens;

/// Builds a styled plain-text [`WidgetNode`] ready for fluent chaining.
pub fn text(content: impl Into<String>) -> WidgetNode {
    WidgetNode::text(content)
}

/// Builds a primary theme-tokenized clickable button [`WidgetNode`].
pub fn primary_button(label: impl Into<String>, handler: impl Fn() + 'static) -> WidgetNode {
    let tokens = current_theme_tokens();
    WidgetNode::component(Button::new(label).on_click(handler))
        .bg(tokens.accent_primary)
        .text_color(tokens.text_on_accent)
        .px(14.0)
        .py(8.0)
        .rounded(8.0)
        .cursor_pointer()
}

/// Zero-macro fluent style, typography, logical-inset, theme-token, and interaction extension
/// trait implemented directly on [`WidgetNode`].
pub trait StyledNode: Sized {
    fn style_with(self, patch: Style) -> Self;

    fn p(self, all: f32) -> Self {
        self.style_with(Style::empty().padding_all(all))
    }

    fn px(self, x: f32) -> Self {
        self.style_with(Style::empty().padding_start(x).padding_end(x))
    }

    fn py(self, y: f32) -> Self {
        self.style_with(Style::empty().padding_xy(0.0, y))
    }

    fn p_start(self, start: f32) -> Self {
        self.style_with(Style::empty().padding_start(start))
    }

    fn p_end(self, end: f32) -> Self {
        self.style_with(Style::empty().padding_end(end))
    }

    fn gap(self, gap: f32) -> Self {
        self.style_with(Style::empty().gap(gap))
    }

    fn w(self, width: f32) -> Self {
        self.style_with(Style::empty().width(width))
    }

    fn h(self, height: f32) -> Self {
        self.style_with(Style::empty().height(height))
    }

    fn min_h(self, min_height: f32) -> Self {
        self.style_with(Style::empty().min_height(min_height))
    }

    fn size(self, width: f32, height: f32) -> Self {
        self.style_with(Style::empty().size(width, height))
    }

    fn grow(self, factor: f32) -> Self {
        self.style_with(Style::empty().flex_grow(factor))
    }

    fn items_center(self) -> Self {
        self.style_with(Style::empty().cross_align(FlexAlign::Center))
    }

    fn justify_between(self) -> Self {
        self.style_with(Style::empty().main_align(FlexAlign::SpaceBetween))
    }

    fn justify_center(self) -> Self {
        self.style_with(Style::empty().main_align(FlexAlign::Center))
    }

    fn bg(self, color: Color) -> Self {
        self.style_with(Style::empty().bg(color))
    }

    fn text_color(self, color: Color) -> Self {
        self.style_with(Style::empty().color(color))
    }

    fn font_size(self, size: f32) -> Self {
        self.style_with(Style::empty().font_size(size))
    }

    fn bold(self) -> Self {
        self.style_with(Style::empty().bold())
    }

    fn rounded(self, radius: f32) -> Self {
        self.style_with(Style::empty().radius(radius))
    }

    fn border(self, width: f32, color: Color) -> Self {
        self.style_with(Style {
            border: Some(Border {
                width,
                color,
                style: BorderStyle::Solid,
            }),
            ..Style::empty()
        })
    }

    fn cursor_pointer(self) -> Self {
        self.style_with(Style::empty().cursor(CursorShape::Pointer))
    }

    fn on_hover_bg(self, color: Color) -> Self {
        self.style_with(Style::empty().on_hover(Style::empty().bg(color)))
    }

    /// Applies the active theme's canvas background and primary text color.
    fn surface(self) -> Self {
        let tokens = current_theme_tokens();
        self.style_with(
            Style::empty()
                .bg(tokens.surface_canvas)
                .color(tokens.text_primary),
        )
    }

    /// Applies the active theme's elevated panel surface, subtle border, and rounded corners.
    fn panel(self) -> Self {
        let tokens = current_theme_tokens();
        self.style_with(Style {
            background_color: Some(tokens.surface_panel),
            corner_radius: Some(10.0),
            border: Some(Border {
                width: 1.0,
                color: tokens.border_normal,
                style: BorderStyle::Solid,
            }),
            ..Style::empty()
        })
    }

    /// Applies theme-tokenized medium heading typography.
    fn title_md(self) -> Self {
        let tokens = current_theme_tokens();
        self.style_with(Style {
            font_size: Some(20.0),
            font_weight: Some(FontWeight::Bold),
            color: Some(tokens.text_title),
            ..Style::empty()
        })
    }

    /// Applies theme-tokenized primary body text color and readable sizing.
    fn body(self) -> Self {
        let tokens = current_theme_tokens();
        self.style_with(Style {
            font_size: Some(14.0),
            color: Some(tokens.text_primary),
            ..Style::empty()
        })
    }

    /// Applies theme-tokenized secondary muted caption styling.
    fn muted(self) -> Self {
        let tokens = current_theme_tokens();
        self.style_with(Style {
            font_size: Some(13.0),
            color: Some(tokens.text_muted),
            ..Style::empty()
        })
    }

    /// Attaches a left-click callback with pointer cursor directly on this node.
    fn on_click(self, handler: impl Fn() + 'static) -> Self;

    /// Attaches an arbitrary event handler directly on this node.
    fn on_event(self, handler: impl Fn(&Event) -> EventPropagation + 'static) -> Self;

    /// Marks this node focusable for keyboard Tab navigation.
    fn focusable(self, focusable: bool) -> Self;

    /// Attaches a semantic key and role for accessibility and `TestHarness` semantic locators.
    fn semantic(self, key: SemanticKey, role: SemanticRole, label: impl Into<String>) -> Self;
}

impl StyledNode for WidgetNode {
    fn style_with(self, patch: Style) -> Self {
        self.merge_style(patch)
    }

    fn on_click(self, handler: impl Fn() + 'static) -> Self {
        on_click(self, handler)
    }

    fn on_event(self, handler: impl Fn(&Event) -> EventPropagation + 'static) -> Self {
        on_event(self, handler)
    }

    fn focusable(self, focusable: bool) -> Self {
        Interactive::new(self).focusable(focusable).into_node()
    }

    fn semantic(self, key: SemanticKey, role: SemanticRole, label: impl Into<String>) -> Self {
        self.semantics(
            ironside_core::component::WidgetSemantics::new(key, role).with_label(label.into()),
        )
    }
}
