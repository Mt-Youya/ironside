//! Render-pass target stack and batched draw submission helpers (rects, glyphs, RGBA8 images,
//! and dual-plane NV12/P010 YUV images).

use ironside_core::scene::ImageId;

use crate::image::{ImageInstance, ImagePipelineState, YuvInstance, YuvPipelineState};
use crate::text::{GlyphInstance, TextPipelineState};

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
    pub(super) yuv_images: Vec<YuvInstance>,
    pub(super) batches: Vec<DrawBatch>,
    pub(super) viewport: [f32; 2],
}

impl PendingDraws {
    pub(super) fn new() -> Self {
        Self {
            rects: Vec::new(),
            glyphs: Vec::new(),
            images: Vec::new(),
            yuv_images: Vec::new(),
            batches: Vec::new(),
            viewport: [1.0, 1.0],
        }
    }

    pub(super) fn clear(&mut self) {
        self.rects.clear();
        self.glyphs.clear();
        self.images.clear();
        self.yuv_images.clear();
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
    GlyphMask,
    GlyphColor,
    Images,
    YuvImages,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoundGroup1 {
    GlyphPage(crate::text::AtlasPageRef),
    Image(ImageId),
    YuvImage(ImageId),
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
    yuv_state: &YuvPipelineState,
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
    let yuv_range = buffer_pool
        .yuv_images
        .write(device, queue, &pending.yuv_images)
        .map(|(_, off, len)| off..(off + len));

    let rect_buf = buffer_pool.rects.buffer();
    let glyph_buf = buffer_pool.glyphs.buffer();
    let image_buf = buffer_pool.images.buffer();
    let yuv_buf = buffer_pool.yuv_images.buffer();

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
                    let target_pipe = match page.channel {
                        crate::text::GlyphChannel::Mask => BoundPipeline::GlyphMask,
                        crate::text::GlyphChannel::Color => BoundPipeline::GlyphColor,
                    };
                    if cur_pipeline != Some(target_pipe) {
                        pass.set_pipeline(text_state.pipeline_for_channel(page.channel));
                        pass.set_vertex_buffer(0, buf.slice(range));
                        cur_pipeline = Some(target_pipe);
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
            DrawBatch::YuvImages {
                scissor,
                clip_slot,
                image_id,
                start,
                count,
            } => {
                if let (Some(buf), Some(range), Some(bg)) =
                    (yuv_buf, yuv_range.clone(), yuv_state.bind_group(image_id))
                {
                    if cur_pipeline != Some(BoundPipeline::YuvImages) {
                        pass.set_pipeline(yuv_state.pipeline());
                        pass.set_vertex_buffer(0, buf.slice(range));
                        cur_pipeline = Some(BoundPipeline::YuvImages);
                        cur_group1 = None;
                    }
                    if cur_clip_slot != Some(clip_slot) {
                        pass.set_bind_group(0, clip_bg, &[clip_pool.dynamic_offset(clip_slot)]);
                        cur_clip_slot = Some(clip_slot);
                    }
                    if cur_group1 != Some(BoundGroup1::YuvImage(image_id)) {
                        pass.set_bind_group(1, bg, &[]);
                        cur_group1 = Some(BoundGroup1::YuvImage(image_id));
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
