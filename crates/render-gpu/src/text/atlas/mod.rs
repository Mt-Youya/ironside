//! Dual-channel multi-page GPU glyph atlas physically separating `R8Unorm` monochrome masks
//! and `Rgba8Unorm(Srgb)` full-color emojis/symbols with independent Skyline LRU pools
//! (ADR-0021 §3, ADR-0036 §2).

mod packer;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use cosmic_text::{CacheKey, FontSystem, SwashCache, SwashContent};

use packer::{ATLAS_SIZE, MAX_RETAINED_PAGES, PagedPool, pack_with_zero_border};
pub use packer::{AtlasPageRef, GlyphChannel};

#[derive(Debug, Clone, Copy)]
pub(super) struct AtlasRegion {
    pub(super) page: AtlasPageRef,
    pub(super) uv: [f32; 4],
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) left: i32,
    pub(super) top: i32,
}

struct GpuAtlasPage {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// Dual-channel GPU glyph atlas with physically isolated `R8Unorm` mask and `RGBA8` color pools.
pub(super) struct GlyphAtlas {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    color_format: wgpu::TextureFormat,
    mask_pool: PagedPool<GpuAtlasPage>,
    color_pool: PagedPool<GpuAtlasPage>,
    glyph_cache: HashMap<CacheKey, Option<AtlasRegion>>,
    fallback_cache: HashMap<char, AtlasRegion>,
    frame_index: u64,
}

impl GlyphAtlas {
    pub(super) fn new(device: &wgpu::Device, is_srgb: bool) -> Self {
        Self::with_limits(device, is_srgb, ATLAS_SIZE, MAX_RETAINED_PAGES)
    }

    pub(super) fn with_limits(
        device: &wgpu::Device,
        is_srgb: bool,
        page_size: u32,
        max_retained_pages: usize,
    ) -> Self {
        let color_format = if is_srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ironside-glyph-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ironside-glyph-bind-group-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        Self {
            bind_group_layout,
            sampler,
            color_format,
            mask_pool: PagedPool::new(page_size, max_retained_pages),
            color_pool: PagedPool::new(page_size, max_retained_pages),
            glyph_cache: HashMap::new(),
            fallback_cache: HashMap::new(),
            frame_index: 1,
        }
    }

    pub(super) fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }

    pub(super) fn bind_group_for_page(&self, page: AtlasPageRef) -> Option<&wgpu::BindGroup> {
        match page.channel {
            GlyphChannel::Mask => self.mask_pool.get(page.index).map(|p| &p.bind_group),
            GlyphChannel::Color => self.color_pool.get(page.index).map(|p| &p.bind_group),
        }
    }

    /// Returns `(mask_pages, color_pages, mask_glyphs, color_glyphs)`.
    #[cfg(test)]
    pub(super) fn channel_stats(&self) -> (usize, usize, usize, usize) {
        let mut mask_glyphs = 0usize;
        let mut color_glyphs = 0usize;
        for region in self.glyph_cache.values().flatten() {
            match region.page.channel {
                GlyphChannel::Mask => mask_glyphs += 1,
                GlyphChannel::Color => color_glyphs += 1,
            }
        }
        (
            self.mask_pool.page_count(),
            self.color_pool.page_count(),
            mask_glyphs,
            color_glyphs,
        )
    }

    /// Returns `(mask_evictions, color_evictions)` across the two independent LRU pools.
    #[cfg(test)]
    pub(super) fn eviction_counts(&self) -> (u64, u64) {
        (self.mask_pool.evictions(), self.color_pool.evictions())
    }

    /// Clears all cached glyphs and resets every page's Skyline packer (e.g. after font registration).
    pub(super) fn clear_glyph_cache(&mut self) {
        self.glyph_cache.clear();
        self.fallback_cache.clear();
        self.mask_pool.clear(self.frame_index);
        self.color_pool.clear(self.frame_index);
    }

    /// Advances frame counter and performs independent LRU reclamation on both channel pools.
    pub(super) fn begin_frame(&mut self) {
        self.frame_index = self.frame_index.wrapping_add(1);
        let mask_events = self.mask_pool.reclaim_overflow();
        for ev in mask_events {
            self.purge_channel_page(GlyphChannel::Mask, ev.evicted_page);
            if let Some((from, to)) = ev.remapped {
                self.remap_channel_page(GlyphChannel::Mask, from, to);
            }
        }
        let color_events = self.color_pool.reclaim_overflow();
        for ev in color_events {
            self.purge_channel_page(GlyphChannel::Color, ev.evicted_page);
            if let Some((from, to)) = ev.remapped {
                self.remap_channel_page(GlyphChannel::Color, from, to);
            }
        }
    }

    fn purge_channel_page(&mut self, channel: GlyphChannel, page_index: usize) {
        let target = AtlasPageRef {
            channel,
            index: page_index,
        };
        self.glyph_cache
            .retain(|_, v| v.is_none_or(|r| r.page != target));
        self.fallback_cache.retain(|_, r| r.page != target);
    }

    fn remap_channel_page(&mut self, channel: GlyphChannel, from: usize, to: usize) {
        let src = AtlasPageRef {
            channel,
            index: from,
        };
        let dst = AtlasPageRef { channel, index: to };
        for region in self.glyph_cache.values_mut().flatten() {
            if region.page == src {
                region.page = dst;
            }
        }
        for region in self.fallback_cache.values_mut() {
            if region.page == src {
                region.page = dst;
            }
        }
    }

    pub(super) fn get_or_upload_glyph(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        font_system: &mut FontSystem,
        swash_cache: &mut SwashCache,
        key: CacheKey,
    ) -> Option<AtlasRegion> {
        if let Some(cached) = self.glyph_cache.get(&key).copied() {
            if let Some(region) = cached {
                match region.page.channel {
                    GlyphChannel::Mask => self.mask_pool.touch(region.page.index, self.frame_index),
                    GlyphChannel::Color => {
                        self.color_pool.touch(region.page.index, self.frame_index)
                    }
                }
            }
            return cached;
        }

        if let Some(image) = swash_cache.get_image_uncached(font_system, key)
            && image.placement.width > 0
            && image.placement.height > 0
        {
            let w = image.placement.width;
            let h = image.placement.height;
            let region = match image.content {
                SwashContent::Color => self.upload_channel(
                    device,
                    queue,
                    GlyphChannel::Color,
                    w,
                    h,
                    image.placement.left,
                    image.placement.top,
                    &image.data,
                ),
                SwashContent::Mask => self.upload_channel(
                    device,
                    queue,
                    GlyphChannel::Mask,
                    w,
                    h,
                    image.placement.left,
                    image.placement.top,
                    &image.data,
                ),
                SwashContent::SubpixelMask => {
                    let mut mask = Vec::with_capacity((w as usize) * (h as usize));
                    for px in image.data.chunks_exact(4) {
                        let a =
                            ((u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2])) / 3) as u8;
                        mask.push(a);
                    }
                    self.upload_channel(
                        device,
                        queue,
                        GlyphChannel::Mask,
                        w,
                        h,
                        image.placement.left,
                        image.placement.top,
                        &mask,
                    )
                }
            };
            self.glyph_cache.insert(key, region);
            return region;
        }

        #[cfg(target_os = "ios")]
        if let Some(apple_img) = super::apple_raster::rasterize_glyph(font_system, key) {
            let mask: Vec<u8> = apple_img.rgba.chunks_exact(4).map(|px| px[3]).collect();
            let region = self.upload_channel(
                device,
                queue,
                GlyphChannel::Mask,
                apple_img.width,
                apple_img.height,
                apple_img.left,
                apple_img.top,
                &mask,
            );
            self.glyph_cache.insert(key, region);
            return region;
        }

        self.glyph_cache.insert(key, None);
        None
    }

    pub(super) fn get_or_upload_fallback(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ch: char,
    ) -> Option<AtlasRegion> {
        if let Some(cached) = self.fallback_cache.get(&ch).copied() {
            self.mask_pool.touch(cached.page.index, self.frame_index);
            return Some(cached);
        }
        let mask = [255u8; 4 * 6];
        let uploaded = self.upload_channel(device, queue, GlyphChannel::Mask, 4, 6, 0, 0, &mask)?;
        self.fallback_cache.insert(ch, uploaded);
        Some(uploaded)
    }

    #[allow(clippy::too_many_arguments)]
    fn upload_channel(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        channel: GlyphChannel,
        width: u32,
        height: u32,
        left: i32,
        top: i32,
        bytes: &[u8],
    ) -> Option<AtlasRegion> {
        let (format, bpp, label) = match channel {
            GlyphChannel::Mask => (
                wgpu::TextureFormat::R8Unorm,
                1usize,
                "ironside-glyph-mask-page",
            ),
            GlyphChannel::Color => (self.color_format, 4usize, "ironside-glyph-color-page"),
        };

        let layout = &self.bind_group_layout;
        let sampler = &self.sampler;
        let frame_index = self.frame_index;
        let (alloc, page_size) = match channel {
            GlyphChannel::Mask => {
                let size = self.mask_pool.page_size();
                let alloc = self
                    .mask_pool
                    .allocate_slot(width, height, frame_index, || {
                        create_atlas_page(device, layout, sampler, format, size, label)
                    })?;
                (alloc, size)
            }
            GlyphChannel::Color => {
                let size = self.color_pool.page_size();
                let alloc = self
                    .color_pool
                    .allocate_slot(width, height, frame_index, || {
                        create_atlas_page(device, layout, sampler, format, size, label)
                    })?;
                (alloc, size)
            }
        };

        if let Some(victim) = alloc.evicted_page {
            self.purge_channel_page(channel, victim);
        }

        let page = match channel {
            GlyphChannel::Mask => self.mask_pool.get(alloc.page_index)?,
            GlyphChannel::Color => self.color_pool.get(alloc.page_index)?,
        };

        let padded = pack_with_zero_border(width, height, bpp, bytes);
        let padded_w = width + 2;
        let padded_h = height + 2;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &page.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: alloc.x,
                    y: alloc.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_w * (bpp as u32)),
                rows_per_image: Some(padded_h),
            },
            wgpu::Extent3d {
                width: padded_w,
                height: padded_h,
                depth_or_array_layers: 1,
            },
        );

        let inv = 1.0 / (page_size as f32);
        let gx = alloc.x + 1;
        let gy = alloc.y + 1;
        Some(AtlasRegion {
            page: AtlasPageRef {
                channel,
                index: alloc.page_index,
            },
            uv: [
                gx as f32 * inv,
                gy as f32 * inv,
                (gx + width) as f32 * inv,
                (gy + height) as f32 * inv,
            ],
            width,
            height,
            left,
            top,
        })
    }

    #[cfg(test)]
    fn page_texture_format(&self, page: AtlasPageRef) -> Option<wgpu::TextureFormat> {
        match page.channel {
            GlyphChannel::Mask => self.mask_pool.get(page.index).map(|p| p.texture.format()),
            GlyphChannel::Color => self.color_pool.get(page.index).map(|p| p.texture.format()),
        }
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn insert_synthetic(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: CacheKey,
        channel: GlyphChannel,
        width: u32,
        height: u32,
        bytes: &[u8],
    ) -> Option<AtlasRegion> {
        let region = self.upload_channel(
            device,
            queue,
            channel,
            width,
            height,
            0,
            height as i32,
            bytes,
        )?;
        self.glyph_cache.insert(key, Some(region));
        Some(region)
    }
}

fn create_atlas_page(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    size: u32,
    label: &str,
) -> GpuAtlasPage {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    GpuAtlasPage {
        texture,
        bind_group,
    }
}
