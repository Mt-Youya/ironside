//! WHATWG Fullscreen API Living Standard conformance tests (`https://fullscreen.spec.whatwg.org/`).
//!
//! Active tests strictly exercise shipped Ironside production APIs:
//! - `ironside_core::system_ui` (`SystemBarsConfig`, `EdgeToEdgeMode`, `SystemBarStyle`,
//!   `WindowDecorations`, `TitleBarMode`, `WindowInsets`, `SafeAreaInsets`, `KeyboardInsets`,
//!   `DisplayInfo`, `ScreenOrientation`, `PlatformCapabilities`)
//! - `ironside_core::component::WindowEvent::FullscreenChanged` & `Runtime::dispatch_event`
//! - `ironside_platform::window_control` (`WindowController`, `WindowControlError`,
//!   `TaskbarProgressState`)
//!
//! Browser-specific DOM fullscreen APIs (`requestFullscreen`, `exitFullscreen`, top-layer
//! element stack, `fullscreenchange`/`fullscreenerror`, removing steps) are tracked as Option A
//! `#[ignore = "spec gap: ..."]` tests below.

use ironside_core::component::{Event, WindowEvent};
use ironside_core::geometry::{Insets, Size};
use ironside_core::system_ui::{
    DisplayInfo, EdgeToEdgeMode, KeyboardInsets, PlatformCapabilities, SafeAreaInsets,
    ScreenOrientation, SystemBarStyle, SystemBarsConfig, TitleBarMode, WindowDecorations,
    WindowInsets,
};
use ironside_core::viewport::TargetPlatform;
use ironside_engine::runtime::Runtime;
use ironside_platform::raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use ironside_platform::window_control::{
    TaskbarProgressState, WindowControlError, WindowController,
};

/// WHATWG Fullscreen / Ironside `SystemBarsConfig` presets:
/// Verifies `default()`, `edge_to_edge()`, `immersive()` contracts and JSON serde round-trips.
#[test]
fn fullscreen_system_bars_presets_and_serde_roundtrip() {
    let cases = [
        (
            "default",
            SystemBarsConfig::default(),
            true,
            true,
            false,
            EdgeToEdgeMode::Disabled,
            SystemBarStyle::Auto,
        ),
        (
            "edge_to_edge",
            SystemBarsConfig::edge_to_edge(),
            true,
            true,
            false,
            EdgeToEdgeMode::Enabled,
            SystemBarStyle::Auto,
        ),
        (
            "immersive",
            SystemBarsConfig::immersive(),
            false,
            false,
            true,
            EdgeToEdgeMode::Immersive,
            SystemBarStyle::LightContent,
        ),
    ];

    for (name, cfg, status_vis, nav_vis, home_hidden, edge, style) in cases {
        assert_eq!(cfg.status_bar_visible, status_vis, "{name}");
        assert_eq!(cfg.navigation_bar_visible, nav_vis, "{name}");
        assert_eq!(cfg.home_indicator_auto_hidden, home_hidden, "{name}");
        assert_eq!(cfg.edge_to_edge, edge, "{name}");
        assert_eq!(cfg.status_bar_style, style, "{name}");
        assert_eq!(cfg.navigation_bar_style, style, "{name}");

        let json = serde_json::to_string(&cfg).expect("serialize SystemBarsConfig");
        let back: SystemBarsConfig =
            serde_json::from_str(&json).expect("deserialize SystemBarsConfig");
        assert_eq!(back, cfg, "serde roundtrip failed for {name}");
    }
}

/// WHATWG Fullscreen / desktop chrome `WindowDecorations` & `TitleBarMode`:
/// Verifies default standard title bar, extended content mode, and hidden frameless fullscreen
/// decorations with JSON round-trips.
#[test]
fn fullscreen_window_decorations_and_title_bar_modes() {
    let std_dec = WindowDecorations::default();
    assert!(std_dec.visible);
    assert_eq!(std_dec.title_bar, TitleBarMode::Standard);
    assert_eq!(std_dec.title_bar_height, 28.0);
    assert_eq!(std_dec.draggable_strip_height, 28.0);
    assert_eq!(
        std_dec.system_buttons_inset,
        Insets::new(0.0, 0.0, 0.0, 0.0)
    );

    let modes = [
        (
            TitleBarMode::Standard,
            true,
            28.0_f32,
            Insets::new(0.0, 0.0, 0.0, 0.0),
        ),
        (
            TitleBarMode::ExtendedContent,
            true,
            36.0,
            Insets::new(0.0, 0.0, 0.0, 72.0),
        ),
        (
            TitleBarMode::Hidden,
            false,
            0.0,
            Insets::new(0.0, 0.0, 0.0, 0.0),
        ),
    ];

    for (mode, visible, height, buttons_inset) in modes {
        let dec = WindowDecorations {
            visible,
            title_bar: mode,
            title_bar_height: height,
            draggable_strip_height: height,
            system_buttons_inset: buttons_inset,
        };
        let json = serde_json::to_string(&dec).expect("serialize WindowDecorations");
        let back: WindowDecorations =
            serde_json::from_str(&json).expect("deserialize WindowDecorations");
        assert_eq!(back, dec);
    }
}

/// WHATWG Fullscreen / safe-area & viewport avoidance (`WindowInsets`, `SafeAreaInsets`,
/// `KeyboardInsets`):
/// Verifies `ZERO` immersive insets, per-edge max aggregation, keyboard override, and
/// sanitization of negative / NaN / infinite inputs.
#[test]
fn fullscreen_window_insets_aggregation_and_sanitization() {
    assert_eq!(WindowInsets::ZERO.safe_area(), SafeAreaInsets::ZERO);
    assert_eq!(
        WindowInsets::ZERO.effective_content_insets(),
        Insets::new(0.0, 0.0, 0.0, 0.0)
    );

    let insets = WindowInsets {
        status_bar: Insets::new(44.0, 0.0, 0.0, 0.0),
        navigation_bar: Insets::new(0.0, 0.0, 20.0, 0.0),
        home_indicator: Insets::new(0.0, 0.0, 34.0, 0.0),
        display_cutout: Insets::new(59.0, 12.0, 0.0, 12.0),
        system_gestures: Insets::new(0.0, 24.0, 0.0, 24.0),
        keyboard: KeyboardInsets::bottom(320.0),
        caption_bar: Insets::new(28.0, 0.0, 0.0, 0.0),
    };
    let safe = insets.safe_area();
    assert_eq!(safe, SafeAreaInsets::new(59.0, 12.0, 34.0, 12.0));
    assert_eq!(safe.horizontal(), 24.0);
    assert_eq!(safe.vertical(), 93.0);

    // Effective content insets take per-edge max with active keyboard height.
    assert_eq!(
        insets.effective_content_insets(),
        Insets::new(59.0, 12.0, 320.0, 12.0)
    );

    // Negative / NaN / Infinity values are clamped to 0.0 by `sanitized()`.
    let dirty = SafeAreaInsets::new(-10.0, f32::NAN, f32::INFINITY, 8.0).sanitized();
    assert_eq!(dirty, SafeAreaInsets::new(0.0, 0.0, 0.0, 8.0));
    let from_dirty = WindowInsets::from_safe_area(dirty);
    assert_eq!(from_dirty.safe_area(), dirty);
}

/// WHATWG Fullscreen / Display topology & `PlatformCapabilities`:
/// Verifies `DisplayInfo::primary` scaling, invalid scale/refresh fallback,
/// `ScreenOrientation::from_dimensions`, and `PlatformCapabilities::for_platform` matrix.
#[test]
fn fullscreen_display_info_orientation_and_platform_capabilities() {
    let cases = [
        (
            Size::new(1920.0, 1080.0),
            2.0,
            120.0,
            2.0,
            120.0,
            ScreenOrientation::Landscape,
        ),
        (
            Size::new(390.0, 844.0),
            3.0,
            60.0,
            3.0,
            60.0,
            ScreenOrientation::Portrait,
        ),
        (
            Size::new(800.0, 800.0),
            0.0,
            -30.0,
            1.0,
            60.0,
            ScreenOrientation::Portrait,
        ),
        (
            Size::new(1280.0, 720.0),
            f32::NAN,
            f32::INFINITY,
            1.0,
            60.0,
            ScreenOrientation::Landscape,
        ),
    ];
    for (logical, raw_scale, raw_hz, exp_scale, exp_hz, exp_orient) in cases {
        let info = DisplayInfo::primary(logical, raw_scale, raw_hz);
        assert!(info.is_primary);
        assert_eq!(info.scale_factor, exp_scale);
        assert_eq!(info.refresh_rate_hz, exp_hz);
        assert_eq!(info.orientation, exp_orient);
        assert_eq!(
            info.physical_size,
            Size::new(logical.width * exp_scale, logical.height * exp_scale)
        );
    }

    // Mobile platforms support system_bars + edge_to_edge; Terminal/Headless support neither.
    for platform in [
        TargetPlatform::Ios,
        TargetPlatform::Android,
        TargetPlatform::HarmonyOS,
    ] {
        let caps = PlatformCapabilities::for_platform(platform);
        assert!(caps.system_bars, "{platform:?}");
        assert!(caps.edge_to_edge, "{platform:?}");
    }
    for platform in [TargetPlatform::Terminal, TargetPlatform::Headless] {
        let caps = PlatformCapabilities::for_platform(platform);
        assert!(!caps.multi_window, "{platform:?}");
        assert!(!caps.system_bars, "{platform:?}");
        assert!(!caps.edge_to_edge, "{platform:?}");
    }
}

struct MinimalController;

impl WindowController for MinimalController {
    fn show(&self) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn hide(&self) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn focus(&self) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn set_title(&self, _title: &str) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn set_minimized(&self, _minimized: bool) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn set_always_on_top(&self, _always_on_top: bool) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn drag_window(&self) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn set_taskbar_progress(&self, _state: TaskbarProgressState) -> Result<(), WindowControlError> {
        Ok(())
    }
    fn raw_window_handle(&self) -> Result<RawWindowHandle, WindowControlError> {
        Err(WindowControlError::Unsupported("headless"))
    }
    fn raw_display_handle(&self) -> Result<RawDisplayHandle, WindowControlError> {
        Err(WindowControlError::Unsupported("headless"))
    }
}

/// WHATWG Fullscreen / Ironside `WindowEvent::FullscreenChanged` & `WindowController` defaults:
/// Verifies window-level fullscreen events dispatch cleanly on `Runtime`, and `WindowController`
/// optional fullscreen/maximize/monitor methods fail explicitly with `Unsupported`.
#[test]
fn fullscreen_window_event_and_controller_default_contract() {
    let rt = Runtime::new();
    for entering in [true, false] {
        let ev = Event::Window(WindowEvent::FullscreenChanged(entering));
        assert_eq!(ev.target_widget_id(), None);
        assert!(!rt.dispatch_event_handled(ev).unwrap());
    }

    let ctrl = MinimalController;
    assert!(matches!(
        ctrl.set_fullscreen(true),
        Err(WindowControlError::Unsupported(_))
    ));
    assert!(matches!(
        ctrl.is_fullscreen(),
        Err(WindowControlError::Unsupported(_))
    ));
    assert!(matches!(
        ctrl.set_maximized(true),
        Err(WindowControlError::Unsupported(_))
    ));
    assert!(matches!(
        ctrl.current_monitor_size(),
        Err(WindowControlError::Unsupported(_))
    ));

    // TaskbarProgressState::normalized clamps out-of-range and NaN values into [0.0, 1.0].
    assert_eq!(
        TaskbarProgressState::Normal(1.5).normalized(),
        TaskbarProgressState::Normal(1.0)
    );
    assert_eq!(
        TaskbarProgressState::Paused(-0.2).normalized(),
        TaskbarProgressState::Paused(0.0)
    );
    assert_eq!(
        TaskbarProgressState::Error(f32::NAN).normalized(),
        TaskbarProgressState::Error(0.0)
    );
}

// --- Option A `#[ignore = "spec gap: ..."]` conformance tests ---

/// WHATWG Fullscreen §2 Model & §3 API:
/// `Element.requestFullscreen(options)` with `FullscreenNavigationUI` (`auto`/`show`/`hide`),
/// `Document.fullscreenElement`, and ordered top-layer element stack with re-promotion.
#[test]
#[ignore = "spec gap: WHATWG Fullscreen §2/§3 — DOM element-level requestFullscreen(), fullscreenElement, and top-layer stack are not implemented"]
fn fullscreen_gap_element_request_and_top_layer_stack() {
    let vectors = [
        (
            "requestFullscreen(outer, hide)",
            vec!["outer"],
            Some("outer"),
        ),
        (
            "requestFullscreen(inner, hide) nested",
            vec!["outer", "inner"],
            Some("inner"),
        ),
        (
            "requestFullscreen(outer, show) re-promotes to top",
            vec!["inner", "outer"],
            Some("outer"),
        ),
    ];
    assert_eq!(vectors.len(), 3);
    unimplemented!(
        "spec gap: WHATWG Fullscreen §2/§3 missing ({} WPT vectors: {:?})",
        vectors.len(),
        vectors[0]
    );
}

/// WHATWG Fullscreen §3 `fullscreen element ready check`:
/// Rejecting disconnected nodes, inactive documents, disabled permissions policy
/// (`fullscreenEnabled == false`), or missing transient user activation, queuing `fullscreenerror`.
#[test]
#[ignore = "spec gap: WHATWG Fullscreen §3 — fullscreen element ready check, fullscreenEnabled policy, and fullscreenchange/fullscreenerror events are not implemented"]
fn fullscreen_gap_ready_check_and_error_events() {
    let vectors = [
        (
            "disconnected_node",
            "TypeError + queue fullscreenerror on element",
        ),
        ("inactive_document", "TypeError + queue fullscreenerror"),
        (
            "fullscreenEnabled=false",
            "TypeError + queue fullscreenerror",
        ),
        (
            "no_transient_activation",
            "TypeError + queue fullscreenerror",
        ),
    ];
    assert_eq!(vectors.len(), 4);
    unimplemented!(
        "spec gap: WHATWG Fullscreen §3 ready check missing ({} WPT vectors: {:?})",
        vectors.len(),
        vectors[0]
    );
}

/// WHATWG Fullscreen §2 `removing steps` & §3 `Document.exitFullscreen()`:
/// Layer-by-layer `exitFullscreen()` popping, rejecting `exitFullscreen()` when stack is empty,
/// automatic unfullscreen of removed element and its descendants, and `::backdrop` pseudo-element.
#[test]
#[ignore = "spec gap: WHATWG Fullscreen §2/§3 — Document.exitFullscreen(), removing steps for fullscreen descendants, and ::backdrop are not implemented"]
fn fullscreen_gap_exit_fullscreen_and_removing_steps() {
    let vectors = [
        ("exitFullscreen on empty stack", "rejects with TypeError"),
        (
            "exitFullscreen with 2 layers",
            "pops top layer, keeps outer fullscreen, queues fullscreenchange",
        ),
        (
            "remove ancestor of fullscreen descendant",
            "unfullscreens descendant and restores system UI when stack empties",
        ),
    ];
    assert_eq!(vectors.len(), 3);
    unimplemented!(
        "spec gap: WHATWG Fullscreen §2/§3 missing ({} WPT vectors: {:?})",
        vectors.len(),
        vectors[0]
    );
}
