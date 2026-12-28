use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ironside_core::component::{BuildContext, Component, Key, Modifiers, WidgetNode};
use ironside_core::geometry::{Insets, Size};
use ironside_core::scene::{DrawCall, RenderScene, SceneTextStyle};
use ironside_core::style::{Color, FontWeight, LayoutDirection, Style};
use ironside_render_gpu::{GpuRenderer, SharedFontRegistry};
use ironside_render_software::SoftwareRenderer;
use ironside_testing::{
    EMBEDDED_TEST_FONT_TTF, GoldenPolicy, GoldenStore, HarnessConfig, TestHarness, compare_rgba,
    update_goldens_enabled, verify_or_update_golden, verify_or_update_text_golden,
    write_diff_triad,
};
use ironside_widget::{
    Badge, Button, ProgressBar, StyledNode, ThemeMode, Tone, col, row, set_theme_mode, text,
};

const EMBEDDED_FONT_FAMILY: &str = "Tuffy";
const MATRIX_WIDTH: f32 = 200.0;
const MATRIX_HEIGHT: f32 = 128.0;
const TERMINAL_COLS: usize = 56;
const TERMINAL_ROWS: usize = 28;

/// Serializes visual golden tests that touch process-global `ThemeMode` / `SharedFontRegistry`.
static RENDER_LOCK: Mutex<()> = Mutex::new(());

struct StandardControlMatrixFixture {
    title: &'static str,
    badge_label: &'static str,
    badge_tone: Tone,
    button_label: &'static str,
    direction: LayoutDirection,
    disabled_btn: bool,
    progress: f32,
    safe_area_top: f32,
    terminal_compact: bool,
}

impl StandardControlMatrixFixture {
    fn matrix_case(direction: LayoutDirection, disabled_btn: bool, safe_area_top: f32) -> Self {
        Self {
            title: "Ironside UI",
            badge_label: "AA",
            badge_tone: Tone::Success,
            button_label: if disabled_btn { "Disabled" } else { "Confirm" },
            direction,
            disabled_btn,
            progress: 0.65,
            safe_area_top,
            terminal_compact: false,
        }
    }

    fn terminal_case(direction: LayoutDirection, disabled_btn: bool, safe_area_top: f32) -> Self {
        Self {
            terminal_compact: true,
            ..Self::matrix_case(direction, disabled_btn, safe_area_top)
        }
    }
}

impl Component for StandardControlMatrixFixture {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let (pad_top, pad_x, pad_bottom, gap, bar_w) = if self.terminal_compact {
            let safe_rows = if self.safe_area_top > 0.0 { 1.0 } else { 0.0 };
            (1.0 + safe_rows, 1.0, 1.0, 1.0, 24.0)
        } else {
            (10.0 + self.safe_area_top, 12.0, 10.0, 8.0, 150.0)
        };

        let header = row([
            text(self.title).title_md(),
            WidgetNode::component(Badge::new(self.badge_label).tone(self.badge_tone)),
        ])
        .items_center()
        .gap(gap);

        let btn = WidgetNode::component(Button::new(self.button_label).disabled(self.disabled_btn));
        let prog = WidgetNode::component(ProgressBar::determinate(self.progress).width(bar_w));

        col([header, btn, prog]).surface().style_with(
            Style::empty()
                .direction(self.direction)
                .padding(Insets::new(pad_top, pad_x, pad_bottom, pad_x))
                .gap(gap),
        )
    }
}

fn goldens_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("goldens")
}

fn failure_dir(subdir: &str) -> PathBuf {
    std::env::temp_dir()
        .join("ironside_visual_golden_failures")
        .join(subdir)
}

/// Pins every `DrawCall::Text` in `scene` to the embedded public-domain `Tuffy` TrueType font so
/// CPU software and GPU text shaping never drift with host OS system fonts across macOS/Windows/Linux.
fn pin_scene_to_embedded_font(scene: &mut RenderScene) {
    for (_, modifiers) in &mut scene.text_modifiers {
        modifiers.bold = false;
    }
    for (idx, call) in scene.draw_calls.iter().enumerate() {
        if !matches!(call, DrawCall::Text { .. }) {
            continue;
        }
        match scene.text_styles.binary_search_by_key(&idx, |&(i, _)| i) {
            Ok(pos) => {
                scene.text_styles[pos].1.font_family = Some(EMBEDDED_FONT_FAMILY.to_string());
                scene.text_styles[pos].1.font_weight = Some(FontWeight::Normal);
                scene.text_styles[pos].1.box_width = None;
            }
            Err(pos) => {
                scene.text_styles.insert(
                    pos,
                    (
                        idx,
                        SceneTextStyle {
                            font_family: Some(EMBEDDED_FONT_FAMILY.to_string()),
                            font_weight: Some(FontWeight::Normal),
                            ..SceneTextStyle::default()
                        },
                    ),
                );
            }
        }
    }
}

fn software_baseline_policy() -> GoldenPolicy {
    // SoftwareRenderer is pure Rust CPU rasterization (`tiny-skia` + `swash`).
    // Use strict byte-exact identity on the canonical platform/arch, and ultra-tight perceptual
    // verification across differing CPU SIMD backends if ever needed.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        GoldenPolicy::Exact
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        GoldenPolicy::Perceptual {
            max_delta_e: 1.5,
            max_diff_pixel_ratio: 0.002,
            min_ssim: 0.999,
        }
    }
}

fn new_software_renderer() -> SoftwareRenderer {
    let mut sw = SoftwareRenderer::new();
    sw.register_font_bytes(EMBEDDED_TEST_FONT_TTF.to_vec());
    sw
}

#[test]
fn cross_backend_visual_golden_matrix_matches_persisted_baselines() {
    let _guard = RENDER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    SharedFontRegistry::global().register_font_bytes(EMBEDDED_TEST_FONT_TTF.to_vec());
    let mut gpu = GpuRenderer::new_headless().expect("headless Metal/DX12/wgpu adapter available");
    let mut sw = new_software_renderer();

    let baseline_dir = goldens_dir();
    let fail_dir = failure_dir("matrix");
    let update = update_goldens_enabled();
    let sw_policy = software_baseline_policy();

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
            10.0,
        ),
        (
            "light_1x_safearea",
            ThemeMode::Light,
            1.0,
            LayoutDirection::Ltr,
            false,
            16.0,
        ),
    ];

    for &(name, mode, scale, dir, disabled, safe_top) in cases {
        set_theme_mode(mode);
        let cfg = HarnessConfig::desktop(MATRIX_WIDTH, MATRIX_HEIGHT).with_scale_factor(scale);
        let harness = TestHarness::mount_with_config(
            StandardControlMatrixFixture::matrix_case(dir, disabled, safe_top),
            cfg,
        );
        let mut scene = harness.scene();
        pin_scene_to_embedded_font(&mut scene);

        // 1. Software backend: compare against persisted `crates/testing/goldens/<name>_sw.rgba`.
        let sw_frame = sw
            .render_to_rgba(&scene, Size::new(MATRIX_WIDTH, MATRIX_HEIGHT), scale)
            .expect("software render succeeds");
        assert!(
            sw_frame.pixels.iter().any(|&b| b != 0),
            "software case `{name}` rendered blank"
        );
        let sw_case = format!("{name}_sw");
        let sw_report = verify_or_update_golden(
            GoldenStore {
                baseline_dir: &baseline_dir,
                failure_dir: &fail_dir,
                policy: sw_policy,
                update_baseline: update,
            },
            &sw_case,
            sw_frame.width,
            sw_frame.height,
            &sw_frame.pixels,
        )
        .unwrap_or_else(|err| panic!("software golden `{sw_case}` failed: {err}"));
        assert!(
            sw_report.passed,
            "software golden `{sw_case}` regressed against persisted baseline: {sw_report:?}"
        );

        // 2. GPU backend: compare against persisted `crates/testing/goldens/<name>_gpu.rgba`.
        let gpu_frame = gpu
            .render_to_rgba(&scene, Size::new(MATRIX_WIDTH, MATRIX_HEIGHT), scale)
            .expect("gpu render succeeds");
        assert!(
            gpu_frame.pixels.iter().any(|&b| b != 0),
            "gpu case `{name}` rendered blank"
        );
        let gpu_case = format!("{name}_gpu");
        let gpu_report = verify_or_update_golden(
            GoldenStore {
                baseline_dir: &baseline_dir,
                failure_dir: &fail_dir,
                policy: GoldenPolicy::gpu_cross_driver(),
                update_baseline: update,
            },
            &gpu_case,
            gpu_frame.width,
            gpu_frame.height,
            &gpu_frame.pixels,
        )
        .unwrap_or_else(|err| panic!("gpu golden `{gpu_case}` failed: {err}"));
        assert!(
            gpu_report.passed,
            "gpu golden `{gpu_case}` regressed against persisted baseline: {gpu_report:?}"
        );

        // 3. Terminal backend: compare against persisted `crates/testing/goldens/<name>_term.txt`.
        let term_harness = TestHarness::mount_with_config(
            StandardControlMatrixFixture::terminal_case(dir, disabled, safe_top),
            HarnessConfig::terminal(TERMINAL_COLS, TERMINAL_ROWS),
        );
        let term_frame = term_harness.render_terminal();
        let expected_btn = if disabled { "Disabled" } else { "Confirm" };
        assert!(
            term_frame.contains_text("Ironside UI") && term_frame.contains_text(expected_btn),
            "terminal case `{name}` missing title/button text:\n{}",
            term_frame.plain_text
        );
        let term_case = format!("{name}_term");
        let term_report = verify_or_update_text_golden(
            &baseline_dir,
            &fail_dir,
            &term_case,
            &term_frame.plain_text,
            update,
        )
        .unwrap_or_else(|err| panic!("terminal golden `{term_case}` failed: {err}"));
        assert!(
            term_report.passed,
            "terminal golden `{term_case}` regressed against persisted baseline: {term_report:?}"
        );
    }

    // 4. Focused interactive state matches its committed baseline and differs from unfocused dark.
    set_theme_mode(ThemeMode::Dark);
    let cfg = HarnessConfig::desktop(MATRIX_WIDTH, MATRIX_HEIGHT);
    let unfocused = TestHarness::mount_with_config(
        StandardControlMatrixFixture::matrix_case(LayoutDirection::Ltr, false, 0.0),
        cfg.clone(),
    );
    let mut focused = TestHarness::mount_with_config(
        StandardControlMatrixFixture::matrix_case(LayoutDirection::Ltr, false, 0.0),
        cfg,
    );
    let _ = focused.press_key(Key::Tab, Modifiers::default());

    let mut unf_scene = unfocused.scene();
    pin_scene_to_embedded_font(&mut unf_scene);
    let mut foc_scene = focused.scene();
    pin_scene_to_embedded_font(&mut foc_scene);

    let unf_frame = sw
        .render_to_rgba(&unf_scene, Size::new(MATRIX_WIDTH, MATRIX_HEIGHT), 1.0)
        .expect("unfocused software frame");
    let foc_frame = sw
        .render_to_rgba(&foc_scene, Size::new(MATRIX_WIDTH, MATRIX_HEIGHT), 1.0)
        .expect("focused software frame");
    let focused_report = verify_or_update_golden(
        GoldenStore {
            baseline_dir: &baseline_dir,
            failure_dir: &fail_dir,
            policy: sw_policy,
            update_baseline: update,
        },
        "focused_button_dark_sw",
        foc_frame.width,
        foc_frame.height,
        &foc_frame.pixels,
    )
    .expect("focused button golden check");
    assert!(
        focused_report.passed,
        "focused button golden regressed: {focused_report:?}"
    );
    let focus_delta = compare_rgba(
        foc_frame.width,
        foc_frame.height,
        &unf_frame.pixels,
        &foc_frame.pixels,
        GoldenPolicy::Exact,
    );
    assert!(
        !focus_delta.passed && focus_delta.differing_pixels > 0,
        "focused button must visually differ from unfocused state"
    );

    set_theme_mode(ThemeMode::Dark);
}

#[test]
fn persisted_baselines_fail_loudly_when_missing_and_catch_real_ui_regressions() {
    let _guard = RENDER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    SharedFontRegistry::global().register_font_bytes(EMBEDDED_TEST_FONT_TTF.to_vec());
    let mut gpu = GpuRenderer::new_headless().expect("headless Metal/DX12/wgpu adapter available");
    let mut sw = new_software_renderer();

    let baseline_dir = goldens_dir();
    let neg_fail_dir = failure_dir("negative_regression");
    let _ = std::fs::remove_dir_all(&neg_fail_dir);

    // 1. Missing baseline file must hard-fail when `update_baseline: false`.
    let missing_rgba = verify_or_update_golden(
        GoldenStore {
            baseline_dir: &baseline_dir,
            failure_dir: &neg_fail_dir,
            policy: GoldenPolicy::Exact,
            update_baseline: false,
        },
        "nonexistent_missing_baseline_sw",
        4,
        4,
        &[0u8; 64],
    );
    assert!(
        missing_rgba.is_err(),
        "missing RGBA baseline must return Err when update_baseline=false"
    );

    let missing_txt = verify_or_update_text_golden(
        &baseline_dir,
        &neg_fail_dir,
        "nonexistent_missing_baseline_term",
        "hello",
        false,
    );
    assert!(
        missing_txt.is_err(),
        "missing text baseline must return Err when update_baseline=false"
    );

    // 2. Real UI mutation rendered via SoftwareRenderer & GpuRenderer must fail against committed
    //    `dark_1x_ltr_sw.rgba` and `dark_1x_ltr_gpu.rgba` baselines.
    set_theme_mode(ThemeMode::Dark);
    let mutated_fixture = StandardControlMatrixFixture {
        title: "Ironside UI",
        badge_label: "ERR",
        badge_tone: Tone::Danger,
        button_label: "Cancel!",
        direction: LayoutDirection::Ltr,
        disabled_btn: false,
        progress: 0.15,
        safe_area_top: 10.0,
        terminal_compact: false,
    };
    let mutated_harness = TestHarness::mount_with_config(
        mutated_fixture,
        HarnessConfig::desktop(MATRIX_WIDTH, MATRIX_HEIGHT),
    );
    let mut mutated_scene = mutated_harness.scene();
    pin_scene_to_embedded_font(&mut mutated_scene);

    let mutated_sw = sw
        .render_to_rgba(&mutated_scene, Size::new(MATRIX_WIDTH, MATRIX_HEIGHT), 1.0)
        .expect("mutated software frame");
    let sw_neg = verify_or_update_golden(
        GoldenStore {
            baseline_dir: &baseline_dir,
            failure_dir: &neg_fail_dir,
            policy: GoldenPolicy::Exact,
            update_baseline: false,
        },
        "dark_1x_ltr_sw",
        mutated_sw.width,
        mutated_sw.height,
        &mutated_sw.pixels,
    )
    .expect("committed dark_1x_ltr_sw baseline must exist");
    assert!(
        !sw_neg.passed && sw_neg.differing_pixels > 0,
        "mutated UI must fail against committed Software baseline: {sw_neg:?}"
    );
    assert!(
        neg_fail_dir
            .join("dark_1x_ltr_sw_diff_heatmap.ppm")
            .exists(),
        "regression failure must emit diff heatmap triad artifact"
    );

    // 3. Even a single-pixel RGB tweak must fail exact match against committed Software baseline.
    let baseline_harness = TestHarness::mount_with_config(
        StandardControlMatrixFixture::matrix_case(LayoutDirection::Ltr, false, 0.0),
        HarnessConfig::desktop(MATRIX_WIDTH, MATRIX_HEIGHT),
    );
    let mut baseline_scene = baseline_harness.scene();
    pin_scene_to_embedded_font(&mut baseline_scene);
    let mut tweaked_sw = sw
        .render_to_rgba(&baseline_scene, Size::new(MATRIX_WIDTH, MATRIX_HEIGHT), 1.0)
        .expect("baseline software frame");
    tweaked_sw.pixels[0] = tweaked_sw.pixels[0].wrapping_add(5);
    let single_px_neg = verify_or_update_golden(
        GoldenStore {
            baseline_dir: &baseline_dir,
            failure_dir: &neg_fail_dir,
            policy: GoldenPolicy::Exact,
            update_baseline: false,
        },
        "dark_1x_ltr_sw",
        tweaked_sw.width,
        tweaked_sw.height,
        &tweaked_sw.pixels,
    )
    .expect("committed dark_1x_ltr_sw baseline must exist");
    assert!(
        !single_px_neg.passed && single_px_neg.differing_pixels >= 1,
        "single-pixel perturbation must fail Exact baseline verification: {single_px_neg:?}"
    );

    // 4. Real UI visual mutation must also fail perceptual `GoldenPolicy::gpu_cross_driver()`
    //    against committed `dark_1x_ltr_gpu.rgba`.
    let mutated_gpu = gpu
        .render_to_rgba(&mutated_scene, Size::new(MATRIX_WIDTH, MATRIX_HEIGHT), 1.0)
        .expect("mutated gpu frame");
    let gpu_neg = verify_or_update_golden(
        GoldenStore {
            baseline_dir: &baseline_dir,
            failure_dir: &neg_fail_dir,
            policy: GoldenPolicy::gpu_cross_driver(),
            update_baseline: false,
        },
        "dark_1x_ltr_gpu",
        mutated_gpu.width,
        mutated_gpu.height,
        &mutated_gpu.pixels,
    )
    .expect("committed dark_1x_ltr_gpu baseline must exist");
    assert!(
        !gpu_neg.passed,
        "mutated UI must fail against committed GPU baseline under gpu_cross_driver policy: {gpu_neg:?}"
    );

    // 5. Real Terminal text mutation must fail against committed `dark_1x_ltr_term.txt`.
    let mutated_term_harness = TestHarness::mount_with_config(
        StandardControlMatrixFixture {
            button_label: "Cancel!",
            ..StandardControlMatrixFixture::terminal_case(LayoutDirection::Ltr, false, 0.0)
        },
        HarnessConfig::terminal(TERMINAL_COLS, TERMINAL_ROWS),
    );
    let mutated_term = mutated_term_harness.render_terminal();
    let term_neg = verify_or_update_text_golden(
        &baseline_dir,
        &neg_fail_dir,
        "dark_1x_ltr_term",
        &mutated_term.plain_text,
        false,
    )
    .expect("committed dark_1x_ltr_term baseline must exist");
    assert!(
        !term_neg.passed && term_neg.expected_hash != term_neg.actual_hash,
        "mutated terminal UI must fail against committed terminal baseline: {term_neg:?}"
    );

    let _ = std::fs::remove_dir_all(&neg_fail_dir);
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
