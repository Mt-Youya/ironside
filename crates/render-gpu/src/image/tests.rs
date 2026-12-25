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
