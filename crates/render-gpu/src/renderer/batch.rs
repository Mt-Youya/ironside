//! Geometry transform, radii resolution, and draw batching helpers for GPU scene encoding.

use ironside_core::geometry::{Point, Rect, Transform};
use ironside_core::scene::{ImageId, RenderScene};
use ironside_core::style::{Border, BorderStyle, Color};

use crate::image::ImageInstance;
use crate::text::GlyphInstance;

use super::pass::PendingDraws;
use super::pipeline::{
    DrawBatch, RECT_MODE_SOLID, RectInstance, ScissorRect, color_to_f32_with_opacity,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct ClipEntry {
    pub(super) scissor: ScissorRect,
    pub(super) physical_rect: [f32; 4],
    pub(super) corner_radius: f32,
}

pub(super) fn resolve_radii(
    scene: &RenderScene,
    idx: usize,
    uniform_radius: f32,
    scale: f32,
) -> [f32; 4] {
    if let Some(r) = scene.corner_radii_for(idx) {
        [
            sanitize_radius(r.top_left) * scale,
            sanitize_radius(r.top_right) * scale,
            sanitize_radius(r.bottom_right) * scale,
            sanitize_radius(r.bottom_left) * scale,
        ]
    } else {
        let u = sanitize_radius(uniform_radius) * scale;
        [u, u, u, u]
    }
}

fn sanitize_radius(r: f32) -> f32 {
    if r.is_finite() && r > 0.0 { r } else { 0.0 }
}

pub(super) fn apply_rect_transform(
    rect: Rect<f32>,
    transform: Option<Transform>,
) -> (Rect<f32>, f32) {
    let Some(t) = transform else {
        return (rect, 0.0);
    };
    let sx = (t.a * t.a + t.b * t.b).sqrt().max(0.0);
    let sy = (t.c * t.c + t.d * t.d).sqrt().max(0.0);
    let rot = t.b.atan2(t.a);
    let w = rect.width * sx;
    let h = rect.height * sy;
    let cx = rect.x + rect.width * 0.5;
    let cy = rect.y + rect.height * 0.5;
    let ncx = cx + t.e;
    let ncy = cy + t.f;
    (Rect::new(ncx - w * 0.5, ncy - h * 0.5, w, h), rot)
}

pub(super) fn apply_point_transform(pos: Point<f32>, transform: Option<Transform>) -> Point<f32> {
    let Some(t) = transform else {
        return pos;
    };
    Point::new(pos.x + t.e, pos.y + t.f)
}

pub(super) fn is_valid_positive_rect(rect: Rect<f32>) -> bool {
    rect.x.is_finite()
        && rect.y.is_finite()
        && rect.width.is_finite()
        && rect.height.is_finite()
        && rect.width > 0.0
        && rect.height > 0.0
}

pub(super) fn push_rect_batch(batches: &mut Vec<DrawBatch>, scissor: ScissorRect, start: u32) {
    if let Some(DrawBatch::Rects {
        scissor: prev,
        count,
        ..
    }) = batches.last_mut()
        && *prev == scissor
    {
        *count += 1;
        return;
    }
    batches.push(DrawBatch::Rects {
        scissor,
        start,
        count: 1,
    });
}

pub(super) fn push_glyph_batches(
    batches: &mut Vec<DrawBatch>,
    glyph_instances: &mut Vec<GlyphInstance>,
    scissor: ScissorRect,
    glyphs: Vec<(usize, GlyphInstance)>,
) {
    for (page, inst) in glyphs {
        let start = glyph_instances.len() as u32;
        glyph_instances.push(inst);
        if let Some(DrawBatch::Glyphs {
            scissor: prev_s,
            page: prev_p,
            count,
            ..
        }) = batches.last_mut()
            && *prev_s == scissor
            && *prev_p == page
        {
            *count += 1;
        } else {
            batches.push(DrawBatch::Glyphs {
                scissor,
                page,
                start,
                count: 1,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_image_quad(
    batches: &mut Vec<DrawBatch>,
    image_instances: &mut Vec<ImageInstance>,
    scissor: ScissorRect,
    rect: Rect<f32>,
    image_id: ImageId,
    uv: [f32; 4],
    opacity: f32,
    premultiplied: bool,
    scale: f32,
    viewport: [f32; 2],
) {
    let start = image_instances.len() as u32;
    image_instances.push(ImageInstance {
        rect: [
            rect.x * scale,
            rect.y * scale,
            rect.width * scale,
            rect.height * scale,
        ],
        uv,
        params: [
            viewport[0],
            viewport[1],
            if premultiplied { 1.0 } else { 0.0 },
            opacity.clamp(0.0, 1.0),
        ],
    });
    if let Some(DrawBatch::Images {
        scissor: prev_scissor,
        image_id: prev_id,
        count,
        ..
    }) = batches.last_mut()
        && *prev_scissor == scissor
        && *prev_id == image_id
    {
        *count += 1;
        return;
    }
    batches.push(DrawBatch::Images {
        scissor,
        image_id,
        start,
        count: 1,
    });
}

pub(super) fn push_rect_range(
    pending: &mut PendingDraws,
    scissor: ScissorRect,
    start: u32,
    added: usize,
) {
    for offset in 0..added as u32 {
        push_rect_batch(&mut pending.batches, scissor, start + offset);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_solid_rect(
    pending: &mut PendingDraws,
    scene: &RenderScene,
    call_idx: usize,
    t_rect: Rect<f32>,
    color: Color,
    corner_radius: f32,
    border: Option<Border>,
    opacity: f32,
    rot: f32,
    clip: ClipEntry,
    scale: f32,
    viewport: [f32; 2],
) {
    if !is_valid_positive_rect(t_rect) || opacity <= 0.0 {
        return;
    }
    let (border_color, border_width, border_style) = match border {
        Some(b) if b.width.is_finite() && b.width > 0.0 && b.color.a > 0 => {
            let style_code = match b.style {
                BorderStyle::Solid | BorderStyle::Rounded | BorderStyle::Thick => 0.0,
                BorderStyle::Dashed => 1.0,
                BorderStyle::Dotted => 2.0,
                BorderStyle::Double => 3.0,
            };
            (
                color_to_f32_with_opacity(b.color, opacity),
                b.width * scale,
                style_code,
            )
        }
        _ => ([0.0, 0.0, 0.0, 0.0], 0.0, 0.0),
    };
    let radii = resolve_radii(scene, call_idx, corner_radius, scale);
    let start = pending.rects.len() as u32;
    pending.rects.push(RectInstance {
        rect: [
            t_rect.x * scale,
            t_rect.y * scale,
            t_rect.width * scale,
            t_rect.height * scale,
        ],
        fill_color: color_to_f32_with_opacity(color, opacity),
        border_color,
        radii,
        params: [border_width, RECT_MODE_SOLID, viewport[0], viewport[1]],
        extra: [border_style, scale, clip.corner_radius, rot],
        clip_rect: clip.physical_rect,
    });
    push_rect_batch(&mut pending.batches, clip.scissor, start);
}
