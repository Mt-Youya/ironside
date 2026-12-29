#![allow(dead_code)]
//! Android `AHardwareBuffer` (`VK_ANDROID_external_memory_android_hardware_buffer`) zero-copy
//! external texture validation and `wgpu::hal::api::Vulkan` import seam (ADR-0031).
//!
//! Validates `AHardwareBuffer*` pointer alignment, buffer dimensions, pixel format, GPU sampled
//! usage bits, and Vulkan extension availability, gracefully returning `None` for fallback while
//! preserving exact-once [`super::ExternalTextureReleaseGuard`] release semantics.

use std::ffi::CStr;

use ironside_core::types::Error;

/// `AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE` (`1 << 8`) required for shader sampling.
pub const AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE: u64 = 1 << 8;

/// Required Vulkan device extension for Android `AHardwareBuffer` external memory import.
pub const VK_ANDROID_EXTERNAL_MEMORY_AHB_NAME: &CStr =
    c"VK_ANDROID_external_memory_android_hardware_buffer";

/// Supported Android `AHardwareBuffer_Format` values for zero-copy GPU import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AhbFormat {
    /// `AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM`.
    Rgba8888,
    /// `AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM`.
    Rgbx8888,
    /// `AHARDWAREBUFFER_FORMAT_Y8Cb8Cr8_420` (NV12 / 4:2:0 flexible YUV).
    Y8Cb8Cr8_420,
    /// `AHARDWAREBUFFER_FORMAT_YCbCr_P010` (10-bit HDR 4:2:0 YUV).
    YcbcrP010,
}

/// Validated metadata describing an Android `AHardwareBuffer` surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AhbDescriptor {
    pub ptr: u64,
    pub width: u32,
    pub height: u32,
    pub stride_pixels: u32,
    pub format: AhbFormat,
    pub usage: u64,
}

/// Validates a raw `AHardwareBuffer*` pointer encoded as `u64` (non-null and pointer-aligned).
pub fn validate_ahb_pointer(native_handle: u64) -> Option<u64> {
    let align = std::mem::align_of::<usize>() as u64;
    if native_handle == 0 || native_handle % align != 0 {
        return None;
    }
    Some(native_handle)
}

/// Validates an [`AhbDescriptor`] prior to Vulkan `AHardwareBuffer` import.
pub fn validate_ahb_descriptor(desc: &AhbDescriptor) -> Result<(), Error> {
    if desc.width == 0 || desc.height == 0 {
        return Err(Error::RenderError(format!(
            "invalid AHardwareBuffer dimensions: {}x{}",
            desc.width, desc.height
        )));
    }
    validate_ahb_pointer(desc.ptr).ok_or_else(|| {
        Error::RenderError(format!(
            "invalid or unaligned AHardwareBuffer pointer: 0x{:x}",
            desc.ptr
        ))
    })?;
    if desc.stride_pixels < desc.width {
        return Err(Error::RenderError(format!(
            "AHardwareBuffer stride ({}) smaller than width ({})",
            desc.stride_pixels, desc.width
        )));
    }
    if (desc.usage & AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE) == 0 {
        return Err(Error::RenderError(
            "AHardwareBuffer missing AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE flag".into(),
        ));
    }
    Ok(())
}

/// Returns `true` when the Vulkan device enables `VK_ANDROID_external_memory_android_hardware_buffer`.
pub fn has_ahb_vulkan_extension(enabled_extensions: &[&CStr]) -> bool {
    enabled_extensions.contains(&VK_ANDROID_EXTERNAL_MEMORY_AHB_NAME)
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
fn device_supports_ahb_import(device: &wgpu::Device) -> bool {
    // SAFETY: Read-only HAL probe checking enabled Vulkan device extensions.
    unsafe {
        device
            .as_hal::<wgpu::hal::api::Vulkan>()
            .is_some_and(|hal_dev| has_ahb_vulkan_extension(hal_dev.enabled_device_extensions()))
    }
}

/// Attempts zero-copy Android Vulkan `AHardwareBuffer` RGBA import.
#[cfg(target_os = "android")]
pub(crate) fn import_ahb_rgba(
    device: &wgpu::Device,
    native_handle: u64,
    width: u32,
    height: u32,
    _use_srgb: bool,
) -> Option<wgpu::Texture> {
    if width == 0 || height == 0 {
        return None;
    }
    let _ptr = validate_ahb_pointer(native_handle)?;
    if !device_supports_ahb_import(device) {
        return None;
    }
    // Importing an `AHardwareBuffer*` requires querying `vkGetAndroidHardwareBufferPropertiesANDROID`
    // and binding `VkImportAndroidHardwareBufferInfoANDROID`; fall back cleanly when not wired.
    None
}

/// Attempts zero-copy Android Vulkan `AHardwareBuffer` bi-planar YUV (`NV12` / `P010`) import.
#[cfg(target_os = "android")]
pub(crate) fn import_ahb_yuv(
    device: &wgpu::Device,
    native_handle: u64,
    desc: super::yuv::YuvFrameDescriptor,
) -> Option<(wgpu::Texture, wgpu::Texture)> {
    if desc.width == 0 || desc.height == 0 {
        return None;
    }
    let _ptr = validate_ahb_pointer(native_handle)?;
    if !device_supports_ahb_import(device) {
        return None;
    }
    None
}
