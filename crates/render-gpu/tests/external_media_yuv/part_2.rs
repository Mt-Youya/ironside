use super::*;

#[test]
fn yuv_frame_participates_in_rounded_push_clip_and_push_layer_group_opacity() {
    let mut renderer = GpuRenderer::new_headless().expect("headless GPU");
    let video_id = ImageId::new(600);
    let bg_rgb = [240u8, 220, 40];
    let video_rgb = [30u8, 80, 235];

    let (y10, uv10) = encode_solid_p010(
        32,
        32,
        video_rgb,
        YuvColorSpace::Bt2020,
        YuvColorRange::Limited,
    );
    renderer
        .upload_yuv_frame(
            video_id,
            YuvFrameDescriptor::p010(32, 32, YuvColorSpace::Bt2020, YuvColorRange::Limited)
                .with_platform(ExternalTexturePlatform::MacOsIosSurface),
            &y10,
            &uv10,
            ExternalTextureReleaseGuard::noop(),
        )
        .expect("upload p010 video");

    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 120.0, 120.0),
        color: Color::rgb(bg_rgb[0], bg_rgb[1], bg_rgb[2]),
        corner_radius: 0.0,
        border: None,
    });

    let clip_idx = scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        corner_radius: 0.0,
    }));
    scene.set_corner_radii(
        clip_idx,
        CornerRadii {
            top_left: 28.0,
            top_right: 0.0,
            bottom_right: 28.0,
            bottom_left: 0.0,
        },
    );
    scene.add_draw_call(DrawCall::PushLayer {
        rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        opacity: 0.5,
        backdrop_blur: 0.0,
        corner_radius: 0.0,
    });
    scene.add_draw_call(DrawCall::Image {
        rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        image_id: video_id,
        alt_text: None,
    });
    scene.add_draw_call(DrawCall::PopLayer);
    scene.add_draw_call(DrawCall::PopClip);

    let frame = renderer
        .render_to_rgba(&scene, Size::new(120.0, 120.0), 1.0)
        .expect("render clipped translucent yuv");

    // Expected linear-light 50/50 blend of video over yellow background.
    let expected_blend = [
        linear_to_srgb_u8(
            0.5 * srgb_u8_to_linear(video_rgb[0]) + 0.5 * srgb_u8_to_linear(bg_rgb[0]),
        ),
        linear_to_srgb_u8(
            0.5 * srgb_u8_to_linear(video_rgb[1]) + 0.5 * srgb_u8_to_linear(bg_rgb[1]),
        ),
        linear_to_srgb_u8(
            0.5 * srgb_u8_to_linear(video_rgb[2]) + 0.5 * srgb_u8_to_linear(bg_rgb[2]),
        ),
        255,
    ];

    assert_rgba_near(
        frame.pixel(60, 60),
        expected_blend,
        4,
        "center 50% linear blend",
    );
    assert_rgba_near(
        frame.pixel(12, 12),
        [bg_rgb[0], bg_rgb[1], bg_rgb[2], 255],
        2,
        "rounded top-left corner clipped to background",
    );
    assert_rgba_near(
        frame.pixel(107, 107),
        [bg_rgb[0], bg_rgb[1], bg_rgb[2], 255],
        2,
        "rounded bottom-right corner clipped to background",
    );
    assert_rgba_near(
        frame.pixel(107, 12),
        expected_blend,
        4,
        "sharp top-right corner blended",
    );
    assert_rgba_near(
        frame.pixel(12, 107),
        expected_blend,
        4,
        "sharp bottom-left corner blended",
    );
}
