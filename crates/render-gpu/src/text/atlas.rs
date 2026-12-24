//! Multi-page RGBA8 glyph atlas preventing mid-frame glyph overwrite corruption.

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

struct AtlasPage {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    cursor_x: u32,
    cursor_y: u32,
    shelf_height: u32,
}

pub(super) struct GlyphAtlas {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    pages: Vec<AtlasPage>,
    glyph_cache: HashMap<CacheKey, Option<AtlasRegion>>,
    fallback_cache: HashMap<char, AtlasRegion>,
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

        let first_page = create_atlas_page(device, &bind_group_layout, &sampler, format);
        Self {
            bind_group_layout,
            sampler,
            format,
            pages: vec![first_page],
            glyph_cache: HashMap::new(),
            fallback_cache: HashMap::new(),
        }
    }

    pub(super) fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }

    pub(super) fn bind_group_for_page(&self, page: usize) -> Option<&wgpu::BindGroup> {
        self.pages.get(page).map(|p| &p.bind_group)
    }

    pub(super) fn clear_glyph_cache(&mut self) {
        self.glyph_cache.clear();
    }

    /// Reclaims excess atlas pages safely between frames so mid-frame glyph overwrites never occur.
    pub(super) fn begin_frame(&mut self) {
        if self.pages.len() > MAX_RETAINED_PAGES {
            self.pages.truncate(1);
            if let Some(p0) = self.pages.first_mut() {
                p0.cursor_x = 1;
                p0.cursor_y = 1;
                p0.shelf_height = 0;
            }
            self.glyph_cache.clear();
            self.fallback_cache.clear();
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
            return cached;
        }

        let image = swash_cache.get_image_uncached(font_system, key)?;
        let w = image.placement.width;
        let h = image.placement.height;
        if w == 0 || h == 0 {
            self.glyph_cache.insert(key, None);
            return None;
        }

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
                    let a = ((u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2])) / 3) as u8;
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
        region
    }

    pub(super) fn get_or_upload_fallback(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ch: char,
    ) -> Option<AtlasRegion> {
        if let Some(cached) = self.fallback_cache.get(&ch).copied() {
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

        let needs_new_page = {
            let page = self.pages.last_mut()?;
            if page.cursor_x + width + 1 >= ATLAS_SIZE {
                page.cursor_x = 1;
                page.cursor_y = page.cursor_y.saturating_add(page.shelf_height + 1);
                page.shelf_height = 0;
            }
            page.cursor_y + height + 1 >= ATLAS_SIZE
        };
        if needs_new_page {
            let next_page =
                create_atlas_page(device, &self.bind_group_layout, &self.sampler, self.format);
            self.pages.push(next_page);
        }

        let page_idx = self.pages.len() - 1;
        let page = &mut self.pages[page_idx];
        let x = page.cursor_x;
        let y = page.cursor_y;
        page.cursor_x += width + 1;
        page.shelf_height = page.shelf_height.max(height);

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
    AtlasPage {
        texture,
        bind_group,
        cursor_x: 1,
        cursor_y: 1,
        shelf_height: 0,
    }
}
