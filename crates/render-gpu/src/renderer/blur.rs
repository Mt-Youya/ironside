//! Separable Gaussian/Kawase backdrop blur passes and layer pipeline builders.

use super::layer::{LayerInstance, OffscreenTex};
use super::pipeline::{ScissorRect, upload_vertex_slice};

pub(super) struct BlurScratch {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) src: OffscreenTex,
    pub(super) tmp: OffscreenTex,
    pub(super) out: OffscreenTex,
    pub(super) backdrop_bg: wgpu::BindGroup,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_backdrop_passes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    blur_pipeline: &wgpu::RenderPipeline,
    backdrop_pipeline: &wgpu::RenderPipeline,
    scratch: &BlurScratch,
    src_texture: &wgpu::Texture,
    dst_view: &wgpu::TextureView,
    dst_resolve: Option<&wgpu::TextureView>,
    width: u32,
    height: u32,
    blur_px: f32,
    instance: LayerInstance,
    scissor: ScissorRect,
    clip_bg: &wgpu::BindGroup,
    clip_offset: u32,
) {
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: src_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyTextureInfo {
            texture: &scratch.src.texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );

    let full_rect = [0.0, 0.0, width as f32, height as f32];
    let texel = [1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32];
    let mut steps = vec![(blur_px * 0.25).clamp(0.5, 1.5)];
    if blur_px > 4.0 {
        steps.push((blur_px * 0.4).clamp(1.5, 4.0));
    }
    if blur_px > 16.0 {
        steps.push((blur_px * 0.5).clamp(4.0, 8.0));
    }

    for (iter_idx, step) in steps.into_iter().enumerate() {
        let h_src_bg = if iter_idx == 0 {
            &scratch.src.bind_group
        } else {
            &scratch.out.bind_group
        };
        run_blur_pass(
            device,
            queue,
            encoder,
            blur_pipeline,
            clip_bg,
            h_src_bg,
            &scratch.tmp.view,
            full_rect,
            [width as f32, height as f32],
            [1.0, 0.0],
            texel,
            step,
        );
        run_blur_pass(
            device,
            queue,
            encoder,
            blur_pipeline,
            clip_bg,
            &scratch.tmp.bind_group,
            &scratch.out.view,
            full_rect,
            [width as f32, height as f32],
            [0.0, 1.0],
            texel,
            step,
        );
    }

    let Some(buf) = upload_vertex_slice(device, queue, "ironside-backdrop-inst", &[instance])
    else {
        return;
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("ironside-backdrop-composite-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: dst_view,
            depth_slice: None,
            resolve_target: dst_resolve,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    });
    pass.set_pipeline(backdrop_pipeline);
    pass.set_bind_group(0, clip_bg, &[clip_offset]);
    pass.set_bind_group(1, &scratch.backdrop_bg, &[]);
    pass.set_vertex_buffer(0, buf.slice(..));
    pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
    pass.draw(0..6, 0..1);
}

#[allow(clippy::too_many_arguments)]
fn run_blur_pass(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    clip_bg: &wgpu::BindGroup,
    src_bg: &wgpu::BindGroup,
    dst_view: &wgpu::TextureView,
    full_rect: [f32; 4],
    viewport: [f32; 2],
    dir: [f32; 2],
    texel: [f32; 2],
    step: f32,
) {
    let inst = LayerInstance {
        rect: full_rect,
        radii: [0.0; 4],
        params: [viewport[0], viewport[1], 1.0, step],
        extra: [dir[0], dir[1], texel[0], texel[1]],
    };
    let Some(buf) = upload_vertex_slice(device, queue, "ironside-blur-inst", &[inst]) else {
        return;
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("ironside-blur-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: dst_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, clip_bg, &[0]);
    pass.set_bind_group(1, src_bg, &[]);
    pass.set_vertex_buffer(0, buf.slice(..));
    pass.draw(0..6, 0..1);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_layer_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    label: &str,
    frag_entry: &str,
    target_format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
    sample_count: u32,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_layer"),
            buffers: &[LayerInstance::layout()],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(frag_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview: None,
        cache: None,
    })
}

pub(super) fn create_msaa_texture(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    sample_count: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}
