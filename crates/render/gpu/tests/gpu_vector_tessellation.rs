//! End-to-end headless GPU pixel readback tests for native GPU vector tessellation
//! (filled polygons, Bezier curves, stroked paths, MSAA 4x anti-aliasing, Earcut hole bridging
//! for single/multi-hole compound shapes, and GPU extended blend modes `Multiply` / `Screen`).

#![cfg(feature = "vector")]

use std::sync::Arc;

use ironside_core::geometry::{Point, Rect, Size};
use ironside_core::render::Renderer;
use ironside_core::scene::{Clip, Color, DrawCall, PathOp, RenderScene};
use ironside_core::semantic::{VectorGraphicData, VectorPrimitive};
use ironside_render_gpu::{
    BlendMode, GpuRenderer, GradientStop, PipelineCacheConfig, VectorGradient,
};

fn assert_rgba_near(actual: [u8; 4], expected: [u8; 4], tol: u8, label: &str) {
    for i in 0..4 {
        assert!(
            actual[i].abs_diff(expected[i]) <= tol,
            "{label}: channel {i} expected {expected:?}, got {actual:?}"
        );
    }
}

fn srgb_u8_to_linear(v: u8) -> f32 {
    let c = f32::from(v) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_u8(c: f32) -> u8 {
    let clamped = c.clamp(0.0, 1.0);
    let srgb = if clamped <= 0.003_130_8 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round() as u8
}

#[test]
fn gpu_native_vector_tessellation_renders_concave_polygon_curves_and_strokes() {
    let mut renderer = GpuRenderer::new_headless_msaa(4).expect("headless MSAA 4x GPU");
    assert_eq!(renderer.sample_count(), 4);

    let mut scene = RenderScene::new();

    // 1. Concave L-shaped filled polygon (tests Earcut triangulation on concave geometry).
    let concave_l = vec![
        PathOp::MoveTo(Point::new(10.0, 10.0)),
        PathOp::LineTo(Point::new(70.0, 10.0)),
        PathOp::LineTo(Point::new(70.0, 30.0)),
        PathOp::LineTo(Point::new(30.0, 30.0)),
        PathOp::LineTo(Point::new(30.0, 70.0)),
        PathOp::LineTo(Point::new(10.0, 70.0)),
        PathOp::ClosePath,
    ];
    scene.push_filled_path(
        concave_l,
        Some(Color::rgb(220, 45, 65)),
        Color::transparent(),
        0.0,
    );

    // 2. Closed Bezier dome (quadratic + cubic curves) filled in blue.
    let bezier_shape = vec![
        PathOp::MoveTo(Point::new(90.0, 60.0)),
        PathOp::QuadraticCurveTo {
            control: Point::new(130.0, 5.0),
            end: Point::new(170.0, 60.0),
        },
        PathOp::CubicCurveTo {
            control1: Point::new(170.0, 85.0),
            control2: Point::new(90.0, 85.0),
            end: Point::new(90.0, 60.0),
        },
        PathOp::ClosePath,
    ];
    scene.push_filled_path(
        bezier_shape,
        Some(Color::rgb(35, 115, 235)),
        Color::transparent(),
        0.0,
    );

    // 3. Diagonal stroked polyline (tests stroke extrusion and MSAA 4x diagonal anti-aliasing).
    let diag_stroke = vec![
        PathOp::MoveTo(Point::new(20.0, 100.0)),
        PathOp::LineTo(Point::new(160.0, 130.0)),
    ];
    scene.push_filled_path(diag_stroke, None, Color::rgb(40, 210, 95), 8.0);

    let frame = renderer
        .render_to_rgba(&scene, Size::new(200.0, 150.0), 1.0)
        .expect("render native GPU vectors");

    let stats = renderer.vector_render_stats();
    assert_eq!(
        stats.gpu_direct_hits, 3,
        "all 3 vector paths must hit native GPU tessellation"
    );
    assert_eq!(
        stats.cpu_fallback_hits, 0,
        "no CPU tiny-skia fallback expected for simple paths"
    );
    assert_eq!(
        renderer.texture_cache_stats().0,
        0,
        "native GPU vector tessellation must upload zero CPU textures"
    );
    assert_eq!(
        renderer.extended_blend_pipeline_count(),
        0,
        "default Alpha rendering must compile zero extended blend pipelines"
    );

    // Concave L-shape interior vs cutout exterior.
    assert_rgba_near(frame.pixel(20, 20), [220, 45, 65, 255], 3, "L top-left");
    assert_rgba_near(frame.pixel(55, 20), [220, 45, 65, 255], 3, "L top-right");
    assert_rgba_near(frame.pixel(20, 55), [220, 45, 65, 255], 3, "L bottom-left");
    assert_rgba_near(
        frame.pixel(55, 55),
        [0, 0, 0, 0],
        0,
        "L concave cutout must remain transparent",
    );

    // Bezier dome interior vs outside.
    assert_rgba_near(
        frame.pixel(130, 52),
        [35, 115, 235, 255],
        3,
        "Bezier interior",
    );
    assert_rgba_near(frame.pixel(130, 12), [0, 0, 0, 0], 0, "above Bezier apex");

    // Diagonal stroke center hit.
    assert_rgba_near(
        frame.pixel(90, 115),
        [40, 210, 95, 255],
        3,
        "diagonal stroke center",
    );

    // Verify MSAA 4x anti-aliasing produces intermediate alpha coverage along the diagonal edge.
    let mut partial_alpha_pixels = 0usize;
    for y in 95..140 {
        for x in 25..155 {
            let a = frame.pixel(x, y)[3];
            if a > 0 && a < 255 {
                partial_alpha_pixels += 1;
            }
        }
    }
    assert!(
        partial_alpha_pixels > 10,
        "expected MSAA 4x anti-aliased partial coverage pixels along diagonal stroke, found {partial_alpha_pixels}"
    );
}

#[test]
fn gpu_vector_graphic_hits_gpu_directly_for_compound_donut_hole() {
    let mut renderer = GpuRenderer::new_headless_msaa(4).expect("headless MSAA 4x GPU");

    // Simple SVG triangle -> direct GPU tessellation.
    let simple = Arc::new(VectorGraphicData {
        title: "SimpleTriangle".into(),
        description: None,
        view_box: [0.0, 0.0, 100.0, 100.0],
        primitives: vec![VectorPrimitive::Path {
            d: "M 50 10 L 90 90 L 10 90 Z".into(),
            fill: Some(Color::rgb(240, 160, 30).into()),
            stroke: Some(Color::rgb(20, 20, 20).into()),
            stroke_width: Some(4.0),
            stroke_linecap: None,
            stroke_linejoin: None,
            label: None,
        }],
    });

    // Compound path with inner hole -> direct GPU Earcut hole bridging (no CPU fallback).
    let donut = Arc::new(VectorGraphicData {
        title: "HoleSquare".into(),
        description: None,
        view_box: [0.0, 0.0, 100.0, 100.0],
        primitives: vec![VectorPrimitive::Path {
            d: "M 10 10 L 90 10 L 90 90 L 10 90 Z M 30 30 L 30 70 L 70 70 L 70 30 Z".into(),
            fill: Some(Color::rgb(140, 60, 220).into()),
            stroke: None,
            stroke_width: None,
            stroke_linecap: None,
            stroke_linejoin: None,
            label: None,
        }],
    });

    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::VectorGraphic {
        rect: Rect::new(0.0, 0.0, 100.0, 100.0),
        data: simple,
        current_color: Color::black(),
    });
    scene.add_draw_call(DrawCall::VectorGraphic {
        rect: Rect::new(100.0, 0.0, 100.0, 100.0),
        data: donut,
        current_color: Color::black(),
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(200.0, 100.0), 1.0)
        .expect("render native GPU compound hole SVG");

    let stats = renderer.vector_render_stats();
    assert!(
        stats.gpu_direct_hits >= 2,
        "both simple and compound-hole SVG paths must hit GPU direct, got {}",
        stats.gpu_direct_hits
    );
    assert_eq!(
        stats.cpu_fallback_hits, 0,
        "compound hole SVG path must render directly on GPU without CPU tiny-skia fallback"
    );
    assert_eq!(
        renderer.texture_cache_stats().0,
        0,
        "zero CPU textures should be uploaded for bridged compound holes"
    );

    assert_rgba_near(frame.pixel(50, 65), [240, 160, 30, 255], 4, "triangle fill");
    assert_rgba_near(
        frame.pixel(118, 50),
        [140, 60, 220, 255],
        4,
        "donut ring fill (left)",
    );
    assert_rgba_near(
        frame.pixel(182, 50),
        [140, 60, 220, 255],
        4,
        "donut ring fill (right)",
    );
    assert_rgba_near(
        frame.pixel(150, 50),
        [0, 0, 0, 0],
        0,
        "donut center hole must stay strictly transparent on GPU",
    );
}

#[test]
fn gpu_native_tessellation_handles_multi_hole_and_curved_donut() {
    let mut renderer = GpuRenderer::new_headless_msaa(4).expect("headless MSAA 4x GPU");

    // 1. Multi-hole badge (outer rect with two side-by-side square holes).
    let multi_hole = Arc::new(VectorGraphicData {
        title: "TwoHoleBadge".into(),
        description: None,
        view_box: [0.0, 0.0, 120.0, 80.0],
        primitives: vec![VectorPrimitive::Path {
            d: "M 5 5 L 115 5 L 115 75 L 5 75 Z \
                M 20 20 L 20 60 L 50 60 L 50 20 Z \
                M 70 20 L 70 60 L 100 60 L 100 20 Z"
                .into(),
            fill: Some(Color::rgb(30, 175, 160).into()),
            stroke: None,
            stroke_width: None,
            stroke_linecap: None,
            stroke_linejoin: None,
            label: None,
        }],
    });

    // 2. Curved circular donut (outer SVG arc circle CW + inner SVG arc circle CCW).
    let curved_donut = Arc::new(VectorGraphicData {
        title: "CurvedDonut".into(),
        description: None,
        view_box: [0.0, 0.0, 100.0, 100.0],
        primitives: vec![VectorPrimitive::Path {
            d: "M 90 50 A 40 40 0 1 1 10 50 A 40 40 0 1 1 90 50 Z \
                M 70 50 A 20 20 0 1 0 30 50 A 20 20 0 1 0 70 50 Z"
                .into(),
            fill: Some(Color::rgb(235, 95, 50).into()),
            stroke: None,
            stroke_width: None,
            stroke_linecap: None,
            stroke_linejoin: None,
            label: None,
        }],
    });

    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::VectorGraphic {
        rect: Rect::new(0.0, 0.0, 120.0, 80.0),
        data: multi_hole,
        current_color: Color::black(),
    });
    scene.add_draw_call(DrawCall::VectorGraphic {
        rect: Rect::new(130.0, 0.0, 100.0, 100.0),
        data: curved_donut,
        current_color: Color::black(),
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(240.0, 100.0), 1.0)
        .expect("render multi-hole and curved donut");

    let stats = renderer.vector_render_stats();
    assert_eq!(stats.gpu_direct_hits, 2);
    assert_eq!(stats.cpu_fallback_hits, 0);

    // Multi-hole badge: center bridge solid, both holes strictly transparent.
    assert_rgba_near(frame.pixel(60, 40), [30, 175, 160, 255], 3, "center pillar");
    assert_rgba_near(
        frame.pixel(35, 40),
        [0, 0, 0, 0],
        0,
        "left hole transparent",
    );
    assert_rgba_near(
        frame.pixel(85, 40),
        [0, 0, 0, 0],
        0,
        "right hole transparent",
    );

    // Curved circular donut: ring solid at all 4 quadrants, center strictly transparent.
    assert_rgba_near(
        frame.pixel(180, 20),
        [235, 95, 50, 255],
        3,
        "curved ring top",
    );
    assert_rgba_near(
        frame.pixel(180, 80),
        [235, 95, 50, 255],
        3,
        "curved ring bottom",
    );
    assert_rgba_near(
        frame.pixel(150, 50),
        [235, 95, 50, 255],
        3,
        "curved ring left",
    );
    assert_rgba_near(
        frame.pixel(210, 50),
        [235, 95, 50, 255],
        3,
        "curved ring right",
    );
    assert_rgba_near(frame.pixel(180, 50), [0, 0, 0, 0], 0, "curved donut hole");
}

#[test]
fn gpu_extended_blend_modes_multiply_and_screen_match_linear_math() {
    let mut renderer = GpuRenderer::new_headless_msaa(4).expect("headless MSAA 4x GPU");
    assert_eq!(renderer.extended_blend_pipeline_count(), 0);

    let dst_color = Color::rgb(200, 120, 80);
    let src_color = Color::rgb(100, 180, 220);

    let mut scene = RenderScene::new();
    // Call 0: solid backdrop rectangle (default Alpha).
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 160.0, 80.0),
        color: dst_color,
        corner_radius: 0.0,
        border: None,
    });
    // Call 1: Multiply-blended rectangle on the left half.
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 10.0, 60.0, 60.0),
        color: src_color,
        corner_radius: 0.0,
        border: None,
    });
    // Call 2: Screen-blended native GPU vector path on the right half.
    scene.push_filled_path(
        vec![
            PathOp::MoveTo(Point::new(90.0, 10.0)),
            PathOp::LineTo(Point::new(150.0, 10.0)),
            PathOp::LineTo(Point::new(150.0, 70.0)),
            PathOp::LineTo(Point::new(90.0, 70.0)),
            PathOp::ClosePath,
        ],
        Some(src_color),
        Color::transparent(),
        0.0,
    );

    let frame = renderer
        .render_to_rgba_with_blends(
            &scene,
            Size::new(160.0, 80.0),
            1.0,
            &[(1, BlendMode::Multiply), (2, BlendMode::Screen)],
        )
        .expect("render Multiply + Screen blend modes");

    // Only the two actually-used extended pipelines (rect Multiply + vector Screen) were compiled.
    assert_eq!(renderer.extended_blend_pipeline_count(), 2);
    assert_eq!(renderer.vector_render_stats().gpu_direct_hits, 1);

    let dst_lin = [
        srgb_u8_to_linear(dst_color.r),
        srgb_u8_to_linear(dst_color.g),
        srgb_u8_to_linear(dst_color.b),
    ];
    let src_lin = [
        srgb_u8_to_linear(src_color.r),
        srgb_u8_to_linear(src_color.g),
        srgb_u8_to_linear(src_color.b),
    ];

    let expected_multiply = [
        linear_to_srgb_u8(dst_lin[0] * src_lin[0]),
        linear_to_srgb_u8(dst_lin[1] * src_lin[1]),
        linear_to_srgb_u8(dst_lin[2] * src_lin[2]),
        255,
    ];
    let expected_screen = [
        linear_to_srgb_u8(dst_lin[0] + src_lin[0] - dst_lin[0] * src_lin[0]),
        linear_to_srgb_u8(dst_lin[1] + src_lin[1] - dst_lin[1] * src_lin[1]),
        linear_to_srgb_u8(dst_lin[2] + src_lin[2] - dst_lin[2] * src_lin[2]),
        255,
    ];

    // Unblended backdrop pixel.
    assert_rgba_near(frame.pixel(5, 5), [200, 120, 80, 255], 2, "backdrop alpha");
    // Left half: Multiply rect.
    assert_rgba_near(frame.pixel(40, 40), expected_multiply, 3, "Multiply rect");
    // Right half: Screen GPU vector.
    assert_rgba_near(frame.pixel(120, 40), expected_screen, 3, "Screen vector");
}

#[test]
fn gpu_native_vector_linear_and_radial_gradients_with_rounded_clip_and_msaa() {
    let mut renderer = GpuRenderer::new_headless_msaa(4).expect("headless MSAA 4x GPU");
    assert!(renderer.supports("vector_gradient"));
    assert!(renderer.supports("pipeline_warmup"));

    let mut scene = RenderScene::new();

    // Call 0: Rounded clip around the first gradient polygon.
    scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(10.0, 10.0, 100.0, 80.0),
        corner_radius: 18.0,
    }));
    // Call 1: 3-stop horizontal linear gradient vector path (Red -> Green -> Blue) + solid stroke.
    let rect_path = vec![
        PathOp::MoveTo(Point::new(10.0, 10.0)),
        PathOp::LineTo(Point::new(110.0, 10.0)),
        PathOp::LineTo(Point::new(110.0, 90.0)),
        PathOp::LineTo(Point::new(10.0, 90.0)),
        PathOp::ClosePath,
    ];
    scene.add_draw_call(DrawCall::Path {
        path: rect_path,
        color: Color::rgb(20, 20, 20),
        stroke_width: 4.0,
    });
    // Call 2: PopClip.
    scene.add_draw_call(DrawCall::PopClip);

    // Call 3: 2-stop radial gradient vector path (White center -> Blue rim) on a Bezier dome.
    let dome_path = vec![
        PathOp::MoveTo(Point::new(130.0, 50.0)),
        PathOp::QuadraticCurveTo {
            control: Point::new(180.0, 0.0),
            end: Point::new(230.0, 50.0),
        },
        PathOp::QuadraticCurveTo {
            control: Point::new(180.0, 100.0),
            end: Point::new(130.0, 50.0),
        },
        PathOp::ClosePath,
    ];
    scene.add_draw_call(DrawCall::Path {
        path: dome_path,
        color: Color::transparent(),
        stroke_width: 0.0,
    });

    let linear_grad = VectorGradient::linear_stops(
        Point::new(10.5, 50.0),
        Point::new(110.5, 50.0),
        vec![
            GradientStop::new(0.0, Color::rgb(255, 0, 0)),
            GradientStop::new(0.5, Color::rgb(0, 255, 0)),
            GradientStop::new(1.0, Color::rgb(0, 0, 255)),
        ],
    );
    let radial_grad = VectorGradient::radial(
        Point::new(180.0, 50.0),
        45.0,
        Color::rgb(255, 255, 255),
        Color::rgb(0, 0, 255),
    );

    let frame = renderer
        .render_to_rgba_with_vector_gradients(
            &scene,
            Size::new(240.0, 100.0),
            1.0,
            &[(1, linear_grad), (3, radial_grad)],
        )
        .expect("render native GPU gradient vectors");

    let stats = renderer.vector_render_stats();
    assert_eq!(stats.gpu_direct_hits, 2);
    assert_eq!(stats.cpu_fallback_hits, 0);
    assert_eq!(renderer.texture_cache_stats().0, 0);

    // Rounded clip corner (11, 11) must be clipped out despite path covering (10..110, 10..90).
    assert_rgba_near(frame.pixel(11, 11), [0, 0, 0, 0], 0, "rounded clip corner");

    // 3-stop linear gradient checks (x=15 near Red, x=60 at Green midpoint, x=105 near Blue).
    let left_px = frame.pixel(18, 50);
    assert!(
        left_px[0] > 200 && left_px[2] < 30 && left_px[3] == 255,
        "expected red-dominant left stop, got {left_px:?}"
    );
    assert_rgba_near(
        frame.pixel(60, 50),
        [0, 255, 0, 255],
        12,
        "linear midpoint green",
    );
    let right_px = frame.pixel(102, 50);
    assert!(
        right_px[2] > 200 && right_px[0] < 30 && right_px[3] == 255,
        "expected blue-dominant right stop, got {right_px:?}"
    );

    // Solid dark stroke on top edge (x=60, y=10) rendered with gradient_slot = 0.
    assert_rgba_near(
        frame.pixel(60, 11),
        [20, 20, 20, 255],
        8,
        "solid stroke over gradient",
    );

    // Radial gradient center (180, 50) = White, outer ring (215, 50) = near Blue, outside = transparent.
    assert_rgba_near(
        frame.pixel(180, 50),
        [255, 255, 255, 255],
        8,
        "radial center white",
    );
    let radial_outer = frame.pixel(218, 50);
    assert!(
        radial_outer[2] > 235 && radial_outer[0] < 140 && radial_outer[3] == 255,
        "expected blue-shifted radial outer pixel, got {radial_outer:?}"
    );
    assert_rgba_near(
        frame.pixel(135, 15),
        [0, 0, 0, 0],
        0,
        "outside radial Bezier dome",
    );
}

#[test]
fn gpu_extended_blend_modes_darken_and_lighten_match_linear_math() {
    let mut renderer = GpuRenderer::new_headless_msaa(4).expect("headless MSAA 4x GPU");

    let dst_color = Color::rgb(200, 90, 160);
    let src_color = Color::rgb(80, 210, 120);

    let mut scene = RenderScene::new();
    // Call 0: solid backdrop rectangle.
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 160.0, 80.0),
        color: dst_color,
        corner_radius: 0.0,
        border: None,
    });
    // Call 1: Darken rectangle on left half.
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 10.0, 60.0, 60.0),
        color: src_color,
        corner_radius: 0.0,
        border: None,
    });
    // Call 2: Lighten GPU vector on right half.
    scene.push_filled_path(
        vec![
            PathOp::MoveTo(Point::new(90.0, 10.0)),
            PathOp::LineTo(Point::new(150.0, 10.0)),
            PathOp::LineTo(Point::new(150.0, 70.0)),
            PathOp::LineTo(Point::new(90.0, 70.0)),
            PathOp::ClosePath,
        ],
        Some(src_color),
        Color::transparent(),
        0.0,
    );

    let frame = renderer
        .render_to_rgba_with_blends(
            &scene,
            Size::new(160.0, 80.0),
            1.0,
            &[(1, BlendMode::Darken), (2, BlendMode::Lighten)],
        )
        .expect("render Darken + Lighten blend modes");

    let expected_darken = [
        dst_color.r.min(src_color.r),
        dst_color.g.min(src_color.g),
        dst_color.b.min(src_color.b),
        255,
    ];
    let expected_lighten = [
        dst_color.r.max(src_color.r),
        dst_color.g.max(src_color.g),
        dst_color.b.max(src_color.b),
        255,
    ];

    assert_rgba_near(frame.pixel(40, 40), expected_darken, 3, "Darken rect");
    assert_rgba_near(frame.pixel(120, 40), expected_lighten, 3, "Lighten vector");
}

#[test]
fn gpu_pipeline_warmup_is_idempotent_and_persists_cache() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ironside-warmup-test-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();

    let mut renderer =
        GpuRenderer::new_headless_msaa_with_cache(4, PipelineCacheConfig::with_dir(&dir))
            .expect("headless MSAA 4x GPU with cache");
    assert_eq!(renderer.extended_blend_pipeline_count(), 0);

    let first = renderer.warm_up_pipelines();
    assert_eq!(first.core_pipelines, 9);
    assert_eq!(first.newly_compiled, 8);
    assert_eq!(first.total_pipelines, 17);
    assert!(!first.was_already_warm());
    assert_eq!(renderer.extended_blend_pipeline_count(), 8);

    // Second warm-up call is strictly idempotent with zero new compilations.
    let second = renderer.warm_up_pipelines();
    assert_eq!(second.core_pipelines, 9);
    assert_eq!(second.newly_compiled, 0);
    assert_eq!(second.total_pipelines, 17);
    assert!(second.was_already_warm());
    assert!(!second.cache_persisted);

    let _ = std::fs::remove_dir_all(&dir);
}
