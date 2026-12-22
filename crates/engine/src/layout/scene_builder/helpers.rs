use ironside_core::geometry::{Point, Rect};
use ironside_core::scene::{DrawCall, RenderScene, SceneCursor};
use ironside_core::style::{Border, Color, Style, TextModifiers};

use super::super::text::DEFAULT_FONT_SIZE;

pub(super) fn sanitize_corner_radius(style: Option<&Style>) -> f32 {
    style
        .and_then(|s| s.corner_radii.map(|r| r.max_radius()).or(s.corner_radius))
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(0.0)
}

pub(super) fn sanitize_font_size(style: Option<&Style>) -> f32 {
    style
        .and_then(|s| s.font_size)
        .filter(|fs| fs.is_finite() && *fs > 0.0)
        .unwrap_or(DEFAULT_FONT_SIZE)
}

pub(super) fn resolve_text_modifiers(style: Option<&Style>) -> TextModifiers {
    let Some(style) = style else {
        return TextModifiers::NONE;
    };
    let mut mods = style.text_modifiers.unwrap_or(TextModifiers::NONE);
    if let Some(weight) = style.font_weight {
        mods = mods.union(TextModifiers::from_font_weight(weight));
    }
    mods
}

pub(super) fn point_in_clips(clips: &[Rect<f32>], point: Point<f32>) -> bool {
    clips.iter().all(|clip| {
        point.x >= clip.x
            && point.x < clip.x + clip.width
            && point.y >= clip.y
            && point.y < clip.y + clip.height
    })
}

pub(super) fn record_caret_if_present(
    scene: &mut RenderScene,
    rect: Rect<f32>,
    style: Option<&Style>,
    clips: &[Rect<f32>],
) {
    let Some(shape) = style.and_then(|s| s.caret_shape) else {
        return;
    };
    let pos = Point::new(rect.x, rect.y);
    if pos.x.is_finite() && pos.y.is_finite() && point_in_clips(clips, pos) {
        scene.set_cursor(SceneCursor {
            position: pos,
            shape,
        });
    }
}

fn visible_border(style: &Style) -> Option<Border> {
    style
        .border
        .filter(|b| b.width.is_finite() && b.width > 0.0 && b.color.a > 0)
}

pub(super) fn emit_rect_if_visible(
    scene: &mut RenderScene,
    rect: Rect<f32>,
    style: Option<&Style>,
) {
    let Some(style) = style else {
        return;
    };
    let corner_radius = sanitize_corner_radius(Some(style));

    if let Some(shadow) = style.box_shadow
        && shadow.color.a > 0
    {
        scene.add_draw_call(DrawCall::BoxShadow {
            rect,
            shadow,
            corner_radius,
        });
    }

    if let Some(gradient) = style.background_gradient {
        scene.add_draw_call(DrawCall::GradientRect {
            rect,
            gradient,
            corner_radius,
        });
    }

    let bg = style.background_color.filter(|c| c.a > 0);
    let border = visible_border(style);
    if bg.is_some() || border.is_some() {
        scene.add_draw_call(DrawCall::Rectangle {
            rect,
            color: bg.unwrap_or(Color::transparent()),
            corner_radius,
            border,
        });
    }

    if let Some(sides) = style.border_sides {
        if let Some(b) = sides.top.filter(|b| b.width > 0.0 && b.color.a > 0) {
            scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(rect.x, rect.y, rect.width, b.width),
                color: b.color,
                corner_radius: 0.0,
                border: None,
            });
        }
        if let Some(b) = sides.bottom.filter(|b| b.width > 0.0 && b.color.a > 0) {
            scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(rect.x, rect.y + rect.height - b.width, rect.width, b.width),
                color: b.color,
                corner_radius: 0.0,
                border: None,
            });
        }
        if let Some(b) = sides.left.filter(|b| b.width > 0.0 && b.color.a > 0) {
            scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(rect.x, rect.y, b.width, rect.height),
                color: b.color,
                corner_radius: 0.0,
                border: None,
            });
        }
        if let Some(b) = sides.right.filter(|b| b.width > 0.0 && b.color.a > 0) {
            scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(rect.x + rect.width - b.width, rect.y, b.width, rect.height),
                color: b.color,
                corner_radius: 0.0,
                border: None,
            });
        }
    }
}
