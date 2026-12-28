//! Geometry transform, radii resolution, and draw batching helpers for GPU scene encoding.

use ironside_core::geometry::{Point, Rect, Transform};
use ironside_core::scene::{ImageId, RenderScene};
use ironside_core::style::{Border, BorderStyle, Color};

use crate::image::{ImageInstance, YuvFrameDescriptor, YuvInstance};
use crate::text::GlyphInstance;

use super::clip::ClipUniform;
use super::color::color_to_f32_with_opacity;
use super::pass::PendingDraws;
use super::pipeline::{DrawBatch, RECT_MODE_SOLID, RectInstance, ScissorRect};

#[derive(Debug, Clone, Copy)]
pub(super) struct ClipEntry {
    pub(super) scissor: ScissorRect,
    pub(super) rounded_clips: ClipUniform,
    pub(super) clip_slot: u32,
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

#[derive(Debug, Clone, Copy)]
pub(super) struct RectTransform {
    pub(super) rect: Rect<f32>,
    pub(super) rot: f32,
    pub(super) flip_x: bool,
    pub(super) flip_y: bool,
}

pub(super) fn flip_uv(mut uv: [f32; 4], flip_x: bool, flip_y: bool) -> [f32; 4] {
    if flip_x {
        uv.swap(0, 2);
    }
    if flip_y {
        uv.swap(1, 3);
    }
    uv
}

pub(super) fn flip_radii(mut radii: [f32; 4], flip_x: bool, flip_y: bool) -> [f32; 4] {
    if flip_x {
        radii.swap(0, 1);
        radii.swap(2, 3);
    }
    if flip_y {
        radii.swap(0, 3);
        radii.swap(1, 2);
    }
    radii
}

pub(super) fn decompose_rect_transform(
    rect: Rect<f32>,
    transform: Option<Transform>,
) -> RectTransform {
    let Some(t) = transform else {
        return RectTransform {
            rect,
            rot: 0.0,
            flip_x: false,
            flip_y: false,
        };
    };
    let sx = (t.a * t.a + t.b * t.b).sqrt().max(0.0);
    let sy = (t.c * t.c + t.d * t.d).sqrt().max(0.0);
    let det = t.a * t.d - t.b * t.c;
    let axis_aligned = t.b.abs() <= 1e-5 && t.c.abs() <= 1e-5;
    let (flip_x, flip_y, rot) = if axis_aligned {
        (t.a < 0.0, t.d < 0.0, 0.0)
    } else if det < 0.0 {
        (true, false, (-t.b).atan2(-t.a))
    } else {
        (false, false, t.b.atan2(t.a))
    };
    let w = rect.width * sx;
    let h = rect.height * sy;
    let cx = rect.x + rect.width * 0.5;
    let cy = rect.y + rect.height * 0.5;
    let (ncx, ncy) = if axis_aligned {
        // Canvas-space mirrors (e.g. `Transform::flip_horizontal_in_rect`) encode the pivot
        // in `e`/`f`, whereas center-origin `Transform::scale(-1, 1)` leaves `e`/`f` at zero.
        let x = if flip_x && t.e != 0.0 {
            t.a * cx + t.e
        } else {
            cx + t.e
        };
        let y = if flip_y && t.f != 0.0 {
            t.d * cy + t.f
        } else {
            cy + t.f
        };
        (x, y)
    } else if det < 0.0 && (t.e != 0.0 || t.f != 0.0) {
        let mapped = t.transform_point(Point::new(cx, cy));
        (mapped.x, mapped.y)
    } else {
        (cx + t.e, cy + t.f)
    };
    RectTransform {
        rect: Rect::new(ncx - w * 0.5, ncy - h * 0.5, w, h),
        rot,
        flip_x,
        flip_y,
    }
}

pub(super) fn apply_rect_transform(
    rect: Rect<f32>,
    transform: Option<Transform>,
) -> (Rect<f32>, f32) {
    let tr = decompose_rect_transform(rect, transform);
    (tr.rect, tr.rot)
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

pub(super) fn push_rect_batch(
    batches: &mut Vec<DrawBatch>,
    scissor: ScissorRect,
    clip_slot: u32,
    start: u32,
) {
    if let Some(DrawBatch::Rects {
        scissor: prev,
        clip_slot: prev_clip,
        count,
        ..
    }) = batches.last_mut()
        && *prev == scissor
        && *prev_clip == clip_slot
    {
        *count += 1;
        return;
    }
    batches.push(DrawBatch::Rects {
        scissor,
        clip_slot,
        start,
        count: 1,
    });
}

pub(super) fn push_glyph_batches(
    batches: &mut Vec<DrawBatch>,
    glyph_instances: &mut Vec<GlyphInstance>,
    scissor: ScissorRect,
    clip_slot: u32,
    glyphs: Vec<(crate::text::AtlasPageRef, GlyphInstance)>,
) {
    for (page, inst) in glyphs {
        let start = glyph_instances.len() as u32;
        glyph_instances.push(inst);
        if let Some(DrawBatch::Glyphs {
            scissor: prev_s,
            clip_slot: prev_c,
            page: prev_p,
            count,
            ..
        }) = batches.last_mut()
            && *prev_s == scissor
            && *prev_c == clip_slot
            && *prev_p == page
        {
            *count += 1;
        } else {
            batches.push(DrawBatch::Glyphs {
                scissor,
                clip_slot,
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
    clip_slot: u32,
    rect: Rect<f32>,
    image_id: ImageId,
    uv: [f32; 4],
    opacity: f32,
    premultiplied: bool,
    is_srgb_target: bool,
    scale: f32,
    viewport: [f32; 2],
) {
    let alpha_mode = if !premultiplied {
        0.0
    } else if is_srgb_target {
        2.0
    } else {
        1.0
    };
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
            alpha_mode,
            opacity.clamp(0.0, 1.0),
        ],
    });
    if let Some(DrawBatch::Images {
        scissor: prev_scissor,
        clip_slot: prev_clip,
        image_id: prev_id,
        count,
        ..
    }) = batches.last_mut()
        && *prev_scissor == scissor
        && *prev_clip == clip_slot
        && *prev_id == image_id
    {
        *count += 1;
        return;
    }
    batches.push(DrawBatch::Images {
        scissor,
        clip_slot,
        image_id,
        start,
        count: 1,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_yuv_quad(
    batches: &mut Vec<DrawBatch>,
    yuv_instances: &mut Vec<YuvInstance>,
    scissor: ScissorRect,
    clip_slot: u32,
    rect: Rect<f32>,
    image_id: ImageId,
    uv: [f32; 4],
    opacity: f32,
    descriptor: YuvFrameDescriptor,
    is_srgb_target: bool,
    scale: f32,
    viewport: [f32; 2],
) {
    let start = yuv_instances.len() as u32;
    yuv_instances.push(YuvInstance {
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
            opacity.clamp(0.0, 1.0),
            if is_srgb_target { 1.0 } else { 0.0 },
        ],
        yuv_mode: descriptor.shader_mode(),
    });
    if let Some(DrawBatch::YuvImages {
        scissor: prev_scissor,
        clip_slot: prev_clip,
        image_id: prev_id,
        count,
        ..
    }) = batches.last_mut()
        && *prev_scissor == scissor
        && *prev_clip == clip_slot
        && *prev_id == image_id
    {
        *count += 1;
        return;
    }
    batches.push(DrawBatch::YuvImages {
        scissor,
        clip_slot,
        image_id,
        start,
        count: 1,
    });
}

pub(super) fn push_rect_range(
    pending: &mut PendingDraws,
    scissor: ScissorRect,
    clip_slot: u32,
    start: u32,
    added: usize,
) {
    for offset in 0..added as u32 {
        push_rect_batch(&mut pending.batches, scissor, clip_slot, start + offset);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_solid_rect(
    pending: &mut PendingDraws,
    scene: &RenderScene,
    call_idx: usize,
    tr: RectTransform,
    color: Color,
    corner_radius: f32,
    border: Option<Border>,
    opacity: f32,
    clip: ClipEntry,
    is_srgb: bool,
    scale: f32,
    viewport: [f32; 2],
) {
    let t_rect = tr.rect;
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
                color_to_f32_with_opacity(b.color, opacity, is_srgb),
                b.width * scale,
                style_code,
            )
        }
        _ => ([0.0, 0.0, 0.0, 0.0], 0.0, 0.0),
    };
    let radii = flip_radii(
        resolve_radii(scene, call_idx, corner_radius, scale),
        tr.flip_x,
        tr.flip_y,
    );
    let start = pending.rects.len() as u32;
    pending.rects.push(RectInstance {
        rect: [
            t_rect.x * scale,
            t_rect.y * scale,
            t_rect.width * scale,
            t_rect.height * scale,
        ],
        fill_color: color_to_f32_with_opacity(color, opacity, is_srgb),
        border_color,
        radii,
        params: [border_width, RECT_MODE_SOLID, viewport[0], viewport[1]],
        extra: [border_style, scale, 0.0, tr.rot],
    });
    push_rect_batch(&mut pending.batches, clip.scissor, clip.clip_slot, start);
}

#[cfg(feature = "vector")]
impl super::GpuRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode_vector_graphic(
        &mut self,
        pending: &mut PendingDraws,
        tr: RectTransform,
        data: &ironside_core::semantic::VectorGraphicData,
        current_color: Color,
        opacity: f32,
        clip: ClipEntry,
        is_srgb: bool,
        scale: f32,
        target_w: u32,
        target_h: u32,
        viewport: [f32; 2],
    ) {
        use crate::vector::rasterize::{VectorSegment, ViewBoxMapping, split_vector_segments};
        use ironside_core::style::TextModifiers;

        let Some(mapping) = ViewBoxMapping::compute(data.view_box, tr.rect, scale) else {
            return;
        };
        let Some(vg_scissor) =
            ScissorRect::from_logical(mapping.fitted_logical_rect, scale, target_w, target_h)
                .and_then(|r| clip.scissor.intersect(r))
        else {
            return;
        };
        let uv = flip_uv([0.0, 0.0, 1.0, 1.0], tr.flip_x, tr.flip_y);
        for segment in split_vector_segments(data, &mapping, current_color) {
            match segment {
                VectorSegment::Raster { primitives } => {
                    if let Some(image_id) = self.vector_rasterizer.get_or_rasterize_segment(
                        &self.device,
                        &self.queue,
                        &mut self.image_state,
                        primitives,
                        &mapping,
                        current_color,
                    ) {
                        push_image_quad(
                            &mut pending.batches,
                            &mut pending.images,
                            vg_scissor,
                            clip.clip_slot,
                            mapping.fitted_logical_rect,
                            image_id,
                            uv,
                            opacity,
                            true,
                            is_srgb,
                            scale,
                            viewport,
                        );
                    }
                }
                VectorSegment::Text {
                    position,
                    content,
                    color,
                    font_size,
                } => {
                    let prepared = self.text_state.prepare_text_styled(
                        &self.device,
                        &self.queue,
                        position,
                        content,
                        color,
                        font_size,
                        TextModifiers::NONE,
                        None,
                        opacity,
                        scale,
                        viewport,
                        None,
                    );
                    push_glyph_batches(
                        &mut pending.batches,
                        &mut pending.glyphs,
                        vg_scissor,
                        clip.clip_slot,
                        prepared.glyphs,
                    );
                }
            }
        }
    }
}
