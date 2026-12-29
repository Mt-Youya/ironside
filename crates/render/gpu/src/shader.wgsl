const MAX_ROUNDED_CLIPS: u32 = 7u;

struct RoundedClip {
    rect: vec4<f32>,   // physical px: x, y, w, h
    radii: vec4<f32>,  // physical px: tl, tr, br, bl
}

struct ClipUniform {
    count: vec4<u32>,  // .x = active rounded clip count (0..=7)
    clips: array<RoundedClip, 7>,
}

@group(0) @binding(0)
var<uniform> clip_uniform: ClipUniform;

// Signed distance to a rounded box with independent 4-corner radii:
// radii = (top_left, top_right, bottom_right, bottom_left).
fn sd_rounded_box_4(p: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let r_top = select(radii.x, radii.y, p.x > 0.0);
    let r_bot = select(radii.w, radii.z, p.x > 0.0);
    let r = clamp(select(r_top, r_bot, p.y > 0.0), 0.0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

// Intersects all active rounded-corner clip regions at framebuffer physical pixel `px`.
fn evaluate_rounded_clips(px: vec2<f32>) -> f32 {
    let count = min(clip_uniform.count.x, MAX_ROUNDED_CLIPS);
    var alpha = 1.0;
    for (var i = 0u; i < count; i = i + 1u) {
        let c = clip_uniform.clips[i];
        if c.rect.z <= 0.0 || c.rect.w <= 0.0 {
            return 0.0;
        }
        let half = c.rect.zw * 0.5;
        let p = px - (c.rect.xy + half);
        let d = sd_rounded_box_4(p, half, c.radii);
        alpha = min(alpha, clamp(0.5 - d, 0.0, 1.0));
        if alpha <= 0.0 {
            return 0.0;
        }
    }
    return alpha;
}

// Exact IEC 61966-2-1 sRGB EOTF used for premultiplied sRGB vector textures on sRGB targets.
fn srgb_to_linear_channel(c: f32) -> f32 {
    let clamped = clamp(c, 0.0, 1.0);
    if clamped <= 0.04045 {
        return clamped / 12.92;
    }
    return pow((clamped + 0.055) / 1.055, 2.4);
}

fn srgb_to_linear_vec3(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(srgb_to_linear_channel(rgb.r), srgb_to_linear_channel(rgb.g), srgb_to_linear_channel(rgb.b));
}

fn quad_corner(i: u32) -> vec2<f32> {
    return vec2<f32>(select(0.0, 1.0, i == 1u || i == 4u || i == 5u), select(0.0, 1.0, i == 2u || i == 3u || i == 5u));
}

fn px_to_ndc(px: vec2<f32>, viewport: vec2<f32>) -> vec4<f32> {
    return vec4<f32>((px.x / viewport.x) * 2.0 - 1.0, 1.0 - (px.y / viewport.y) * 2.0, 0.0, 1.0);
}

// Smooth Gaussian error-function approximation for analytical SDF box shadows.
fn approx_erf(x: f32) -> f32 {
    let s = sign(x);
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * exp(-a * a);
    return s * y;
}

// Clockwise perimeter distance from top-left along the nearest rectangle edge.
fn rect_perimeter_pos(local_pos: vec2<f32>, size: vec2<f32>) -> f32 {
    let d_top = local_pos.y;
    let d_bottom = size.y - local_pos.y;
    let d_left = local_pos.x;
    let d_right = size.x - local_pos.x;
    let min_v = min(d_top, d_bottom);
    let min_h = min(d_left, d_right);
    if min_v <= min_h {
        if d_top <= d_bottom {
            return local_pos.x;
        }
        return size.x + size.y + (size.x - local_pos.x);
    }
    if d_right <= d_left {
        return size.x + local_pos.y;
    }
    return 2.0 * size.x + size.y + (size.y - local_pos.y);
}

struct RectInstance {
    @location(0) rect: vec4<f32>,         // physical pixels: x, y, width, height
    @location(1) fill_color: vec4<f32>,   // solid fill / gradient start / shadow color
    @location(2) border_color: vec4<f32>, // border color / gradient end / inset hole
    @location(3) radii: vec4<f32>,        // 4-corner radii: tl, tr, br, bl (physical px)
    @location(4) params: vec4<f32>,       // border_width_or_blur, mode (0..4), vp_w, vp_h
    @location(5) extra: vec4<f32>,        // mode-specific x, y, reserved, rot_rad
}

struct RectVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) fill_color: vec4<f32>,
    @location(3) border_color: vec4<f32>,
    @location(4) radii: vec4<f32>,
    @location(5) params: vec4<f32>,       // border_width_or_blur, mode, extra.x, extra.y
}

@vertex
fn vs_rect(
    @builtin(vertex_index) vertex_index: u32,
    inst: RectInstance,
) -> RectVertexOutput {
    let unit = quad_corner(vertex_index);
    let local = unit * inst.rect.zw;
    let center = inst.rect.xy + inst.rect.zw * 0.5;
    let rel = local - inst.rect.zw * 0.5;
    let angle = inst.extra.w;
    var px: vec2<f32>;
    if inst.params.y > 4.5 {
        let raw_px = inst.rect.xy + local;
        px = vec2<f32>(
            inst.border_color.x * raw_px.x + inst.border_color.z * raw_px.y + inst.extra.x,
            inst.border_color.y * raw_px.x + inst.border_color.w * raw_px.y + inst.extra.y,
        );
    } else if abs(angle) > 1e-5 {
        let c = cos(angle);
        let s = sin(angle);
        px = center + vec2<f32>(rel.x * c - rel.y * s, rel.x * s + rel.y * c);
    } else {
        px = inst.rect.xy + local;
    }

    var out: RectVertexOutput;
    out.clip_position = px_to_ndc(px, inst.params.zw);
    out.local_pos = local;
    out.size = inst.rect.zw;
    out.fill_color = inst.fill_color;
    out.border_color = inst.border_color;
    out.radii = inst.radii;
    out.params = vec4<f32>(inst.params.x, inst.params.y, inst.extra.x, inst.extra.y);
    return out;
}

@fragment
fn fs_rect(in: RectVertexOutput) -> @location(0) vec4<f32> {
    let clip_a = evaluate_rounded_clips(in.clip_position.xy);
    if clip_a <= 0.0 {
        discard;
    }

    let half_size = in.size * 0.5;
    let p = in.local_pos - half_size;
    let mode = in.params.y;

    // Mode 5: Arbitrary 2D-affine solid rounded rectangle (text decorations & span backgrounds).
    if mode > 4.5 {
        let d = sd_rounded_box_4(p, half_size, in.radii);
        let outer_alpha = clamp(0.5 - d, 0.0, 1.0);
        let final_alpha = in.fill_color.a * outer_alpha * clip_a;
        if final_alpha <= 0.0 {
            discard;
        }
        return vec4<f32>(in.fill_color.rgb, final_alpha);
    }

    // Mode 4: Analytical Gaussian SDF inward/inset shadow clipped strictly inside the 4-corner box.
    if mode > 3.5 {
        let d_outer = sd_rounded_box_4(p, half_size, in.radii);
        let outer_alpha = clamp(0.5 - d_outer, 0.0, 1.0);
        if outer_alpha <= 0.0 {
            discard;
        }
        let offset = in.border_color.xy;
        let hole_half = in.border_color.zw;
        let spread = in.params.z;
        let blur = max(in.params.x, 0.0);
        let hole_radii = max(in.radii - vec4<f32>(spread), vec4<f32>(0.0));
        let d_hole = sd_rounded_box_4(p - offset, hole_half, hole_radii);
        var coverage: f32;
        if blur <= 0.5 {
            coverage = clamp(0.5 + d_hole, 0.0, 1.0);
        } else {
            let sigma = max(blur * 0.5, 0.5);
            coverage = 0.5 * (1.0 + approx_erf(d_hole / (sigma * 1.41421356)));
        }
        let final_alpha = in.fill_color.a * coverage * outer_alpha * clip_a;
        if final_alpha <= 0.001 {
            discard;
        }
        return vec4<f32>(in.fill_color.rgb, final_alpha);
    }

    // Mode 3: Smooth fragment-shader radial gradient with 4-corner SDF clipping.
    if mode > 2.5 {
        let d = sd_rounded_box_4(p, half_size, in.radii);
        let outer_alpha = clamp(0.5 - d, 0.0, 1.0);
        if outer_alpha <= 0.0 {
            discard;
        }
        let center_px = in.params.zw * in.size;
        let max_dx = max(center_px.x, in.size.x - center_px.x);
        let max_dy = max(center_px.y, in.size.y - center_px.y);
        let max_dist = max(length(vec2<f32>(max_dx, max_dy)), 1e-4);
        let t = clamp(length(in.local_pos - center_px) / max_dist, 0.0, 1.0);
        let grad_color = mix(in.fill_color, in.border_color, t);
        let final_alpha = grad_color.a * outer_alpha * clip_a;
        if final_alpha <= 0.0 {
            discard;
        }
        return vec4<f32>(grad_color.rgb, final_alpha);
    }

    // Mode 2: Analytical Gaussian SDF BoxShadow.
    if mode > 1.5 {
        let inner_half = in.params.zw;
        let blur = max(in.params.x, 0.0);
        let d = sd_rounded_box_4(p, inner_half, in.radii);
        var coverage: f32;
        if blur <= 0.5 {
            coverage = clamp(0.5 - d, 0.0, 1.0);
        } else {
            let sigma = max(blur * 0.5, 0.5);
            coverage = 0.5 * (1.0 - approx_erf(d / (sigma * 1.41421356)));
        }
        let final_alpha = in.fill_color.a * coverage * clip_a;
        if final_alpha <= 0.001 {
            discard;
        }
        return vec4<f32>(in.fill_color.rgb, final_alpha);
    }

    let d = sd_rounded_box_4(p, half_size, in.radii);
    let outer_alpha = clamp(0.5 - d, 0.0, 1.0);
    if outer_alpha <= 0.0 {
        discard;
    }

    // Mode 1: Arbitrary-angle smooth linear gradient with 4-corner SDF clipping.
    if mode > 0.5 {
        let dir = in.params.zw;
        let extent = abs(dir.x) * half_size.x + abs(dir.y) * half_size.y;
        let proj = dot(p, dir);
        let t = select(0.5, clamp((proj + extent) / max(2.0 * extent, 1e-4), 0.0, 1.0), extent > 1e-4);
        let grad_color = mix(in.fill_color, in.border_color, t);
        let final_alpha = grad_color.a * outer_alpha * clip_a;
        if final_alpha <= 0.0 {
            discard;
        }
        return vec4<f32>(grad_color.rgb, final_alpha);
    }

    // Mode 0: Solid 4-corner rounded rectangle + crisp border (Solid/Dashed/Dotted/Double).
    var color = in.fill_color;
    let border_width = in.params.x;
    if border_width > 0.0 && in.border_color.a > 0.0 {
        let inner_d = d + border_width;
        var border_mix = clamp(inner_d + 0.5, 0.0, 1.0);
        let border_style = in.params.z;
        if border_style > 0.5 {
            if border_style > 2.5 {
                // Double: two concentric strokes (outer third + inner third, transparent middle third).
                let third = border_width / 3.0;
                let outer_stroke = clamp(d + third + 0.5, 0.0, 1.0);
                let inner_outer = clamp(-2.0 * third - d + 0.5, 0.0, 1.0);
                let inner_inner = clamp(inner_d + 0.5, 0.0, 1.0);
                border_mix = max(outer_stroke, min(inner_outer, inner_inner));
            } else {
                let dpi = select(in.params.w, 1.0, in.params.w <= 0.0);
                let is_dotted = border_style > 1.5;
                let dash_len = select(8.0, 2.0, is_dotted) * dpi;
                let gap_len = select(5.0, 4.0, is_dotted) * dpi;
                let period = dash_len + gap_len;
                let perim = rect_perimeter_pos(in.local_pos, in.size);
                let phase = perim - floor(perim / period) * period;
                border_mix = border_mix * select(0.0, 1.0, phase < dash_len);
            }
        }
        if in.fill_color.a <= 0.0 {
            color = vec4<f32>(in.border_color.rgb, in.border_color.a * border_mix);
        } else {
            color = mix(in.fill_color, in.border_color, border_mix);
        }
    }

    let final_alpha = color.a * outer_alpha * clip_a;
    if final_alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(color.rgb, final_alpha);
}

// Dual-channel glyph atlas (ADR-0036 §2):
// - Monochrome mask pages use `R8Unorm` (coverage in `.r`, tinted by `in.color.rgb`).
// - Full-color emoji/symbol pages use `Rgba8Unorm(Srgb)` (native colors in `.rgb`, never tinted).
@group(1) @binding(0)
var glyph_atlas_tex: texture_2d<f32>;

@group(1) @binding(1)
var glyph_atlas_sampler: sampler;

struct GlyphInstance {
    @location(0) rect: vec4<f32>,   // physical pixels: x, y, width, height
    @location(1) uv: vec4<f32>,     // normalized atlas UVs: u0, v0, u1, v1
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>, // viewport_w, viewport_h, tx_phys, ty_phys
    @location(4) affine: vec4<f32>, // 2x2 affine linear matrix: a, b, c, d
}

struct GlyphVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vs_glyph(
    @builtin(vertex_index) vertex_index: u32,
    inst: GlyphInstance,
) -> GlyphVertexOutput {
    let unit = quad_corner(vertex_index);
    let local_px = inst.rect.xy + unit * inst.rect.zw;
    let px = vec2<f32>(
        inst.affine.x * local_px.x + inst.affine.z * local_px.y + inst.params.z,
        inst.affine.y * local_px.x + inst.affine.w * local_px.y + inst.params.w,
    );

    var out: GlyphVertexOutput;
    out.clip_position = px_to_ndc(px, inst.params.xy);
    out.uv = mix(inst.uv.xy, inst.uv.zw, unit);
    out.color = inst.color;
    return out;
}

@fragment
fn fs_glyph_mask(in: GlyphVertexOutput) -> @location(0) vec4<f32> {
    let clip_a = evaluate_rounded_clips(in.clip_position.xy);
    if clip_a <= 0.0 {
        discard;
    }
    let sample = textureSample(glyph_atlas_tex, glyph_atlas_sampler, in.uv);
    let alpha = sample.r * in.color.a * clip_a;
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(in.color.rgb, alpha);
}

@fragment
fn fs_glyph_color(in: GlyphVertexOutput) -> @location(0) vec4<f32> {
    let clip_a = evaluate_rounded_clips(in.clip_position.xy);
    if clip_a <= 0.0 {
        discard;
    }
    let sample = textureSample(glyph_atlas_tex, glyph_atlas_sampler, in.uv);
    let alpha = sample.a * in.color.a * clip_a;
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(sample.rgb, alpha);
}

@group(1) @binding(0)
var image_tex: texture_2d<f32>;

@group(1) @binding(1)
var image_sampler: sampler;

struct ImageInstance {
    @location(0) rect: vec4<f32>,   // physical pixels: x, y, width, height
    @location(1) uv: vec4<f32>,     // normalized UVs: u0, v0, u1, v1
    @location(2) params: vec4<f32>, // viewport_w, viewport_h, alpha_mode (0=straight,1=pm_linear,2=pm_srgb_to_linear), opacity
}

struct ImageVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha_mode: f32,
    @location(2) opacity: f32,
}

@vertex
fn vs_image(
    @builtin(vertex_index) vertex_index: u32,
    inst: ImageInstance,
) -> ImageVertexOutput {
    let unit = quad_corner(vertex_index);
    let px = inst.rect.xy + unit * inst.rect.zw;

    var out: ImageVertexOutput;
    out.clip_position = px_to_ndc(px, inst.params.xy);
    out.uv = mix(inst.uv.xy, inst.uv.zw, unit);
    out.alpha_mode = inst.params.z;
    out.opacity = inst.params.w;
    return out;
}

// Outputs premultiplied RGBA to match PREMULTIPLIED_ALPHA_BLENDING on the image pipeline.
@fragment
fn fs_image(in: ImageVertexOutput) -> @location(0) vec4<f32> {
    let clip_a = evaluate_rounded_clips(in.clip_position.xy);
    if clip_a <= 0.0 {
        discard;
    }
    let sampled = textureSample(image_tex, image_sampler, in.uv);
    let mask = in.opacity * clip_a;
    let alpha = sampled.a * mask;
    if alpha <= 0.0 {
        discard;
    }
    if in.alpha_mode > 1.5 {
        // Premultiplied sRGB vector texture rendered onto an sRGB target: unpremultiply, decode to
        // linear light, and re-premultiply in linear space so edges blend without darkening.
        let straight = clamp(sampled.rgb / max(sampled.a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0));
        let linear_rgb = srgb_to_linear_vec3(straight);
        return vec4<f32>(linear_rgb * alpha, alpha);
    }
    if in.alpha_mode > 0.5 {
        return vec4<f32>(sampled.rgb * mask, alpha);
    }
    return vec4<f32>(sampled.rgb * alpha, alpha);
}

@group(1) @binding(0)
var layer_tex: texture_2d<f32>;

@group(1) @binding(1)
var layer_sampler: sampler;

@group(1) @binding(2)
var backdrop_orig_tex: texture_2d<f32>;

struct LayerInstance {
    @location(0) rect: vec4<f32>,   // physical px: x, y, w, h
    @location(1) radii: vec4<f32>,  // 4-corner radii: tl, tr, br, bl (physical px)
    @location(2) params: vec4<f32>, // vp_w, vp_h, opacity, blur_step
    @location(3) extra: vec4<f32>,  // dir_x, dir_y, texel_w, texel_h
}

struct LayerVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) radii: vec4<f32>,
    @location(4) params: vec4<f32>, // opacity, blur_step, dir_x, dir_y
    @location(5) texel: vec2<f32>,  // texel_w, texel_h
}

@vertex
fn vs_layer(
    @builtin(vertex_index) vertex_index: u32,
    inst: LayerInstance,
) -> LayerVertexOutput {
    let unit = quad_corner(vertex_index);
    let local = unit * inst.rect.zw;
    let px = inst.rect.xy + local;

    var out: LayerVertexOutput;
    out.clip_position = px_to_ndc(px, inst.params.xy);
    out.uv = vec2<f32>(px.x / inst.params.x, px.y / inst.params.y);
    out.local_pos = local;
    out.size = inst.rect.zw;
    out.radii = inst.radii;
    out.params = vec4<f32>(inst.params.z, inst.params.w, inst.extra.x, inst.extra.y);
    out.texel = inst.extra.zw;
    return out;
}

// 9-tap separable Gaussian / Kawase blur pass along (dir_x, dir_y) * blur_step.
@fragment
fn fs_blur(in: LayerVertexOutput) -> @location(0) vec4<f32> {
    let step_uv = vec2<f32>(in.params.z, in.params.w) * in.texel * in.params.y;
    var acc = textureSample(layer_tex, layer_sampler, in.uv) * 0.204164;
    acc += (textureSample(layer_tex, layer_sampler, in.uv + step_uv * 1.0)
          + textureSample(layer_tex, layer_sampler, in.uv - step_uv * 1.0)) * 0.180174;
    acc += (textureSample(layer_tex, layer_sampler, in.uv + step_uv * 2.0)
          + textureSample(layer_tex, layer_sampler, in.uv - step_uv * 2.0)) * 0.123832;
    acc += (textureSample(layer_tex, layer_sampler, in.uv + step_uv * 3.0)
          + textureSample(layer_tex, layer_sampler, in.uv - step_uv * 3.0)) * 0.066282;
    acc += (textureSample(layer_tex, layer_sampler, in.uv + step_uv * 4.0)
          + textureSample(layer_tex, layer_sampler, in.uv - step_uv * 4.0)) * 0.027630;
    return acc;
}

// Blits premultiplied offscreen layer multiplied by opacity and 4-corner rounded-rect clip.
@fragment
fn fs_composite(in: LayerVertexOutput) -> @location(0) vec4<f32> {
    let clip_a = evaluate_rounded_clips(in.clip_position.xy);
    if clip_a <= 0.0 {
        discard;
    }
    let half_size = in.size * 0.5;
    let p = in.local_pos - half_size;
    let d = sd_rounded_box_4(p, half_size, in.radii);
    let mask = clamp(0.5 - d, 0.0, 1.0) * clip_a;
    if mask <= 0.0 {
        discard;
    }
    let use_texel = in.texel.x > 0.0 && in.texel.y > 0.0;
    let safe_texel = max(in.texel, vec2<f32>(1.0, 1.0));
    let sample_uv = select(in.uv, in.clip_position.xy / safe_texel, use_texel);
    let sampled = textureSample(layer_tex, layer_sampler, sample_uv);
    let out_color = sampled * (in.params.x * mask);
    if out_color.a <= 0.0 {
        discard;
    }
    return out_color;
}

// Replaces backdrop inside 4-corner rounded rect with blurred ROI snapshot, preserving edges.
@fragment
fn fs_backdrop(in: LayerVertexOutput) -> @location(0) vec4<f32> {
    let clip_a = evaluate_rounded_clips(in.clip_position.xy);
    let half_size = in.size * 0.5;
    let p = in.local_pos - half_size;
    let d = sd_rounded_box_4(p, half_size, in.radii);
    let mask = clamp(0.5 - d, 0.0, 1.0) * clip_a * in.params.x;
    let use_roi = in.texel.x > 0.0 && in.texel.y > 0.0;
    let safe_texel = max(in.texel, vec2<f32>(1.0, 1.0));
    let sample_uv = select(
        in.uv,
        clamp((in.clip_position.xy - in.params.zw) / safe_texel, vec2<f32>(0.0), vec2<f32>(1.0)),
        use_roi,
    );
    let orig = textureSample(backdrop_orig_tex, layer_sampler, sample_uv);
    let blurred = textureSample(layer_tex, layer_sampler, sample_uv);
    return mix(orig, blurred, mask);
}

// Native GPU-tessellated vector triangle pipeline (solid + 2..=8 stop linear/radial gradients,
// MSAA-compatible, clipped by group 0 rounded-rect stack).
const MAX_VECTOR_GRADIENT_STOPS: u32 = 8u;

struct VectorGradientUniform {
    // .x = mode (0=solid, 1=linear, 2=radial), .y = stop_count (2..=8), .z = spread (0=clamp, 1=repeat, 2=reflect)
    header: vec4<u32>,
    // linear: (start_x, start_y, end_x, end_y) physical px; radial: (center_x, center_y, radius_px, 0)
    geom: vec4<f32>,
    stop_colors: array<vec4<f32>, 8>,
    stop_offsets: array<vec4<f32>, 2>,
}

@group(1) @binding(0)
var<uniform> vector_gradient: VectorGradientUniform;

struct VectorVertex {
    @location(0) ndc_pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) local_pos: vec2<f32>,
}

struct VectorVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local_pos: vec2<f32>,
}

fn apply_gradient_spread(t: f32, spread: u32) -> f32 {
    if spread == 1u {
        return fract(t);
    }
    if spread == 2u {
        let m = t - 2.0 * floor(t * 0.5);
        return select(2.0 - m, m, m <= 1.0);
    }
    return clamp(t, 0.0, 1.0);
}

fn gradient_stop_offset(idx: u32) -> f32 {
    let v = vector_gradient.stop_offsets[idx >> 2u];
    let lane = idx & 3u;
    if lane == 0u {
        return v.x;
    }
    if lane == 1u {
        return v.y;
    }
    if lane == 2u {
        return v.z;
    }
    return v.w;
}

fn sample_vector_gradient(local_pos: vec2<f32>) -> vec4<f32> {
    let mode = vector_gradient.header.x;
    var raw_t = 0.0;
    if mode == 1u {
        let start = vector_gradient.geom.xy;
        let end = vector_gradient.geom.zw;
        let delta = end - start;
        let len_sq = dot(delta, delta);
        raw_t = select(0.0, dot(local_pos - start, delta) / len_sq, len_sq > 1e-6);
    } else {
        let center = vector_gradient.geom.xy;
        let radius = max(vector_gradient.geom.z, 1e-4);
        raw_t = length(local_pos - center) / radius;
    }
    let t = apply_gradient_spread(raw_t, vector_gradient.header.z);
    let count = clamp(vector_gradient.header.y, 2u, MAX_VECTOR_GRADIENT_STOPS);
    var color = vector_gradient.stop_colors[0];
    var prev_off = gradient_stop_offset(0u);
    if t <= prev_off {
        return color;
    }
    for (var i = 1u; i < count; i = i + 1u) {
        let next_off = gradient_stop_offset(i);
        let next_color = vector_gradient.stop_colors[i];
        if t <= next_off {
            let span = max(next_off - prev_off, 1e-5);
            let frac = clamp((t - prev_off) / span, 0.0, 1.0);
            return mix(color, next_color, frac);
        }
        color = next_color;
        prev_off = next_off;
    }
    return color;
}

@vertex
fn vs_vector(v: VectorVertex) -> VectorVertexOutput {
    var out: VectorVertexOutput;
    out.clip_position = vec4<f32>(v.ndc_pos, 0.0, 1.0);
    out.color = v.color;
    out.local_pos = v.local_pos;
    return out;
}

@fragment
fn fs_vector(in: VectorVertexOutput) -> @location(0) vec4<f32> {
    let clip_a = evaluate_rounded_clips(in.clip_position.xy);
    if clip_a <= 0.0 {
        discard;
    }
    var base = in.color;
    if vector_gradient.header.x != 0u {
        base = sample_vector_gradient(in.local_pos);
    }
    let alpha = base.a * clip_a;
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(base.rgb, alpha);
}
