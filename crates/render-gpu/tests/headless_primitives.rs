use ironside_core::geometry::{Point, Rect, Size};
use ironside_core::scene::{Clip, Color, DrawCall, ImageId, PathOp, RenderScene};
use ironside_core::style::{Border, BorderStyle};
use ironside_render_gpu::GpuRenderer;

fn assert_rgba_near(actual: [u8; 4], expected: [u8; 4], tol: u8, label: &str) {
    for i in 0..4 {
        assert!(
            actual[i].abs_diff(expected[i]) <= tol,
            "{label}: channel {i} expected {expected:?}, got {actual:?}"
        );
    }
}

#[test]
fn headless_gpu_renders_solid_rectangle_exact_pixels() {
    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 20.0, 40.0, 30.0),
        color: Color::rgb(220, 40, 80),
        corner_radius: 0.0,
        border: None,
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(100.0, 80.0), 1.0)
        .expect("offscreen render");

    assert_eq!(frame.width, 100);
    assert_eq!(frame.height, 80);
    assert_rgba_near(frame.pixel(25, 35), [220, 40, 80, 255], 2, "inside rect");
    assert_rgba_near(frame.pixel(5, 5), [0, 0, 0, 0], 0, "outside rect");
    assert_rgba_near(frame.pixel(60, 35), [0, 0, 0, 0], 0, "right of rect");
}

#[test]
fn headless_gpu_renders_rounded_corners_and_border() {
    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 10.0, 80.0, 60.0),
        color: Color::rgb(30, 80, 200),
        corner_radius: 16.0,
        border: Some(Border {
            width: 4.0,
            color: Color::rgb(255, 220, 40),
            style: BorderStyle::Solid,
        }),
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(100.0, 80.0), 1.0)
        .expect("offscreen render");

    assert_rgba_near(frame.pixel(50, 40), [30, 80, 200, 255], 2, "center fill");
    assert_rgba_near(frame.pixel(50, 11), [255, 220, 40, 255], 3, "top border");
    assert_rgba_near(frame.pixel(10, 10), [0, 0, 0, 0], 0, "rounded corner cut");
    assert_rgba_near(frame.pixel(89, 69), [0, 0, 0, 0], 0, "bottom-right cut");
}

#[test]
fn headless_gpu_enforces_push_clip_and_restores_on_pop_clip() {
    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();

    scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(20.0, 20.0, 40.0, 40.0),
        corner_radius: 0.0,
    }));
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 100.0, 100.0),
        color: Color::rgb(20, 200, 90),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::PopClip);

    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(70.0, 70.0, 20.0, 20.0),
        color: Color::rgb(230, 50, 50),
        corner_radius: 0.0,
        border: None,
    });

    scene.add_draw_call(DrawCall::Image {
        rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        image_id: ImageId(1),
        alt_text: None,
    });
    scene.add_draw_call(DrawCall::Path {
        path: vec![
            PathOp::MoveTo(Point::new(5.0, 85.0)),
            PathOp::LineTo(Point::new(35.0, 85.0)),
        ],
        color: Color::white(),
        stroke_width: 4.0,
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(100.0, 100.0), 1.0)
        .expect("offscreen render");

    assert_rgba_near(frame.pixel(40, 40), [20, 200, 90, 255], 2, "inside clip");
    assert_rgba_near(frame.pixel(10, 10), [0, 0, 0, 0], 0, "clipped outside");
    assert_rgba_near(frame.pixel(80, 80), [230, 50, 50, 255], 2, "after pop clip");
    if cfg!(feature = "vector") {
        assert_rgba_near(
            frame.pixel(20, 85),
            [255, 255, 255, 255],
            3,
            "path stroke rendered",
        );
    } else {
        assert_rgba_near(
            frame.pixel(20, 85),
            [0, 0, 0, 0],
            0,
            "path skipped without vector feature",
        );
    }
}

#[test]
fn headless_gpu_renders_sdf_shadow_diagonal_gradient_four_corner_radii_and_rounded_clip() {
    use ironside_core::style::{BoxShadow, CornerRadii, LinearGradient, TextModifiers};

    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();

    // 1. Diagonal 135-deg linear gradient (top-left red -> bottom-right blue) with 4-corner radii.
    let grad_idx = scene.add_draw_call(DrawCall::GradientRect {
        rect: Rect::new(10.0, 10.0, 60.0, 60.0),
        gradient: LinearGradient {
            angle_deg: 135.0,
            start: Color::rgb(255, 0, 0),
            end: Color::rgb(0, 0, 255),
        },
        corner_radius: 0.0,
    });
    scene.set_corner_radii(
        grad_idx,
        CornerRadii {
            top_left: 18.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        },
    );

    // 2. Analytical Gaussian SDF BoxShadow at (90, 20, 40, 40) with blur 10.
    scene.add_draw_call(DrawCall::BoxShadow {
        rect: Rect::new(90.0, 20.0, 40.0, 40.0),
        shadow: BoxShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            blur_radius: 10.0,
            spread_radius: 0.0,
            color: Color::rgba(0, 0, 0, 200),
        },
        corner_radius: 6.0,
    });

    // 3. Rounded PushClip clips top-left corner of child rect.
    scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(10.0, 90.0, 50.0, 50.0),
        corner_radius: 20.0,
    }));
    let child_idx = scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 90.0, 50.0, 50.0),
        color: Color::rgb(0, 220, 120),
        corner_radius: 0.0,
        border: None,
    });
    scene.set_opacity(child_idx, 0.5);
    scene.add_draw_call(DrawCall::PopClip);

    // 4. Bold underlined text draws underline pixels cleanly.
    scene.add_styled_text(
        Point::new(75.0, 100.0),
        "Hello",
        Color::white(),
        16.0,
        TextModifiers::BOLD.union(TextModifiers::UNDERLINE),
    );

    let frame = renderer
        .render_to_rgba(&scene, Size::new(160.0, 160.0), 1.0)
        .expect("offscreen render");

    // 4-corner radii: top-left (10,10) clipped to transparent; top-right (68,12) stays sharp & opaque.
    assert_eq!(frame.pixel(10, 10)[3], 0, "top-left corner must be rounded");
    assert!(
        frame.pixel(68, 12)[3] > 200,
        "top-right corner must stay sharp"
    );

    // 135-deg gradient: near top-left interior is reddish, near bottom-right interior is bluish.
    let tl = frame.pixel(22, 22);
    let br = frame.pixel(64, 64);
    assert!(tl[0] > tl[2], "top-left should lean red: {tl:?}");
    assert!(br[2] > br[0], "bottom-right should lean blue: {br:?}");

    // Gaussian SDF shadow emits soft non-zero halo outside rect edge (e.g. x=86 is 4px left of box).
    let halo = frame.pixel(86, 40);
    assert!(
        halo[3] > 5 && halo[3] < 200,
        "expected soft Gaussian shadow halo outside box, got {halo:?}"
    );

    // Rounded PushClip + 0.5 opacity.
    assert_eq!(
        frame.pixel(10, 90)[3],
        0,
        "rounded clip must cut top-left corner"
    );
    let mid_clip = frame.pixel(35, 115);
    assert!(
        mid_clip[3] > 100 && mid_clip[3] < 160,
        "expected ~50% opacity inside rounded clip, got {mid_clip:?}"
    );
}

#[test]
fn headless_gpu_renders_dashed_dotted_and_double_border_patterns() {
    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();

    // 1. Dashed border (8px dash / 5px gap, period 13px)
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 10.0, 80.0, 30.0),
        color: Color::transparent(),
        corner_radius: 0.0,
        border: Some(Border {
            width: 4.0,
            color: Color::rgb(255, 60, 40),
            style: BorderStyle::Dashed,
        }),
    });

    // 2. Dotted border (2px dot / 4px gap, period 6px)
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 50.0, 80.0, 30.0),
        color: Color::transparent(),
        corner_radius: 0.0,
        border: Some(Border {
            width: 4.0,
            color: Color::rgb(40, 220, 120),
            style: BorderStyle::Dotted,
        }),
    });

    // 3. Double border (width 9px => 3px outer stroke, 3px transparent middle, 3px inner stroke)
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 90.0, 80.0, 40.0),
        color: Color::transparent(),
        corner_radius: 0.0,
        border: Some(Border {
            width: 9.0,
            color: Color::rgb(60, 140, 255),
            style: BorderStyle::Double,
        }),
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(100.0, 140.0), 1.0)
        .expect("offscreen render");

    // Dashed top edge (y = 11): x=12 (local 2.5 => dash), x=20 (local 10.5 => gap), x=25 (phase 2.5 => dash)
    assert_rgba_near(frame.pixel(12, 11), [255, 60, 40, 255], 3, "dashed dash 1");
    assert_rgba_near(frame.pixel(20, 11), [0, 0, 0, 0], 0, "dashed gap 1");
    assert_rgba_near(frame.pixel(25, 11), [255, 60, 40, 255], 3, "dashed dash 2");
    assert_rgba_near(frame.pixel(33, 11), [0, 0, 0, 0], 0, "dashed gap 2");

    // Dotted top edge (y = 51): x=11 (local 1.5 => dot), x=13 (local 3.5 => gap), x=16 (phase 0.5 => dot)
    assert_rgba_near(frame.pixel(11, 51), [40, 220, 120, 255], 3, "dotted dot 1");
    assert_rgba_near(frame.pixel(13, 51), [0, 0, 0, 0], 0, "dotted gap 1");
    assert_rgba_near(frame.pixel(16, 51), [40, 220, 120, 255], 3, "dotted dot 2");

    // Double top edge (x = 50): y=91 (outer third), y=94 (middle gap), y=97 (inner third), y=105 (interior)
    assert_rgba_near(
        frame.pixel(50, 91),
        [60, 140, 255, 255],
        3,
        "double outer top",
    );
    assert_rgba_near(
        frame.pixel(50, 94),
        [0, 0, 0, 0],
        0,
        "double middle gap top",
    );
    assert_rgba_near(
        frame.pixel(50, 97),
        [60, 140, 255, 255],
        3,
        "double inner top",
    );
    assert_rgba_near(frame.pixel(50, 105), [0, 0, 0, 0], 0, "double interior");

    // Double left edge (y = 110): x=11 (outer third), x=14 (middle gap), x=17 (inner third)
    assert_rgba_near(
        frame.pixel(11, 110),
        [60, 140, 255, 255],
        3,
        "double outer left",
    );
    assert_rgba_near(
        frame.pixel(14, 110),
        [0, 0, 0, 0],
        0,
        "double middle gap left",
    );
    assert_rgba_near(
        frame.pixel(17, 110),
        [60, 140, 255, 255],
        3,
        "double inner left",
    );
}

#[test]
fn headless_gpu_renders_radial_gradient_center_to_corner() {
    use ironside_core::style::RadialGradient;

    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::RadialGradientRect {
        rect: Rect::new(10.0, 10.0, 80.0, 80.0),
        gradient: RadialGradient {
            center: (0.5, 0.5),
            start: Color::rgb(255, 20, 20),
            end: Color::rgb(20, 40, 255),
        },
        corner_radius: 0.0,
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(100.0, 100.0), 1.0)
        .expect("offscreen render");

    let center = frame.pixel(50, 50);
    let corner = frame.pixel(11, 11);
    let outside = frame.pixel(2, 2);

    assert!(
        center[0] > 235 && center[2] < 45 && center[3] == 255,
        "radial center should match start red: {center:?}"
    );
    // At pixel (11,11) inside (10..90)^2, normalized radius t ≈ 0.9625; in linear sRGB space
    // R = srgb(lerp(1.0, linear(20/255), 0.9625)) ≈ 59 and B ≈ 251.
    assert!(
        corner[2] > 240 && corner[0].abs_diff(59) <= 6 && corner[3] == 255,
        "radial corner should match linear-light blend near end blue: {corner:?}"
    );
    assert_eq!(outside, [0, 0, 0, 0], "outside radial rect must stay clear");
}

#[test]
fn headless_gpu_renders_inset_shadow_strictly_inside_box() {
    use ironside_core::style::BoxShadow;

    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::InsetShadow {
        rect: Rect::new(20.0, 20.0, 80.0, 80.0),
        shadow: BoxShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            blur_radius: 12.0,
            spread_radius: 4.0,
            color: Color::rgba(0, 0, 0, 220),
        },
        corner_radius: 8.0,
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(120.0, 120.0), 1.0)
        .expect("offscreen render");

    // Just inside the top edge should be strongly darkened by the inset shadow.
    let inner_edge = frame.pixel(60, 22);
    // Deep center of the box should be much lighter than the inner edge.
    let center = frame.pixel(60, 60);
    // Immediately outside the box and outside rounded corner must stay completely transparent.
    let outside_top = frame.pixel(60, 18);
    let outside_corner = frame.pixel(20, 20);

    assert!(
        inner_edge[3] > 100,
        "expected visible inset shadow near inner edge, got {inner_edge:?}"
    );
    assert!(
        inner_edge[3] > center[3] + 60,
        "inset shadow must fade toward center: edge={inner_edge:?} center={center:?}"
    );
    assert_eq!(
        outside_top[3], 0,
        "inset shadow must stay transparent outside top edge: {outside_top:?}"
    );
    assert_eq!(
        outside_corner[3], 0,
        "inset shadow must clip outside rounded corner: {outside_corner:?}"
    );
}

#[test]
fn headless_gpu_push_layer_opacity_group_eliminates_overlap_seam() {
    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();

    scene.add_draw_call(DrawCall::PushLayer {
        rect: Rect::new(0.0, 0.0, 120.0, 80.0),
        opacity: 0.5,
        backdrop_blur: 0.0,
        corner_radius: 0.0,
    });
    // Two overlapping opaque red rectangles inside a single 0.5 opacity group.
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 10.0, 50.0, 50.0),
        color: Color::rgb(255, 0, 0),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(40.0, 10.0, 50.0, 50.0),
        color: Color::rgb(255, 0, 0),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::PopLayer);

    let frame = renderer
        .render_to_rgba(&scene, Size::new(120.0, 80.0), 1.0)
        .expect("offscreen render");

    let left_only = frame.pixel(20, 35);
    let overlap = frame.pixel(50, 35);
    let right_only = frame.pixel(80, 35);

    // Every covered pixel must have ~50% alpha (~128) with NO double-blended seam (~191) in overlap!
    assert!(
        left_only[3].abs_diff(128) <= 4,
        "left-only pixel should be ~50% alpha: {left_only:?}"
    );
    assert!(
        overlap[3].abs_diff(left_only[3]) <= 2,
        "overlap must match non-overlapping alpha (no double-blend seam): left={left_only:?} overlap={overlap:?}"
    );
    assert!(
        right_only[3].abs_diff(left_only[3]) <= 2,
        "right-only must match left-only: left={left_only:?} right={right_only:?}"
    );
}

#[test]
fn headless_gpu_push_layer_backdrop_blur_smooths_high_contrast_stripes() {
    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();

    // High-contrast 4px black / 4px white vertical stripe backdrop across 120x80 viewport.
    for i in 0..30 {
        let color = if i % 2 == 0 {
            Color::black()
        } else {
            Color::white()
        };
        scene.add_draw_call(DrawCall::Rectangle {
            rect: Rect::new((i * 4) as f32, 0.0, 4.0, 80.0),
            color,
            corner_radius: 0.0,
            border: None,
        });
    }

    // Backdrop-blur glass panel covering center region (30..90, 20..60).
    scene.add_draw_call(DrawCall::PushLayer {
        rect: Rect::new(30.0, 20.0, 60.0, 40.0),
        opacity: 1.0,
        backdrop_blur: 10.0,
        corner_radius: 0.0,
    });
    scene.add_draw_call(DrawCall::PopLayer);

    let frame = renderer
        .render_to_rgba(&scene, Size::new(120.0, 80.0), 1.0)
        .expect("offscreen render");

    // Outside the blurred panel: stripes stay crisp pure black and pure white.
    assert_rgba_near(
        frame.pixel(1, 5),
        [0, 0, 0, 255],
        1,
        "unblurred black stripe",
    );
    assert_rgba_near(
        frame.pixel(5, 5),
        [255, 255, 255, 255],
        1,
        "unblurred white stripe",
    );

    // Inside the blurred panel: 50/50 black & white stripes average to 0.5 linear light,
    // which encodes in sRGB as linear_to_srgb(0.5) ≈ 188 (not nonlinear 128).
    let blurred_on_black = frame.pixel(57, 40);
    let blurred_on_white = frame.pixel(61, 40);
    assert!(
        (165..=210).contains(&blurred_on_black[0]),
        "blurred black stripe should converge to linear-light 50% gray (~188 sRGB): {blurred_on_black:?}"
    );
    assert!(
        (165..=210).contains(&blurred_on_white[0]),
        "blurred white stripe should converge to linear-light 50% gray (~188 sRGB): {blurred_on_white:?}"
    );
    assert!(
        blurred_on_black[0].abs_diff(blurred_on_white[0]) < 30,
        "blurred adjacent stripes should converge in luminance: black={blurred_on_black:?} white={blurred_on_white:?}"
    );
}

#[test]
fn headless_gpu_msaa_4x_renders_antialiased_rounded_box() {
    let mut renderer = GpuRenderer::new_headless_msaa(4).expect("headless 4x MSAA GPU");
    assert_eq!(renderer.sample_count(), 4);

    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 10.0, 80.0, 60.0),
        color: Color::rgb(40, 160, 240),
        corner_radius: 16.0,
        border: None,
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(100.0, 80.0), 1.0)
        .expect("MSAA offscreen render");

    assert_rgba_near(frame.pixel(50, 40), [40, 160, 240, 255], 2, "MSAA center");
    assert_rgba_near(
        frame.pixel(10, 10),
        [0, 0, 0, 0],
        0,
        "MSAA rounded corner cut",
    );
    // Rounded arc edge has smooth intermediate anti-aliased alpha pixels.
    let mut has_aa_pixel = false;
    for y in 10..26 {
        for x in 10..26 {
            let a = frame.pixel(x, y)[3];
            if a > 10 && a < 245 {
                has_aa_pixel = true;
            }
        }
    }
    assert!(
        has_aa_pixel,
        "expected anti-aliased rounded corner edge under 4x MSAA"
    );
}

#[test]
fn headless_gpu_uses_srgb_target_and_blends_in_linear_light() {
    use ironside_core::style::LinearGradient;

    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    assert!(
        renderer.texture_format().is_srgb(),
        "headless renderer must use an sRGB render target, got {:?}",
        renderer.texture_format()
    );

    // Upload an opaque mid-tone image and a 50%-alpha white image to verify zero double-gamma.
    let opaque_mid: Vec<u8> = [128u8, 64, 192, 255].repeat(16);
    renderer
        .upload_rgba_texture(ImageId::new(501), 4, 4, &opaque_mid)
        .expect("upload opaque mid");
    let half_white: Vec<u8> = [255u8, 255, 255, 128].repeat(16);
    renderer
        .upload_rgba_texture(ImageId::new(502), 4, 4, &half_white)
        .expect("upload half white");

    let mut scene = RenderScene::new();
    // 1. Black backdrop + 50% white rect -> linear 0.5 -> sRGB ~188 (nonlinear would wrongly give ~128).
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 120.0, 40.0),
        color: Color::black(),
        corner_radius: 0.0,
        border: None,
    });
    let half_rect = scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(5.0, 5.0, 30.0, 30.0),
        color: Color::white(),
        corner_radius: 0.0,
        border: None,
    });
    scene.set_opacity(half_rect, 0.5);

    // 2. Half-white image over black backdrop -> also linear 0.5 -> sRGB ~188.
    scene.add_draw_call(DrawCall::Image {
        rect: Rect::new(45.0, 5.0, 30.0, 30.0),
        image_id: ImageId::new(502),
        alt_text: None,
    });

    // 3. Opaque mid-tone image -> exact sRGB roundtrip [128, 64, 192, 255] with no gamma washout.
    scene.add_draw_call(DrawCall::Image {
        rect: Rect::new(85.0, 5.0, 30.0, 30.0),
        image_id: ImageId::new(501),
        alt_text: None,
    });

    // 4. Red -> Green horizontal linear gradient: midpoint (0.5, 0.5, 0.0) in linear light -> (~188, ~188, 0).
    scene.add_draw_call(DrawCall::GradientRect {
        rect: Rect::new(0.0, 50.0, 120.0, 30.0),
        gradient: LinearGradient {
            angle_deg: 90.0,
            start: Color::rgb(255, 0, 0),
            end: Color::rgb(0, 255, 0),
        },
        corner_radius: 0.0,
    });

    let frame = renderer
        .render_to_rgba(&scene, Size::new(120.0, 90.0), 1.0)
        .expect("render sRGB linear-light scene");

    assert_rgba_near(
        frame.pixel(20, 20),
        [188, 188, 188, 255],
        3,
        "50% white rect over black in linear sRGB",
    );
    assert_rgba_near(
        frame.pixel(60, 20),
        [188, 188, 188, 255],
        3,
        "50% white image over black in linear sRGB",
    );
    assert_rgba_near(
        frame.pixel(100, 20),
        [128, 64, 192, 255],
        2,
        "opaque sRGB image roundtrip without double-gamma",
    );
    assert_rgba_near(
        frame.pixel(60, 65),
        [188, 188, 0, 255],
        5,
        "red-to-green gradient midpoint in linear light",
    );
}

#[test]
fn headless_gpu_intersects_nested_rounded_clips_with_independent_four_corner_radii() {
    use ironside_core::style::CornerRadii;

    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let mut scene = RenderScene::new();

    // Outer clip: rounded ONLY at top-left (30px).
    let outer_idx = scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        corner_radius: 0.0,
    }));
    scene.set_corner_radii(
        outer_idx,
        CornerRadii {
            top_left: 30.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        },
    );

    // Intermediate rectangular clip: must NOT clobber the parent's rounded top-left clip!
    scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        corner_radius: 0.0,
    }));

    // Inner clip: rounded ONLY at bottom-right (30px).
    let inner_idx = scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        corner_radius: 0.0,
    }));
    scene.set_corner_radii(
        inner_idx,
        CornerRadii {
            top_left: 0.0,
            top_right: 0.0,
            bottom_right: 30.0,
            bottom_left: 0.0,
        },
    );

    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        color: Color::rgb(40, 210, 220),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::PopClip);
    scene.add_draw_call(DrawCall::PopClip);

    // Back under outer-only clip: draw a small red marker in bottom-right to prove inner clip popped
    // while outer top-left clip remains active.
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(98.0, 98.0, 12.0, 12.0),
        color: Color::rgb(230, 50, 50),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::PopClip);

    let frame = renderer
        .render_to_rgba(&scene, Size::new(120.0, 120.0), 1.0)
        .expect("render nested rounded clips");

    assert_rgba_near(
        frame.pixel(60, 60),
        [40, 210, 220, 255],
        2,
        "nested interior",
    );
    assert_eq!(
        frame.pixel(14, 14)[3],
        0,
        "outer rounded top-left clip must survive nested rectangular + inner rounded clips"
    );
    // Inside inner clip, cyan was cut at (105, 105) and then red marker drew there after inner PopClip!
    assert_rgba_near(
        frame.pixel(105, 105),
        [230, 50, 50, 255],
        2,
        "bottom-right restored after inner PopClip",
    );
    // Just outside the red marker (96, 106) is still inside the inner bottom-right rounded cut:
    // dist from bottom-right corner circle center (80, 80) to (96, 106) = sqrt(16^2+26^2) ≈ 30.53 > 30.
    assert_eq!(
        frame.pixel(96, 106)[3],
        0,
        "inner bottom-right rounded clip must cut cyan child"
    );
    assert_rgba_near(
        frame.pixel(106, 14),
        [40, 210, 220, 255],
        2,
        "unrounded top-right corner stays sharp",
    );
    assert_rgba_near(
        frame.pixel(14, 106),
        [40, 210, 220, 255],
        2,
        "unrounded bottom-left corner stays sharp",
    );
}
