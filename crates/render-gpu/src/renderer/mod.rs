mod batch;
mod blur;
mod clip;
pub(crate) mod color;
mod effects;
mod encode;
mod layer;
mod pass;
mod pipeline;
mod readback;

use ironside_core::geometry::Size;
use ironside_core::render::Renderer;
use ironside_core::scene::{ImageId, RenderScene};
use ironside_core::semantic::{MediaCapabilityMatrix, MediaRenderMode};
use ironside_core::types::Error;

use crate::image::{ImagePipelineState, VECTOR_CACHE_ID_BIT};
use crate::surface::{SurfaceLifecycle, SurfaceState};
use crate::text::TextPipelineState;
#[cfg(feature = "vector")]
use crate::vector::VectorRasterizer;
use clip::ClipUniformPool;
use color::{negotiate_sample_count, select_surface_format};
use layer::LayerPipelineState;
use pipeline::{create_rect_pipeline, create_shader_module, request_adapter, request_device};

struct ActiveSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    supports_copy_src: bool,
}

/// `wgpu`-based renderer supporting both headless offscreen RGBA readback and windowed surface presentation.
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    target_format: wgpu::TextureFormat,
    sample_count: u32,
    clip_pool: ClipUniformPool,
    rect_pipeline: wgpu::RenderPipeline,
    text_state: TextPipelineState,
    image_state: ImagePipelineState,
    layer_state: LayerPipelineState,
    #[cfg(feature = "vector")]
    vector_rasterizer: VectorRasterizer,
    surface: Option<ActiveSurface>,
    lifecycle: SurfaceLifecycle,
    last_scene: Option<RenderScene>,
}

impl GpuRenderer {
    /// Creates a headless renderer synchronously (`sample_count = 1`) on native targets.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_headless() -> Result<Self, Error> {
        Self::new_headless_msaa(1)
    }

    /// Creates a headless renderer synchronously with explicit MSAA `sample_count` (`1` or `4`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_headless_msaa(sample_count: u32) -> Result<Self, Error> {
        pollster::block_on(Self::new_headless_msaa_async(sample_count))
    }

    /// Asynchronously creates a headless renderer (`sample_count = 1`).
    pub async fn new_headless_async() -> Result<Self, Error> {
        Self::new_headless_msaa_async(1).await
    }

    /// Asynchronously creates a headless renderer with explicit MSAA `sample_count` (`1` or `4`).
    pub async fn new_headless_msaa_async(sample_count: u32) -> Result<Self, Error> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = request_adapter(&instance, None).await?;
        let target_format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let format_flags = adapter.get_texture_format_features(target_format).flags;
        let negotiated = negotiate_sample_count(sample_count, format_flags)?;
        let (device, queue) = request_device(&adapter).await?;

        Ok(Self::build_renderer(
            device,
            queue,
            target_format,
            negotiated,
            None,
            SurfaceLifecycle::new(Size::new(1.0, 1.0), 1.0),
        ))
    }

    /// Creates a windowed renderer synchronously (`sample_count = 1`) on native targets.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_with_surface(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        logical_size: Size<f32>,
        scale_factor: f32,
    ) -> Result<Self, Error> {
        Self::new_with_surface_msaa(target, logical_size, scale_factor, 1)
    }

    /// Creates a windowed renderer synchronously with configurable MSAA `sample_count` (`1` or `4`,
    /// negotiated against adapter surface format capabilities).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_with_surface_msaa(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        logical_size: Size<f32>,
        scale_factor: f32,
        sample_count: u32,
    ) -> Result<Self, Error> {
        pollster::block_on(Self::new_with_surface_msaa_async(
            target,
            logical_size,
            scale_factor,
            sample_count,
        ))
    }

    /// Creates a windowed renderer synchronously from a platform-provided unsafe raw surface
    /// target (`sample_count = 1`).
    ///
    /// # Safety
    /// The underlying native surface handle inside `target` must outlive the returned `GpuRenderer`.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(unsafe_code)]
    pub unsafe fn new_with_surface_unsafe(
        target: wgpu::SurfaceTargetUnsafe,
        logical_size: Size<f32>,
        scale_factor: f32,
    ) -> Result<Self, Error> {
        // SAFETY: Forwarded from caller's lifetime guarantee.
        unsafe { Self::new_with_surface_unsafe_msaa(target, logical_size, scale_factor, 1) }
    }

    /// Creates a windowed renderer synchronously from an unsafe raw surface target with
    /// configurable MSAA `sample_count` (`1` or `4`, negotiated against adapter capabilities).
    ///
    /// # Safety
    /// The underlying native surface handle inside `target` must outlive the returned `GpuRenderer`.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(unsafe_code)]
    pub unsafe fn new_with_surface_unsafe_msaa(
        target: wgpu::SurfaceTargetUnsafe,
        logical_size: Size<f32>,
        scale_factor: f32,
        sample_count: u32,
    ) -> Result<Self, Error> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        // SAFETY: Caller guarantees the native surface handle outlives the created surface.
        let surface = unsafe { instance.create_surface_unsafe(target) }.map_err(|err| {
            Error::RenderError(format!("failed to create unsafe wgpu surface: {err}"))
        })?;
        pollster::block_on(Self::finish_surface_init(
            instance,
            surface,
            logical_size,
            scale_factor,
            sample_count,
        ))
    }

    /// Asynchronously creates a windowed renderer bound to a platform-provided
    /// [`wgpu::SurfaceTarget`] (`sample_count = 1`).
    pub async fn new_with_surface_async(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        logical_size: Size<f32>,
        scale_factor: f32,
    ) -> Result<Self, Error> {
        Self::new_with_surface_msaa_async(target, logical_size, scale_factor, 1).await
    }

    /// Asynchronously creates a windowed renderer bound to a platform-provided
    /// [`wgpu::SurfaceTarget`] with configurable MSAA `sample_count` (`1` or `4`).
    pub async fn new_with_surface_msaa_async(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        logical_size: Size<f32>,
        scale_factor: f32,
        sample_count: u32,
    ) -> Result<Self, Error> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(target)
            .map_err(|err| Error::RenderError(format!("failed to create wgpu surface: {err}")))?;
        Self::finish_surface_init(instance, surface, logical_size, scale_factor, sample_count).await
    }

    async fn finish_surface_init(
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        logical_size: Size<f32>,
        scale_factor: f32,
        requested_sample_count: u32,
    ) -> Result<Self, Error> {
        let adapter = request_adapter(&instance, Some(&surface)).await?;
        let caps = surface.get_capabilities(&adapter);
        let target_format = select_surface_format(&caps.formats)
            .ok_or_else(|| Error::RenderError("surface supports no texture formats".into()))?;
        let format_flags = adapter.get_texture_format_features(target_format).flags;
        let sample_count = negotiate_sample_count(requested_sample_count, format_flags)?;
        let (device, queue) = request_device(&adapter).await?;

        let supports_copy_src = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        let usage = if supports_copy_src {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        };

        let mut lifecycle = SurfaceLifecycle::new(logical_size, scale_factor);
        let (phys_w, phys_h) = lifecycle.physical_size().unwrap_or((1, 1));
        let config = wgpu::SurfaceConfiguration {
            usage,
            format: target_format,
            width: phys_w,
            height: phys_h,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        if lifecycle.state() == SurfaceState::Ready {
            surface.configure(&device, &config);
            lifecycle.finish_reconfigure();
        }

        Ok(Self::build_renderer(
            device,
            queue,
            target_format,
            sample_count,
            Some(ActiveSurface {
                surface,
                config,
                supports_copy_src,
            }),
            lifecycle,
        ))
    }

    fn build_renderer(
        device: wgpu::Device,
        queue: wgpu::Queue,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
        surface: Option<ActiveSurface>,
        lifecycle: SurfaceLifecycle,
    ) -> Self {
        let clip_pool = ClipUniformPool::new(&device);
        let clip_bgl = clip_pool.bind_group_layout();
        let shader = create_shader_module(&device);
        let rect_pipeline =
            create_rect_pipeline(&device, &shader, clip_bgl, target_format, sample_count);
        let text_state =
            TextPipelineState::new(&device, &shader, clip_bgl, target_format, sample_count);
        let image_state =
            ImagePipelineState::new(&device, &shader, clip_bgl, target_format, sample_count);
        let layer_state =
            LayerPipelineState::new(&device, &shader, clip_bgl, target_format, sample_count);
        Self {
            device,
            queue,
            target_format,
            sample_count,
            clip_pool,
            rect_pipeline,
            text_state,
            image_state,
            layer_state,
            #[cfg(feature = "vector")]
            vector_rasterizer: VectorRasterizer::new(),
            surface,
            lifecycle,
            last_scene: None,
        }
    }

    pub fn surface_lifecycle(&self) -> &SurfaceLifecycle {
        &self.lifecycle
    }

    pub fn sample_count(&self) -> u32 {
        self.sample_count
    }

    /// Reconfigures the surface for a new logical size or scale factor and marks a full redraw.
    pub fn resize(&mut self, logical_size: Size<f32>, scale_factor: f32) {
        self.lifecycle.begin_resize(logical_size, scale_factor);
        self.reconfigure_surface_if_active();
    }

    /// Suspends surface submission while minimized or backgrounded.
    pub fn pause(&mut self) {
        self.lifecycle.pause();
    }

    /// Resumes rendering after minimization or backgrounding, reconfiguring the surface for a full redraw.
    pub fn resume(&mut self, logical_size: Size<f32>, scale_factor: f32) {
        self.lifecycle.begin_resume(logical_size, scale_factor);
        self.reconfigure_surface_if_active();
    }

    /// Recovers from a lost or outdated surface by reconfiguring it and marking a full redraw.
    pub fn handle_surface_lost(&mut self) {
        self.lifecycle.mark_lost();
        self.reconfigure_surface_if_active();
    }

    /// Presents `scene` to the active surface; returns `Ok(false)` without error when paused or timed out.
    pub fn render_to_surface(&mut self, scene: &RenderScene) -> Result<bool, Error> {
        if self.lifecycle.state() == SurfaceState::Paused {
            return Ok(false);
        }
        if self.lifecycle.state() != SurfaceState::Ready {
            self.reconfigure_surface_if_active();
        }
        if self.lifecycle.state() != SurfaceState::Ready {
            return Ok(false);
        }

        let (output, supports_copy_src) = {
            let Some(active) = self.surface.as_ref() else {
                return Err(Error::RenderError(
                    "render_to_surface called on headless GpuRenderer".into(),
                ));
            };
            let copy_src = active.supports_copy_src;
            let frame = match active.surface.get_current_texture() {
                Ok(frame) => frame,
                Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                    self.handle_surface_lost();
                    let active = self.surface.as_ref().expect("surface exists");
                    active.surface.get_current_texture().map_err(|err| {
                        Error::RenderError(format!("surface recovery failed: {err}"))
                    })?
                }
                Err(wgpu::SurfaceError::Timeout) => return Ok(false),
                Err(err) => {
                    return Err(Error::RenderError(format!("surface acquire failed: {err}")));
                }
            };
            (frame, copy_src)
        };

        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let (width, height) = self.lifecycle.physical_size().unwrap_or((1, 1));
        let scale = self.lifecycle.scale_factor();

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ironside-surface-encoder"),
            });
        let main_tex = supports_copy_src.then_some(&output.texture);
        self.encode_scene(&mut encoder, &view, main_tex, scene, width, height, scale);
        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        self.lifecycle.mark_rendered();
        Ok(true)
    }

    fn reconfigure_surface_if_active(&mut self) {
        let Some((w, h)) = self.lifecycle.physical_size() else {
            self.lifecycle.pause();
            return;
        };
        if let Some(active) = self.surface.as_mut() {
            active.config.width = w;
            active.config.height = h;
            active.surface.configure(&self.device, &active.config);
        }
        self.lifecycle.finish_reconfigure();
    }

    /// Registers additional in-memory TTF/OTF font bytes with the text rasterizer.
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) {
        self.text_state.load_font_bytes(bytes);
    }

    /// Uploads or updates an external Straight RGBA8 texture (video frame or bitmap).
    ///
    /// IDs with the reserved high bit (`1u64 << 63`) are rejected to keep the internal vector cache isolated.
    pub fn upload_rgba_texture(
        &mut self,
        id: ImageId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), Error> {
        if (id.0 & VECTOR_CACHE_ID_BIT) != 0 {
            return Err(Error::RenderError(format!(
                "ImageId({}) uses reserved high-bit vector cache namespace",
                id.0
            )));
        }
        let _ = self.image_state.upload_rgba(
            &self.device,
            &self.queue,
            id,
            width,
            height,
            rgba,
            false,
        )?;
        Ok(())
    }

    /// Removes a cached external RGBA8 texture by `ImageId`.
    pub fn remove_rgba_texture(&mut self, id: ImageId) -> bool {
        if (id.0 & VECTOR_CACHE_ID_BIT) != 0 {
            return false;
        }
        self.image_state.remove(id)
    }

    /// Clears all external RGBA8 textures while retaining internal vector raster cache entries.
    pub fn clear_rgba_textures(&mut self) {
        self.image_state.clear_external();
    }

    /// Configures bounded LRU entry count and byte budget for the GPU texture cache.
    pub fn set_texture_cache_limits(&mut self, max_entries: usize, max_bytes: usize) {
        self.image_state.set_cache_limits(max_entries, max_bytes);
    }

    /// Returns `(entry_count, total_bytes)` currently resident in the GPU texture cache.
    pub fn texture_cache_stats(&self) -> (usize, usize) {
        (
            self.image_state.cached_texture_count(),
            self.image_state.cached_texture_bytes(),
        )
    }

    /// Returns the media & vector capability matrix for this renderer configuration.
    pub fn media_capabilities(&self, has_media_provider: bool) -> MediaCapabilityMatrix {
        if cfg!(feature = "vector") {
            if has_media_provider {
                MediaCapabilityMatrix::gpu_with_media_provider()
            } else {
                MediaCapabilityMatrix::gpu_without_media_provider()
            }
        } else {
            MediaCapabilityMatrix {
                video: if has_media_provider {
                    MediaRenderMode::GpuTexture
                } else {
                    MediaRenderMode::FallbackSummary
                },
                audio: MediaRenderMode::FallbackSummary,
                vector_graphic: MediaRenderMode::FallbackSummary,
                canvas: MediaRenderMode::FallbackSummary,
            }
        }
    }

    pub fn texture_format(&self) -> wgpu::TextureFormat {
        self.target_format
    }
}

impl Renderer for GpuRenderer {
    fn render(&mut self, scene: &RenderScene) {
        self.last_scene = Some(scene.clone());
    }

    fn name(&self) -> &'static str {
        "GpuRenderer"
    }

    fn supports(&self, feature: &str) -> bool {
        matches!(
            feature,
            "rectangle"
                | "corner_radius"
                | "border"
                | "clip"
                | "text"
                | "hidpi"
                | "headless"
                | "image"
                | "radial_gradient"
                | "inset_shadow"
                | "backdrop_blur"
                | "opacity_group"
                | "msaa"
        ) || (cfg!(feature = "vector") && matches!(feature, "path" | "vector_graphic"))
    }
}
