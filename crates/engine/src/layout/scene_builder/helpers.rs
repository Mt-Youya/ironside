use ironside_core::geometry::{Point, Rect, Transform};
use ironside_core::rich_text::TextSpan;
use ironside_core::scene::{DrawCall, RenderScene, SceneCursor, SceneTextStyle};
use ironside_core::style::{Border, Color, Overflow, Style, TextModifiers};
use ironside_core::text::TextAlign;
use ironside_core::types::WidgetId;
use ironside_core::widget::WidgetTree;

use super::super::text::{DEFAULT_FONT_SIZE, TextMeasurer};
use super::super::tree::LayoutTree;

pub(super) fn text_align_offset_x(
    text: &str,
    inner_w: f32,
    style: Option<&Style>,
    measurer: &dyn TextMeasurer,
) -> f32 {
    let align = style.and_then(|s| s.text_align).unwrap_or(TextAlign::Left);
    match align {
        TextAlign::Left | TextAlign::Justify => 0.0,
        TextAlign::Center | TextAlign::Right => {
            if !inner_w.is_finite() || inner_w <= 0.0 {
                return 0.0;
            }
            let measured_w = measurer.measure(text, style, None).width;
            let slack = (inner_w - measured_w).max(0.0);
            match align {
                TextAlign::Center => slack * 0.5,
                TextAlign::Right => slack,
                _ => 0.0,
            }
        }
    }
}

pub(super) fn sanitize_corner_radius(style: Option<&Style>) -> f32 {
    style
        .and_then(|s| s.corner_radii.map(|r| r.max_radius()).or(s.corner_radius))
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(0.0)
}

pub(super) struct ContainerLayerPlan {
    pub(super) push_layer: bool,
    pub(super) layer_opacity: f32,
    pub(super) backdrop_blur: f32,
    pub(super) inner_opacity: f32,
}

pub(super) fn plan_container_layer(
    parent_opacity: f32,
    style: Option<&Style>,
) -> ContainerLayerPlan {
    let local_opacity = style
        .and_then(|s| s.opacity)
        .filter(|v| v.is_finite())
        .map_or(1.0, |v| v.clamp(0.0, 1.0));
    let backdrop_blur = style
        .and_then(|s| s.backdrop_blur)
        .filter(|b| b.is_finite() && *b > 0.0)
        .unwrap_or(0.0);
    let is_opacity_group = style.and_then(|s| s.opacity_group) == Some(true) && local_opacity < 1.0;
    let combined = (parent_opacity * local_opacity).clamp(0.0, 1.0);
    ContainerLayerPlan {
        push_layer: (backdrop_blur > 0.0 || is_opacity_group) && combined > 0.0,
        layer_opacity: if is_opacity_group { combined } else { 1.0 },
        backdrop_blur,
        inner_opacity: if is_opacity_group { 1.0 } else { combined },
    }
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

pub(super) fn resolve_scene_text_style(style: Option<&Style>) -> SceneTextStyle {
    let Some(style) = style else {
        return SceneTextStyle::default();
    };
    SceneTextStyle {
        font_family: style.font_family.clone(),
        line_height: style.line_height.filter(|v| v.is_finite() && *v > 0.0),
        letter_spacing: style.letter_spacing.filter(|v| v.is_finite()),
    }
}

pub(super) fn compose_transforms(parent: Transform, child: Transform) -> Transform {
    Transform {
        a: parent.a * child.a + parent.c * child.b,
        b: parent.b * child.a + parent.d * child.b,
        c: parent.a * child.c + parent.c * child.d,
        d: parent.b * child.c + parent.d * child.d,
        e: parent.a * child.e + parent.c * child.f + parent.e,
        f: parent.b * child.e + parent.d * child.f + parent.f,
    }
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

fn attach_common_metadata(
    scene: &mut RenderScene,
    idx: usize,
    opacity: f32,
    transform: Transform,
    style: &Style,
) {
    scene.set_opacity(idx, opacity);
    scene.set_draw_transform(idx, transform);
    if let Some(radii) = style.corner_radii {
        scene.set_corner_radii(idx, radii);
    }
}

pub(super) fn emit_rect_if_visible(
    scene: &mut RenderScene,
    rect: Rect<f32>,
    style: Option<&Style>,
    opacity: f32,
    transform: Transform,
) {
    let Some(style) = style else {
        return;
    };
    if opacity <= 0.0 {
        return;
    }
    let corner_radius = sanitize_corner_radius(Some(style));

    if let Some(shadow) = style.box_shadow
        && shadow.color.a > 0
    {
        let idx = scene.add_draw_call(DrawCall::BoxShadow {
            rect,
            shadow,
            corner_radius,
        });
        attach_common_metadata(scene, idx, opacity, transform, style);
    }

    if let Some(gradient) = style.background_gradient {
        let idx = scene.add_draw_call(DrawCall::GradientRect {
            rect,
            gradient,
            corner_radius,
        });
        attach_common_metadata(scene, idx, opacity, transform, style);
    }

    if let Some(radial) = style.background_radial_gradient {
        let idx = scene.add_draw_call(DrawCall::RadialGradientRect {
            rect,
            gradient: radial,
            corner_radius,
        });
        attach_common_metadata(scene, idx, opacity, transform, style);
    }

    let bg = style.background_color.filter(|c| c.a > 0);
    let border = visible_border(style);
    if bg.is_some() || border.is_some() {
        let idx = scene.add_draw_call(DrawCall::Rectangle {
            rect,
            color: bg.unwrap_or(Color::transparent()),
            corner_radius,
            border,
        });
        attach_common_metadata(scene, idx, opacity, transform, style);
    }

    if let Some(sides) = style.border_sides {
        let side_rects = [
            sides
                .top
                .map(|b| (b, Rect::new(rect.x, rect.y, rect.width, b.width))),
            sides.bottom.map(|b| {
                (
                    b,
                    Rect::new(rect.x, rect.y + rect.height - b.width, rect.width, b.width),
                )
            }),
            sides
                .left
                .map(|b| (b, Rect::new(rect.x, rect.y, b.width, rect.height))),
            sides.right.map(|b| {
                (
                    b,
                    Rect::new(rect.x + rect.width - b.width, rect.y, b.width, rect.height),
                )
            }),
        ];
        for (b, side_rect) in side_rects
            .into_iter()
            .flatten()
            .filter(|(b, _)| b.width > 0.0 && b.color.a > 0)
        {
            let idx = scene.add_draw_call(DrawCall::Rectangle {
                rect: side_rect,
                color: b.color,
                corner_radius: 0.0,
                border: None,
            });
            scene.set_opacity(idx, opacity);
            scene.set_draw_transform(idx, transform);
        }
    }

    if let Some(shadow) = style.inset_shadow
        && shadow.color.a > 0
    {
        let idx = scene.add_draw_call(DrawCall::InsetShadow {
            rect,
            shadow,
            corner_radius,
        });
        attach_common_metadata(scene, idx, opacity, transform, style);
    }
}

/// Emits multi-span [`WidgetKind::RichText`] with line wrapping inside `rect`.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_rich_text_wrapped(
    scene: &mut RenderScene,
    spans: &[TextSpan],
    rect: Rect<f32>,
    style: Option<&Style>,
    measurer: &dyn TextMeasurer,
    is_cell_grid: bool,
    opacity: f32,
    transform: Transform,
) {
    if opacity <= 0.0 {
        return;
    }
    let base_color = style.and_then(|s| s.color).unwrap_or(Color::black());
    let base_font_size = sanitize_font_size(style);
    let base_modifiers = resolve_text_modifiers(style);
    let base_text_style = resolve_scene_text_style(style);
    let padding = style.and_then(|s| s.padding);
    let left_x = rect.x + padding.map_or(0.0, |p| p.left);
    let inner_w = (rect.width - padding.map_or(0.0, |p| p.left + p.right)).max(0.0);
    let max_x = if inner_w > 0.0 {
        left_x + inner_w
    } else {
        f32::INFINITY
    };
    let line_height_ratio = base_text_style.line_height.unwrap_or(1.4);

    let mut cursor_x = left_x;
    let mut cursor_y = rect.y + padding.map_or(0.0, |p| p.top);
    let mut line_h = if is_cell_grid {
        1.0
    } else {
        (base_font_size * line_height_ratio).max(base_font_size)
    };

    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let font_size = span
            .style
            .font_size
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(base_font_size);
        let color = span.style.color.unwrap_or(base_color);
        let mut span_style = Style {
            font_size: Some(font_size),
            font_family: if span.style.monospace {
                Some("monospace".to_string())
            } else {
                base_text_style.font_family.clone()
            },
            ..Style::default()
        };
        if span.style.bold {
            span_style.text_modifiers = Some(TextModifiers::BOLD);
        }
        let modifiers = base_modifiers.union(span.style.modifiers());
        let mut text_style = base_text_style.clone();
        if span.style.monospace {
            text_style.font_family = Some("monospace".to_string());
        }

        for (seg_idx, raw_line) in span.text.split('\n').enumerate() {
            if seg_idx > 0 {
                cursor_x = left_x;
                cursor_y += line_h;
                line_h = if is_cell_grid {
                    1.0
                } else {
                    (font_size * line_height_ratio).max(font_size)
                };
            }
            if raw_line.is_empty() {
                continue;
            }
            let mut rest = raw_line;
            while !rest.is_empty() {
                let measured = measurer.measure(rest, Some(&span_style), None);
                let chunk_len = if cursor_x + measured.width <= max_x + 0.5 || !max_x.is_finite() {
                    rest.len()
                } else if cursor_x > left_x + 0.5 {
                    cursor_x = left_x;
                    cursor_y += line_h;
                    continue;
                } else {
                    split_fit_prefix(rest, max_x - cursor_x, &span_style, measurer)
                };
                let chunk = &rest[..chunk_len];
                let chunk_size = measurer.measure(chunk, Some(&span_style), None);
                line_h = line_h.max(chunk_size.height.max(if is_cell_grid {
                    1.0
                } else {
                    font_size * line_height_ratio
                }));
                if let Some(bg) = span.style.background_color
                    && bg.a > 0
                {
                    let bg_idx = scene.add_draw_call(DrawCall::Rectangle {
                        rect: Rect::new(cursor_x, cursor_y, chunk_size.width, chunk_size.height),
                        color: bg,
                        corner_radius: if is_cell_grid { 0.0 } else { 2.0 },
                        border: None,
                    });
                    scene.set_opacity(bg_idx, opacity);
                    scene.set_draw_transform(bg_idx, transform);
                }
                let text_idx = scene.add_rich_styled_text(
                    Point::new(cursor_x, cursor_y),
                    chunk,
                    color,
                    font_size,
                    modifiers,
                    text_style.clone(),
                );
                scene.set_opacity(text_idx, opacity);
                scene.set_draw_transform(text_idx, transform);

                cursor_x += chunk_size.width;
                rest = &rest[chunk_len..];
                if !rest.is_empty() {
                    cursor_x = left_x;
                    cursor_y += line_h;
                }
            }
        }
    }
}

fn split_fit_prefix(text: &str, avail_w: f32, style: &Style, measurer: &dyn TextMeasurer) -> usize {
    if avail_w <= 0.0 {
        return text.chars().next().map_or(0, char::len_utf8);
    }
    let mut last_fit = 0usize;
    let mut last_ws = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        let next = byte_idx + ch.len_utf8();
        let w = measurer.measure(&text[..next], Some(style), None).width;
        if w > avail_w && last_fit > 0 {
            break;
        }
        last_fit = next;
        if ch.is_whitespace() {
            last_ws = next;
        }
    }
    if last_ws > 0 && last_ws < text.len() {
        last_ws
    } else {
        last_fit.max(text.chars().next().map_or(0, char::len_utf8))
    }
}

/// Emits vertical and horizontal scrollbars when content overflows `rect`.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_scrollbars_if_needed(
    scene: &mut RenderScene,
    tree: &WidgetTree,
    layout: &LayoutTree,
    id: WidgetId,
    rect: Rect<f32>,
    overflow: Overflow,
    scroll: (f32, f32),
    is_cell_grid: bool,
) {
    let Some((content_w, content_h)) = crate::runtime::scroll::content_extent(tree, layout, id)
    else {
        return;
    };
    let min_span = if is_cell_grid { 3.0 } else { 6.0 };
    let bar_size = if is_cell_grid {
        1.0
    } else {
        8.0_f32.min(rect.width * 0.25).min(rect.height * 0.25)
    };
    let radius = if is_cell_grid { 0.0 } else { bar_size * 0.5 };
    let min_thumb = if is_cell_grid { 1.0 } else { 16.0 };

    // Vertical scrollbar
    let v_overflows = content_h > rect.height + 0.5;
    if rect.height > 0.0 && rect.width >= min_span && (v_overflows || overflow == Overflow::Scroll)
    {
        let track_x = rect.x + rect.width - bar_size;
        scene.add_draw_call(DrawCall::Rectangle {
            rect: Rect::new(track_x, rect.y, bar_size, rect.height),
            color: Color::rgba(120, 130, 145, 50),
            corner_radius: radius,
            border: None,
        });
        if v_overflows {
            let ratio = (rect.height / content_h).clamp(0.1, 1.0);
            let thumb_h = (rect.height * ratio).max(min_thumb).min(rect.height);
            let max_scroll = (content_h - rect.height).max(1.0);
            let thumb_y =
                rect.y + (scroll.1 / max_scroll).clamp(0.0, 1.0) * (rect.height - thumb_h);
            scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(track_x, thumb_y, bar_size, thumb_h),
                color: Color::rgba(160, 170, 185, 160),
                corner_radius: radius,
                border: None,
            });
        }
    }

    // Horizontal scrollbar
    let h_overflows = content_w > rect.width + 0.5;
    if rect.width > 0.0 && rect.height >= min_span && h_overflows {
        let track_y = rect.y + rect.height - bar_size;
        let track_w = if v_overflows {
            (rect.width - bar_size).max(0.0)
        } else {
            rect.width
        };
        if track_w > 0.0 {
            scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(rect.x, track_y, track_w, bar_size),
                color: Color::rgba(120, 130, 145, 50),
                corner_radius: radius,
                border: None,
            });
            let ratio = (rect.width / content_w).clamp(0.1, 1.0);
            let thumb_w = (track_w * ratio).max(min_thumb).min(track_w);
            let max_scroll = (content_w - rect.width).max(1.0);
            let thumb_x = rect.x + (scroll.0 / max_scroll).clamp(0.0, 1.0) * (track_w - thumb_w);
            scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(thumb_x, track_y, thumb_w, bar_size),
                color: Color::rgba(160, 170, 185, 160),
                corner_radius: radius,
                border: None,
            });
        }
    }
}
