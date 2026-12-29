#![allow(dead_code)]
//! Windows DX12 / DXGI shared handle (`ID3D12Resource` / shared `NT HANDLE`) zero-copy external
//! texture validation and `wgpu::hal::api::Dx12` import seam (ADR-0031).
//!
//! Validates Windows handle sentinels (`NULL`, `INVALID_HANDLE_VALUE`), DXGI pixel formats, and
//! D3D12 backend availability, falling back cleanly (`None`) when zero-copy import is unavailable
//! while preserving exact-once [`super::ExternalTextureReleaseGuard`] release semantics.

use ironside_core::types::Error;

/// Windows `INVALID_HANDLE_VALUE` (`(HANDLE)-1`) on 64-bit targets.
pub const INVALID_HANDLE_VALUE_64: u64 = u64::MAX;
/// Windows `INVALID_HANDLE_VALUE` (`(HANDLE)-1`) zero-extended from 32-bit targets.
pub const INVALID_HANDLE_VALUE_32: u64 = u32::MAX as u64;

/// Classification of a Windows DXGI / D3D12 shared surface handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DxgiSharedHandleKind {
    /// Modern `CreateSharedHandle` NT `HANDLE` opened via `ID3D12Device::OpenSharedHandle`.
    NtHandle,
    /// Legacy D3D11 global shared handle (`D3D11_RESOURCE_MISC_SHARED`).
    LegacyGlobalHandle,
    /// Direct in-process COM `ID3D12Resource*` pointer.
    D3d12ResourcePtr,
}

/// Supported DXGI pixel formats for zero-copy external textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DxgiFormat {
    /// `DXGI_FORMAT_B8G8R8A8_UNORM` / `_SRGB`.
    B8G8R8A8Unorm,
    /// `DXGI_FORMAT_R8G8B8A8_UNORM` / `_SRGB`.
    R8G8B8A8Unorm,
    /// `DXGI_FORMAT_NV12` (bi-planar 8-bit 4:2:0 YUV).
    Nv12,
    /// `DXGI_FORMAT_P010` (bi-planar 10-bit 4:2:0 HDR YUV).
    P010,
}

/// Validated metadata describing a Windows DXGI / D3D12 shared hardware surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DxgiSharedDescriptor {
    pub handle: u64,
    pub kind: DxgiSharedHandleKind,
    pub format: DxgiFormat,
    pub width: u32,
    pub height: u32,
}

/// Validates a raw Windows `HANDLE` or `ID3D12Resource*` encoded as `u64`.
///
/// Rejects `0` (`NULL`) and both 32-bit and 64-bit `INVALID_HANDLE_VALUE` sentinels.
pub fn validate_dxgi_handle(native_handle: u64) -> Option<u64> {
    if native_handle == 0
        || native_handle == INVALID_HANDLE_VALUE_64
        || native_handle == INVALID_HANDLE_VALUE_32
    {
        return None;
    }
    Some(native_handle)
}

/// Validates a [`DxgiSharedDescriptor`] before attempting D3D12 HAL import.
pub fn validate_dxgi_descriptor(desc: &DxgiSharedDescriptor) -> Result<(), Error> {
    if desc.width == 0 || desc.height == 0 {
        return Err(Error::RenderError(format!(
            "invalid DXGI shared surface dimensions: {}x{}",
            desc.width, desc.height
        )));
    }
    let handle = validate_dxgi_handle(desc.handle).ok_or_else(|| {
        Error::RenderError(format!(
            "invalid DXGI shared handle value: 0x{:x}",
            desc.handle
        ))
    })?;
    if desc.kind == DxgiSharedHandleKind::D3d12ResourcePtr {
        let align = std::mem::align_of::<usize>() as u64;
        if handle % align != 0 {
            return Err(Error::RenderError(format!(
                "unaligned ID3D12Resource pointer: 0x{handle:x}"
            )));
        }
    }
    if matches!(desc.format, DxgiFormat::Nv12 | DxgiFormat::P010)
        && (desc.width < 2 || desc.height < 2)
    {
        return Err(Error::RenderError(format!(
            "DXGI 4:2:0 YUV surface requires at least 2x2 dimensions, got {}x{}",
            desc.width, desc.height
        )));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn device_is_dx12(device: &wgpu::Device) -> bool {
    // SAFETY: Read-only HAL probe checking whether the active wgpu device uses the DX12 backend.
    unsafe { device.as_hal::<wgpu::hal::api::Dx12>().is_some() }
}

/// Attempts zero-copy Windows DX12/DXGI RGBA/BGRA import.
///
/// Probes for an active `wgpu::hal::api::Dx12` device and validates `native_handle`. Returns
/// `None` when the backend is non-DX12 (e.g. Vulkan/WARP fallback) or when the shared handle
/// cannot be opened directly, allowing callers to fall back to `FallbackRgba8` cleanly.
#[cfg(target_os = "windows")]
pub(crate) fn import_dxgi_rgba(
    device: &wgpu::Device,
    native_handle: u64,
    width: u32,
    height: u32,
    _use_srgb: bool,
) -> Option<wgpu::Texture> {
    if width == 0 || height == 0 {
        return None;
    }
    let _handle = validate_dxgi_handle(native_handle)?;
    if !device_is_dx12(device) {
        return None;
    }
    // Opening a raw NT HANDLE requires `ID3D12Device::OpenSharedHandle` and verifying the
    // resulting `D3D12_RESOURCE_DESC` matches `(width, height, format)` before calling
    // `wgpu::hal::dx12::Device::texture_from_raw`; fall back cleanly until COM interop is active.
    None
}

/// Attempts zero-copy Windows DX12/DXGI bi-planar YUV (`NV12` / `P010`) import.
#[cfg(target_os = "windows")]
pub(crate) fn import_dxgi_yuv(
    device: &wgpu::Device,
    native_handle: u64,
    desc: super::yuv::YuvFrameDescriptor,
) -> Option<(wgpu::Texture, wgpu::Texture)> {
    if desc.width < 2 || desc.height < 2 {
        return None;
    }
    let _handle = validate_dxgi_handle(native_handle)?;
    if !device_is_dx12(device) {
        return None;
    }
    None
}
