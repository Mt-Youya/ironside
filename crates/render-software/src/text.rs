//! Pure-Rust CPU text shaping, measurement, and antialiased glyph blitting via `cosmic-text`.

use std::sync::{Arc, RwLock};

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style as FontStyle, SwashCache,
    SwashContent, Weight, Wrap,
};
use ironside_core::geometry::{Rect, Size};
use ironside_core::scene::SceneTextStyle;
use ironside_core::style::{Color, FontWeight, Style, TextModifiers};
use ironside_engine::layout::TextMeasurer;
use tiny_skia::{Mask, Pixmap, Transform as SkTransform};

use crate::clip_layer::{fill_solid_rect, to_skia_color};

/// CPU text measurer backed by `cosmic-text` matching `SoftwareRenderer` layout metrics.
pub struct SoftwareTextMeasurer {
    font_system: RwLock<FontSystem>,
}

impl SoftwareTextMeasurer {
    pub fn new() -> Self {
        Self {
            font_system: RwLock::new(FontSystem::new()),
        }
    }

    pub fn register_font_bytes(&self, bytes: Vec<u8>) {
        if let Ok(mut fs) = self.font_system.write() {
            fs.db_mut().load_font_data(bytes);
        }
    }
}

impl Default for SoftwareTextMeasurer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextMeasurer for SoftwareTextMeasurer {
    fn measure(&self, text: &str, style: Option<&Style>, max_width: Option<f32>) -> Size<f32> {
        if text.is_empty() {
            return Size::zero();
        }
        let size = style
            .and_then(|s| s.font_size)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(14.0);
        let lh_ratio = style
            .and_then(|s| s.line_height)
            .filter(|v| v.is_finite() && *v > 0.5)
            .unwrap_or(1.25);
        let line_height = (size * lh_ratio).ceil();
        let Ok(mut fs) = self.font_system.write() else {
            return Size::new(text.chars().count() as f32 * size * 0.6, line_height);
        };
        let mut buf = Buffer::new(&mut fs, Metrics::new(size, line_height));
        let wrap_w = max_width.filter(|w| w.is_finite()).map(|w| w.max(1.0));
        buf.set_wrap(
            &mut fs,
            if wrap_w.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            },
        );
        buf.set_size(&mut fs, wrap_w, None);
        buf.set_text(&mut fs, text, &Attrs::new(), Shaping::Advanced, None);
        buf.shape_until_scroll(&mut fs, false);
        let mut width: f32 = 0.0;
        let mut lines = 0usize;
        for run in buf.layout_runs() {
            width = width.max(run.line_w);
            lines += 1;
        }
        Size::new(width.ceil(), (lines.max(1) as f32) * line_height)
    }
}

/// Software text rasterizer wrapping a `cosmic-text` `FontSystem` and `SwashCache`.
pub(crate) struct SoftwareTextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
    extra_fonts: Vec<Arc<Vec<u8>>>,
}

impl SoftwareTextEngine {
    pub(crate) fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            extra_fonts: Vec::new(),
        }
    }

    pub(crate) fn register_font_bytes(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let arc = Arc::new(bytes);
        self.font_system.db_mut().load_font_data((*arc).clone());
        self.extra_fonts.push(arc);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text(
        &mut self,
        pixmap: &mut Pixmap,
        content: &str,
        bounds: Rect<f32>,
        color: Color,
        font_size: f32,
        text_style: Option<&SceneTextStyle>,
        modifiers: TextModifiers,
        opacity: f32,
        scale: f32,
        transform: SkTransform,
        mask: Option<&Mask>,
    ) {
        if content.is_empty() || color.a == 0 || opacity <= 0.0 {
            return;
        }
        let size = font_size.max(1.0);
        let line_height = text_style
            .and_then(|s| s.line_height)
            .unwrap_or_else(|| (size * 1.25).ceil());

        let mut attrs = Attrs::new();
        if let Some(style) = text_style {
            if let Some(fam) = style.font_family.as_deref() {
                attrs = attrs.family(match fam {
                    "serif" => Family::Serif,
                    "monospace" => Family::Monospace,
                    "sans-serif" => Family::SansSerif,
                    other => Family::Name(other),
                });
            }
            if let Some(weight) = style.font_weight {
                attrs = attrs.weight(map_weight(weight));
            }
        }
        if modifiers.bold {
            attrs = attrs.weight(Weight::BOLD);
        }
        if modifiers.italic {
            attrs = attrs.style(FontStyle::Italic);
        }

        let eff_opacity = if modifiers.dim {
            opacity * 0.65
        } else {
            opacity
        };
        let phys_size = (size * scale).max(1.0);
        let phys_lh = (line_height * scale).max(phys_size);
        let max_w = (bounds.width > 0.0).then_some(bounds.width * scale);

        let mut buf = Buffer::new(&mut self.font_system, Metrics::new(phys_size, phys_lh));
        buf.set_wrap(&mut self.font_system, Wrap::WordOrGlyph);
        buf.set_size(&mut self.font_system, max_w, None);
        buf.set_text(
            &mut self.font_system,
            content,
            &attrs,
            Shaping::Advanced,
            None,
        );
        buf.shape_until_scroll(&mut self.font_system, false);

        let mut origin = tiny_skia::Point::from_xy(bounds.x, bounds.y);
        transform.map_point(&mut origin);
        let ox = origin.x;
        let oy = origin.y;

        let alpha_scale = (f32::from(color.a) / 255.0) * eff_opacity.clamp(0.0, 1.0);
        let mut drew_any = false;
        for run in buf.layout_runs() {
            let baseline_y = oy + run.line_y;
            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((ox, baseline_y), 1.0);
                let Some(img) = self
                    .swash_cache
                    .get_image(&mut self.font_system, physical.cache_key)
                else {
                    continue;
                };
                if img.placement.width == 0 || img.placement.height == 0 {
                    continue;
                }
                drew_any = true;
                let gx = physical.x + img.placement.left;
                let gy = physical.y - img.placement.top;
                blit_glyph_image(
                    pixmap,
                    gx,
                    gy,
                    img.placement.width,
                    img.placement.height,
                    &img.data,
                    img.content,
                    color,
                    alpha_scale,
                    mask,
                );
            }
            if modifiers.underline && run.line_w > 0.0 {
                let line_rect = Rect::new(
                    bounds.x,
                    bounds.y + (run.line_y + phys_size * 0.12) / scale,
                    run.line_w / scale,
                    (1.0_f32).max(size * 0.07),
                );
                fill_solid_rect(
                    pixmap,
                    line_rect,
                    to_skia_color(color, eff_opacity),
                    transform,
                    mask,
                );
            }
            if modifiers.strikethrough && run.line_w > 0.0 {
                let line_rect = Rect::new(
                    bounds.x,
                    bounds.y + (run.line_y - phys_size * 0.32) / scale,
                    run.line_w / scale,
                    (1.0_f32).max(size * 0.07),
                );
                fill_solid_rect(
                    pixmap,
                    line_rect,
                    to_skia_color(color, eff_opacity),
                    transform,
                    mask,
                );
            }
        }

        // Deterministic fallback glyphs when headless container has zero system fonts installed.
        if !drew_any {
            let step = (size * 0.55).max(3.0);
            let mut cursor_x = bounds.x;
            for ch in content.chars() {
                if !ch.is_whitespace() {
                    let g = Rect::new(cursor_x, bounds.y + size * 0.15, step * 0.7, size * 0.7);
                    fill_solid_rect(
                        pixmap,
                        g,
                        to_skia_color(color, eff_opacity),
                        transform,
                        mask,
                    );
                }
                cursor_x += step;
            }
        }
    }
}

fn map_weight(w: FontWeight) -> Weight {
    match w {
        FontWeight::Thin => Weight::THIN,
        FontWeight::ExtraLight => Weight::EXTRA_LIGHT,
        FontWeight::Light => Weight::LIGHT,
        FontWeight::Normal => Weight::NORMAL,
        FontWeight::Medium => Weight::MEDIUM,
        FontWeight::SemiBold => Weight::SEMIBOLD,
        FontWeight::Bold => Weight::BOLD,
        FontWeight::ExtraBold => Weight::EXTRA_BOLD,
        FontWeight::Black => Weight::BLACK,
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_glyph_image(
    pixmap: &mut Pixmap,
    gx: i32,
    gy: i32,
    gw: u32,
    gh: u32,
    data: &[u8],
    content: SwashContent,
    color: Color,
    alpha_scale: f32,
    mask: Option<&Mask>,
) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let mask_bytes = mask.map(Mask::data);
    let dst = pixmap.data_mut();

    for row in 0..gh as i32 {
        let py = gy + row;
        if py < 0 || py >= ph {
            continue;
        }
        for col in 0..gw as i32 {
            let px = gx + col;
            if px < 0 || px >= pw {
                continue;
            }
            let src_idx = (row as usize) * (gw as usize) + (col as usize);
            let (sr, sg, sb, sa) = match content {
                SwashContent::Mask => {
                    let cov = f32::from(*data.get(src_idx).unwrap_or(&0)) / 255.0;
                    (color.r, color.g, color.b, cov * alpha_scale)
                }
                SwashContent::SubpixelMask => {
                    let base = src_idx * 4;
                    let cov = (u16::from(*data.get(base).unwrap_or(&0))
                        + u16::from(*data.get(base + 1).unwrap_or(&0))
                        + u16::from(*data.get(base + 2).unwrap_or(&0)))
                        as f32
                        / (3.0 * 255.0);
                    (color.r, color.g, color.b, cov * alpha_scale)
                }
                SwashContent::Color => {
                    let base = src_idx * 4;
                    let r = *data.get(base).unwrap_or(&0);
                    let g = *data.get(base + 1).unwrap_or(&0);
                    let b = *data.get(base + 2).unwrap_or(&0);
                    let a = f32::from(*data.get(base + 3).unwrap_or(&0)) / 255.0;
                    (r, g, b, a * alpha_scale)
                }
            };
            if sa <= 0.0 {
                continue;
            }
            let dst_pixel_idx = (py as usize) * (pw as usize) + (px as usize);
            let clip_cov = mask_bytes
                .and_then(|m| m.get(dst_pixel_idx).copied())
                .map_or(1.0, |v| f32::from(v) / 255.0);
            let a = (sa * clip_cov).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }

            let off = dst_pixel_idx * 4;
            let inv = 1.0 - a;
            // tiny-skia pixmap stores premultiplied RGBA8.
            let out_r = (f32::from(sr) * a + f32::from(dst[off]) * inv).round();
            let out_g = (f32::from(sg) * a + f32::from(dst[off + 1]) * inv).round();
            let out_b = (f32::from(sb) * a + f32::from(dst[off + 2]) * inv).round();
            let out_a = (255.0 * a + f32::from(dst[off + 3]) * inv).round();
            dst[off] = out_r.clamp(0.0, 255.0) as u8;
            dst[off + 1] = out_g.clamp(0.0, 255.0) as u8;
            dst[off + 2] = out_b.clamp(0.0, 255.0) as u8;
            dst[off + 3] = out_a.clamp(0.0, 255.0) as u8;
        }
    }
}
