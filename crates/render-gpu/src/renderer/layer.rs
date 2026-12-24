//! Offscreen layer compositing, backdrop blur scratch pool, and MSAA attachment state.

use bytemuck::{Pod, Zeroable};

use super::blur::{BlurScratch, build_layer_pipeline, create_msaa_texture, encode_backdrop_passes};
use super::pipeline::{ScissorRect, upload_vertex_slice};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(super) struct LayerInstance {
    pub(super) rect: [f32; 4],
    pub(super) radii: [f32; 4],
    pub(super) params: [f32; 4],
    pub(super) extra: [f32; 4],
}

impl LayerInstance {
    pub(super) fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LayerInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &ATTRS,
        }
    }
}

pub(super) struct OffscreenTex {
    pub(super) texture: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) bind_group: wgpu::BindGroup,
}

struct MsaaTarget {
    width: u32,
    height: u32,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

pub(super) struct LayerSlot {
    width: u32,
    height: u32,
    pub(super) resolved: OffscreenTex,
    _msaa_texture: Option<wgpu::Texture>,
    pub(super) msaa_view: Option<wgpu::TextureView>,
}

pub(super) struct LayerPipelineState {
    target_format: wgpu::TextureFormat,
    sample_count: u32,
    sampler: wgpu::Sampler,
    layer_bgl: wgpu::BindGroupLayout,
    backdrop_bgl: wgpu::BindGroupLayout,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    backdrop_pipeline: wgpu::RenderPipeline,
    blur_scratch: Option<BlurScratch>,
    layer_pool: Vec<LayerSlot>,
    main_msaa: Option<MsaaTarget>,
}

impl LayerPipelineState {
    pub(super) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        clip_bgl: &wgpu::BindGroupLayout,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ironside-layer-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };

        let layer_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ironside-layer-bgl"),
            entries: &[tex_entry(0), sampler_entry],
        });
        let backdrop_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ironside-backdrop-bgl"),
            entries: &[tex_entry(0), sampler_entry, tex_entry(2)],
        });

        let layer_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ironside-layer-pl"),
            bind_group_layouts: &[clip_bgl, &layer_bgl],
            push_constant_ranges: &[],
        });
        let backdrop_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ironside-backdrop-pl"),
            bind_group_layouts: &[clip_bgl, &backdrop_bgl],
            push_constant_ranges: &[],
        });

        let blur_pipeline = build_layer_pipeline(
            device,
            shader,
            &layer_pl,
            "ironside-blur-pipeline",
            "fs_blur",
            target_format,
            wgpu::BlendState::REPLACE,
            1,
        );
        let composite_pipeline = build_layer_pipeline(
            device,
            shader,
            &layer_pl,
            "ironside-composite-pipeline",
            "fs_composite",
            target_format,
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            sample_count,
        );
        let backdrop_pipeline = build_layer_pipeline(
            device,
            shader,
            &backdrop_pl,
            "ironside-backdrop-pipeline",
            "fs_backdrop",
            target_format,
            wgpu::BlendState::REPLACE,
            sample_count,
        );

        Self {
            target_format,
            sample_count,
            sampler,
            layer_bgl,
            backdrop_bgl,
            blur_pipeline,
            composite_pipeline,
            backdrop_pipeline,
            blur_scratch: None,
            layer_pool: Vec::new(),
            main_msaa: None,
        }
    }

    pub(super) fn ensure_main_msaa(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if self.sample_count <= 1 {
            return;
        }
        let needs_new = self
            .main_msaa
            .as_ref()
            .is_none_or(|m| m.width != width || m.height != height);
        if needs_new {
            let (tex, view) = create_msaa_texture(
                device,
                "ironside-main-msaa",
                width,
                height,
                self.target_format,
                self.sample_count,
            );
            self.main_msaa = Some(MsaaTarget {
                width,
                height,
                _texture: tex,
                view,
            });
        }
    }

    pub(super) fn main_msaa_view(&self) -> Option<&wgpu::TextureView> {
        self.main_msaa.as_ref().map(|m| &m.view)
    }

    pub(super) fn ensure_layer_slot(
        &mut self,
        device: &wgpu::Device,
        idx: usize,
        width: u32,
        height: u32,
    ) {
        while self.layer_pool.len() <= idx {
            self.layer_pool
                .push(self.create_layer_slot(device, width, height));
        }
        if self.layer_pool[idx].width != width || self.layer_pool[idx].height != height {
            self.layer_pool[idx] = self.create_layer_slot(device, width, height);
        }
    }

    pub(super) fn layer_slot(&self, idx: usize) -> &LayerSlot {
        &self.layer_pool[idx]
    }

    fn create_layer_slot(&self, device: &wgpu::Device, width: u32, height: u32) -> LayerSlot {
        let resolved = self.create_offscreen_tex(device, "ironside-layer-tex", width, height);
        let (msaa_tex, msaa_view) = if self.sample_count > 1 {
            let (t, v) = create_msaa_texture(
                device,
                "ironside-layer-msaa",
                width,
                height,
                self.target_format,
                self.sample_count,
            );
            (Some(t), Some(v))
        } else {
            (None, None)
        };
        LayerSlot {
            width,
            height,
            resolved,
            _msaa_texture: msaa_tex,
            msaa_view,
        }
    }

    fn create_offscreen_tex(
        &self,
        device: &wgpu::Device,
        label: &str,
        width: u32,
        height: u32,
    ) -> OffscreenTex {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ironside-layer-bg"),
            layout: &self.layer_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        OffscreenTex {
            texture,
            view,
            bind_group,
        }
    }

    fn ensure_blur_scratch(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let needs_new = self
            .blur_scratch
            .as_ref()
            .is_none_or(|s| s.width != width || s.height != height);
        if needs_new {
            let src = self.create_offscreen_tex(device, "ironside-blur-src", width, height);
            let tmp = self.create_offscreen_tex(device, "ironside-blur-tmp", width, height);
            let out = self.create_offscreen_tex(device, "ironside-blur-out", width, height);
            let backdrop_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ironside-backdrop-bg"),
                layout: &self.backdrop_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&out.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&src.view),
                    },
                ],
            });
            self.blur_scratch = Some(BlurScratch {
                width,
                height,
                src,
                tmp,
                out,
                backdrop_bg,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode_backdrop_blur_to_main(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        src_texture: &wgpu::Texture,
        main_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        blur_px: f32,
        instance: LayerInstance,
        scissor: ScissorRect,
        clip_bg: &wgpu::BindGroup,
        clip_offset: u32,
    ) {
        self.ensure_blur_scratch(device, width, height);
        let (dst_view, dst_resolve) = match &self.main_msaa {
            Some(msaa) => (&msaa.view, Some(main_view)),
            None => (main_view, None),
        };
        let scratch = self.blur_scratch.as_ref().expect("blur scratch allocated");
        encode_backdrop_passes(
            device,
            queue,
            encoder,
            &self.blur_pipeline,
            &self.backdrop_pipeline,
            scratch,
            src_texture,
            dst_view,
            dst_resolve,
            width,
            height,
            blur_px,
            instance,
            scissor,
            clip_bg,
            clip_offset,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode_backdrop_blur_to_slot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        slot_idx: usize,
        width: u32,
        height: u32,
        blur_px: f32,
        instance: LayerInstance,
        scissor: ScissorRect,
        clip_bg: &wgpu::BindGroup,
        clip_offset: u32,
    ) {
        self.ensure_blur_scratch(device, width, height);
        let slot = &self.layer_pool[slot_idx];
        let (dst_view, dst_resolve) = match &slot.msaa_view {
            Some(msaa) => (msaa, Some(&slot.resolved.view)),
            None => (&slot.resolved.view, None),
        };
        let scratch = self.blur_scratch.as_ref().expect("blur scratch allocated");
        encode_backdrop_passes(
            device,
            queue,
            encoder,
            &self.blur_pipeline,
            &self.backdrop_pipeline,
            scratch,
            &slot.resolved.texture,
            dst_view,
            dst_resolve,
            width,
            height,
            blur_px,
            instance,
            scissor,
            clip_bg,
            clip_offset,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode_layer_composite(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        pool_idx: usize,
        dst_view: &wgpu::TextureView,
        dst_resolve: Option<&wgpu::TextureView>,
        load_op: wgpu::LoadOp<wgpu::Color>,
        instance: LayerInstance,
        scissor: ScissorRect,
        clip_bg: &wgpu::BindGroup,
        clip_offset: u32,
    ) {
        let Some(buf) = upload_vertex_slice(device, queue, "ironside-composite-inst", &[instance])
        else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ironside-layer-composite-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst_view,
                depth_slice: None,
                resolve_target: dst_resolve,
                ops: wgpu::Operations {
                    load: load_op,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.composite_pipeline);
        pass.set_bind_group(0, clip_bg, &[clip_offset]);
        pass.set_bind_group(1, &self.layer_pool[pool_idx].resolved.bind_group, &[]);
        pass.set_vertex_buffer(0, buf.slice(..));
        pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
        pass.draw(0..6, 0..1);
    }
}
