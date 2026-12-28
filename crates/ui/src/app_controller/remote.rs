//! Headless remote preview activation, runtime `TargetPlatform` layout context, and
//! multi-viewport session coordinator sharing one `KernelHandle` (ADR-0042 / Ticket 02).

use std::collections::HashMap;
use std::sync::Arc;

use ironside_core::agent::Actor;
use ironside_core::component::Component;
use ironside_core::native_control::NativeControlSnapshot;
use ironside_core::scene::{ImageId, RenderScene};
use ironside_core::types::Error;
use ironside_core::viewport::{TargetPlatform, with_target_platform};
use ironside_engine::bitmap::{BitmapSyncState, BitmapTextureRegistry, DecodedBitmap};
use ironside_engine::runtime::{Modifiers as KeyModifiers, ScrollDelta};
use ironside_kernel::KernelHandle;
use ironside_widget::semantic_surface::{SemanticRenderMetrics, ViewOverrideRegistry};

use super::{AppController, AppLifecycleState, RenderBackend, SafeAreaInsets, TouchPhase};

/// Platform-agnostic viewport and OS preference metrics for a remote preview session.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteViewportSpec {
    pub logical_width: f32,
    pub logical_height: f32,
    pub scale_factor: f32,
    /// `[top, right, bottom, left]` in logical pixels.
    pub safe_area: [f32; 4],
    pub target_platform: TargetPlatform,
    pub dark_mode: bool,
    pub font_scale: f32,
    pub reduce_motion: bool,
}

impl Default for RemoteViewportSpec {
    fn default() -> Self {
        Self {
            logical_width: 393.0,
            logical_height: 852.0,
            scale_factor: 3.0,
            safe_area: [59.0, 0.0, 34.0, 0.0],
            target_platform: TargetPlatform::Ios,
            dark_mode: false,
            font_scale: 1.0,
            reduce_motion: false,
        }
    }
}

/// Rendered scene snapshot produced for a single connected preview device.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteSessionFrame {
    pub session_id: u64,
    pub kernel_revision: u64,
    pub scene: RenderScene,
    pub native_controls: Vec<NativeControlSnapshot>,
}

/// Newly registered or updated bitmap payload queued for preview asset upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedBitmapAsset {
    pub id: ImageId,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl AppController {
    /// Sets the runtime [`TargetPlatform`] used while building and laying out this controller's UI.
    pub fn set_target_platform(&mut self, platform: TargetPlatform) {
        if self.target_platform != platform {
            self.target_platform = platform;
            if let Some(app) = self.app.as_mut() {
                app.request_redraw();
            }
        }
    }

    pub const fn target_platform(&self) -> TargetPlatform {
        self.target_platform
    }

    /// Activates headless remote-scene rendering without creating any local GPU or CPU surface.
    /// Fails if called before [`Self::start`] or [`Self::start_with_kernel`].
    pub fn attach_remote_preview(
        &mut self,
        logical_width: f32,
        logical_height: f32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        let Some(app) = self.app.as_mut() else {
            return Err(Error::PlatformError(
                "AppController::attach_remote_preview called before start()".into(),
            ));
        };
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let phys_w = ((logical_width.max(1.0)) * scale).round().max(1.0) as u32;
        let phys_h = ((logical_height.max(1.0)) * scale).round().max(1.0) as u32;
        app.handle_resize(phys_w, phys_h, scale);
        self.teardown_backend();
        self.backend = Some(RenderBackend::RemoteScene);
        self.sync_physics_viewport();
        self.activate_and_sync();
        Ok(())
    }

    /// Applies a full set of remote device viewport metrics and accessibility/theme preferences.
    pub fn apply_remote_viewport(&mut self, spec: &RemoteViewportSpec) {
        let scale = if spec.scale_factor.is_finite() && spec.scale_factor > 0.0 {
            spec.scale_factor
        } else {
            1.0
        };
        let phys_w = ((spec.logical_width.max(1.0)) * scale).round().max(1.0) as u32;
        let phys_h = ((spec.logical_height.max(1.0)) * scale).round().max(1.0) as u32;
        self.resize(phys_w, phys_h, scale);
        self.set_safe_area_insets(SafeAreaInsets {
            top: spec.safe_area[0],
            right: spec.safe_area[1],
            bottom: spec.safe_area[2],
            left: spec.safe_area[3],
        });
        self.dark_mode = Some(spec.dark_mode);
        let _ = self.set_system_color_scheme(spec.dark_mode);
        let _ = self.set_dynamic_type_scale(spec.font_scale);
        let _ = self.set_reduce_motion(spec.reduce_motion);
        self.set_target_platform(spec.target_platform);
        if let Some(app) = self.app.as_mut() {
            app.request_redraw();
        }
    }

    /// Produces the latest [`RenderScene`] for a headless remote-preview controller without
    /// presenting to a local GPU/CPU surface. Returns `None` when inactive or clean (unless `force`).
    pub fn render_remote_scene(&mut self, force: bool) -> Option<RenderScene> {
        if self.state != AppLifecycleState::Active {
            return None;
        }
        let target_platform = self.target_platform;
        let dark_mode = self.dark_mode;
        let font_scale = self.dynamic_type_scale();
        let reduce_motion = self.reduce_motion();

        with_target_platform(target_platform, || {
            if let Some(is_dark) = dark_mode {
                let _ = self.set_system_color_scheme(is_dark);
            }
            if let Some(app) = self.app.as_mut() {
                let mut prefs = app.runtime().accessibility_preferences();
                prefs.font_scale = font_scale;
                prefs.reduced_motion = reduce_motion;
                app.runtime_mut().set_accessibility_preferences(prefs);
                ironside_widget::set_accessibility_preferences(prefs);
            }
            let _ = self.sync_if_dirty();
            let app = self.app.as_mut()?;
            if app.flush_external_updates() || force {
                app.request_redraw();
            }
            app.take_scene_if_needed()
        })
    }

    #[cfg(feature = "preview-client")]
    pub(crate) fn render_scene_direct(
        &mut self,
        scene: &RenderScene,
        logical_size: ironside_core::geometry::Size<f32>,
        scale_factor: f32,
    ) -> Result<Option<ironside_render_gpu::HeadlessFrame>, Error> {
        let Some(backend) = self.backend.as_mut() else {
            return Ok(None);
        };
        match backend {
            RenderBackend::Headless(gpu) => {
                let frame = gpu.render_to_rgba(scene, logical_size, scale_factor)?;
                Ok(Some(frame))
            }
            RenderBackend::ThreadedHeadless {
                host,
                next_frame_id,
            } => {
                *next_frame_id = next_frame_id.wrapping_add(1).max(1);
                let snap = ironside_render_gpu::RenderFrameSnapshot::new(
                    Arc::new(scene.clone()),
                    logical_size,
                    scale_factor,
                    *next_frame_id,
                );
                let frame = host.render_readback_sync(snap)?;
                Ok(Some(frame))
            }
            RenderBackend::LiveSurface(gpu) => {
                gpu.render_to_surface(scene)?;
                Ok(None)
            }
            RenderBackend::ThreadedLiveSurface {
                host,
                next_frame_id,
            } => {
                *next_frame_id = next_frame_id.wrapping_add(1).max(1);
                let snap = ironside_render_gpu::RenderFrameSnapshot::new(
                    Arc::new(scene.clone()),
                    logical_size,
                    scale_factor,
                    *next_frame_id,
                );
                let _ = host.submit_frame(snap);
                Ok(None)
            }
            #[cfg(feature = "software-renderer")]
            RenderBackend::Software(sw) => {
                let (frame, _) =
                    sw.render_to_rgba_incremental(scene, logical_size, scale_factor)?;
                Ok(Some(ironside_render_gpu::HeadlessFrame {
                    width: frame.width,
                    height: frame.height,
                    pixels: frame.pixels,
                }))
            }
            RenderBackend::RemoteScene => Ok(None),
        }
    }

    #[cfg(feature = "preview-client")]
    pub(crate) fn upload_image_direct(
        &mut self,
        id: ImageId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), Error> {
        let Some(backend) = self.backend.as_mut() else {
            return Ok(());
        };
        match backend {
            RenderBackend::Headless(gpu) | RenderBackend::LiveSurface(gpu) => {
                gpu.upload_rgba_texture(id, width, height, rgba)
            }
            #[cfg(feature = "software-renderer")]
            RenderBackend::Software(sw) => sw.upload_rgba_texture(id, width, height, rgba),
            RenderBackend::ThreadedHeadless { .. }
            | RenderBackend::ThreadedLiveSurface { .. }
            | RenderBackend::RemoteScene => Ok(()),
        }
    }
}

enum RunnerSource {
    SharedKernel {
        kernel: KernelHandle,
        metrics: SemanticRenderMetrics,
    },
    ComponentFactory(Arc<dyn Fn() -> Box<dyn Component> + Send + Sync>),
}

struct BoxedComponent(Box<dyn Component>);

impl Component for BoxedComponent {
    fn build(
        &self,
        ctx: &mut ironside_core::component::BuildContext,
    ) -> ironside_core::component::WidgetNode {
        self.0.build(ctx)
    }
}

/// Multi-device headless coordinator driving one independent [`AppController`] per connected
/// preview device while sharing a single [`KernelHandle`] (ADR-0042).
pub struct MultiViewportPreviewRunner {
    source: RunnerSource,
    sessions: HashMap<u64, AppController>,
    bitmaps: BitmapTextureRegistry,
    bitmap_sync: BitmapSyncState,
}

impl MultiViewportPreviewRunner {
    /// Creates a multi-viewport runner backed by a single shared [`KernelHandle`].
    pub fn with_shared_kernel(kernel: KernelHandle, metrics: SemanticRenderMetrics) -> Self {
        Self {
            source: RunnerSource::SharedKernel { kernel, metrics },
            sessions: HashMap::new(),
            bitmaps: BitmapTextureRegistry::new(),
            bitmap_sync: BitmapSyncState::new(),
        }
    }

    /// Creates a multi-viewport runner that instantiates a fresh root component per device.
    pub fn with_component_factory<F, C>(factory: F) -> Self
    where
        F: Fn() -> C + Send + Sync + 'static,
        C: Component + 'static,
    {
        Self {
            source: RunnerSource::ComponentFactory(Arc::new(move || Box::new(factory()))),
            sessions: HashMap::new(),
            bitmaps: BitmapTextureRegistry::new(),
            bitmap_sync: BitmapSyncState::new(),
        }
    }

    /// Registers a decoded bitmap in the shared texture registry so it will be incrementally
    /// exported via [`Self::take_pending_bitmap_uploads`].
    pub fn register_bitmap(&mut self, bitmap: DecodedBitmap) -> ImageId {
        self.bitmaps.insert(bitmap)
    }

    /// Computes the incremental bitmap sync plan and returns newly registered/updated RGBA assets.
    pub fn take_pending_bitmap_uploads(&mut self) -> Vec<UploadedBitmapAsset> {
        let delta = self.bitmaps.sync_delta(&mut self.bitmap_sync, false);
        delta
            .uploads
            .into_iter()
            .map(|(id, bitmap)| UploadedBitmapAsset {
                id,
                width: bitmap.width(),
                height: bitmap.height(),
                rgba: bitmap.rgba().to_vec(),
            })
            .collect()
    }

    /// Attaches a new heterogeneous preview device session and produces its initial frame.
    pub fn attach_session(
        &mut self,
        session_id: u64,
        viewport: RemoteViewportSpec,
    ) -> Result<RemoteSessionFrame, Error> {
        let mut controller = AppController::new();
        match &self.source {
            RunnerSource::SharedKernel { kernel, metrics } => {
                controller.start_with_kernel(
                    kernel.clone(),
                    Actor::human(format!("preview-device-{session_id}")),
                    *metrics,
                    ViewOverrideRegistry::new(),
                );
            }
            RunnerSource::ComponentFactory(factory) => {
                controller.start(BoxedComponent(factory()));
            }
        }
        controller.attach_remote_preview(
            viewport.logical_width,
            viewport.logical_height,
            viewport.scale_factor,
        )?;
        controller.apply_remote_viewport(&viewport);
        let scene = controller.render_remote_scene(true).unwrap_or_default();
        let native_controls = controller.collect_native_controls();
        let rev = controller.revision().map(|r| r.value()).unwrap_or(0);
        self.sessions.insert(session_id, controller);
        Ok(RemoteSessionFrame {
            session_id,
            kernel_revision: rev,
            scene,
            native_controls,
        })
    }

    pub fn detach_session(&mut self, session_id: u64) -> bool {
        self.sessions.remove(&session_id).is_some()
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn controller(&self, session_id: u64) -> Option<&AppController> {
        self.sessions.get(&session_id)
    }

    pub fn controller_mut(&mut self, session_id: u64) -> Option<&mut AppController> {
        self.sessions.get_mut(&session_id)
    }

    pub fn update_viewport(&mut self, session_id: u64, viewport: &RemoteViewportSpec) -> bool {
        let Some(ctrl) = self.sessions.get_mut(&session_id) else {
            return false;
        };
        ctrl.apply_remote_viewport(viewport);
        true
    }

    pub fn dispatch_touch(&mut self, session_id: u64, phase: TouchPhase, x: f32, y: f32) -> bool {
        self.sessions.get_mut(&session_id).is_some_and(|c| {
            let scale = c.app().map_or(1.0, |a| a.scale_factor());
            c.on_touch(phase, x * scale, y * scale)
        })
    }

    pub fn dispatch_scroll(
        &mut self,
        session_id: u64,
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
    ) -> bool {
        self.sessions.get_mut(&session_id).is_some_and(|c| {
            let Some(app) = c.app.as_mut() else {
                return false;
            };
            let scale = f64::from(app.scale_factor());
            app.handle_physical_wheel(
                f64::from(x) * scale,
                f64::from(y) * scale,
                ScrollDelta::Pixels(delta_x, delta_y),
                KeyModifiers::default(),
            )
        })
    }

    pub fn dispatch_ime_preedit(
        &mut self,
        session_id: u64,
        text: &str,
        cursor: Option<usize>,
    ) -> bool {
        self.sessions
            .get_mut(&session_id)
            .is_some_and(|c| c.on_ime_preedit(text, cursor.map(|p| (p, p))))
    }

    pub fn dispatch_ime_commit(&mut self, session_id: u64, text: &str) -> bool {
        self.sessions
            .get_mut(&session_id)
            .is_some_and(|c| c.on_text_input(text))
    }

    pub fn set_keyboard_height(&mut self, session_id: u64, height: f32) -> bool {
        self.sessions.get_mut(&session_id).is_some_and(|c| {
            let _ = c.set_soft_keyboard_height(height);
            true
        })
    }

    pub fn dispatch_native_control_event_json(&mut self, session_id: u64, json: &str) -> bool {
        self.sessions
            .get_mut(&session_id)
            .is_some_and(|c| c.dispatch_native_control_event_json(json))
    }

    /// Synchronizes all attached device controllers against the shared kernel (if any) and returns
    /// fresh frames for every dirty session (or all sessions when `force_all` is true).
    pub fn render_dirty_sessions(&mut self, force_all: bool) -> Vec<RemoteSessionFrame> {
        let mut session_ids: Vec<u64> = self.sessions.keys().copied().collect();
        session_ids.sort_unstable();
        let mut frames = Vec::new();
        for session_id in session_ids {
            if let Some(ctrl) = self.sessions.get_mut(&session_id)
                && let Some(scene) = ctrl.render_remote_scene(force_all)
            {
                let native_controls = ctrl.collect_native_controls();
                let rev = ctrl.revision().map(|r| r.value()).unwrap_or(0);
                frames.push(RemoteSessionFrame {
                    session_id,
                    kernel_revision: rev,
                    scene,
                    native_controls,
                });
            }
        }
        frames
    }
}
