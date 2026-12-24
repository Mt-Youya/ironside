mod atlas;
mod measurer;
mod registry;

pub use measurer::CosmicTextMeasurer;
pub use registry::SharedFontRegistry;

use bytemuck::{Pod, Zeroable};
use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style as FontStyle, SwashCache, Weight,
    Wrap,
};
use ironside_core::geometry::{Point, Rect};
use ironside_core::scene::SceneTextStyle;
use ironside_core::style::{Color, TextModifiers};

use crate::renderer::color::color_to_f32_with_opacity;
use atlas::GlyphAtlas;

pub(super) const DEFAULT_FONT_SIZE: f32 = 14.0;
pub(super) const LINE_HEIGHT_RATIO: f32 = 1.4;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct GlyphInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) uv: [f32; 4],
    pub(crate) color: [f32; 4],
    pub(crate) viewport: [f32; 2],
}

impl GlyphInstance {
    pub(crate) fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x2,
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
    pub(crate) glyphs: Vec<(usize, GlyphInstance)>,
    pub(crate) decorations: Vec<Rect<f32>>,
}

pub(crate) struct TextPipelineState {
    is_srgb: bool,
    registry: SharedFontRegistry,
    synced_chunks: usize,
    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas: GlyphAtlas,
    pipeline: wgpu::RenderPipeline,
}

impl TextPipelineState {
    pub(crate) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        clip_bgl: &wgpu::BindGroupLayout,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let is_srgb = target_format.is_srgb();
        let atlas = GlyphAtlas::new(device, is_srgb);

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ironside-glyph-pipeline-layout"),
            bind_group_layouts: &[clip_bgl, atlas.bind_group_layout()],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ironside-glyph-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_glyph"),
                buffers: &[GlyphInstance::layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_glyph"),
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
            cache: None,
        });

        let registry = SharedFontRegistry::global();
        let mut font_system = FontSystem::new();
        let mut synced_chunks = 0;
        registry.sync_into(&mut font_system, &mut synced_chunks);

        Self {
            is_srgb,
            registry,
            synced_chunks,
            font_system,
            swash_cache: SwashCache::new(),
            atlas,
            pipeline,
        }
    }

    pub(crate) fn begin_frame(&mut self) {
        self.atlas.begin_frame();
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
            self.atlas.clear_glyph_cache();
        }
    }

    pub(crate) fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }

    pub(crate) fn bind_group_for_page(&self, page: usize) -> Option<&wgpu::BindGroup> {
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
        let logical_lh = (logical_fs * lh_ratio).ceil();
        let metrics = Metrics::new(logical_fs, logical_lh);

        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        let logical_wrap = max_width.filter(|w| w.is_finite()).map(|w| w.max(1.0));
        buffer.set_wrap(
            &mut self.font_system,
            if logical_wrap.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            },
        );
        buffer.set_size(&mut self.font_system, logical_wrap, None);
        let family_str = text_style.and_then(|s| s.font_family.as_deref());
        let attrs = build_cosmic_attrs(family_str, modifiers);
        buffer.set_text(&mut self.font_system, text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let origin_x = position.x * scale;
        let origin_y = position.y * scale;
        let bar_thickness = (logical_fs * 0.08 * scale).max(1.0);

        for run in buffer.layout_runs() {
            let scaled_line_y = (run.line_y * scale).round() as i32;
            if run.line_w > 0.0 {
                let run_w = run.line_w * scale;
                if modifiers.underline {
                    out.decorations.push(Rect::new(
                        origin_x,
                        (scaled_line_y as f32) + (logical_fs * 0.12 * scale),
                        run_w,
                        bar_thickness,
                    ));
                }
                if modifiers.strikethrough {
                    out.decorations.push(Rect::new(
                        origin_x,
                        (scaled_line_y as f32) - (logical_fs * 0.30 * scale),
                        run_w,
                        bar_thickness,
                    ));
                }
            }
            for glyph in run.glyphs {
                let physical = glyph.physical((origin_x, origin_y), scale);
                let Some(region) = self.atlas.get_or_upload_glyph(
                    device,
                    queue,
                    &mut self.font_system,
                    &mut self.swash_cache,
                    physical.cache_key,
                ) else {
                    continue;
                };
                let gx = (physical.x + region.left) as f32;
                let gy = (scaled_line_y + physical.y - region.top) as f32;
                let instance_color = if region.is_color {
                    [1.0, 1.0, 1.0, rgba[3]]
                } else {
                    rgba
                };
                out.glyphs.push((
                    region.page,
                    GlyphInstance {
                        rect: [gx, gy, region.width as f32, region.height as f32],
                        uv: region.uv,
                        color: instance_color,
                        viewport,
                    },
                ));
            }
        }

        out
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
    ) -> Vec<(usize, GlyphInstance)> {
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
                            viewport,
                        },
                    ));
                }
                x += cell_w;
            }
        }
        instances
    }
}

pub(super) fn build_cosmic_attrs<'a>(
    font_family: Option<&'a str>,
    modifiers: TextModifiers,
) -> Attrs<'a> {
    let family = match font_family.map(str::trim) {
        Some(f) if f.eq_ignore_ascii_case("monospace") => Family::Monospace,
        Some(f) if f.eq_ignore_ascii_case("serif") => Family::Serif,
        Some(f) if f.eq_ignore_ascii_case("sans-serif") || f.is_empty() => Family::SansSerif,
        Some(custom) => Family::Name(custom),
        None => Family::SansSerif,
    };
    let weight = if modifiers.bold {
        Weight::BOLD
    } else if modifiers.dim {
        Weight::LIGHT
    } else {
        Weight::NORMAL
    };
    let style = if modifiers.italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };
    Attrs::new().family(family).weight(weight).style(style)
}

pub(super) fn sanitize_font_size(font_size: Option<f32>) -> f32 {
    font_size
        .filter(|fs| fs.is_finite() && *fs > 0.0)
        .unwrap_or(DEFAULT_FONT_SIZE)
}
