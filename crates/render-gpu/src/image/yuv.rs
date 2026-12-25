//! Dual-plane hardware `NV12` (8-bit 4:2:0) and `P010` (10-bit HDR 4:2:0) YUV fragment shader
//! pipeline supporting BT.709 / BT.2020 color matrices and Limited / Full ranges (ADR-0031).
//!
//! Uses `R8Unorm` + `Rg8Unorm` for `NV12` and `Rg8Unorm` + `Rgba8Unorm` (zero-repack little-endian
//! 10-bit MSB unpack in WGSL) for `P010`, guaranteeing 100% adapter compatibility across Metal,
//! DX12, Vulkan, GLES, Mesa lavapipe, and WebGPU without requiring optional 16-bit normalized
//! texture features.

use bytemuck::{Pod, Zeroable};
use ironside_core::scene::ImageId;
use ironside_core::types::Error;

use super::external::{ExternalTexturePlatform, ExternalTextureReleaseGuard};
use super::{DEFAULT_MAX_TEXTURE_BYTES, DEFAULT_MAX_TEXTURES, TextureCache};

pub(crate) const YUV_WGSL_SOURCE: &str = include_str!("yuv.wgsl");

/// Semi-planar 4:2:0 YUV pixel format supported by the GPU media pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum YuvFormat {
    /// 8-bit 4:2:0 semi-planar (`Y` plane in `R8`, interleaved `UV` plane in `RG8`).
    Nv12,
    /// 10-bit 4:2:0 semi-planar with MSB-aligned little-endian 16-bit samples (`P010`).
    P010,
}

/// YCbCr color matrix standard for converting video frames to linear sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum YuvColorSpace {
    /// ITU-R BT.709 (HD / SDR standard).
    Bt709,
    /// ITU-R BT.2020 NCL (UHD / HDR10 standard).
    Bt2020,
}

/// Quantization range of YCbCr luma and chroma channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum YuvColorRange {
    /// Studio / video range (`[16..235]` / `[16..240]` in 8-bit; `[64..940]` / `[64..960]` in 10-bit).
    Limited,
    /// Full `[0..255]` (8-bit) or `[0..1023]` (10-bit) range.
    Full,
}

/// Metadata describing an uploaded dual-plane YUV video frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct YuvFrameDescriptor {
    pub width: u32,
    pub height: u32,
    pub format: YuvFormat,
    pub color_space: YuvColorSpace,
    pub color_range: YuvColorRange,
    pub platform: ExternalTexturePlatform,
}

impl YuvFrameDescriptor {
    /// Creates an `NV12` descriptor with [`ExternalTexturePlatform::HeadlessSimulated`].
    pub const fn nv12(
        width: u32,
        height: u32,
        color_space: YuvColorSpace,
        color_range: YuvColorRange,
    ) -> Self {
        Self {
            width,
            height,
            format: YuvFormat::Nv12,
            color_space,
            color_range,
            platform: ExternalTexturePlatform::HeadlessSimulated,
        }
    }

    /// Creates a `P010` descriptor with [`ExternalTexturePlatform::HeadlessSimulated`].
    pub const fn p010(
        width: u32,
        height: u32,
        color_space: YuvColorSpace,
        color_range: YuvColorRange,
    ) -> Self {
        Self {
            width,
            height,
            format: YuvFormat::P010,
            color_space,
            color_range,
            platform: ExternalTexturePlatform::HeadlessSimulated,
        }
    }

    /// Overrides the originating hardware platform metadata.
    pub const fn with_platform(mut self, platform: ExternalTexturePlatform) -> Self {
        self.platform = platform;
        self
    }

    /// Encodes `(format, color_space, color_range, 0.0)` for [`YuvInstance::yuv_mode`].
    pub(crate) const fn shader_mode(self) -> [f32; 4] {
        let fmt = match self.format {
            YuvFormat::Nv12 => 0.0,
            YuvFormat::P010 => 1.0,
        };
        let cs = match self.color_space {
            YuvColorSpace::Bt709 => 0.0,
            YuvColorSpace::Bt2020 => 1.0,
        };
        let range = match self.color_range {
            YuvColorRange::Limited => 0.0,
            YuvColorRange::Full => 1.0,
        };
        [fmt, cs, range, 0.0]
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct YuvInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) uv: [f32; 4],
    pub(crate) params: [f32; 4],
    pub(crate) yuv_mode: [f32; 4],
}

impl YuvInstance {
    pub(crate) fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<YuvInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &ATTRS,
        }
    }
}

pub(crate) fn validate_yuv_planes(
    desc: YuvFrameDescriptor,
    y_plane: &[u8],
    uv_plane: &[u8],
) -> Result<(u32, u32, usize), Error> {
    if desc.width == 0 || desc.height == 0 {
        return Err(Error::RenderError(format!(
            "invalid YUV dimensions: {}x{}",
            desc.width, desc.height
        )));
    }
    let chroma_w = desc.width.div_ceil(2);
    let chroma_h = desc.height.div_ceil(2);
    let (y_bpp, uv_bpp) = match desc.format {
        YuvFormat::Nv12 => (1usize, 2usize),
        YuvFormat::P010 => (2usize, 4usize),
    };
    let expected_y = (desc.width as usize)
        .checked_mul(desc.height as usize)
        .and_then(|n| n.checked_mul(y_bpp));
    let expected_uv = (chroma_w as usize)
        .checked_mul(chroma_h as usize)
        .and_then(|n| n.checked_mul(uv_bpp));
    if expected_y != Some(y_plane.len()) {
        return Err(Error::RenderError(format!(
            "invalid {:?} Y plane length for {}x{}: expected {:?}, got {}",
            desc.format,
            desc.width,
            desc.height,
            expected_y,
            y_plane.len()
        )));
    }
    if expected_uv != Some(uv_plane.len()) {
        return Err(Error::RenderError(format!(
            "invalid {:?} UV plane length for {}x{} (chroma {}x{}): expected {:?}, got {}",
            desc.format,
            desc.width,
            desc.height,
            chroma_w,
            chroma_h,
            expected_uv,
            uv_plane.len()
        )));
    }
    Ok((chroma_w, chroma_h, y_plane.len() + uv_plane.len()))
}

struct GpuYuvEntry {
    descriptor: YuvFrameDescriptor,
    y_texture: wgpu::Texture,
    uv_texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    release_guard: ExternalTextureReleaseGuard,
}

pub(crate) struct YuvPipelineState {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    cache: TextureCache<GpuYuvEntry>,
}

impl YuvPipelineState {
    pub(crate) fn new(
        device: &wgpu::Device,
        clip_bgl: &wgpu::BindGroupLayout,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
        pipeline_cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ironside-yuv-shader"),
            source: wgpu::ShaderSource::Wgsl(YUV_WGSL_SOURCE.into()),
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ironside-yuv-sampler"),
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

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ironside-yuv-bgl"),
            entries: &[
                tex_entry(0),
                tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ironside-yuv-pl"),
            bind_group_layouts: &[clip_bgl, &bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ironside-yuv-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_yuv"),
                buffers: &[YuvInstance::layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_yuv"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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
            cache: pipeline_cache,
        });

        Self {
            pipeline,
            bind_group_layout,
            sampler,
            cache: TextureCache::new(DEFAULT_MAX_TEXTURES, DEFAULT_MAX_TEXTURE_BYTES),
        }
    }

    pub(crate) fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }

    pub(crate) fn set_cache_limits(&mut self, max_entries: usize, max_bytes: usize) {
        self.cache.set_limits(max_entries, max_bytes);
    }

    pub(crate) fn cached_count(&self) -> usize {
        self.cache.len()
    }

    pub(crate) fn cached_bytes(&self) -> usize {
        self.cache.total_bytes()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upload_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: ImageId,
        desc: YuvFrameDescriptor,
        y_plane: &[u8],
        uv_plane: &[u8],
        release_guard: ExternalTextureReleaseGuard,
    ) -> Result<Vec<ImageId>, Error> {
        let (chroma_w, chroma_h, total_bytes) = match validate_yuv_planes(desc, y_plane, uv_plane) {
            Ok(ok) => ok,
            Err(err) => {
                drop(release_guard);
                return Err(err);
            }
        };

        let (y_fmt, uv_fmt, y_bpp, uv_bpp) = match desc.format {
            YuvFormat::Nv12 => (
                wgpu::TextureFormat::R8Unorm,
                wgpu::TextureFormat::Rg8Unorm,
                1u32,
                2u32,
            ),
            YuvFormat::P010 => (
                wgpu::TextureFormat::Rg8Unorm,
                wgpu::TextureFormat::Rgba8Unorm,
                2u32,
                4u32,
            ),
        };

        if let Some(existing) = self.cache.get_mut_and_touch(id)
            && existing.descriptor.width == desc.width
            && existing.descriptor.height == desc.height
            && existing.descriptor.format == desc.format
        {
            write_plane(
                queue,
                &existing.y_texture,
                desc.width,
                desc.height,
                y_bpp,
                y_plane,
            );
            write_plane(
                queue,
                &existing.uv_texture,
                chroma_w,
                chroma_h,
                uv_bpp,
                uv_plane,
            );
            existing.descriptor = desc;
            // Dropping the replaced guard releases the previous frame exact-once once GPU finishes.
            existing.release_guard = release_guard;
            return Ok(Vec::new());
        }

        let y_texture =
            create_plane_texture(device, "ironside-yuv-y", desc.width, desc.height, y_fmt);
        let uv_texture =
            create_plane_texture(device, "ironside-yuv-uv", chroma_w, chroma_h, uv_fmt);
        write_plane(queue, &y_texture, desc.width, desc.height, y_bpp, y_plane);
        write_plane(queue, &uv_texture, chroma_w, chroma_h, uv_bpp, uv_plane);

        let y_view = y_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let uv_view = uv_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ironside-yuv-bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&y_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&uv_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });

        let evicted = self.cache.insert(
            id,
            GpuYuvEntry {
                descriptor: desc,
                y_texture,
                uv_texture,
                bind_group,
                release_guard,
            },
            total_bytes,
        );
        Ok(evicted)
    }

    pub(crate) fn touch_descriptor(&mut self, id: ImageId) -> Option<YuvFrameDescriptor> {
        self.cache.touch(id).map(|entry| entry.descriptor)
    }

    pub(crate) fn bind_group(&self, id: ImageId) -> Option<&wgpu::BindGroup> {
        self.cache.get(id).map(|entry| &entry.bind_group)
    }

    pub(crate) fn share_release_guard(&self, id: ImageId) -> Option<ExternalTextureReleaseGuard> {
        self.cache
            .get(id)
            .map(|entry| entry.release_guard.share_for_gpu_submission())
    }

    pub(crate) fn remove(&mut self, id: ImageId) -> bool {
        self.cache.remove(id).is_some()
    }

    pub(crate) fn clear(&mut self) {
        self.cache.retain(|_| false);
    }
}

fn create_plane_texture(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn write_plane(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    data: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * bytes_per_pixel),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
