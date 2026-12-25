use ironside_core::geometry::{Rect, Transform};
use ironside_core::scene::{DrawCall, RenderScene};
use ironside_core::style::CornerRadii;

use super::bounds::{expand, intersect, path_aabb, shadow_aabb, text_aabb, transform_aabb};

const AA_PAD: f32 = 1.0;

pub(super) struct Entry<'a> {
    scene: &'a RenderScene,
    idx: usize,
    clip_ctx: u64,
    layer_ctx: u64,
    bounds: Option<Rect<f32>>,
}

fn same(a: &Entry<'_>, b: &Entry<'_>) -> bool {
    let (sa, sb, ia, ib) = (a.scene, b.scene, a.idx, b.idx);
    a.clip_ctx == b.clip_ctx
        && a.layer_ctx == b.layer_ctx
        && sa.draw_calls[ia] == sb.draw_calls[ib]
        && sa.text_modifiers_for(ia) == sb.text_modifiers_for(ib)
        && sa.text_style_for(ia) == sb.text_style_for(ib)
        && sa.corner_radii_for(ia) == sb.corner_radii_for(ib)
        && sa.opacity_for(ia) == sb.opacity_for(ib)
        && sa.draw_transform_for(ia) == sb.draw_transform_for(ib)
        && sa.image_uv_for(ia) == sb.image_uv_for(ib)
        && sa.gradient_stops_for(ia) == sb.gradient_stops_for(ib)
        && sa.path_fill_for(ia) == sb.path_fill_for(ib)
}

pub(super) fn analyze_scene(
    scene: &RenderScene,
    vp: Rect<f32>,
) -> (Vec<Entry<'_>>, Vec<(Rect<f32>, f32)>) {
    let mut items = Vec::with_capacity(scene.draw_calls.len());
    let mut clips: Vec<(Option<Rect<f32>>, u64)> = vec![(Some(vp), 0)];
    let mut layers = vec![0u64];
    let mut blurs = Vec::new();

    for (idx, call) in scene.draw_calls.iter().enumerate() {
        let (active_clip, clip_ctx) = clips.last().copied().unwrap_or((Some(vp), 0));
        let layer_ctx = layers.last().copied().unwrap_or(0);
        let tr = scene.draw_transform_for(idx);
        let rad = scene.corner_radii_for(idx);
        let clip_rect = (clips.len() > 1).then_some(active_clip).flatten();

        let raw = match call {
            DrawCall::PushClip(c) => {
                let nxt = active_clip
                    .and_then(|a| transform_aabb(c.rect, tr).and_then(|r| intersect(a, r)));
                let v = [
                    c.rect.x,
                    c.rect.y,
                    c.rect.width,
                    c.rect.height,
                    c.corner_radius,
                ];
                clips.push((nxt, hash_ctx(clip_ctx, &v, rad, tr)));
                nxt
            }
            DrawCall::PopClip => {
                if clips.len() > 1 {
                    clips.pop();
                }
                None
            }
            DrawCall::PushLayer {
                rect: r,
                opacity,
                backdrop_blur: bl,
                corner_radius,
            } => {
                let base = transform_aabb(*r, tr).unwrap_or(vp);
                let b = if bl.is_finite() && *bl > 0.0 {
                    *bl
                } else {
                    0.0
                };
                let pad = if b > 0.0 {
                    (b * 2.0).ceil() + 2.0
                } else {
                    AA_PAD
                };
                if b > 0.0
                    && let Some(c) = active_clip.and_then(|a| intersect(a, base))
                {
                    blurs.push((c, pad));
                }
                let op = *opacity * scene.opacity_for(idx);
                let v = [r.x, r.y, r.width, r.height, op, b, *corner_radius];
                layers.push(hash_ctx(layer_ctx, &v, rad, tr));
                active_clip.and_then(|a| intersect(a, expand(base, pad)))
            }
            DrawCall::PopLayer => {
                if layers.len() > 1 {
                    layers.pop();
                }
                None
            }
            DrawCall::Rectangle { rect, .. }
            | DrawCall::GradientRect { rect, .. }
            | DrawCall::RadialGradientRect { rect, .. }
            | DrawCall::InsetShadow { rect, .. }
            | DrawCall::Image { rect, .. }
            | DrawCall::VectorGraphic { rect, .. } => active_clip.and_then(|a| {
                transform_aabb(*rect, tr).and_then(|r| intersect(a, expand(r, AA_PAD)))
            }),
            DrawCall::BoxShadow { rect, shadow, .. } => active_clip
                .and_then(|a| shadow_aabb(*rect, *shadow, tr).and_then(|r| intersect(a, r))),
            DrawCall::Text {
                position,
                text,
                font_size,
                ..
            } => active_clip.and_then(|a| {
                let ts = scene.text_style_for(idx);
                text_aabb(*position, text, *font_size, ts, tr, clip_rect)
                    .and_then(|r| intersect(a, r))
            }),
            DrawCall::Path {
                path, stroke_width, ..
            } => active_clip
                .and_then(|a| path_aabb(path, *stroke_width, tr).and_then(|r| intersect(a, r))),
        };

        items.push(Entry {
            scene,
            idx,
            clip_ctx,
            layer_ctx,
            bounds: raw.and_then(|r| intersect(r, vp)),
        });
    }
    (items, blurs)
}

pub(super) fn diff_items(prev: &[Entry<'_>], next: &[Entry<'_>], dirty: &mut Vec<Rect<f32>>) {
    let min_len = prev.len().min(next.len());
    let (mut pre, mut suf) = (0, 0);
    while pre < min_len && same(&prev[pre], &next[pre]) {
        pre += 1;
    }
    while suf < (min_len - pre) && same(&prev[prev.len() - 1 - suf], &next[next.len() - 1 - suf]) {
        suf += 1;
    }
    let (pm, nm) = (&prev[pre..prev.len() - suf], &next[pre..next.len() - suf]);
    if pm.len() == nm.len() {
        for (a, b) in pm.iter().zip(nm.iter()).filter(|(a, b)| !same(a, b)) {
            dirty.extend(a.bounds);
            dirty.extend(b.bounds);
        }
        return;
    }
    let (mut i, mut j) = (0, 0);
    while i < pm.len() && j < nm.len() {
        if same(&pm[i], &nm[j]) {
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let dn = (1..=16).find(|&d| j + d < nm.len() && same(&pm[i], &nm[j + d]));
        let dp = (1..=16).find(|&d| i + d < pm.len() && same(&pm[i + d], &nm[j]));
        if let Some(n) = dn
            && dp.is_none_or(|p| n <= p)
        {
            dirty.extend(nm[j..j + n].iter().filter_map(|e| e.bounds));
            j += n;
        } else if let Some(p) = dp {
            dirty.extend(pm[i..i + p].iter().filter_map(|e| e.bounds));
            i += p;
        } else {
            dirty.extend(pm[i].bounds);
            dirty.extend(nm[j].bounds);
            (i, j) = (i + 1, j + 1);
        }
    }
    dirty.extend(pm[i..].iter().filter_map(|e| e.bounds));
    dirty.extend(nm[j..].iter().filter_map(|e| e.bounds));
}

fn hash_ctx(parent: u64, vals: &[f32], rad: Option<CornerRadii>, tr: Option<Transform>) -> u64 {
    let mut h = parent ^ 0xcbf2_9ce4_8422_2325;
    let mut mix = |xs: &[f32]| {
        for &v in xs {
            let bits = if v == 0.0 { 0 } else { v.to_bits() };
            h = (h ^ u64::from(bits)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(vals);
    if let Some(r) = rad {
        mix(&[1.0, r.top_left, r.top_right, r.bottom_right, r.bottom_left]);
    }
    if let Some(t) = tr {
        mix(&[2.0, t.a, t.b, t.c, t.d, t.e, t.f]);
    }
    h
}
