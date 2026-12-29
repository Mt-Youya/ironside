#![allow(dead_code)]
//! Linux Vulkan `VK_EXT_external_memory_dma_buf` zero-copy external texture validation and
//! `wgpu::hal::api::Vulkan` import seam (ADR-0031).
//!
//! Validates DMA-BUF file descriptors, DRM FourCC formats, and plane strides, probes whether the
//! active Vulkan device enables `VK_EXT_external_memory_dma_buf` + `VK_KHR_external_memory_fd`,
//! and gracefully falls back (`None`) when direct import cannot proceed while preserving
//! exact-once [`super::ExternalTextureReleaseGuard`] cleanup semantics.

use std::ffi::CStr;

use ironside_core::types::Error;

/// DRM FourCC `'AR24'` (`DRM_FORMAT_ARGB8888`, little-endian BGRA8888 in memory).
pub const DRM_FORMAT_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");
/// DRM FourCC `'AB24'` (`DRM_FORMAT_ABGR8888`, little-endian RGBA8888 in memory).
pub const DRM_FORMAT_ABGR8888: u32 = u32::from_le_bytes(*b"AB24");
/// DRM FourCC `'XR24'` (`DRM_FORMAT_XRGB8888`, opaque BGRA8888).
pub const DRM_FORMAT_XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
/// DRM FourCC `'NV12'` (`DRM_FORMAT_NV12`, bi-planar 8-bit 4:2:0 YUV).
pub const DRM_FORMAT_NV12: u32 = u32::from_le_bytes(*b"NV12");
/// DRM FourCC `'P010'` (`DRM_FORMAT_P010`, bi-planar 10-bit 4:2:0 HDR YUV).
pub const DRM_FORMAT_P010: u32 = u32::from_le_bytes(*b"P010");

/// Required Vulkan device extension for DMA-BUF external memory import.
pub const VK_EXT_EXTERNAL_MEMORY_DMA_BUF_NAME: &CStr = c"VK_EXT_external_memory_dma_buf";
/// Required Vulkan device extension for POSIX file descriptor external memory import.
pub const VK_KHR_EXTERNAL_MEMORY_FD_NAME: &CStr = c"VK_KHR_external_memory_fd";

/// Per-plane metadata for a Linux `DMA-BUF` surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DmaBufPlaneDescriptor {
    pub fd: i32,
    pub offset: u32,
    pub stride: u32,
}

/// Validated metadata describing a single-plane or bi-planar Linux `DMA-BUF` buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DmaBufDescriptor {
    pub width: u32,
    pub height: u32,
    pub drm_fourcc: u32,
    pub modifier: u64,
    pub planes: Vec<DmaBufPlaneDescriptor>,
}

/// Validates a raw `u64` handle encoding a POSIX `DMA-BUF` file descriptor.
///
/// Rejects `0` (stdin / unbound handle) and values outside `1..=i32::MAX`.
pub fn validate_dmabuf_fd(native_handle: u64) -> Option<i32> {
    if native_handle == 0 || native_handle > i32::MAX as u64 {
        return None;
    }
    Some(native_handle as i32)
}

/// Validates a [`DmaBufDescriptor`] for RGBA/BGRA or bi-planar NV12/P010 zero-copy import.
pub fn validate_dmabuf_descriptor(desc: &DmaBufDescriptor) -> Result<(), Error> {
    if desc.width == 0 || desc.height == 0 {
        return Err(Error::RenderError(format!(
            "invalid DMA-BUF dimensions: {}x{}",
            desc.width, desc.height
        )));
    }
    let min_planes: usize = match desc.drm_fourcc {
        DRM_FORMAT_ARGB8888 | DRM_FORMAT_ABGR8888 | DRM_FORMAT_XRGB8888 => 1,
        DRM_FORMAT_NV12 | DRM_FORMAT_P010 => 2,
        other => {
            return Err(Error::RenderError(format!(
                "unsupported DMA-BUF DRM FourCC: 0x{other:08x}"
            )));
        }
    };
    if desc.planes.len() < min_planes {
        return Err(Error::RenderError(format!(
            "DMA-BUF format 0x{:08x} requires at least {min_planes} planes, got {}",
            desc.drm_fourcc,
            desc.planes.len()
        )));
    }

    for (idx, plane) in desc.planes.iter().take(min_planes).enumerate() {
        if plane.fd <= 0 {
            return Err(Error::RenderError(format!(
                "invalid DMA-BUF plane {idx} file descriptor: {}",
                plane.fd
            )));
        }
        let min_stride = min_plane_stride(desc.drm_fourcc, desc.width, idx)?;
        if plane.stride < min_stride {
            return Err(Error::RenderError(format!(
                "DMA-BUF plane {idx} stride {} smaller than minimum row bytes {min_stride}",
                plane.stride
            )));
        }
    }
    Ok(())
}

fn min_plane_stride(drm_fourcc: u32, width: u32, plane_idx: usize) -> Result<u32, Error> {
    let bytes = match (drm_fourcc, plane_idx) {
        (DRM_FORMAT_ARGB8888 | DRM_FORMAT_ABGR8888 | DRM_FORMAT_XRGB8888, 0) => {
            width.checked_mul(4)
        }
        (DRM_FORMAT_NV12, 0) => Some(width),
        (DRM_FORMAT_NV12, 1) => width.div_ceil(2).checked_mul(2),
        (DRM_FORMAT_P010, 0) => width.checked_mul(2),
        (DRM_FORMAT_P010, 1) => width.div_ceil(2).checked_mul(4),
        _ => None,
    };
    bytes.ok_or_else(|| Error::RenderError("DMA-BUF plane stride overflow".into()))
}

/// Returns `true` when the Vulkan device enables both `VK_EXT_external_memory_dma_buf` and
/// `VK_KHR_external_memory_fd`.
pub fn has_dmabuf_vulkan_extensions(enabled_extensions: &[&CStr]) -> bool {
    let has_dmabuf = enabled_extensions.contains(&VK_EXT_EXTERNAL_MEMORY_DMA_BUF_NAME);
    let has_fd = enabled_extensions.contains(&VK_KHR_EXTERNAL_MEMORY_FD_NAME);
    has_dmabuf && has_fd
}

#[cfg(all(
    target_os = "linux",
    not(any(target_os = "android", target_env = "ohos"))
))]
#[allow(unsafe_code)]
fn device_supports_dmabuf_import(device: &wgpu::Device) -> bool {
    // SAFETY: Read-only HAL probe for enabled Vulkan device extensions; guard dropped before return.
    unsafe {
        device
            .as_hal::<wgpu::hal::api::Vulkan>()
            .is_some_and(|hal_dev| {
                has_dmabuf_vulkan_extensions(hal_dev.enabled_device_extensions())
            })
    }
}

/// Attempts zero-copy Linux Vulkan `DMA-BUF` RGBA/BGRA import.
///
/// Validates the DMA-BUF fd, dimensions, and Vulkan external-memory extensions; returns `None`
/// when the active adapter/backend lacks `VK_EXT_external_memory_dma_buf` or complete plane
/// modifier metadata so the caller degrades cleanly to `FallbackRgba8` while still releasing
/// the handle's exact-once guard.
#[cfg(all(
    target_os = "linux",
    not(any(target_os = "android", target_env = "ohos"))
))]
pub(crate) fn import_dmabuf_rgba(
    device: &wgpu::Device,
    native_handle: u64,
    width: u32,
    height: u32,
    _use_srgb: bool,
) -> Option<wgpu::Texture> {
    if width == 0 || height == 0 {
        return None;
    }
    let _fd = validate_dmabuf_fd(native_handle)?;
    if !device_supports_dmabuf_import(device) {
        return None;
    }
    // Raw `u64` fd handles do not carry DRM format modifiers or per-plane strides required to
    // construct `VkImageDrmFormatModifierExplicitCreateInfoEXT`; safely signal fallback until
    // full modifier-bearing descriptors are wired from the Linux media host.
    None
}

/// Attempts zero-copy Linux Vulkan `DMA-BUF` bi-planar YUV (`NV12` / `P010`) import.
#[cfg(all(
    target_os = "linux",
    not(any(target_os = "android", target_env = "ohos"))
))]
pub(crate) fn import_dmabuf_yuv(
    device: &wgpu::Device,
    native_handle: u64,
    desc: super::yuv::YuvFrameDescriptor,
) -> Option<(wgpu::Texture, wgpu::Texture)> {
    if desc.width == 0 || desc.height == 0 {
        return None;
    }
    let _fd = validate_dmabuf_fd(native_handle)?;
    if !device_supports_dmabuf_import(device) {
        return None;
    }
    None
}
