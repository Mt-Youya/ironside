#[cfg(target_os = "ios")]
mod apple_raster;
mod atlas;
mod layout;
mod measurer;
#[cfg(any(target_os = "android", target_env = "ohos", test))]
mod mobile_fonts;
mod registry;
mod shaping_cache;

pub use atlas::{AtlasPageRef, GlyphChannel};
pub use layout::CosmicTextLayoutEngine;
pub use measurer::CosmicTextMeasurer;
#[cfg(any(target_os = "android", test))]
pub use mobile_fonts::discover_android_system_font_paths;
#[cfg(any(target_env = "ohos", test))]
pub use mobile_fonts::discover_harmonyos_system_font_paths;
pub use registry::SharedFontRegistry;

use bytemuck::{Pod, Zeroable};
use cosmic_text::{
    Attrs, Buffer, FontSystem, Metrics, Shaping, Style as FontStyle, SubpixelBin, SwashCache,
    Weight, Wrap,
};
use ironside_core::geometry::{Point, Rect};
use ironside_core::scene::SceneTextStyle;
use ironside_core::style::{Color, TextModifiers};
use ironside_core::text::TextAlign;

use crate::renderer::color::color_to_f32_with_opacity;
use atlas::GlyphAtlas;
use shaping_cache::{
    CachedGlyph, CachedLine, CachedShapedText, ShapingCache, ShapingCacheKey, align_code,
    resolve_cosmic_weight, resolve_font_family_chain, sanitize_font_size,
};

pub(super) const DEFAULT_FONT_SIZE: f32 = 14.0;
pub(super) const LINE_HEIGHT_RATIO: f32 = 1.4;

/// Quantizes a horizontal glyph position into `(whole_px, subpixel_quarter_bin)`.
///
/// Below `2.0x` display scale, retains 4 quarter-pixel bins (`0..=3`, i.e. 1/4 logical px steps)
/// for crisp low-DPI text spacing; at `>= 2.0x` HiDPI scale, collapses to whole-pixel caching
/// (`bin == 0`) to conserve atlas memory (ADR-0036 §2).
pub fn quantize_horizontal_subpixel_quarter(x_px: f32, scale_factor: f32) -> (i32, u8) {
    if !x_px.is_finite() {
        return (0, 0);
    }
    if !scale_factor.is_finite() || scale_factor >= 2.0 {
        return (x_px.round() as i32, 0);
    }
    let quarters = (x_px * 4.0).round() as i64;
    let whole = quarters.div_euclid(4) as i32;
    let bin = quarters.rem_euclid(4) as u8;
    (whole, bin)
}

fn quarter_bin_to_cosmic(bin: u8) -> SubpixelBin {
    match bin & 3 {
        0 => SubpixelBin::Zero,
        1 => SubpixelBin::One,
        2 => SubpixelBin::Two,
        _ => SubpixelBin::Three,
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct GlyphInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) uv: [f32; 4],
    pub(crate) color: [f32; 4],
    pub(crate) params: [f32; 4], // viewport_w, viewport_h, reserved, reserved
}

impl GlyphInstance {
    pub(crate) fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GlyphInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &ATTRS,
        }
    }
}

/// Output of text shaping & glyph rasterization: page-tagged glyph quads plus decoration bars
/// (underline / strikethrough) in physical pixel rectangles.
pub(crate) struct PreparedText {
    pub(crate) glyphs: Vec<(AtlasPageRef, GlyphInstance)>,
    pub(crate) decorations: Vec<Rect<f32>>,
}

pub(crate) struct TextPipelineState {
    is_srgb: bool,
    registry: SharedFontRegistry,
    synced_chunks: usize,
    font_generation: u64,
    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas: GlyphAtlas,
    shaping_cache: ShapingCache,
    mask_pipeline: wgpu::RenderPipeline,
    color_pipeline: wgpu::RenderPipeline,
}

impl TextPipelineState {
    pub(crate) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        clip_bgl: &wgpu::BindGroupLayout,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
        pipeline_cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let is_srgb = target_format.is_srgb();
        let atlas = GlyphAtlas::new(device, is_srgb);

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ironside-glyph-pipeline-layout"),
            bind_group_layouts: &[clip_bgl, atlas.bind_group_layout()],
            push_constant_ranges: &[],
        });

        let build_pipeline = |label: &'static str, entry_point: &'static str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_glyph"),
                    buffers: &[GlyphInstance::layout()],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(entry_point),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: sample_count,
                    ..Default::default()
                },
                multiview: None,
                cache: pipeline_cache,
            })
        };
        let mask_pipeline = build_pipeline("ironside-glyph-mask-pipeline", "fs_glyph_mask");
        let color_pipeline = build_pipeline("ironside-glyph-color-pipeline", "fs_glyph_color");

        let registry = SharedFontRegistry::global();
        let mut font_system = registry::create_font_system();
        let mut synced_chunks = 0;
        registry.sync_into(&mut font_system, &mut synced_chunks);

        Self {
            is_srgb,
            registry,
            synced_chunks,
            font_generation: 1,
            font_system,
            swash_cache: SwashCache::new(),
            atlas,
            shaping_cache: ShapingCache::new(),
            mask_pipeline,
            color_pipeline,
        }
    }

    pub(crate) fn begin_frame(&mut self) {
        self.atlas.begin_frame();
    }

    pub(crate) fn shaping_cache_stats(&self) -> (u64, u64) {
        self.shaping_cache.stats()
    }

    #[cfg(test)]
    pub(super) fn atlas_channel_stats(&self) -> (usize, usize, usize, usize) {
        self.atlas.channel_stats()
    }

    pub(crate) fn load_font_bytes(&mut self, bytes: Vec<u8>) {
        self.registry.register_font_bytes(bytes);
        self.sync_registry();
    }

    fn sync_registry(&mut self) {
        if self
            .registry
            .sync_into(&mut self.font_system, &mut self.synced_chunks)
        {
            self.font_generation = self.font_generation.wrapping_add(1);
            self.atlas.clear_glyph_cache();
            self.shaping_cache.clear();
        }
    }

    pub(crate) fn pipeline_for_channel(&self, channel: GlyphChannel) -> &wgpu::RenderPipeline {
        match channel {
            GlyphChannel::Mask => &self.mask_pipeline,
            GlyphChannel::Color => &self.color_pipeline,
        }
    }

    pub(crate) fn bind_group_for_page(&self, page: AtlasPageRef) -> Option<&wgpu::BindGroup> {
        self.atlas.bind_group_for_page(page)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_text_styled(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        position: Point<f32>,
        text: &str,
        color: Color,
        font_size: f32,
        modifiers: TextModifiers,
        text_style: Option<&SceneTextStyle>,
        opacity: f32,
        scale: f32,
        viewport: [f32; 2],
        max_width: Option<f32>,
    ) -> PreparedText {
        let mut out = PreparedText {
            glyphs: Vec::new(),
            decorations: Vec::new(),
        };
        if text.is_empty() || color.a == 0 || opacity <= 0.0 {
            return out;
        }
        let dim_factor = if modifiers.dim { 0.65 } else { 1.0 };
        let rgba = color_to_f32_with_opacity(color, opacity * dim_factor, self.is_srgb);

        self.sync_registry();
        let logical_fs = sanitize_font_size(Some(font_size));
        if self.font_system.db().is_empty() {
            out.glyphs = self.prepare_fallback_bitmap_text(
                device, queue, position, text, rgba, logical_fs, scale, viewport,
            );
            return out;
        }

        let lh_ratio = text_style
            .and_then(|s| s.line_height)
            .filter(|v| v.is_finite() && *v > 0.5)
            .unwrap_or(LINE_HEIGHT_RATIO);
        let letter_spacing = text_style
            .and_then(|s| s.letter_spacing)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0);
        let logical_wrap = max_width.filter(|w| w.is_finite()).map(|w| w.max(1.0));
        let box_width = text_style
            .and_then(|s| s.box_width)
            .filter(|w| w.is_finite() && *w > 0.0)
            .or(logical_wrap);
        let align = text_style
            .and_then(|s| s.text_align)
            .unwrap_or(TextAlign::Left);
        let weight = resolve_cosmic_weight(text_style.and_then(|s| s.font_weight), modifiers);
        let family_str = text_style.and_then(|s| s.font_family.as_deref());

        let cache_key = ShapingCacheKey {
            text: text.to_string(),
            font_size_bits: logical_fs.to_bits(),
            line_height_bits: lh_ratio.to_bits(),
            letter_spacing_bits: letter_spacing.to_bits(),
            wrap_width_bits: logical_wrap.unwrap_or(-1.0).to_bits(),
            box_width_bits: box_width.unwrap_or(-1.0).to_bits(),
            scale_bits: scale.to_bits(),
            family: family_str.map(str::to_string),
            weight: weight.0,
            italic: modifiers.italic,
            align: align_code(align),
            font_generation: self.font_generation,
        };

        let shaped = if let Some(hit) = self.shaping_cache.get(&cache_key) {
            hit.clone()
        } else {
            let computed = self.shape_text(
                text,
                logical_fs,
                lh_ratio,
                letter_spacing,
                logical_wrap,
                box_width,
                align,
                family_str,
                weight,
                modifiers.italic,
                scale,
            );
            self.shaping_cache.insert(cache_key, computed.clone());
            computed
        };

        let origin_x = (position.x * scale).round() as i32;
        let origin_y = (position.y * scale).round() as i32;
        let bar_thickness = (logical_fs * 0.08 * scale).max(1.0);

        for line in &shaped.lines {
            if line.width_px > 0.0 {
                let lx = origin_x as f32 + line.align_x_px;
                let ly = (origin_y + line.line_y_px) as f32;
                if modifiers.underline {
                    out.decorations.push(Rect::new(
                        lx,
                        ly + (logical_fs * 0.12 * scale),
                        line.width_px,
                        bar_thickness,
                    ));
                }
                if modifiers.strikethrough {
                    out.decorations.push(Rect::new(
                        lx,
                        ly - (logical_fs * 0.30 * scale),
                        line.width_px,
                        bar_thickness,
                    ));
                }
            }
        }

        for glyph in &shaped.glyphs {
            let mut key = glyph.cache_key;
            let (whole_x, sub_bin) =
                quantize_horizontal_subpixel_quarter(position.x * scale + glyph.rel_x_px, scale);
            key.x_bin = quarter_bin_to_cosmic(sub_bin);
            if scale >= 2.0 {
                key.y_bin = SubpixelBin::Zero;
            }
            let Some(region) = self.atlas.get_or_upload_glyph(
                device,
                queue,
                &mut self.font_system,
                &mut self.swash_cache,
                key,
            ) else {
                continue;
            };
            let gx = (whole_x + region.left) as f32;
            let gy = (origin_y + glyph.rel_y_px - region.top) as f32;
            out.glyphs.push((
                region.page,
                GlyphInstance {
                    rect: [gx, gy, region.width as f32, region.height as f32],
                    uv: region.uv,
                    color: rgba,
                    params: [viewport[0], viewport[1], 0.0, 0.0],
                },
            ));
        }

        out
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_text(
        &mut self,
        text: &str,
        logical_fs: f32,
        lh_ratio: f32,
        letter_spacing: f32,
        logical_wrap: Option<f32>,
        box_width: Option<f32>,
        align: TextAlign,
        family_str: Option<&str>,
        weight: Weight,
        italic: bool,
        scale: f32,
    ) -> CachedShapedText {
        let logical_lh = (logical_fs * lh_ratio).ceil();
        let metrics = Metrics::new(logical_fs, logical_lh);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_wrap(
            &mut self.font_system,
            if logical_wrap.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            },
        );
        buffer.set_size(&mut self.font_system, logical_wrap, None);

        let family = resolve_font_family_chain(self.font_system.db(), family_str);
        let style = if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        let attrs = Attrs::new().family(family).weight(weight).style(style);
        buffer.set_text(&mut self.font_system, text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut lines = Vec::new();
        let mut glyphs = Vec::new();
        let line_count = buffer.layout_runs().count();
        let apply_per_line_align = matches!(align, TextAlign::Center | TextAlign::Right)
            && (line_count > 1 || text.contains('\n'));
        let spacing_px = letter_spacing * scale;

        for run in buffer.layout_runs() {
            let line_y_px = (run.line_y * scale).round() as i32;
            let glyph_count = run.glyphs.len();
            let extra_spacing_logical = letter_spacing * glyph_count.saturating_sub(1) as f32;
            let effective_line_w = (run.line_w + extra_spacing_logical).max(0.0);
            let align_x_px = if apply_per_line_align && let Some(bw) = box_width {
                let slack = (bw - effective_line_w).max(0.0) * scale;
                match align {
                    TextAlign::Center => slack * 0.5,
                    TextAlign::Right => slack,
                    _ => 0.0,
                }
            } else {
                0.0
            };

            lines.push(CachedLine {
                line_y_px,
                align_x_px,
                width_px: effective_line_w * scale,
            });

            for (idx, glyph) in run.glyphs.iter().enumerate() {
                let physical = glyph.physical((align_x_px, 0.0), scale);
                let x_offset = glyph.font_size * glyph.x_offset;
                let rel_x_px =
                    (glyph.x + x_offset).mul_add(scale, align_x_px) + (idx as f32 * spacing_px);
                glyphs.push(CachedGlyph {
                    cache_key: physical.cache_key,
                    rel_x_px,
                    rel_y_px: line_y_px + physical.y,
                });
            }
        }

        CachedShapedText { lines, glyphs }
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_fallback_bitmap_text(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        position: Point<f32>,
        text: &str,
        rgba: [f32; 4],
        logical_fs: f32,
        scale: f32,
        viewport: [f32; 2],
    ) -> Vec<(AtlasPageRef, GlyphInstance)> {
        let cell_w = (logical_fs * 0.6 * scale).max(2.0);
        let cell_h = (logical_fs * scale).max(2.0);
        let line_h = (logical_fs * LINE_HEIGHT_RATIO * scale).max(cell_h);
        let mut instances = Vec::new();

        for (line_idx, line) in text.split('\n').enumerate() {
            let y = position.y * scale + (line_idx as f32) * line_h;
            let mut x = position.x * scale;
            for ch in line.chars() {
                if !ch.is_whitespace()
                    && let Some(region) = self.atlas.get_or_upload_fallback(device, queue, ch)
                {
                    instances.push((
                        region.page,
                        GlyphInstance {
                            rect: [x, y, cell_w * 0.8, cell_h * 0.8],
                            uv: region.uv,
                            color: rgba,
                            params: [viewport[0], viewport[1], 0.0, 0.0],
                        },
                    ));
                }
                x += cell_w;
            }
        }
        instances
    }
}
