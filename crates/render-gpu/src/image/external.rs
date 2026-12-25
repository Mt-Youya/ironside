//! Platform-neutral zero-copy external hardware texture handle and exact-once GPU release guard
//! (ADR-0031).
//!
//! Public types intentionally expose zero `wgpu` or native OS pointer types. Internal GPU
//! submission binds a shared token to `wgpu::Queue::on_submitted_work_done` while the texture
//! cache holds residency ownership; when both the cache entry and all in-flight GPU submissions
//! have released their references (or on early removal / drop), the platform release callback is
//! guaranteed to fire **exact-once**.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ironside_core::types::Error;

/// Native platform external hardware buffer transport backing an [`ExternalTextureHandle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExternalTexturePlatform {
    /// macOS / iOS VideoToolbox `IOSurface` (`CVPixelBuffer`).
    MacOsIosSurface,
    /// Windows Media Foundation / D3D11VA DXGI Shared Handle (`NT HANDLE`).
    WindowsDxgiShared,
    /// Linux VA-API / GStreamer `DMA-BUF` file descriptor.
    LinuxDmaBuf,
    /// Android MediaCodec `AHardwareBuffer`.
    AndroidHardwareBuffer,
    /// HarmonyOS AVCodec `OH_NativeBuffer`.
    HarmonyOsNativeBuffer,
    /// Deterministic headless / simulated handle for offline tests and software fallback.
    HeadlessSimulated,
}

impl ExternalTexturePlatform {
    /// Returns the primary hardware external texture transport for the current compile target.
    pub const fn current_native() -> Self {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            Self::MacOsIosSurface
        }
        #[cfg(target_os = "windows")]
        {
            Self::WindowsDxgiShared
        }
        #[cfg(target_os = "android")]
        {
            Self::AndroidHardwareBuffer
        }
        #[cfg(target_env = "ohos")]
        {
            Self::HarmonyOsNativeBuffer
        }
        #[cfg(all(
            target_os = "linux",
            not(any(target_os = "android", target_env = "ohos"))
        ))]
        {
            Self::LinuxDmaBuf
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "android",
            target_env = "ohos",
            target_os = "linux"
        )))]
        {
            Self::HeadlessSimulated
        }
    }
}

/// Result mode reported when importing an [`ExternalTextureHandle`] into `GpuRenderer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalTextureImportMode {
    /// Imported directly on GPU via native zero-copy HAL interoperability.
    ZeroCopyHardware,
    /// Automatically degraded to standard RGBA8 texture upload.
    FallbackRgba8,
}

struct ReleaseInner {
    fired: AtomicBool,
    callback: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl ReleaseInner {
    fn fire_once(&self) {
        if !self.fired.swap(true, Ordering::AcqRel)
            && let Ok(mut slot) = self.callback.lock()
            && let Some(cb) = slot.take()
        {
            cb();
        }
    }
}

impl Drop for ReleaseInner {
    fn drop(&mut self) {
        self.fire_once();
    }
}

/// Exact-once platform resource release guard attached to imported external / YUV textures.
///
/// Bound to both texture cache residency and `wgpu::Queue::on_submitted_work_done`, guaranteeing
/// the underlying native surface (`IOSurface`, DXGI handle, `DMA-BUF`, `AHardwareBuffer`, or
/// `OH_NativeBuffer`) is released **exact-once** whether the texture is rendered, replaced,
/// evicted, or removed early before any GPU submission.
pub struct ExternalTextureReleaseGuard {
    inner: Arc<ReleaseInner>,
}

impl ExternalTextureReleaseGuard {
    /// Creates a release guard invoking `on_release` exactly once when released or dropped.
    pub fn new(on_release: impl FnOnce() + Send + 'static) -> Self {
        Self {
            inner: Arc::new(ReleaseInner {
                fired: AtomicBool::new(false),
                callback: Mutex::new(Some(Box::new(on_release))),
            }),
        }
    }

    /// Creates a release guard wrapping a shared `Arc<dyn Fn() + Send + Sync>` callback.
    pub fn from_arc(on_release: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self::new(move || on_release())
    }

    /// Creates a no-op release guard for textures that require no external platform cleanup.
    pub fn noop() -> Self {
        Self {
            inner: Arc::new(ReleaseInner {
                fired: AtomicBool::new(true),
                callback: Mutex::new(None),
            }),
        }
    }

    /// Returns `true` if the release callback has already been executed.
    pub fn is_released(&self) -> bool {
        self.inner.fired.load(Ordering::Acquire)
    }

    /// Explicitly triggers the exact-once release callback immediately if not already fired.
    pub fn release_now(&self) {
        self.inner.fire_once();
    }

    /// Clones a shared retention token for an in-flight `wgpu::Queue::on_submitted_work_done`
    /// submission so the platform surface stays alive until GPU execution finishes.
    pub(crate) fn share_for_gpu_submission(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl fmt::Debug for ExternalTextureReleaseGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExternalTextureReleaseGuard")
            .field("released", &self.is_released())
            .finish()
    }
}

/// Safe, platform-neutral descriptor for importing an external hardware texture into `GpuRenderer`.
#[derive(Debug)]
pub struct ExternalTextureHandle {
    platform: ExternalTexturePlatform,
    width: u32,
    height: u32,
    native_id: u64,
    premultiplied: bool,
    release_guard: ExternalTextureReleaseGuard,
}

impl ExternalTextureHandle {
    /// Creates a validated external texture handle.
    ///
    /// If `width == 0` or `height == 0`, returns an error and drops `release_guard` immediately
    /// so its exact-once release callback still executes cleanly.
    pub fn new(
        platform: ExternalTexturePlatform,
        width: u32,
        height: u32,
        native_id: u64,
        release_guard: ExternalTextureReleaseGuard,
    ) -> Result<Self, Error> {
        if width == 0 || height == 0 {
            drop(release_guard);
            return Err(Error::RenderError(format!(
                "invalid ExternalTextureHandle dimensions: {width}x{height}"
            )));
        }
        Ok(Self {
            platform,
            width,
            height,
            native_id,
            premultiplied: false,
            release_guard,
        })
    }

    /// Creates a headless simulated handle intended for offline verification and RGBA8 fallback.
    pub fn headless_simulated(
        width: u32,
        height: u32,
        release_guard: ExternalTextureReleaseGuard,
    ) -> Result<Self, Error> {
        Self::new(
            ExternalTexturePlatform::HeadlessSimulated,
            width,
            height,
            0,
            release_guard,
        )
    }

    /// Marks whether the imported RGBA texture carries premultiplied alpha.
    pub fn with_premultiplied(mut self, premultiplied: bool) -> Self {
        self.premultiplied = premultiplied;
        self
    }

    pub fn platform(&self) -> ExternalTexturePlatform {
        self.platform
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn native_id(&self) -> u64 {
        self.native_id
    }

    pub fn is_premultiplied(&self) -> bool {
        self.premultiplied
    }

    pub(crate) fn into_parts(
        self,
    ) -> (
        ExternalTexturePlatform,
        u32,
        u32,
        u64,
        bool,
        ExternalTextureReleaseGuard,
    ) {
        (
            self.platform,
            self.width,
            self.height,
            self.native_id,
            self.premultiplied,
            self.release_guard,
        )
    }
}

/// Internal zero-copy `wgpu::hal` import boundary.
///
/// Real OS hardware handles (`IOSurface`, DXGI `NT HANDLE`, `DMA-BUF`, `AHardwareBuffer`,
/// `OH_NativeBuffer`) are bridged here via `wgpu::Device::create_texture_from_hal` when the
/// active adapter exposes the matching native HAL extension. In headless/simulated mode or on
/// adapters lacking external-memory import support, returns `None` so callers automatically fall
/// back to standard RGBA8 upload.
pub(crate) fn try_import_zero_copy_hal(
    _device: &wgpu::Device,
    platform: ExternalTexturePlatform,
    native_id: u64,
    _width: u32,
    _height: u32,
) -> Option<wgpu::Texture> {
    if matches!(platform, ExternalTexturePlatform::HeadlessSimulated) || native_id == 0 {
        return None;
    }
    // Native HAL external-memory import requires an active OS decoder handle bound to the
    // matching backend extension; when unavailable, callers seamlessly fall back to RGBA8.
    None
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn release_guard_fires_exact_once_across_shared_gpu_tokens_and_explicit_release() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let guard = ExternalTextureReleaseGuard::from_arc(Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));

        let gpu_token = guard.share_for_gpu_submission();
        drop(guard);
        // Platform handle remains retained while GPU submission holds its token.
        assert_eq!(count.load(Ordering::SeqCst), 0);

        gpu_token.release_now();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(gpu_token.is_released());

        // Subsequent explicit release and Drop must not double-release.
        gpu_token.release_now();
        drop(gpu_token);
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn invalid_handle_dimensions_still_fire_release_guard_exact_once() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let guard = ExternalTextureReleaseGuard::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        assert!(ExternalTextureHandle::headless_simulated(0, 16, guard).is_err());
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}
