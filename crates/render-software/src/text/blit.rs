//! Dual-channel CPU glyph blitters onto premultiplied `tiny_skia::Pixmap`:
//! - `blit_mask_r8`: tints `R8` coverage masks by foreground `Color`.
//! - `blit_color_rgba8`: preserves native `RGBA8` emoji/symbol colors without tinting.

use ironside_core::style::Color;
use tiny_skia::{Mask, Pixmap};

#[allow(clippy::too_many_arguments)]
pub(super) fn blit_mask_r8(
    pixmap: &mut Pixmap,
    gx: i32,
    gy: i32,
    gw: u32,
    gh: u32,
    alpha_r8: &[u8],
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
            let cov = f32::from(*alpha_r8.get(src_idx).unwrap_or(&0)) / 255.0;
            blend_over_premul(
                dst,
                mask_bytes,
                pw,
                px,
                py,
                color.r,
                color.g,
                color.b,
                cov * alpha_scale,
            );
        }
    }
}

/// Blits an `RGBA8` full-color glyph directly in native colors (never foreground-tinted).
#[allow(clippy::too_many_arguments)]
pub(super) fn blit_color_rgba8(
    pixmap: &mut Pixmap,
    gx: i32,
    gy: i32,
    gw: u32,
    gh: u32,
    rgba8: &[u8],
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
            let base = ((row as usize) * (gw as usize) + (col as usize)) * 4;
            let r = *rgba8.get(base).unwrap_or(&0);
            let g = *rgba8.get(base + 1).unwrap_or(&0);
            let b = *rgba8.get(base + 2).unwrap_or(&0);
            let a = f32::from(*rgba8.get(base + 3).unwrap_or(&0)) / 255.0;
            blend_over_premul(dst, mask_bytes, pw, px, py, r, g, b, a * alpha_scale);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_over_premul(
    dst: &mut [u8],
    mask_bytes: Option<&[u8]>,
    pw: i32,
    px: i32,
    py: i32,
    sr: u8,
    sg: u8,
    sb: u8,
    sa: f32,
) {
    if sa <= 0.0 {
        return;
    }
    let dst_pixel_idx = (py as usize) * (pw as usize) + (px as usize);
    let clip_cov = mask_bytes
        .and_then(|m| m.get(dst_pixel_idx).copied())
        .map_or(1.0, |v| f32::from(v) / 255.0);
    let a = (sa * clip_cov).clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let off = dst_pixel_idx * 4;
    let inv = 1.0 - a;
    dst[off] = (f32::from(sr) * a + f32::from(dst[off]) * inv)
        .round()
        .clamp(0.0, 255.0) as u8;
    dst[off + 1] = (f32::from(sg) * a + f32::from(dst[off + 1]) * inv)
        .round()
        .clamp(0.0, 255.0) as u8;
    dst[off + 2] = (f32::from(sb) * a + f32::from(dst[off + 2]) * inv)
        .round()
        .clamp(0.0, 255.0) as u8;
    dst[off + 3] = (255.0 * a + f32::from(dst[off + 3]) * inv)
        .round()
        .clamp(0.0, 255.0) as u8;
}
