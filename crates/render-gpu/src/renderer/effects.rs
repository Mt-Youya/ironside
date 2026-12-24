use ironside_core::geometry::Rect;
use ironside_core::style::{BoxShadow, LinearGradient, RadialGradient};

use super::pipeline::{
    RECT_MODE_GRADIENT, RECT_MODE_INSET_SHADOW, RECT_MODE_RADIAL, RECT_MODE_SHADOW, RectInstance,
    color_to_f32_with_opacity,
};

/// Emits a single analytical Gaussian SDF rounded-box shadow quad (`RECT_MODE_SHADOW`).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_box_shadow_instances(
    rect_instances: &mut Vec<RectInstance>,
    rect: Rect<f32>,
    shadow: BoxShadow,
    radii: [f32; 4],
    opacity: f32,
    rotation_rad: f32,
    clip_rect: [f32; 4],
    clip_radius: f32,
    scale: f32,
    viewport: [f32; 2],
) -> usize {
    if rect.width <= 0.0 || rect.height <= 0.0 || shadow.color.a == 0 || opacity <= 0.0 {
        return 0;
    }
    let spread = shadow.spread_radius;
    let blur = shadow.blur_radius.max(0.0);
    let inner_w = (rect.width + spread * 2.0).max(0.0) * scale;
    let inner_h = (rect.height + spread * 2.0).max(0.0) * scale;
    if inner_w <= 0.0 || inner_h <= 0.0 {
        return 0;
    }

    // Pad outer quad by 3*sigma (~1.5*blur) so the Gaussian tail reaches near zero cleanly.
    let pad = (blur * 1.5 + 1.0) * scale;
    let quad_x = (rect.x + shadow.offset_x - spread) * scale - pad;
    let quad_y = (rect.y + shadow.offset_y - spread) * scale - pad;
    let quad_w = inner_w + pad * 2.0;
    let quad_h = inner_h + pad * 2.0;
    let spread_px = spread.max(0.0) * scale;
    let scaled_radii = [
        (radii[0] + spread_px).max(0.0),
        (radii[1] + spread_px).max(0.0),
        (radii[2] + spread_px).max(0.0),
        (radii[3] + spread_px).max(0.0),
    ];

    rect_instances.push(RectInstance {
        rect: [quad_x, quad_y, quad_w, quad_h],
        fill_color: color_to_f32_with_opacity(shadow.color, opacity),
        border_color: [0.0, 0.0, 0.0, 0.0],
        radii: scaled_radii,
        params: [blur * scale, RECT_MODE_SHADOW, viewport[0], viewport[1]],
        extra: [inner_w * 0.5, inner_h * 0.5, clip_radius, rotation_rad],
        clip_rect,
    });
    1
}

/// Emits a single true fragment-shader arbitrary-angle linear gradient quad (`RECT_MODE_GRADIENT`).
///
/// CSS gradient angle convention: `0°` = bottom-to-top `(0, -1)`, `90°` = left-to-right `(1, 0)`,
/// `180°` = top-to-bottom `(0, 1)`, `270°` = right-to-left `(-1, 0)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_gradient_instances(
    rect_instances: &mut Vec<RectInstance>,
    rect: Rect<f32>,
    gradient: LinearGradient,
    radii: [f32; 4],
    opacity: f32,
    rotation_rad: f32,
    clip_rect: [f32; 4],
    clip_radius: f32,
    scale: f32,
    viewport: [f32; 2],
) -> usize {
    if rect.width <= 0.0 || rect.height <= 0.0 || opacity <= 0.0 {
        return 0;
    }
    let rad = gradient.angle_deg.to_radians();
    let dir_x = rad.sin();
    let dir_y = -rad.cos();

    rect_instances.push(RectInstance {
        rect: [
            rect.x * scale,
            rect.y * scale,
            rect.width * scale,
            rect.height * scale,
        ],
        fill_color: color_to_f32_with_opacity(gradient.start, opacity),
        border_color: color_to_f32_with_opacity(gradient.end, opacity),
        radii,
        params: [0.0, RECT_MODE_GRADIENT, viewport[0], viewport[1]],
        extra: [dir_x, dir_y, clip_radius, rotation_rad],
        clip_rect,
    });
    1
}

/// Emits a single true fragment-shader radial gradient quad (`RECT_MODE_RADIAL`).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_radial_gradient_instances(
    rect_instances: &mut Vec<RectInstance>,
    rect: Rect<f32>,
    gradient: RadialGradient,
    radii: [f32; 4],
    opacity: f32,
    rotation_rad: f32,
    clip_rect: [f32; 4],
    clip_radius: f32,
    scale: f32,
    viewport: [f32; 2],
) -> usize {
    if rect.width <= 0.0 || rect.height <= 0.0 || opacity <= 0.0 {
        return 0;
    }
    let cx = if gradient.center.0.is_finite() {
        gradient.center.0.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let cy = if gradient.center.1.is_finite() {
        gradient.center.1.clamp(0.0, 1.0)
    } else {
        0.5
    };

    rect_instances.push(RectInstance {
        rect: [
            rect.x * scale,
            rect.y * scale,
            rect.width * scale,
            rect.height * scale,
        ],
        fill_color: color_to_f32_with_opacity(gradient.start, opacity),
        border_color: color_to_f32_with_opacity(gradient.end, opacity),
        radii,
        params: [0.0, RECT_MODE_RADIAL, viewport[0], viewport[1]],
        extra: [cx, cy, clip_radius, rotation_rad],
        clip_rect,
    });
    1
}

/// Emits an analytical Gaussian SDF inward/inset shadow quad (`RECT_MODE_INSET_SHADOW`).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_inset_shadow_instances(
    rect_instances: &mut Vec<RectInstance>,
    rect: Rect<f32>,
    shadow: BoxShadow,
    radii: [f32; 4],
    opacity: f32,
    rotation_rad: f32,
    clip_rect: [f32; 4],
    clip_radius: f32,
    scale: f32,
    viewport: [f32; 2],
) -> usize {
    if rect.width <= 0.0 || rect.height <= 0.0 || shadow.color.a == 0 || opacity <= 0.0 {
        return 0;
    }
    let blur = shadow.blur_radius.max(0.0) * scale;
    let spread = shadow.spread_radius * scale;
    let w_px = rect.width * scale;
    let h_px = rect.height * scale;
    let hole_half_w = (w_px * 0.5 - spread).max(0.0);
    let hole_half_h = (h_px * 0.5 - spread).max(0.0);

    rect_instances.push(RectInstance {
        rect: [rect.x * scale, rect.y * scale, w_px, h_px],
        fill_color: color_to_f32_with_opacity(shadow.color, opacity),
        border_color: [
            shadow.offset_x * scale,
            shadow.offset_y * scale,
            hole_half_w,
            hole_half_h,
        ],
        radii,
        params: [blur, RECT_MODE_INSET_SHADOW, viewport[0], viewport[1]],
        extra: [spread, 0.0, clip_radius, rotation_rad],
        clip_rect,
    });
    1
}
