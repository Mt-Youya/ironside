//! Multi-page RGBA8 glyph atlas with Skyline packing and LRU page eviction (ADR-0021 §3).

use std::collections::HashMap;

use cosmic_text::{CacheKey, FontSystem, SwashCache, SwashContent};

const ATLAS_SIZE: u32 = 1024;
const MAX_RETAINED_PAGES: usize = 4;

#[derive(Debug, Clone, Copy)]
pub(super) struct AtlasRegion {
    pub(super) page: usize,
    pub(super) uv: [f32; 4],
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) is_color: bool,
}

#[derive(Debug, Clone, Copy)]
struct SkylineNode {
    x: u32,
    y: u32,
    width: u32,
}

struct AtlasPage {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    skyline: Vec<SkylineNode>,
    last_used_frame: u64,
}

impl AtlasPage {
    fn reset(&mut self, frame: u64) {
        self.skyline.clear();
        self.skyline.push(SkylineNode {
            x: 1,
            y: 1,
            width: ATLAS_SIZE - 2,
        });
        self.last_used_frame = frame;
    }

    fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        let req_w = width + 1;
        let req_h = height + 1;
        let mut best: Option<(usize, u32, u32)> = None;

        for i in 0..self.skyline.len() {
            if let Some(y) = self.fit_at(i, req_w, req_h) {
                let top = y + req_h;
                if best.is_none_or(|(_, best_top, best_y)| {
                    top < best_top || (top == best_top && y < best_y)
                }) {
                    best = Some((i, top, y));
                }
            }
        }

        let (idx, _, y) = best?;
        let x = self.skyline[idx].x;
        let new_node = SkylineNode {
            x,
            y: y + req_h,
            width: req_w,
        };
        self.skyline.insert(idx, new_node);

        // Shrink/remove overlapped skyline segments to the right.
        let i = idx + 1;
        while i < self.skyline.len() {
            let prev_end = self.skyline[i - 1].x + self.skyline[i - 1].width;
            if self.skyline[i].x < prev_end {
                let shrink = prev_end - self.skyline[i].x;
                if self.skyline[i].width <= shrink {
                    self.skyline.remove(i);
                    continue;
                } else {
                    self.skyline[i].x += shrink;
                    self.skyline[i].width -= shrink;
                    break;
                }
            } else {
                break;
            }
        }

        // Merge adjacent segments with identical height.
        let mut m = 0;
        while m + 1 < self.skyline.len() {
            if self.skyline[m].y == self.skyline[m + 1].y {
                self.skyline[m].width += self.skyline[m + 1].width;
                self.skyline.remove(m + 1);
            } else {
                m += 1;
            }
        }

        Some((x, y))
    }

    fn fit_at(&self, mut idx: usize, req_w: u32, req_h: u32) -> Option<u32> {
        let x = self.skyline[idx].x;
        if x + req_w >= ATLAS_SIZE {
            return None;
        }
        let mut width_left = req_w;
        let mut max_y = self.skyline[idx].y;
        while width_left > 0 {
            let node = self.skyline.get(idx)?;
            max_y = max_y.max(node.y);
            if max_y + req_h >= ATLAS_SIZE {
                return None;
            }
            if node.width >= width_left {
                return Some(max_y);
            }
            width_left -= node.width;
            idx += 1;
        }
        Some(max_y)
    }
}

pub(super) struct GlyphAtlas {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    pages: Vec<AtlasPage>,
    glyph_cache: HashMap<CacheKey, Option<AtlasRegion>>,
    fallback_cache: HashMap<char, AtlasRegion>,
    frame_index: u64,
    page_evictions: u64,
}

impl GlyphAtlas {
    pub(super) fn new(device: &wgpu::Device, is_srgb: bool) -> Self {
        let format = if is_srgb {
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

        let first_page = create_atlas_page(device, &bind_group_layout, &sampler, format, 0);
        Self {
            bind_group_layout,
            sampler,
            format,
            pages: vec![first_page],
            glyph_cache: HashMap::new(),
            fallback_cache: HashMap::new(),
            frame_index: 1,
            page_evictions: 0,
        }
    }

    pub(super) fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }

    pub(super) fn bind_group_for_page(&self, page: usize) -> Option<&wgpu::BindGroup> {
        self.pages.get(page).map(|p| &p.bind_group)
    }

    /// Clears all cached glyphs and resets every page's Skyline packer (e.g. after font registration).
    pub(super) fn clear_glyph_cache(&mut self) {
        self.glyph_cache.clear();
        self.fallback_cache.clear();
        for page in &mut self.pages {
            page.reset(self.frame_index);
        }
    }

    /// Advances frame counter and performs single-page LRU reclamation when exceeding retention cap.
    pub(super) fn begin_frame(&mut self) {
        self.frame_index = self.frame_index.wrapping_add(1);
        while self.pages.len() > MAX_RETAINED_PAGES {
            // Find the least recently used page (excluding the newest page) and reclaim only it.
            let victim = self
                .pages
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.last_used_frame)
                .map(|(idx, _)| idx)
                .unwrap_or(0);
            self.evict_page(victim);
            if self.pages.len() > MAX_RETAINED_PAGES {
                let last_idx = self.pages.len() - 1;
                if victim != last_idx {
                    self.pages.swap_remove(victim);
                    // Remap cached regions that pointed to `last_idx` onto `victim`.
                    for region in self.glyph_cache.values_mut().flatten() {
                        if region.page == last_idx {
                            region.page = victim;
                        }
                    }
                    for region in self.fallback_cache.values_mut() {
                        if region.page == last_idx {
                            region.page = victim;
                        }
                    }
                } else {
                    self.pages.pop();
                }
            }
        }
    }

    fn evict_page(&mut self, page_idx: usize) {
        self.glyph_cache
            .retain(|_, v| v.is_none_or(|r| r.page != page_idx));
        self.fallback_cache.retain(|_, r| r.page != page_idx);
        if let Some(page) = self.pages.get_mut(page_idx) {
            page.reset(self.frame_index);
        }
        self.page_evictions += 1;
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
            if let Some(region) = cached
                && let Some(page) = self.pages.get_mut(region.page)
            {
                page.last_used_frame = self.frame_index;
            }
            return cached;
        }

        if let Some(image) = swash_cache.get_image_uncached(font_system, key)
            && image.placement.width > 0
            && image.placement.height > 0
        {
            let w = image.placement.width;
            let h = image.placement.height;
            let (rgba_bytes, is_color): (Vec<u8>, bool) = match image.content {
                SwashContent::Color => (image.data, true),
                SwashContent::Mask => {
                    let mut out = Vec::with_capacity(image.data.len() * 4);
                    for a in image.data {
                        out.extend_from_slice(&[255, 255, 255, a]);
                    }
                    (out, false)
                }
                SwashContent::SubpixelMask => {
                    let mut out = Vec::with_capacity(image.data.len());
                    for px in image.data.chunks_exact(4) {
                        let a =
                            ((u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2])) / 3) as u8;
                        out.extend_from_slice(&[255, 255, 255, a]);
                    }
                    (out, false)
                }
            };

            let region = self.upload_rgba(
                device,
                queue,
                w,
                h,
                image.placement.left,
                image.placement.top,
                &rgba_bytes,
                is_color,
            );
            self.glyph_cache.insert(key, region);
            return region;
        }

        #[cfg(target_os = "ios")]
        if let Some(apple_img) = super::apple_raster::rasterize_glyph(font_system, key) {
            let region = self.upload_rgba(
                device,
                queue,
                apple_img.width,
                apple_img.height,
                apple_img.left,
                apple_img.top,
                &apple_img.rgba,
                false,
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
            if let Some(page) = self.pages.get_mut(cached.page) {
                page.last_used_frame = self.frame_index;
            }
            return Some(cached);
        }
        let bitmap = [255u8; 4 * 6 * 4];
        let uploaded = self.upload_rgba(device, queue, 4, 6, 0, 0, &bitmap, false)?;
        self.fallback_cache.insert(ch, uploaded);
        Some(uploaded)
    }

    #[allow(clippy::too_many_arguments)]
    fn upload_rgba(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        left: i32,
        top: i32,
        rgba_data: &[u8],
        is_color: bool,
    ) -> Option<AtlasRegion> {
        if width + 2 > ATLAS_SIZE || height + 2 > ATLAS_SIZE {
            return None;
        }

        // Try fitting into any existing page first (starting from the newest).
        let mut target: Option<(usize, u32, u32)> = None;
        for idx in (0..self.pages.len()).rev() {
            if let Some((x, y)) = self.pages[idx].allocate(width, height) {
                target = Some((idx, x, y));
                break;
            }
        }

        let (page_idx, x, y) = if let Some(found) = target {
            found
        } else if self.pages.len() < MAX_RETAINED_PAGES {
            let next_page = create_atlas_page(
                device,
                &self.bind_group_layout,
                &self.sampler,
                self.format,
                self.frame_index,
            );
            self.pages.push(next_page);
            let idx = self.pages.len() - 1;
            let (x, y) = self.pages[idx].allocate(width, height)?;
            (idx, x, y)
        } else {
            // Try recycling an older LRU page not touched in the current frame; if all pages were
            // touched this frame, grow temporarily and let begin_frame() reclaim cleanly next frame.
            let candidate = self
                .pages
                .iter()
                .enumerate()
                .filter(|(_, p)| p.last_used_frame < self.frame_index)
                .min_by_key(|(_, p)| p.last_used_frame)
                .map(|(idx, _)| idx);
            if let Some(victim) = candidate {
                self.evict_page(victim);
                let (x, y) = self.pages[victim].allocate(width, height)?;
                (victim, x, y)
            } else {
                let next_page = create_atlas_page(
                    device,
                    &self.bind_group_layout,
                    &self.sampler,
                    self.format,
                    self.frame_index,
                );
                self.pages.push(next_page);
                let idx = self.pages.len() - 1;
                let (x, y) = self.pages[idx].allocate(width, height)?;
                (idx, x, y)
            }
        };

        let page = &mut self.pages[page_idx];
        page.last_used_frame = self.frame_index;

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &page.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let inv = 1.0 / (ATLAS_SIZE as f32);
        Some(AtlasRegion {
            page: page_idx,
            uv: [
                x as f32 * inv,
                y as f32 * inv,
                (x + width) as f32 * inv,
                (y + height) as f32 * inv,
            ],
            width,
            height,
            left,
            top,
            is_color,
        })
    }
}

fn create_atlas_page(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    frame_index: u64,
) -> AtlasPage {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ironside-glyph-atlas-page"),
        size: wgpu::Extent3d {
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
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
        label: Some("ironside-glyph-bind-group"),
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
    let mut page = AtlasPage {
        texture,
        bind_group,
        skyline: Vec::new(),
        last_used_frame: frame_index,
    };
    page.reset(frame_index);
    page
}
