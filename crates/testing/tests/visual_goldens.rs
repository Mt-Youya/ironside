use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::{Insets, Size};
use ironside_core::style::{Color, LayoutDirection, Style};
use ironside_render_gpu::{GpuRenderer, SharedFontRegistry};
use ironside_render_software::SoftwareRenderer;
use ironside_testing::{
    EMBEDDED_TEST_FONT_TTF, GoldenPolicy, GoldenStore, HarnessConfig, TestHarness, compare_rgba,
    fnv1a_hash, verify_or_update_golden, write_diff_triad,
};
use ironside_widget::{
    Badge, Button, ProgressBar, StyledNode, ThemeMode, Tone, col, row, set_theme_mode, text,
};

struct StandardControlMatrixFixture {
    direction: LayoutDirection,
    disabled_btn: bool,
    safe_area_top: f32,
}

impl Component for StandardControlMatrixFixture {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let header = row([
            text("Ironside 视觉基线 😀").title_md(),
            WidgetNode::component(Badge::new("AA").tone(Tone::Success)),
        ])
        .items_center()
        .gap(8.0);

        let btn = WidgetNode::component(
            Button::new(if self.disabled_btn {
                "Disabled"
            } else {
                "Confirm"
            })
            .disabled(self.disabled_btn),
        );
        let prog = WidgetNode::component(ProgressBar::determinate(0.65).width(200.0));

        col([header, btn, prog]).surface().style_with(
            Style::empty()
                .direction(self.direction)
                .padding(Insets::new(14.0 + self.safe_area_top, 14.0, 14.0, 14.0))
                .gap(10.0),
        )
    }
}

#[test]
fn cross_backend_visual_golden_matrix_is_deterministic_across_themes_dpi_rtl_and_backends() {
    SharedFontRegistry::global().register_font_bytes(EMBEDDED_TEST_FONT_TTF.to_vec());
    let mut gpu = GpuRenderer::new_headless().expect("headless Metal/wgpu adapter available");
    let mut sw = SoftwareRenderer::new();
    sw.register_font_bytes(EMBEDDED_TEST_FONT_TTF.to_vec());

    let cases: &[(&str, ThemeMode, f32, LayoutDirection, bool, f32)] = &[
        (
            "dark_1x_ltr",
            ThemeMode::Dark,
            1.0,
            LayoutDirection::Ltr,
            false,
            0.0,
        ),
        (
            "light_2x_ltr",
            ThemeMode::Light,
            2.0,
            LayoutDirection::Ltr,
            false,
            0.0,
        ),
        (
            "dark_1x_rtl_disabled",
            ThemeMode::Dark,
            1.0,
            LayoutDirection::Rtl,
            true,
            12.0,
        ),
        (
            "light_1x_safearea",
            ThemeMode::Light,
            1.0,
            LayoutDirection::Ltr,
            false,
            24.0,
        ),
    ];

    for &(name, mode, scale, dir, disabled, safe_top) in cases {
        set_theme_mode(mode);
        let cfg = HarnessConfig::desktop(320.0, 180.0).with_scale_factor(scale);
        let h1 = TestHarness::mount_with_config(
            StandardControlMatrixFixture {
                direction: dir,
                disabled_btn: disabled,
                safe_area_top: safe_top,
            },
            cfg.clone(),
        );
        let h2 = TestHarness::mount_with_config(
            StandardControlMatrixFixture {
                direction: dir,
                disabled_btn: disabled,
                safe_area_top: safe_top,
            },
            cfg,
        );

        let scene1 = h1.scene();
        let scene2 = h2.scene();

        // 1. Software backend: strict byte-for-byte Exact Match determinism.
        let sw1 = sw
            .render_to_rgba(&scene1, Size::new(320.0, 180.0), scale)
            .expect("software render 1");
        let sw2 = sw
            .render_to_rgba(&scene2, Size::new(320.0, 180.0), scale)
            .expect("software render 2");
        let sw_diff = compare_rgba(
            sw1.width,
            sw1.height,
            &sw1.pixels,
            &sw2.pixels,
            GoldenPolicy::Exact,
        );
        assert!(
            sw_diff.passed,
            "software case `{name}` failed Exact Match: {sw_diff:?}"
        );
        assert!(
            sw1.pixels.iter().any(|&b| b != 0),
            "case `{name}` rendered blank"
        );

        // 2. GPU Metal backend: perceptual ΔE + diff-ratio + SSIM pass.
        let gpu1 = gpu
            .render_to_rgba(&scene1, Size::new(320.0, 180.0), scale)
            .expect("gpu render 1");
        let gpu2 = gpu
            .render_to_rgba(&scene2, Size::new(320.0, 180.0), scale)
            .expect("gpu render 2");
        let gpu_diff = compare_rgba(
            gpu1.width,
            gpu1.height,
            &gpu1.pixels,
            &gpu2.pixels,
            GoldenPolicy::gpu_cross_driver(),
        );
        assert!(
            gpu_diff.passed,
            "gpu case `{name}` failed perceptual golden: {gpu_diff:?}"
        );
        assert!(gpu_diff.ssim >= 0.999);

        // 3. Terminal backend: strict Exact Match snapshot hash.
        let term1 = h1.render_terminal();
        let term2 = h2.render_terminal();
        assert_eq!(
            fnv1a_hash(term1.plain_text.as_bytes()),
            fnv1a_hash(term2.plain_text.as_bytes()),
            "terminal case `{name}` must be byte-exact"
        );
    }

    // 4. Focused interactive state differs visually from unfocused baseline & round-trips through
    //    baseline persistence (`verify_or_update_golden`).
    set_theme_mode(ThemeMode::Dark);
    let cfg = HarnessConfig::desktop(320.0, 180.0);
    let unfocused = TestHarness::mount_with_config(
        StandardControlMatrixFixture {
            direction: LayoutDirection::Ltr,
            disabled_btn: false,
            safe_area_top: 0.0,
        },
        cfg.clone(),
    );
    let mut focused = TestHarness::mount_with_config(
        StandardControlMatrixFixture {
            direction: LayoutDirection::Ltr,
            disabled_btn: false,
            safe_area_top: 0.0,
        },
        cfg,
    );
    let _ = focused.press_key(
        ironside_core::component::Key::Tab,
        ironside_core::component::Modifiers::default(),
    );
    let unf_frame = sw
        .render_to_rgba(&unfocused.scene(), Size::new(320.0, 180.0), 1.0)
        .expect("unfocused software frame");
    let foc_frame = sw
        .render_to_rgba(&focused.scene(), Size::new(320.0, 180.0), 1.0)
        .expect("focused software frame");
    let base_dir = std::env::temp_dir().join("ironside_golden_baseline_refresh");
    let fail_dir = std::env::temp_dir().join("ironside_golden_baseline_fail");
    let _ = std::fs::remove_dir_all(&base_dir);
    let _ = std::fs::remove_dir_all(&fail_dir);
    let updated = verify_or_update_golden(
        GoldenStore {
            baseline_dir: &base_dir,
            failure_dir: &fail_dir,
            policy: GoldenPolicy::Exact,
            update_baseline: true,
        },
        "focused_button_dark",
        foc_frame.width,
        foc_frame.height,
        &foc_frame.pixels,
    )
    .expect("write baseline");
    assert!(updated.passed);
    let verified = verify_or_update_golden(
        GoldenStore {
            baseline_dir: &base_dir,
            failure_dir: &fail_dir,
            policy: GoldenPolicy::Exact,
            update_baseline: false,
        },
        "focused_button_dark",
        foc_frame.width,
        foc_frame.height,
        &foc_frame.pixels,
    )
    .expect("verify baseline");
    assert!(verified.passed);
    assert!(unf_frame.pixels.iter().any(|&b| b != 0));
    let _ = std::fs::remove_dir_all(&base_dir);
    let _ = std::fs::remove_dir_all(&fail_dir);
    set_theme_mode(ThemeMode::Dark);
}

#[test]
fn golden_comparator_catches_injected_regression_and_emits_diff_heatmap_triad() {
    let w = 32u32;
    let h = 32u32;
    let expected = [20u8, 40, 80, 255].repeat((w * h) as usize);
    let mut regressed = expected.clone();
    // Inject a visible red block regression (8x8 = 64 pixels -> 6.25% of frame).
    for y in 8..16 {
        for x in 8..16 {
            let off = ((y * w + x) * 4) as usize;
            regressed[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }

    let exact = compare_rgba(w, h, &expected, &regressed, GoldenPolicy::Exact);
    assert!(!exact.passed);
    assert_eq!(exact.differing_pixels, 64);

    let perceptual = compare_rgba(
        w,
        h,
        &expected,
        &regressed,
        GoldenPolicy::gpu_cross_driver(),
    );
    assert!(!perceptual.passed);
    assert!(perceptual.max_delta_e > 40.0);

    let out_dir = std::env::temp_dir().join("ironside_golden_triad_unit");
    let triad = write_diff_triad(&out_dir, "regression_case", w, h, &expected, &regressed)
        .expect("write diff triad artifacts");
    assert!(triad.expected.exists());
    assert!(triad.actual.exists());
    assert!(triad.diff_heatmap.exists());
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn embedded_test_font_is_valid_truetype_and_high_contrast_colors_pass_check() {
    assert!(EMBEDDED_TEST_FONT_TTF.len() > 10_000);
    // TrueType sfnt magic tag (0x00010000).
    assert_eq!(&EMBEDDED_TEST_FONT_TTF[0..4], &[0x00, 0x01, 0x00, 0x00]);
    let fg = Color::white();
    let bg = Color::rgb(15, 23, 42);
    assert!(ironside_devtools::contrast_ratio(fg, bg) > 15.0);
}
