use ironside_core::scene::ImageId;

use super::yuv::validate_yuv_planes;
use super::{
    TextureCache, VECTOR_CACHE_ID_BIT, YuvColorRange, YuvColorSpace, YuvFrameDescriptor,
    validate_rgba8,
};

#[test]
fn validate_rgba8_rejects_zero_dimensions_and_mismatched_lengths() {
    assert_eq!(validate_rgba8(2, 2, &[0u8; 16]).unwrap(), 16);
    assert!(validate_rgba8(0, 2, &[]).is_err());
    assert!(validate_rgba8(2, 0, &[]).is_err());
    assert!(validate_rgba8(2, 2, &[0u8; 12]).is_err());
    assert!(validate_rgba8(2, 2, &[0u8; 20]).is_err());
}

#[test]
fn texture_cache_evicts_least_recently_used_by_entry_count_and_byte_budget() {
    let mut cache = TextureCache::new(2, 100);
    assert!(cache.insert(ImageId(1), "a", 40).is_empty());
    assert!(cache.insert(ImageId(2), "b", 40).is_empty());
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.total_bytes(), 80);

    assert_eq!(cache.touch(ImageId(1)), Some(&"a"));

    let evicted = cache.insert(ImageId(3), "c", 40);
    assert_eq!(evicted, vec![ImageId(2)]);
    assert!(cache.contains(ImageId(1)));
    assert!(!cache.contains(ImageId(2)));
    assert!(cache.contains(ImageId(3)));
    assert_eq!(cache.total_bytes(), 80);

    let evicted_bytes = cache.insert(ImageId(4), "d", 70);
    assert_eq!(evicted_bytes.len(), 2);
    assert_eq!(cache.len(), 1);
    assert!(cache.contains(ImageId(4)));
    assert_eq!(cache.total_bytes(), 70);
}

#[test]
fn texture_cache_retain_separates_external_and_vector_namespaces() {
    let mut cache = TextureCache::new(8, 1024);
    let ext = ImageId(7);
    let vec_id = ImageId(1 | VECTOR_CACHE_ID_BIT);
    cache.insert(ext, 1u8, 16);
    cache.insert(vec_id, 2u8, 32);

    cache.retain(|id| (id.0 & VECTOR_CACHE_ID_BIT) != 0);
    assert!(!cache.contains(ext));
    assert!(cache.contains(vec_id));
    assert_eq!(cache.total_bytes(), 32);
}

#[test]
fn validate_yuv_planes_checks_nv12_and_p010_dimensions_and_lengths() {
    let nv12 = YuvFrameDescriptor::nv12(16, 8, YuvColorSpace::Bt709, YuvColorRange::Limited);
    assert_eq!(
        validate_yuv_planes(nv12, &[0u8; 16 * 8], &[0u8; 8 * 4 * 2]).unwrap(),
        (8, 4, 192)
    );
    assert!(validate_yuv_planes(nv12, &[0u8; 10], &[0u8; 64]).is_err());
    assert!(validate_yuv_planes(nv12, &[0u8; 128], &[0u8; 10]).is_err());

    let p010 = YuvFrameDescriptor::p010(16, 8, YuvColorSpace::Bt2020, YuvColorRange::Limited);
    assert_eq!(
        validate_yuv_planes(p010, &[0u8; 16 * 8 * 2], &[0u8; 8 * 4 * 4]).unwrap(),
        (8, 4, 384)
    );

    let zero = YuvFrameDescriptor::nv12(0, 8, YuvColorSpace::Bt709, YuvColorRange::Full);
    assert!(validate_yuv_planes(zero, &[], &[]).is_err());

    assert_eq!(nv12.shader_mode(), [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(p010.shader_mode(), [1.0, 1.0, 0.0, 0.0]);
}

#[cfg(target_os = "macos")]
#[test]
fn metal_iosurface_validates_bounds_and_wraps_p010_unorm16_when_feature_enabled() {
    use super::metal_iosurface::{
        apple_iosurface::{FOURCC_BGRA8, FOURCC_P010_VIDEO, OwnedIoSurface},
        import_p010_iosurface_unorm16, import_rgba_or_bgra_iosurface,
    };

    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .expect("macOS Metal adapter");

    let supports_16bit = adapter
        .features()
        .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM);
    let required_features = if supports_16bit {
        wgpu::Features::TEXTURE_FORMAT_16BIT_NORM
    } else {
        wgpu::Features::empty()
    };
    let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("iosurface-unit-test"),
        required_features,
        required_limits:
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::default(),
        trace: wgpu::Trace::Off,
    }))
    .expect("macOS Metal device");

    let bgra = OwnedIoSurface::create_single_plane_4bpp(16, 16, FOURCC_BGRA8).expect("bgra");
    // Requesting larger dimensions than the backing IOSurface must safely return None.
    assert!(import_rgba_or_bgra_iosurface(&device, bgra.as_raw_handle(), 32, 16, true).is_none());
    let tex = import_rgba_or_bgra_iosurface(&device, bgra.as_raw_handle(), 16, 16, true)
        .expect("BGRA8 sRGB zero-copy wrap");
    assert_eq!(tex.format(), wgpu::TextureFormat::Bgra8UnormSrgb);

    if supports_16bit {
        let p010 =
            OwnedIoSurface::create_biplanar_420(32, 16, 2, 4, FOURCC_P010_VIDEO).expect("p010");
        let (y16, uv16) =
            import_p010_iosurface_unorm16(&device, p010.as_raw_handle(), 32, 16).expect("p010 16b");
        assert_eq!(y16.format(), wgpu::TextureFormat::R16Unorm);
        assert_eq!(uv16.format(), wgpu::TextureFormat::Rg16Unorm);
        assert_eq!(uv16.size().width, 16);
        assert_eq!(uv16.size().height, 8);
    }
}

#[test]
fn external_release_guard_fires_exact_once_across_shared_tokens_and_invalid_handles() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{ExternalTextureHandle, ExternalTextureReleaseGuard};

    let count = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&count);
    let guard = ExternalTextureReleaseGuard::from_arc(Arc::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    }));
    let gpu_token = guard.share_for_gpu_submission();
    drop(guard);
    assert_eq!(count.load(Ordering::SeqCst), 0);

    gpu_token.release_now();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(gpu_token.is_released());
    gpu_token.release_now();
    drop(gpu_token);
    assert_eq!(count.load(Ordering::SeqCst), 1);

    let err_count = Arc::new(AtomicUsize::new(0));
    let ec = Arc::clone(&err_count);
    let err_guard = ExternalTextureReleaseGuard::new(move || {
        ec.fetch_add(1, Ordering::SeqCst);
    });
    assert!(ExternalTextureHandle::headless_simulated(0, 16, err_guard).is_err());
    assert_eq!(err_count.load(Ordering::SeqCst), 1);
}

#[test]
fn linux_dmabuf_validates_fds_descriptors_and_vulkan_extensions() {
    use super::linux_dmabuf::{
        DRM_FORMAT_ARGB8888, DRM_FORMAT_NV12, DmaBufDescriptor, DmaBufPlaneDescriptor,
        VK_EXT_EXTERNAL_MEMORY_DMA_BUF_NAME, VK_KHR_EXTERNAL_MEMORY_FD_NAME,
        has_dmabuf_vulkan_extensions, validate_dmabuf_descriptor, validate_dmabuf_fd,
    };

    assert_eq!(validate_dmabuf_fd(0), None);
    assert_eq!(validate_dmabuf_fd(u64::MAX), None);
    assert_eq!(validate_dmabuf_fd(42), Some(42));

    let valid_rgba = DmaBufDescriptor {
        width: 16,
        height: 16,
        drm_fourcc: DRM_FORMAT_ARGB8888,
        modifier: 0,
        planes: vec![DmaBufPlaneDescriptor {
            fd: 9,
            offset: 0,
            stride: 64,
        }],
    };
    assert!(validate_dmabuf_descriptor(&valid_rgba).is_ok());

    let bad_stride = DmaBufDescriptor {
        planes: vec![DmaBufPlaneDescriptor {
            fd: 9,
            offset: 0,
            stride: 32,
        }],
        ..valid_rgba.clone()
    };
    assert!(validate_dmabuf_descriptor(&bad_stride).is_err());

    let nv12_missing_plane = DmaBufDescriptor {
        width: 16,
        height: 16,
        drm_fourcc: DRM_FORMAT_NV12,
        modifier: 0,
        planes: vec![DmaBufPlaneDescriptor {
            fd: 10,
            offset: 0,
            stride: 16,
        }],
    };
    assert!(validate_dmabuf_descriptor(&nv12_missing_plane).is_err());

    assert!(!has_dmabuf_vulkan_extensions(&[
        VK_EXT_EXTERNAL_MEMORY_DMA_BUF_NAME
    ]));
    assert!(has_dmabuf_vulkan_extensions(&[
        VK_EXT_EXTERNAL_MEMORY_DMA_BUF_NAME,
        VK_KHR_EXTERNAL_MEMORY_FD_NAME,
    ]));
}

#[test]
fn windows_dxgi_validates_handles_alignment_and_formats() {
    use super::windows_dxgi::{
        DxgiFormat, DxgiSharedDescriptor, DxgiSharedHandleKind, INVALID_HANDLE_VALUE_32,
        INVALID_HANDLE_VALUE_64, validate_dxgi_descriptor, validate_dxgi_handle,
    };

    assert_eq!(validate_dxgi_handle(0), None);
    assert_eq!(validate_dxgi_handle(INVALID_HANDLE_VALUE_64), None);
    assert_eq!(validate_dxgi_handle(INVALID_HANDLE_VALUE_32), None);
    assert_eq!(validate_dxgi_handle(0x1234), Some(0x1234));

    let valid = DxgiSharedDescriptor {
        handle: 0x1000,
        kind: DxgiSharedHandleKind::D3d12ResourcePtr,
        format: DxgiFormat::B8G8R8A8Unorm,
        width: 64,
        height: 64,
    };
    assert!(validate_dxgi_descriptor(&valid).is_ok());

    let unaligned = DxgiSharedDescriptor {
        handle: 0x1001,
        ..valid
    };
    assert!(validate_dxgi_descriptor(&unaligned).is_err());

    let tiny_nv12 = DxgiSharedDescriptor {
        format: DxgiFormat::Nv12,
        width: 1,
        height: 1,
        ..valid
    };
    assert!(validate_dxgi_descriptor(&tiny_nv12).is_err());
}

#[test]
fn android_ahb_validates_pointer_alignment_usage_and_vulkan_extension() {
    use super::android_ahb::{
        AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE, AhbDescriptor, AhbFormat,
        VK_ANDROID_EXTERNAL_MEMORY_AHB_NAME, has_ahb_vulkan_extension, validate_ahb_descriptor,
        validate_ahb_pointer,
    };

    assert_eq!(validate_ahb_pointer(0), None);
    assert_eq!(validate_ahb_pointer(3), None);
    assert_eq!(validate_ahb_pointer(0x2000), Some(0x2000));

    let valid = AhbDescriptor {
        ptr: 0x2000,
        width: 32,
        height: 32,
        stride_pixels: 32,
        format: AhbFormat::Rgba8888,
        usage: AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE,
    };
    assert!(validate_ahb_descriptor(&valid).is_ok());

    let missing_usage = AhbDescriptor { usage: 0, ..valid };
    assert!(validate_ahb_descriptor(&missing_usage).is_err());

    let small_stride = AhbDescriptor {
        stride_pixels: 16,
        ..valid
    };
    assert!(validate_ahb_descriptor(&small_stride).is_err());

    assert!(!has_ahb_vulkan_extension(&[]));
    assert!(has_ahb_vulkan_extension(&[
        VK_ANDROID_EXTERNAL_MEMORY_AHB_NAME
    ]));
}

#[test]
fn non_native_platform_handles_fallback_cleanly_and_fire_release_guard_exact_once() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{
        ExternalTextureHandle, ExternalTextureImportMode, ExternalTexturePlatform,
        ExternalTextureReleaseGuard,
    };
    use crate::GpuRenderer;

    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    for (idx, platform) in [
        ExternalTexturePlatform::LinuxDmaBuf,
        ExternalTexturePlatform::WindowsDxgiShared,
        ExternalTexturePlatform::AndroidHardwareBuffer,
    ]
    .into_iter()
    .enumerate()
    {
        let fired = Arc::new(AtomicUsize::new(0));
        let f = Arc::clone(&fired);
        let handle = ExternalTextureHandle::from_native(
            platform,
            4,
            4,
            0x1000,
            ExternalTextureReleaseGuard::new(move || {
                f.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .expect("valid external handle");

        let fallback = vec![255u8; 4 * 4 * 4];
        let id = ImageId::new(900 + idx as u64);
        let mode = renderer
            .import_external_texture(id, handle, Some(&fallback))
            .expect("fallback import succeeds");
        assert_eq!(mode, ExternalTextureImportMode::FallbackRgba8);
        assert_eq!(fired.load(Ordering::SeqCst), 0);

        assert!(renderer.remove_external_texture(id));
        assert_eq!(fired.load(Ordering::SeqCst), 1);
    }
}
