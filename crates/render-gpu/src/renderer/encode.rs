#[cfg(feature = "vector")]
use ironside_core::geometry::Rect;
use ironside_core::scene::{DrawCall, RenderScene};
#[cfg(feature = "vector")]
use ironside_core::style::{Color, TextModifiers};

#[cfg(feature = "vector")]
use crate::vector::rasterize::{VectorSegment, ViewBoxMapping, split_vector_segments};

use super::GpuRenderer;
use super::batch::{
    ClipEntry, apply_point_transform, apply_rect_transform, encode_solid_rect,
    is_valid_positive_rect, push_glyph_batches, push_image_quad, push_rect_batch, push_rect_range,
    resolve_radii,
};
use super::pass::{LayerFrame, PendingDraws, TargetRef, TargetState, flush_pending};
use super::pipeline::{RECT_MODE_SOLID, RectInstance, ScissorRect, color_to_f32_with_opacity};

impl GpuRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode_scene(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        main_view: &wgpu::TextureView,
        main_texture: Option<&wgpu::Texture>,
        scene: &RenderScene,
        target_w: u32,
        target_h: u32,
        scale: f32,
    ) {
        #[cfg(feature = "debug")]
        let _debug_span = ironside_debug::debug_span!(
            ironside_debug::DebugLayer::Render,
            ironside_debug::DebugEventKind::FrameTiming,
            "ui.render.gpu.encode",
            format!("draw_calls={} target={}x{} scale={scale:.2}", scene.draw_calls.len(), target_w, target_h);
            "render.draw_calls" => scene.draw_calls.len(),
            "render.width" => target_w,
            "render.height" => target_h,
            "render.scale" => scale,
        );
        self.text_state.begin_frame();
        self.layer_state
            .ensure_main_msaa(&self.device, target_w, target_h);

        let mut pending = PendingDraws::new();
        let mut clip_stack: Vec<Option<ClipEntry>> = vec![Some(ClipEntry {
            scissor: ScissorRect::full(target_w, target_h),
            physical_rect: [0.0, 0.0, target_w as f32, target_h as f32],
            corner_radius: 0.0,
        })];
        let mut target_stack = vec![TargetState {
            target: TargetRef::Main,
            cleared: false,
        }];
        let mut layer_stack: Vec<LayerFrame> = Vec::new();
        let mut offscreen_depth: usize = 0;
        let viewport = [target_w as f32, target_h as f32];

        for (call_idx, call) in scene.draw_calls.iter().enumerate() {
            let active_clip = clip_stack.last().copied().flatten();
            let opacity = scene.opacity_for(call_idx);
            let transform = scene.draw_transform_for(call_idx);

            match call {
                DrawCall::PushClip(clip) => {
                    let next = active_clip.and_then(|cur| {
                        let scissor =
                            ScissorRect::from_logical(clip.rect, scale, target_w, target_h)
                                .and_then(|r| cur.scissor.intersect(r))?;
                        let radius = if clip.corner_radius.is_finite() && clip.corner_radius > 0.0 {
                            clip.corner_radius * scale
                        } else {
                            0.0
                        };
                        Some(ClipEntry {
                            scissor,
                            physical_rect: [
                                clip.rect.x * scale,
                                clip.rect.y * scale,
                                clip.rect.width * scale,
                                clip.rect.height * scale,
                            ],
                            corner_radius: radius,
                        })
                    });
                    clip_stack.push(next);
                }
                DrawCall::PopClip => {
                    if clip_stack.len() > 1 {
                        clip_stack.pop();
                    }
                }
                DrawCall::PushLayer {
                    rect,
                    opacity: layer_opacity,
                    backdrop_blur,
                    corner_radius,
                } => {
                    self.push_layer_call(
                        encoder,
                        main_view,
                        main_texture,
                        scene,
                        call_idx,
                        *rect,
                        *layer_opacity * opacity,
                        *backdrop_blur,
                        *corner_radius,
                        transform,
                        active_clip,
                        target_w,
                        target_h,
                        scale,
                        viewport,
                        &mut clip_stack,
                        &mut target_stack,
                        &mut layer_stack,
                        &mut offscreen_depth,
                        &mut pending,
                    );
                }
                DrawCall::PopLayer => {
                    if let Some(frame) = layer_stack.pop() {
                        self.finish_layer_frame(
                            encoder,
                            main_view,
                            frame,
                            &mut clip_stack,
                            &mut target_stack,
                            &mut offscreen_depth,
                            &mut pending,
                        );
                    }
                }
                DrawCall::BoxShadow {
                    rect,
                    shadow,
                    corner_radius,
                } => {
                    let Some(clip) = active_clip else { continue };
                    let (t_rect, rot) = apply_rect_transform(*rect, transform);
                    let radii = resolve_radii(scene, call_idx, *corner_radius, scale);
                    let start = pending.rects.len() as u32;
                    let added = super::effects::push_box_shadow_instances(
                        &mut pending.rects,
                        t_rect,
                        *shadow,
                        radii,
                        opacity,
                        rot,
                        clip.physical_rect,
                        clip.corner_radius,
                        scale,
                        viewport,
                    );
                    push_rect_range(&mut pending, clip.scissor, start, added);
                }
                DrawCall::InsetShadow {
                    rect,
                    shadow,
                    corner_radius,
                } => {
                    let Some(clip) = active_clip else { continue };
                    let (t_rect, rot) = apply_rect_transform(*rect, transform);
                    let radii = resolve_radii(scene, call_idx, *corner_radius, scale);
                    let start = pending.rects.len() as u32;
                    let added = super::effects::push_inset_shadow_instances(
                        &mut pending.rects,
                        t_rect,
                        *shadow,
                        radii,
                        opacity,
                        rot,
                        clip.physical_rect,
                        clip.corner_radius,
                        scale,
                        viewport,
                    );
                    push_rect_range(&mut pending, clip.scissor, start, added);
                }
                DrawCall::GradientRect {
                    rect,
                    gradient,
                    corner_radius,
                } => {
                    let Some(clip) = active_clip else { continue };
                    let (t_rect, rot) = apply_rect_transform(*rect, transform);
                    let radii = resolve_radii(scene, call_idx, *corner_radius, scale);
                    let start = pending.rects.len() as u32;
                    let added = super::effects::push_gradient_instances(
                        &mut pending.rects,
                        t_rect,
                        *gradient,
                        radii,
                        opacity,
                        rot,
                        clip.physical_rect,
                        clip.corner_radius,
                        scale,
                        viewport,
                    );
                    push_rect_range(&mut pending, clip.scissor, start, added);
                }
                DrawCall::RadialGradientRect {
                    rect,
                    gradient,
                    corner_radius,
                } => {
                    let Some(clip) = active_clip else { continue };
                    let (t_rect, rot) = apply_rect_transform(*rect, transform);
                    let radii = resolve_radii(scene, call_idx, *corner_radius, scale);
                    let start = pending.rects.len() as u32;
                    let added = super::effects::push_radial_gradient_instances(
                        &mut pending.rects,
                        t_rect,
                        *gradient,
                        radii,
                        opacity,
                        rot,
                        clip.physical_rect,
                        clip.corner_radius,
                        scale,
                        viewport,
                    );
                    push_rect_range(&mut pending, clip.scissor, start, added);
                }
                DrawCall::Rectangle {
                    rect,
                    color,
                    corner_radius,
                    border,
                } => {
                    let Some(clip) = active_clip else { continue };
                    let (t_rect, rot) = apply_rect_transform(*rect, transform);
                    encode_solid_rect(
                        &mut pending,
                        scene,
                        call_idx,
                        t_rect,
                        *color,
                        *corner_radius,
                        *border,
                        opacity,
                        rot,
                        clip,
                        scale,
                        viewport,
                    );
                }
                DrawCall::Text {
                    position,
                    text,
                    color,
                    font_size,
                } => {
                    let Some(clip) = active_clip else { continue };
                    let pos = apply_point_transform(*position, transform);
                    if !pos.x.is_finite() || !pos.y.is_finite() {
                        continue;
                    }
                    let clip_right_logical = (clip.scissor.x + clip.scissor.width) as f32 / scale;
                    let wrap_max =
                        (clip_stack.len() > 1).then(|| (clip_right_logical - pos.x).max(1.0));
                    let prepared = self.text_state.prepare_text_styled(
                        &self.device,
                        &self.queue,
                        pos,
                        text,
                        *color,
                        *font_size,
                        scene.text_modifiers_for(call_idx),
                        scene.text_style_for(call_idx),
                        opacity,
                        scale,
                        viewport,
                        wrap_max,
                    );
                    push_glyph_batches(
                        &mut pending.batches,
                        &mut pending.glyphs,
                        clip.scissor,
                        prepared.glyphs,
                    );
                    let deco_color = color_to_f32_with_opacity(*color, opacity);
                    for bar in prepared.decorations {
                        let start = pending.rects.len() as u32;
                        pending.rects.push(RectInstance {
                            rect: [bar.x, bar.y, bar.width, bar.height],
                            fill_color: deco_color,
                            border_color: [0.0; 4],
                            radii: [0.0; 4],
                            params: [0.0, RECT_MODE_SOLID, viewport[0], viewport[1]],
                            extra: [0.0, 0.0, clip.corner_radius, 0.0],
                            clip_rect: clip.physical_rect,
                        });
                        push_rect_batch(&mut pending.batches, clip.scissor, start);
                    }
                }
                DrawCall::Image { rect, image_id, .. } => {
                    let Some(clip) = active_clip else { continue };
                    let (t_rect, _) = apply_rect_transform(*rect, transform);
                    if !is_valid_positive_rect(t_rect) || opacity <= 0.0 {
                        continue;
                    }
                    let Some(premultiplied) = self.image_state.touch_premultiplied(*image_id)
                    else {
                        continue;
                    };
                    push_image_quad(
                        &mut pending.batches,
                        &mut pending.images,
                        clip.scissor,
                        t_rect,
                        *image_id,
                        scene.image_uv_for(call_idx),
                        opacity,
                        premultiplied,
                        scale,
                        viewport,
                    );
                }
                DrawCall::Path {
                    path,
                    color,
                    stroke_width,
                } => {
                    let Some(clip) = active_clip else { continue };
                    #[cfg(feature = "vector")]
                    if let Some((logical_rect, image_id)) =
                        self.vector_rasterizer.get_or_rasterize_path(
                            &self.device,
                            &self.queue,
                            &mut self.image_state,
                            path,
                            *color,
                            *stroke_width,
                            scale,
                            target_w,
                            target_h,
                        )
                    {
                        push_image_quad(
                            &mut pending.batches,
                            &mut pending.images,
                            clip.scissor,
                            logical_rect,
                            image_id,
                            [0.0, 0.0, 1.0, 1.0],
                            opacity,
                            true,
                            scale,
                            viewport,
                        );
                    }
                    #[cfg(not(feature = "vector"))]
                    let _ = (clip, path, color, stroke_width);
                }
                DrawCall::VectorGraphic {
                    rect,
                    data,
                    current_color,
                } => {
                    let Some(clip) = active_clip else { continue };
                    #[cfg(feature = "vector")]
                    self.encode_vector_graphic(
                        &mut pending,
                        apply_rect_transform(*rect, transform).0,
                        data,
                        *current_color,
                        opacity,
                        clip.scissor,
                        scale,
                        target_w,
                        target_h,
                        viewport,
                    );
                    #[cfg(not(feature = "vector"))]
                    let _ = (clip, rect, data, current_color);
                }
            }
        }

        while let Some(frame) = layer_stack.pop() {
            self.finish_layer_frame(
                encoder,
                main_view,
                frame,
                &mut clip_stack,
                &mut target_stack,
                &mut offscreen_depth,
                &mut pending,
            );
        }

        let main_target = target_stack.last_mut().expect("main target exists");
        flush_pending(
            &self.device,
            &self.queue,
            &self.rect_pipeline,
            &self.text_state,
            &self.image_state,
            &self.layer_state,
            encoder,
            main_view,
            main_target,
            &mut pending,
            true,
        );
    }

    #[cfg(feature = "vector")]
    #[allow(clippy::too_many_arguments)]
    fn encode_vector_graphic(
        &mut self,
        pending: &mut PendingDraws,
        t_rect: Rect<f32>,
        data: &ironside_core::semantic::VectorGraphicData,
        current_color: Color,
        opacity: f32,
        clip_scissor: ScissorRect,
        scale: f32,
        target_w: u32,
        target_h: u32,
        viewport: [f32; 2],
    ) {
        let Some(mapping) = ViewBoxMapping::compute(data.view_box, t_rect, scale) else {
            return;
        };
        let Some(vg_scissor) =
            ScissorRect::from_logical(mapping.fitted_logical_rect, scale, target_w, target_h)
                .and_then(|r| clip_scissor.intersect(r))
        else {
            return;
        };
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
                            mapping.fitted_logical_rect,
                            image_id,
                            [0.0, 0.0, 1.0, 1.0],
                            opacity,
                            true,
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
                        prepared.glyphs,
                    );
                }
            }
        }
    }
}
