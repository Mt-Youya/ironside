//! Unified lifecycle controller for external native mobile shells (Android, iOS, HarmonyOS; ADR-0011).

mod input;
mod kernel;
mod mobile;
pub mod reload_state;
mod remote;
#[cfg(test)]
mod tests;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use ironside_core::component::Component;
use ironside_core::geometry::Size;
use ironside_core::types::Error;
use ironside_core::viewport::TargetPlatform;
use ironside_render_gpu::{GpuRenderer, HeadlessFrame, SurfaceTarget, SurfaceTargetUnsafe};
#[cfg(feature = "software-renderer")]
use ironside_render_software::SoftwareRenderer;

use crate::desktop_host::DesktopApp;

pub use kernel::RedrawCallback;
pub use mobile::{
    HapticCallback, HapticFeedbackKind, ImeRectDto, ImeSnapshot, ImeTextContextDto,
    OVERSCROLL_MAX_LOGICAL_PX, OVERSCROLL_RESISTANCE, OVERSCROLL_SETTLE_THRESHOLD_PX,
    OVERSCROLL_SPRING_DECAY_PER_SEC, OrientationCallback, SafeAreaInsets, ScreenOrientation,
    SoftKeyboardCallback,
};
pub use reload_state::{ActionReplayEntry, DevReloadState, ReplayOutcome};
pub use remote::{
    MultiViewportPreviewRunner, RemoteSessionFrame, RemoteViewportSpec, UploadedBitmapAsset,
};

use kernel::KernelAttachment;
use mobile::MobileInputState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLifecycleState {
    /// Before [`AppController::start`] or [`AppController::start_with_kernel`] mounts the root.
    Uninitialized,
    /// Root component mounted; awaiting a host rendering surface.
    StartedNoSurface,
    /// Rendering surface attached and ready to draw frames.
    Active,
    /// Backgrounded with the GPU surface released while retaining state and `KernelHandle`.
    Paused,
}

/// Platform-independent single-touch phase mapped into engine pointer events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// Active rendering backend selected by [`AppController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderBackendKind {
    None,
    HeadlessGpu,
    LiveSurfaceGpu,
    SoftwareCpu,
    RemoteScene,
}

enum RenderBackend {
    Headless(GpuRenderer),
    LiveSurface(GpuRenderer),
    #[cfg(feature = "software-renderer")]
    Software(SoftwareRenderer),
    RemoteScene,
}

/// Controlled lifecycle boundary for external mobile and HarmonyOS native hosts.
pub struct AppController {
    state: AppLifecycleState,
    app: Option<DesktopApp>,
    backend: Option<RenderBackend>,
    touch_active: bool,
    kernel: Option<KernelAttachment>,
    redraw_callback: Option<RedrawCallback>,
    is_paused: Arc<AtomicBool>,
    wake_pending: Arc<AtomicBool>,
    mobile: MobileInputState,
    target_platform: TargetPlatform,
    dark_mode: Option<bool>,
    screen_reader_active: bool,
    last_os_capability_result: Option<String>,
    os_capabilities_kernel: ironside_kernel::AgentKernel<
        ironside_kernel::OsCapabilitiesApp<ironside_core::os_capabilities::MemoryOsCapabilities>,
    >,
}

impl AppController {
    pub fn new() -> Self {
        let mut policy = ironside_core::agent::CapabilityPolicy::default_deny();
        for &cap in ironside_core::os_capabilities::ALL_OS_CAPABILITIES {
            let rule = if ironside_core::os_capabilities::is_high_sensitivity_capability(cap) {
                ironside_core::agent::CapabilityRule::allow(
                    ironside_core::agent::ActorSelector::Kind {
                        kind: ironside_core::agent::ActorKind::Human,
                    },
                )
                .with_action_pattern(cap)
            } else {
                ironside_core::agent::CapabilityRule::allow(
                    ironside_core::agent::ActorSelector::Any,
                )
                .with_action_pattern(cap)
            };
            policy.add_rule(rule);
            if ironside_core::os_capabilities::is_high_sensitivity_capability(cap) {
                policy.add_rule(
                    ironside_core::agent::CapabilityRule::require_approval(
                        ironside_core::agent::ActorSelector::Kind {
                            kind: ironside_core::agent::ActorKind::Agent,
                        },
                    )
                    .with_action_pattern(cap),
                );
            }
        }
        let os_kernel = ironside_kernel::AgentKernel::mount_with_config(
            ironside_kernel::OsCapabilitiesApp::new(
                ironside_core::os_capabilities::MemoryOsCapabilities::new(),
            ),
            ironside_kernel::KernelConfig {
                policy,
                ..ironside_kernel::KernelConfig::default()
            },
        )
        .expect("OsCapabilitiesApp mount must succeed");

        Self {
            state: AppLifecycleState::Uninitialized,
            app: None,
            backend: None,
            touch_active: false,
            kernel: None,
            redraw_callback: None,
            is_paused: Arc::new(AtomicBool::new(false)),
            wake_pending: Arc::new(AtomicBool::new(false)),
            mobile: MobileInputState::default(),
            target_platform: TargetPlatform::current(),
            dark_mode: None,
            screen_reader_active: false,
            last_os_capability_result: None,
            os_capabilities_kernel: os_kernel,
        }
    }

    pub fn state(&self) -> AppLifecycleState {
        self.state
    }

    /// Returns which rendering backend is currently attached (`HeadlessGpu`, `LiveSurfaceGpu`,
    /// `SoftwareCpu`, or `None`).
    pub fn backend_kind(&self) -> RenderBackendKind {
        match &self.backend {
            None => RenderBackendKind::None,
            Some(RenderBackend::Headless(_)) => RenderBackendKind::HeadlessGpu,
            Some(RenderBackend::LiveSurface(_)) => RenderBackendKind::LiveSurfaceGpu,
            #[cfg(feature = "software-renderer")]
            Some(RenderBackend::Software(_)) => RenderBackendKind::SoftwareCpu,
            Some(RenderBackend::RemoteScene) => RenderBackendKind::RemoteScene,
        }
    }

    pub fn app(&self) -> Option<&DesktopApp> {
        self.app.as_ref()
    }

    /// Mounts a standalone `Component` and transitions to [`AppLifecycleState::StartedNoSurface`].
    pub fn start<C: Component>(&mut self, root: C) {
        self.cleanup_kernel_attachment();
        let mut app = DesktopApp::new(root, Size::new(360.0, 640.0), 1.0);
        app.focus_next();
        self.app = Some(app);
        self.backend = None;
        self.touch_active = false;
        self.is_paused.store(false, Ordering::SeqCst);
        self.wake_pending.store(false, Ordering::SeqCst);
        self.state = AppLifecycleState::StartedNoSurface;
    }

    /// Attaches an offscreen pure-Rust CPU [`SoftwareRenderer`] directly (ADR-0029 §3).
    #[cfg(feature = "software-renderer")]
    pub fn attach_software_surface(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        let Some(app) = self.app.as_mut() else {
            return Err(Error::PlatformError(
                "AppController::attach_software_surface called before start()".into(),
            ));
        };
        app.handle_resize(physical_width, physical_height, scale_factor);
        self.backend = Some(RenderBackend::Software(SoftwareRenderer::new()));
        self.activate_and_sync();
        Ok(())
    }

    /// Attaches a headless GPU renderer and automatically falls back to CPU [`SoftwareRenderer`]
    /// when no GPU adapter is available (or when `force_gpu_failure` simulates GPU unavailability).
    #[cfg(feature = "software-renderer")]
    pub fn attach_headless_or_software_fallback(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
        force_gpu_failure: bool,
    ) -> Result<RenderBackendKind, Error> {
        if !force_gpu_failure
            && self
                .attach_headless_surface(physical_width, physical_height, scale_factor)
                .is_ok()
        {
            return Ok(RenderBackendKind::HeadlessGpu);
        }
        self.attach_software_surface(physical_width, physical_height, scale_factor)?;
        Ok(RenderBackendKind::SoftwareCpu)
    }

    /// Transitions an active controller to CPU [`SoftwareRenderer`] after an unrecoverable GPU
    /// `DeviceLost` event, preserving widget/kernel state and requesting an immediate redraw.
    #[cfg(feature = "software-renderer")]
    pub fn fallback_to_software_on_device_lost(&mut self) -> Result<(), Error> {
        if self.app.is_none() {
            return Err(Error::PlatformError(
                "AppController::fallback_to_software_on_device_lost called before start()".into(),
            ));
        }
        self.backend = Some(RenderBackend::Software(SoftwareRenderer::new()));
        if let Some(app) = self.app.as_mut() {
            app.request_redraw();
        }
        self.activate_and_sync();
        Ok(())
    }

    /// Attaches an offscreen headless GPU renderer and transitions to [`AppLifecycleState::Active`].
    /// Fails if called before [`Self::start`] or [`Self::start_with_kernel`].
    pub fn attach_headless_surface(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        let Some(app) = self.app.as_mut() else {
            return Err(Error::PlatformError(
                "AppController::attach_headless_surface called before start()".into(),
            ));
        };
        app.handle_resize(physical_width, physical_height, scale_factor);
        let gpu = GpuRenderer::new_headless()?;
        self.backend = Some(RenderBackend::Headless(gpu));
        self.activate_and_sync();
        Ok(())
    }

    /// Attaches a native surface (`CAMetalLayer`, `ANativeWindow`, or `OHNativeWindow`) and
    /// transitions to [`AppLifecycleState::Active`]. Fails if called before [`Self::start`] or
    /// [`Self::start_with_kernel`].
    pub fn attach_surface(
        &mut self,
        target: impl Into<SurfaceTarget<'static>>,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        let Some(app) = self.app.as_mut() else {
            return Err(Error::PlatformError(
                "AppController::attach_surface called before start()".into(),
            ));
        };
        app.handle_resize(physical_width, physical_height, scale_factor);
        let gpu = GpuRenderer::new_with_surface(target, app.logical_size(), app.scale_factor())?;
        self.backend = Some(RenderBackend::LiveSurface(gpu));
        self.activate_and_sync();
        Ok(())
    }

    /// Attaches a raw native surface (`CAMetalLayer`, `ANativeWindow`, or `OHNativeWindow`) via
    /// [`SurfaceTargetUnsafe`] and transitions to [`AppLifecycleState::Active`].
    ///
    /// # Safety
    /// The underlying native surface pointer inside `target` must remain valid until
    /// [`Self::detach_surface`] or [`Drop`].
    #[allow(unsafe_code)]
    pub unsafe fn attach_surface_unsafe(
        &mut self,
        target: SurfaceTargetUnsafe,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        let Some(app) = self.app.as_mut() else {
            return Err(Error::PlatformError(
                "AppController::attach_surface_unsafe called before start()".into(),
            ));
        };
        app.handle_resize(physical_width, physical_height, scale_factor);
        // SAFETY: Caller guarantees the native surface handle outlives the renderer until detach.
        let gpu = unsafe {
            GpuRenderer::new_with_surface_unsafe(target, app.logical_size(), app.scale_factor())
        }?;
        self.backend = Some(RenderBackend::LiveSurface(gpu));
        self.activate_and_sync();
        Ok(())
    }

    /// Reattaches a raw native surface after backgrounding, force-syncs the kernel snapshot, and
    /// schedules a full redraw.
    ///
    /// # Safety
    /// Same lifetime contract as [`Self::attach_surface_unsafe`].
    #[allow(unsafe_code)]
    pub unsafe fn resume_surface_unsafe(
        &mut self,
        target: SurfaceTargetUnsafe,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        unsafe { self.attach_surface_unsafe(target, physical_width, physical_height, scale_factor) }
    }

    pub fn resize(&mut self, physical_width: u32, physical_height: u32, scale_factor: f32) {
        let prev_orientation = self.orientation();
        let Some(app) = self.app.as_mut() else {
            return;
        };
        app.handle_resize(physical_width, physical_height, scale_factor);
        if let Some(RenderBackend::LiveSurface(gpu)) = self.backend.as_mut() {
            gpu.resize(app.logical_size(), app.scale_factor());
        }
        let next_orientation = self.orientation();
        if next_orientation != prev_orientation {
            self.notify_orientation_change(next_orientation);
        }
        let _ = self.apply_mobile_viewport_offset();
    }

    /// Syncs pending kernel updates and renders a frame when dirty; returns `Ok(None)` when
    /// inactive, idle, or presenting to a live surface, and `Ok(Some(_))` for headless renders.
    pub fn render_frame(&mut self) -> Result<Option<HeadlessFrame>, Error> {
        if self.state != AppLifecycleState::Active {
            return Ok(None);
        }
        let _ = self.sync_if_dirty();
        let (Some(app), Some(backend)) = (self.app.as_mut(), self.backend.as_mut()) else {
            return Ok(None);
        };
        if app.flush_external_updates() {
            app.request_redraw();
        }
        let Some(scene) = app.take_scene_if_needed() else {
            return Ok(None);
        };
        match backend {
            RenderBackend::Headless(gpu) => {
                let frame = gpu.render_to_rgba(&scene, app.logical_size(), app.scale_factor())?;
                Ok(Some(frame))
            }
            RenderBackend::LiveSurface(gpu) => {
                gpu.render_to_surface(&scene)?;
                Ok(None)
            }
            #[cfg(feature = "software-renderer")]
            RenderBackend::Software(sw) => {
                let (frame, _) =
                    sw.render_to_rgba_incremental(&scene, app.logical_size(), app.scale_factor())?;
                Ok(Some(HeadlessFrame {
                    width: frame.width,
                    height: frame.height,
                    pixels: frame.pixels,
                }))
            }
            RenderBackend::RemoteScene => Ok(None),
        }
    }

    /// Executes the deterministic 5-step background teardown:
    /// 1. Suppresses redraw wakeups (`is_paused = true`).
    /// 2. Clears runtime focus so focused inputs receive blur events.
    /// 3. Releases all active `EditLease` entries held by the attached human actor while keeping
    ///    `human_attached = true` so high-risk agent actions queue for foreground approval.
    /// 4. Drops the GPU `Surface` and touch state while keeping `KernelHandle` alive.
    /// 5. Transitions to [`AppLifecycleState::Paused`].
    pub fn detach_surface(&mut self) {
        if self.app.is_none() {
            return;
        }
        self.is_paused.store(true, Ordering::SeqCst);
        if let Some(app) = self.app.as_mut() {
            let _ = app.clear_focus();
        }
        if let Some(attachment) = self.kernel.as_ref() {
            let _ = attachment.sync.release_active_leases();
        }
        self.backend = None;
        self.touch_active = false;
        self.mobile.reset_interaction();
        let _ = self.apply_mobile_viewport_offset();
        self.state = AppLifecycleState::Paused;
    }

    /// Semantic alias for [`Self::detach_surface`] when the host enters the background.
    pub fn on_background(&mut self) {
        self.detach_surface();
    }

    /// Recreates the headless surface after backgrounding, force-syncs the kernel snapshot, and
    /// schedules a full redraw.
    pub fn resume_headless_surface(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        self.attach_headless_surface(physical_width, physical_height, scale_factor)
    }

    /// Reattaches a native surface after backgrounding, force-syncs the kernel snapshot, and
    /// schedules a full redraw.
    pub fn resume_surface(
        &mut self,
        target: impl Into<SurfaceTarget<'static>>,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> Result<(), Error> {
        self.attach_surface(target, physical_width, physical_height, scale_factor)
    }

    fn activate_and_sync(&mut self) {
        self.is_paused.store(false, Ordering::SeqCst);
        self.wake_pending.store(false, Ordering::SeqCst);
        self.state = AppLifecycleState::Active;
        if self.kernel.is_some() {
            let _ = self.sync_now();
            if let Some(app) = self.app.as_mut() {
                app.request_redraw();
            }
        }
    }

    fn cleanup_kernel_attachment(&mut self) {
        if let Some(app) = self.app.as_mut() {
            let _ = app.clear_focus();
        }
        if let Some(mut attachment) = self.kernel.take() {
            attachment.shutdown();
        }
    }
}

impl Drop for AppController {
    fn drop(&mut self) {
        self.is_paused.store(true, Ordering::SeqCst);
        // Drop `KernelSubscription` first so any in-flight worker callback returns before
        // releasing leases or running callback drop hooks (such as FFI `release_fn`).
        if let Some(attachment) = self.kernel.as_mut() {
            attachment.subscription = None;
        }
        if let Some(attachment) = self.kernel.as_ref() {
            let _ = attachment.sync.release_active_leases();
        }
        self.redraw_callback = None;
        self.mobile.haptic_callback = None;
        self.mobile.orientation_callback = None;
        self.mobile.soft_keyboard_callback = None;
        self.backend = None;
        self.kernel = None;
        self.app = None;
    }
}

impl Default for AppController {
    fn default() -> Self {
        Self::new()
    }
}
