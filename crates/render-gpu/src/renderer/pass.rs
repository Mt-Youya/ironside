//! Render-pass target stack, layer frame orchestration, and batched draw submission helpers.

use ironside_core::geometry::{Rect, Transform};
use ironside_core::scene::RenderScene;

use crate::image::{ImageInstance, ImagePipelineState};
use crate::text::{GlyphInstance, TextPipelineState};

use super::GpuRenderer;
use super::batch::{ClipEntry, apply_rect_transform, is_valid_positive_rect, resolve_radii};
use super::buffer_pool::InstanceBufferPool;
use super::clip::ClipUniformPool;
use super::layer::{LayerInstance, LayerPipelineState};
use super::pipeline::{DrawBatch, RectInstance, ScissorRect};

pub(super) enum LayerFrame {
    Skipped,
    Inline,
    Offscreen {
        pool_idx: usize,
        instance: LayerInstance,
        scissor: ScissorRect,
        clip_slot: u32,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) enum TargetRef {
    Main,
    Offscreen(usize),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct TargetState {
    pub(super) target: TargetRef,
    pub(super) cleared: bool,
}

pub(super) struct PendingDraws {
    pub(super) rects: Vec<RectInstance>,
    pub(super) glyphs: Vec<GlyphInstance>,
    pub(super) images: Vec<ImageInstance>,
    pub(super) batches: Vec<DrawBatch>,
    pub(super) viewport: [f32; 2],
}

impl PendingDraws {
    pub(super) fn new() -> Self {
        Self {
            rects: Vec::new(),
            glyphs: Vec::new(),
            images: Vec::new(),
            batches: Vec::new(),
            viewport: [1.0, 1.0],
        }
    }

    pub(super) fn clear(&mut self) {
        self.rects.clear();
        self.glyphs.clear();
        self.images.clear();
        self.batches.clear();
    }
}

pub(super) fn resolve_views<'a>(
    target: TargetRef,
    main_view: &'a wgpu::TextureView,
    layer_state: &'a LayerPipelineState,
) -> (&'a wgpu::TextureView, Option<&'a wgpu::TextureView>) {
    match target {
        TargetRef::Main => match layer_state.main_msaa_view() {
            Some(msaa) => (msaa, Some(main_view)),
            None => (main_view, None),
        },
        TargetRef::Offscreen(idx) => {
            let slot = layer_state.layer_slot(idx);
            match &slot.msaa_view {
                Some(msaa) => (msaa, Some(&slot.resolved.view)),
                None => (&slot.resolved.view, None),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoundPipeline {
    Rects,
    Glyphs,
    Images,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoundGroup1 {
    GlyphPage(usize),
    Image(ironside_core::scene::ImageId),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn flush_pending(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rect_pipeline: &wgpu::RenderPipeline,
    buffer_pool: &mut InstanceBufferPool,
    clip_pool: &mut ClipUniformPool,
    text_state: &TextPipelineState,
    image_state: &ImagePipelineState,
    layer_state: &LayerPipelineState,
    encoder: &mut wgpu::CommandEncoder,
    main_view: &wgpu::TextureView,
    target: &mut TargetState,
    pending: &mut PendingDraws,
    force_clear_if_untouched: bool,
) {
    if pending.batches.is_empty() && (target.cleared || !force_clear_if_untouched) {
        return;
    }

    clip_pool.upload(device, queue);
    let rect_range = buffer_pool
        .rects
        .write(device, queue, &pending.rects)
        .map(|(_, off, len)| off..(off + len));
    let glyph_range = buffer_pool
        .glyphs
        .write(device, queue, &pending.glyphs)
        .map(|(_, off, len)| off..(off + len));
    let image_range = buffer_pool
        .images
        .write(device, queue, &pending.images)
        .map(|(_, off, len)| off..(off + len));

    let rect_buf = buffer_pool.rects.buffer();
    let glyph_buf = buffer_pool.glyphs.buffer();
    let image_buf = buffer_pool.images.buffer();

    let load_op = if target.cleared {
        wgpu::LoadOp::Load
    } else {
        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
    };
    target.cleared = true;
    let (color_view, resolve_target) = resolve_views(target.target, main_view, layer_state);

    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("ironside-scene-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color_view,
            depth_slice: None,
            resolve_target,
            ops: wgpu::Operations {
                load: load_op,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    });
    if matches!(target.target, TargetRef::Offscreen(_)) {
        pass.set_viewport(0.0, 0.0, pending.viewport[0], pending.viewport[1], 0.0, 1.0);
    }

    let clip_bg = clip_pool.bind_group();
    let mut cur_pipeline: Option<BoundPipeline> = None;
    let mut cur_clip_slot: Option<u32> = None;
    let mut cur_group1: Option<BoundGroup1> = None;
    let mut cur_scissor: Option<ScissorRect> = None;

    for batch in &pending.batches {
        match *batch {
            DrawBatch::Rects {
                scissor,
                clip_slot,
                start,
                count,
            } => {
                if let (Some(buf), Some(range)) = (rect_buf, rect_range.clone()) {
                    if cur_pipeline != Some(BoundPipeline::Rects) {
                        pass.set_pipeline(rect_pipeline);
                        pass.set_vertex_buffer(0, buf.slice(range));
                        cur_pipeline = Some(BoundPipeline::Rects);
                        cur_group1 = None;
                    }
                    if cur_clip_slot != Some(clip_slot) {
                        pass.set_bind_group(0, clip_bg, &[clip_pool.dynamic_offset(clip_slot)]);
                        cur_clip_slot = Some(clip_slot);
                    }
                    if cur_scissor != Some(scissor) {
                        pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
                        cur_scissor = Some(scissor);
                    }
                    pass.draw(0..6, start..(start + count));
                }
            }
            DrawBatch::Glyphs {
                scissor,
                clip_slot,
                page,
                start,
                count,
            } => {
                if let (Some(buf), Some(range), Some(bg)) = (
                    glyph_buf,
                    glyph_range.clone(),
                    text_state.bind_group_for_page(page),
                ) {
                    if cur_pipeline != Some(BoundPipeline::Glyphs) {
                        pass.set_pipeline(text_state.pipeline());
                        pass.set_vertex_buffer(0, buf.slice(range));
                        cur_pipeline = Some(BoundPipeline::Glyphs);
                        cur_group1 = None;
                    }
                    if cur_clip_slot != Some(clip_slot) {
                        pass.set_bind_group(0, clip_bg, &[clip_pool.dynamic_offset(clip_slot)]);
                        cur_clip_slot = Some(clip_slot);
                    }
                    if cur_group1 != Some(BoundGroup1::GlyphPage(page)) {
                        pass.set_bind_group(1, bg, &[]);
                        cur_group1 = Some(BoundGroup1::GlyphPage(page));
                    }
                    if cur_scissor != Some(scissor) {
                        pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
                        cur_scissor = Some(scissor);
                    }
                    pass.draw(0..6, start..(start + count));
                }
            }
            DrawBatch::Images {
                scissor,
                clip_slot,
                image_id,
                start,
                count,
            } => {
                if let (Some(buf), Some(range), Some(bg)) = (
                    image_buf,
                    image_range.clone(),
                    image_state.bind_group(image_id),
                ) {
                    if cur_pipeline != Some(BoundPipeline::Images) {
                        pass.set_pipeline(image_state.pipeline());
                        pass.set_vertex_buffer(0, buf.slice(range));
                        cur_pipeline = Some(BoundPipeline::Images);
                        cur_group1 = None;
                    }
                    if cur_clip_slot != Some(clip_slot) {
                        pass.set_bind_group(0, clip_bg, &[clip_pool.dynamic_offset(clip_slot)]);
                        cur_clip_slot = Some(clip_slot);
                    }
                    if cur_group1 != Some(BoundGroup1::Image(image_id)) {
                        pass.set_bind_group(1, bg, &[]);
                        cur_group1 = Some(BoundGroup1::Image(image_id));
                    }
                    if cur_scissor != Some(scissor) {
                        pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
                        cur_scissor = Some(scissor);
                    }
                    pass.draw(0..6, start..(start + count));
                }
            }
        }
    }

    drop(pass);
    pending.clear();
}

impl GpuRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_layer_call(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        main_view: &wgpu::TextureView,
        main_texture: Option<&wgpu::Texture>,
        scene: &RenderScene,
        call_idx: usize,
        rect: Rect<f32>,
        combined_opacity: f32,
        backdrop_blur: f32,
        corner_radius: f32,
        transform: Option<Transform>,
        active_clip: Option<ClipEntry>,
        target_w: u32,
        target_h: u32,
        scale: f32,
        viewport: [f32; 2],
        clip_stack: &mut Vec<Option<ClipEntry>>,
        target_stack: &mut Vec<TargetState>,
        layer_stack: &mut Vec<LayerFrame>,
        offscreen_depth: &mut usize,
        pending: &mut PendingDraws,
    ) {
        let eff_opacity = if combined_opacity.is_finite() {
            combined_opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let Some(clip) = active_clip.filter(|_| eff_opacity > 0.0) else {
            clip_stack.push(None);
            layer_stack.push(LayerFrame::Skipped);
            return;
        };
        let (t_rect, _) = apply_rect_transform(rect, transform);
        let (rect_px, radii) = if is_valid_positive_rect(t_rect) {
            (
                [
                    t_rect.x * scale,
                    t_rect.y * scale,
                    t_rect.width * scale,
                    t_rect.height * scale,
                ],
                resolve_radii(scene, call_idx, corner_radius, scale),
            )
        } else {
            ([0.0, 0.0, viewport[0], viewport[1]], [0.0; 4])
        };
        let blur_px = if backdrop_blur.is_finite() && backdrop_blur > 0.0 {
            backdrop_blur * scale
        } else {
            0.0
        };

        let instance = LayerInstance {
            rect: rect_px,
            radii,
            params: [viewport[0], viewport[1], eff_opacity, 0.0],
            extra: [0.0; 4],
        };

        if blur_px > 0.0 {
            let cur = target_stack.last_mut().expect("target stack non-empty");
            flush_pending(
                &self.device,
                &self.queue,
                &self.rect_pipeline,
                &mut self.buffer_pool,
                &mut self.clip_pool,
                &self.text_state,
                &self.image_state,
                &self.layer_state,
                encoder,
                main_view,
                cur,
                pending,
                true,
            );
            self.clip_pool.upload(&self.device, &self.queue);
            let clip_offset = self.clip_pool.dynamic_offset(clip.clip_slot);
            match cur.target {
                TargetRef::Main => {
                    if let Some(src_tex) = main_texture {
                        self.layer_state.encode_backdrop_blur_to_main(
                            &self.device,
                            &self.queue,
                            encoder,
                            &mut self.buffer_pool.layers,
                            src_tex,
                            main_view,
                            target_w,
                            target_h,
                            blur_px,
                            instance,
                            clip.scissor,
                            self.clip_pool.bind_group(),
                            clip_offset,
                        );
                    }
                }
                TargetRef::Offscreen(slot_idx) => {
                    self.layer_state.encode_backdrop_blur_to_slot(
                        &self.device,
                        &self.queue,
                        encoder,
                        &mut self.buffer_pool.layers,
                        slot_idx,
                        target_w,
                        target_h,
                        blur_px,
                        instance,
                        clip.scissor,
                        self.clip_pool.bind_group(),
                        clip_offset,
                    );
                }
            }
        }

        if eff_opacity < 1.0 {
            let cur = target_stack.last_mut().expect("target stack non-empty");
            flush_pending(
                &self.device,
                &self.queue,
                &self.rect_pipeline,
                &mut self.buffer_pool,
                &mut self.clip_pool,
                &self.text_state,
                &self.image_state,
                &self.layer_state,
                encoder,
                main_view,
                cur,
                pending,
                false,
            );
            let pool_idx = *offscreen_depth;
            *offscreen_depth += 1;
            self.layer_state
                .ensure_layer_slot(&self.device, pool_idx, target_w, target_h);
            target_stack.push(TargetState {
                target: TargetRef::Offscreen(pool_idx),
                cleared: false,
            });
            layer_stack.push(LayerFrame::Offscreen {
                pool_idx,
                instance,
                scissor: clip.scissor,
                clip_slot: clip.clip_slot,
            });
        } else {
            layer_stack.push(LayerFrame::Inline);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_layer_frame(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        main_view: &wgpu::TextureView,
        frame: LayerFrame,
        clip_stack: &mut Vec<Option<ClipEntry>>,
        target_stack: &mut Vec<TargetState>,
        offscreen_depth: &mut usize,
        pending: &mut PendingDraws,
    ) {
        match frame {
            LayerFrame::Skipped => {
                if clip_stack.len() > 1 {
                    clip_stack.pop();
                }
            }
            LayerFrame::Inline => {}
            LayerFrame::Offscreen {
                pool_idx,
                instance,
                scissor,
                clip_slot,
            } => {
                let mut child = target_stack.pop().expect("offscreen target");
                flush_pending(
                    &self.device,
                    &self.queue,
                    &self.rect_pipeline,
                    &mut self.buffer_pool,
                    &mut self.clip_pool,
                    &self.text_state,
                    &self.image_state,
                    &self.layer_state,
                    encoder,
                    main_view,
                    &mut child,
                    pending,
                    false,
                );
                *offscreen_depth = offscreen_depth.saturating_sub(1);
                if child.cleared {
                    let parent = target_stack.last_mut().expect("parent target");
                    let load_op = if parent.cleared {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    };
                    parent.cleared = true;
                    self.clip_pool.upload(&self.device, &self.queue);
                    let clip_offset = self.clip_pool.dynamic_offset(clip_slot);
                    let (dst_view, dst_resolve) =
                        resolve_views(parent.target, main_view, &self.layer_state);
                    self.layer_state.encode_layer_composite(
                        &self.device,
                        &self.queue,
                        encoder,
                        &mut self.buffer_pool.layers,
                        pool_idx,
                        dst_view,
                        dst_resolve,
                        load_op,
                        instance,
                        scissor,
                        self.clip_pool.bind_group(),
                        clip_offset,
                    );
                }
            }
        }
    }
}
