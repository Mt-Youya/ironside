use std::ffi::c_void;
use std::ptr;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Duration;

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::style::{Color, FlexDirection, FlexLayout, LayoutMode, Overflow, Style};
use ironside_core::text::TextEditor;
use ironside_reactivity::Signal;
use ironside_ui::app_controller::{
    AppController, HapticFeedbackKind, OVERSCROLL_MAX_LOGICAL_PX, OVERSCROLL_RESISTANCE,
    SafeAreaInsets, ScreenOrientation, TouchPhase,
};
use ironside_widget::{TextInput, TextInputMode};

struct ScrollAndInputPage {
    editor: Signal<TextEditor>,
}

impl Component for ScrollAndInputPage {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let mut rows = Vec::new();
        for i in 0..20 {
            rows.push(
                WidgetNode::container(vec![WidgetNode::text(format!("Row {i}"))]).with_style(
                    Style {
                        width: Some(300.0),
                        height: Some(30.0),
                        flex_shrink: Some(0.0),
                        background_color: Some(Color::rgb(30, 35, 45)),
                        ..Style::default()
                    },
                ),
            );
        }

        let scroll_box = WidgetNode::container(rows).with_style(Style {
            width: Some(300.0),
            height: Some(150.0),
            overflow: Some(Overflow::Scroll),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                ..FlexLayout::default()
            })),
            ..Style::default()
        });

        let input = WidgetNode::component(
            TextInput::new(self.editor)
                .mode(TextInputMode::SingleLine)
                .width(280.0),
        );

        WidgetNode::container(vec![scroll_box, input]).with_style(Style {
            width: Some(320.0),
            height: Some(400.0),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}

#[test]
fn mobile_touch_drag_inertia_safe_area_keyboard_avoidance_and_ime_preedit() {
    let editor = Signal::new(TextEditor::new());
    let mut ctrl = AppController::new();
    ctrl.start(ScrollAndInputPage { editor });
    ctrl.attach_headless_surface(640, 800, 2.0)
        .expect("attach headless");

    let kb_events: Arc<Mutex<Vec<bool>>> = Arc::new(Mutex::new(Vec::new()));
    let kb_events_cb = Arc::clone(&kb_events);
    let kb_flag = Arc::new(AtomicBool::new(false));
    let kb_flag_cb = Arc::clone(&kb_flag);
    ctrl.set_soft_keyboard_visibility_callback(move |visible| {
        kb_flag_cb.store(visible, Ordering::SeqCst);
        kb_events_cb.lock().unwrap().push(visible);
    });

    // 1. Touch drag inside scroll container (logical y=100 -> y=40 at 2x scale -> physical 200 -> 80)
    assert!(ctrl.on_touch_at(TouchPhase::Down, 100.0, 200.0, Duration::from_millis(0)));
    assert!(ctrl.on_touch_at(TouchPhase::Move, 100.0, 80.0, Duration::from_millis(30)));
    let _ = ctrl.on_touch_at(TouchPhase::Up, 100.0, 80.0, Duration::from_millis(35));

    // Inertia should be active and produce a frame deadline.
    assert!(ctrl.next_deadline().is_some());
    assert!(ctrl.advance_time(Duration::from_millis(60)));
    // Advancing far enough lets friction decay inertia to zero.
    for step in 1..=60 {
        let _ = ctrl.advance_time(Duration::from_millis(60 + step * 32));
    }
    assert_eq!(ctrl.next_deadline(), None);

    // 2. Focus TextInput -> soft keyboard callback turns visible = true.
    assert!(ctrl.focus_next().is_some());
    assert!(ctrl.soft_keyboard_visible());
    assert!(kb_flag.load(Ordering::SeqCst));

    // 3. Safe area and soft keyboard height compute positive avoidance offset when keyboard
    //    occludes the focused input (located around y=150..186 inside 400px viewport).
    ctrl.set_safe_area_insets(SafeAreaInsets::new(44.0, 0.0, 34.0, 0.0));
    assert_eq!(ctrl.safe_area_insets().bottom, 34.0);
    let avoidance = ctrl.set_soft_keyboard_height(260.0);
    assert!(
        avoidance > 0.0,
        "expected positive keyboard avoidance offset, got {avoidance}"
    );
    assert_eq!(ctrl.keyboard_avoidance_offset(), avoidance);
    let vp_offset = ctrl.app().unwrap().runtime().viewport_offset();
    assert!((vp_offset.1 - (44.0 - avoidance)).abs() < 1e-3);

    // 4. IME composition (preedit) + commit text flows into TextInput & IME snapshot.
    assert!(ctrl.on_ime_preedit("nihao", Some((5, 5))));
    assert_eq!(
        ctrl.ime_snapshot().unwrap().composing_text.as_str(),
        "nihao"
    );
    assert!(ctrl.on_text_input("你好"));
    assert_eq!(editor.get().text, "你好");
    assert_eq!(ctrl.ime_snapshot().unwrap().text_before_cursor(8), "你好");

    // 5. Clearing focus hides soft keyboard and clears IME snapshot.
    assert!(ctrl.clear_focus());
    assert!(!ctrl.soft_keyboard_visible());
    assert!(ctrl.ime_snapshot().is_none());
    assert_eq!(*kb_events.lock().unwrap(), vec![true, false]);

    // 6. Extended C-FFI surface (touch_at, advance_time, color scheme, a11y JSON export).
    #[allow(unsafe_code)]
    unsafe {
        use ironside_ui::mobile_bridge::{
            ironside_app_advance_time, ironside_app_attach_headless,
            ironside_app_create_todo_kernel, ironside_app_destroy,
            ironside_app_export_a11y_snapshot_json, ironside_app_next_deadline_ms,
            ironside_app_on_touch_at, ironside_app_set_system_color_scheme, ironside_string_free,
        };
        let handle = ironside_app_create_todo_kernel();
        assert!(!handle.is_null());
        assert_eq!(ironside_app_attach_headless(handle, 390, 844, 3.0), 0);
        assert!(ironside_app_on_touch_at(handle, 0, 100.0, 200.0, 10) >= 0);
        assert!(ironside_app_advance_time(handle, 26) >= 0);
        assert!(ironside_app_next_deadline_ms(handle) >= -1);
        assert!(ironside_app_set_system_color_scheme(handle, 0) >= 0);
        let a11y_ptr = ironside_app_export_a11y_snapshot_json(handle);
        assert!(!a11y_ptr.is_null());
        let json = std::ffi::CStr::from_ptr(a11y_ptr).to_str().unwrap();
        assert!(json.contains("nodes"));
        ironside_string_free(a11y_ptr);
        ironside_app_destroy(handle);
    }
}

#[test]
fn orientation_transitions_and_callback_only_fire_on_portrait_landscape_crossings() {
    let editor = Signal::new(TextEditor::new());
    let mut ctrl = AppController::new();
    ctrl.start(ScrollAndInputPage { editor });
    ctrl.attach_headless_surface(640, 800, 2.0)
        .expect("attach portrait headless surface");
    assert_eq!(ctrl.orientation(), ScreenOrientation::Portrait);

    let events: Arc<Mutex<Vec<ScreenOrientation>>> = Arc::new(Mutex::new(Vec::new()));
    let events_cb = Arc::clone(&events);
    ctrl.set_orientation_callback(move |orientation| {
        events_cb.lock().unwrap().push(orientation);
    });

    // Portrait -> Portrait does not fire callback.
    ctrl.resize(600, 800, 2.0);
    assert_eq!(ctrl.orientation(), ScreenOrientation::Portrait);
    assert!(events.lock().unwrap().is_empty());

    // Portrait -> Landscape crosses boundary and fires callback.
    ctrl.resize(900, 600, 2.0);
    assert_eq!(ctrl.orientation(), ScreenOrientation::Landscape);
    assert_eq!(*events.lock().unwrap(), vec![ScreenOrientation::Landscape]);

    // Landscape -> Landscape does not fire again.
    ctrl.resize(1000, 600, 2.0);
    assert_eq!(ctrl.orientation(), ScreenOrientation::Landscape);
    assert_eq!(*events.lock().unwrap(), vec![ScreenOrientation::Landscape]);

    // Square (width == height) resolves to Portrait (width > height => Landscape, else Portrait).
    ctrl.resize(600, 600, 2.0);
    assert_eq!(ctrl.orientation(), ScreenOrientation::Portrait);
    assert_eq!(
        *events.lock().unwrap(),
        vec![ScreenOrientation::Landscape, ScreenOrientation::Portrait]
    );

    // Portrait -> Landscape fires again.
    ctrl.resize(800, 500, 2.0);
    assert_eq!(ctrl.orientation(), ScreenOrientation::Landscape);
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            ScreenOrientation::Landscape,
            ScreenOrientation::Portrait,
            ScreenOrientation::Landscape,
        ]
    );

    #[allow(unsafe_code)]
    unsafe {
        use ironside_ui::mobile_bridge::{
            ironside_app_attach_headless, ironside_app_create_todo_kernel, ironside_app_destroy,
            ironside_app_orientation, ironside_app_resize,
        };
        assert_eq!(ironside_app_orientation(ptr::null()), -1);
        let handle = ironside_app_create_todo_kernel();
        assert!(!handle.is_null());
        assert_eq!(ironside_app_attach_headless(handle, 390, 844, 3.0), 0);
        assert_eq!(ironside_app_orientation(handle), 0);
        assert_eq!(ironside_app_resize(handle, 844, 390, 3.0), 0);
        assert_eq!(ironside_app_orientation(handle), 1);
        ironside_app_destroy(handle);
    }
}

struct HapticFfiState {
    codes: Mutex<Vec<i32>>,
    releases: AtomicUsize,
}

#[allow(unsafe_code)]
extern "C" fn record_haptic_ffi(kind_code: i32, user_data: *mut c_void) {
    let state = unsafe { &*(user_data as *const HapticFfiState) };
    state.codes.lock().unwrap().push(kind_code);
}

#[allow(unsafe_code)]
extern "C" fn release_haptic_ffi(user_data: *mut c_void) {
    let state = unsafe { Arc::from_raw(user_data as *const HapticFfiState) };
    state.releases.fetch_add(1, Ordering::SeqCst);
}

#[test]
fn haptic_callback_and_ffi_exact_once_release() {
    assert_eq!(
        HapticFeedbackKind::from_code(0),
        Some(HapticFeedbackKind::Light)
    );
    assert_eq!(
        HapticFeedbackKind::from_code(1),
        Some(HapticFeedbackKind::Medium)
    );
    assert_eq!(
        HapticFeedbackKind::from_code(2),
        Some(HapticFeedbackKind::Heavy)
    );
    assert_eq!(
        HapticFeedbackKind::from_code(3),
        Some(HapticFeedbackKind::Selection)
    );
    assert_eq!(
        HapticFeedbackKind::from_code(4),
        Some(HapticFeedbackKind::Success)
    );
    assert_eq!(
        HapticFeedbackKind::from_code(5),
        Some(HapticFeedbackKind::Warning)
    );
    assert_eq!(
        HapticFeedbackKind::from_code(6),
        Some(HapticFeedbackKind::Error)
    );
    assert_eq!(HapticFeedbackKind::from_code(-1), None);
    assert_eq!(HapticFeedbackKind::from_code(7), None);

    let mut ctrl = AppController::new();
    assert!(!ctrl.trigger_haptic(HapticFeedbackKind::Light));

    let captured: Arc<Mutex<Vec<HapticFeedbackKind>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_cb = Arc::clone(&captured);
    ctrl.set_haptic_callback(move |kind| {
        captured_cb.lock().unwrap().push(kind);
    });
    assert!(ctrl.trigger_haptic(HapticFeedbackKind::Selection));
    assert!(ctrl.trigger_haptic(HapticFeedbackKind::Success));
    assert_eq!(
        *captured.lock().unwrap(),
        vec![HapticFeedbackKind::Selection, HapticFeedbackKind::Success]
    );

    ctrl.clear_haptic_callback();
    assert!(!ctrl.trigger_haptic(HapticFeedbackKind::Error));

    #[allow(unsafe_code)]
    unsafe {
        use ironside_ui::mobile_bridge::{
            ironside_app_create_todo_kernel, ironside_app_destroy,
            ironside_app_set_haptic_callback, ironside_app_trigger_haptic,
        };
        assert_eq!(ironside_app_trigger_haptic(ptr::null_mut(), 0), -1);

        let untouched = Arc::new(HapticFfiState {
            codes: Mutex::new(Vec::new()),
            releases: AtomicUsize::new(0),
        });
        assert_eq!(
            ironside_app_set_haptic_callback(
                ptr::null_mut(),
                Some(record_haptic_ffi),
                Arc::as_ptr(&untouched) as *mut c_void,
                Some(release_haptic_ffi),
            ),
            -1
        );
        // Failed registration on null handle MUST NOT invoke release_fn.
        assert_eq!(untouched.releases.load(Ordering::SeqCst), 0);

        let handle = ironside_app_create_todo_kernel();
        assert!(!handle.is_null());
        assert_eq!(ironside_app_trigger_haptic(handle, 0), 0);
        assert_eq!(ironside_app_trigger_haptic(handle, -1), -1);
        assert_eq!(ironside_app_trigger_haptic(handle, 99), -1);

        let first = Arc::new(HapticFfiState {
            codes: Mutex::new(Vec::new()),
            releases: AtomicUsize::new(0),
        });
        assert_eq!(
            ironside_app_set_haptic_callback(
                handle,
                Some(record_haptic_ffi),
                Arc::into_raw(Arc::clone(&first)) as *mut c_void,
                Some(release_haptic_ffi),
            ),
            0
        );
        assert_eq!(ironside_app_trigger_haptic(handle, 0), 1);
        assert_eq!(ironside_app_trigger_haptic(handle, 3), 1);
        assert_eq!(ironside_app_trigger_haptic(handle, 6), 1);
        assert_eq!(*first.codes.lock().unwrap(), vec![0, 3, 6]);
        assert_eq!(first.releases.load(Ordering::SeqCst), 0);

        // Replacing releases `first` exactly once.
        let second = Arc::new(HapticFfiState {
            codes: Mutex::new(Vec::new()),
            releases: AtomicUsize::new(0),
        });
        assert_eq!(
            ironside_app_set_haptic_callback(
                handle,
                Some(record_haptic_ffi),
                Arc::into_raw(Arc::clone(&second)) as *mut c_void,
                Some(release_haptic_ffi),
            ),
            0
        );
        assert_eq!(first.releases.load(Ordering::SeqCst), 1);
        assert_eq!(second.releases.load(Ordering::SeqCst), 0);
        assert_eq!(ironside_app_trigger_haptic(handle, 4), 1);
        assert_eq!(*second.codes.lock().unwrap(), vec![4]);

        // Clearing releases `second` exactly once.
        assert_eq!(
            ironside_app_set_haptic_callback(handle, None, ptr::null_mut(), None),
            0
        );
        assert_eq!(second.releases.load(Ordering::SeqCst), 1);
        assert_eq!(ironside_app_trigger_haptic(handle, 1), 0);

        // Destroying handle releases `third` exactly once.
        let third = Arc::new(HapticFfiState {
            codes: Mutex::new(Vec::new()),
            releases: AtomicUsize::new(0),
        });
        assert_eq!(
            ironside_app_set_haptic_callback(
                handle,
                Some(record_haptic_ffi),
                Arc::into_raw(Arc::clone(&third)) as *mut c_void,
                Some(release_haptic_ffi),
            ),
            0
        );
        ironside_app_destroy(handle);
        assert_eq!(third.releases.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn elastic_overscroll_bounce_clamp_viewport_offset_and_spring_return() {
    let editor = Signal::new(TextEditor::new());
    let mut ctrl = AppController::new();
    ctrl.start(ScrollAndInputPage { editor });
    ctrl.attach_headless_surface(640, 800, 2.0)
        .expect("attach headless");
    ctrl.set_safe_area_insets(SafeAreaInsets::new(20.0, 0.0, 0.0, 10.0));
    assert_eq!(ctrl.overscroll_offset(), (0.0, 0.0));

    // 1. Pull DOWN at top boundary (physical y=100 -> y=200 at 2x scale => logical dy=+50).
    // Nonlinear iOS-style rubber-band via `AxisScrollPhysics` (`c * d * x / (d + c * x)`).
    assert!(ctrl.on_touch_at(TouchPhase::Down, 100.0, 100.0, Duration::from_millis(0)));
    assert!(ctrl.on_touch_at(TouchPhase::Move, 100.0, 200.0, Duration::from_millis(16)));
    let expected_y = ctrl.overscroll_offset().1;
    assert!(
        expected_y > 0.0 && expected_y < 50.0 && expected_y > 50.0 * OVERSCROLL_RESISTANCE,
        "expected nonlinear rubber-band overscroll in (17.5, 50.0), got {:?}",
        ctrl.overscroll_offset()
    );
    let vp_offset = ctrl.app().unwrap().runtime().viewport_offset();
    assert!((vp_offset.0 - 10.0).abs() < 1e-3);
    assert!((vp_offset.1 - (20.0 + expected_y)).abs() < 1e-3);

    // 2. Pulling far past boundary clamps to +96.0 logical px and holds while finger is down.
    assert!(ctrl.on_touch_at(TouchPhase::Move, 100.0, 1400.0, Duration::from_millis(32)));
    assert!(
        (ctrl.overscroll_offset().1 - OVERSCROLL_MAX_LOGICAL_PX).abs() < 1e-3,
        "expected clamped overscroll {}, got {:?}",
        OVERSCROLL_MAX_LOGICAL_PX,
        ctrl.overscroll_offset()
    );
    let _ = ctrl.advance_time(Duration::from_millis(48));
    assert!(
        (ctrl.overscroll_offset().1 - OVERSCROLL_MAX_LOGICAL_PX).abs() < 1e-3,
        "overscroll must not spring-decay while finger is held down"
    );

    // 3. Releasing finger activates spring return deadline and smoothly decays back to (0, 0).
    let _ = ctrl.on_touch_at(TouchPhase::Up, 100.0, 1400.0, Duration::from_millis(50));
    assert!(ctrl.next_deadline().is_some());

    assert!(ctrl.advance_time(Duration::from_millis(66)));
    let after_one_tick = ctrl.overscroll_offset().1;
    assert!(
        after_one_tick > 0.0 && after_one_tick < OVERSCROLL_MAX_LOGICAL_PX,
        "expected smooth spring decay after release, got {after_one_tick}"
    );
    let vp_during_spring = ctrl.app().unwrap().runtime().viewport_offset();
    assert!((vp_during_spring.1 - (20.0 + after_one_tick)).abs() < 1e-3);

    for step in 1..=60 {
        let _ = ctrl.advance_time(Duration::from_millis(66 + step * 16));
    }
    assert_eq!(ctrl.overscroll_offset(), (0.0, 0.0));
    assert_eq!(ctrl.next_deadline(), None);
    let vp_settled = ctrl.app().unwrap().runtime().viewport_offset();
    assert!((vp_settled.1 - 20.0).abs() < 1e-3);

    // 4. Inertial fling hitting top boundary bounces into overscroll and settles cleanly.
    // First scroll down into the list (logical dy = -25 => scroll_y > 0).
    let _ = ctrl.on_touch_at(TouchPhase::Down, 100.0, 200.0, Duration::from_millis(2000));
    assert!(ctrl.on_touch_at(TouchPhase::Move, 100.0, 150.0, Duration::from_millis(2050)));
    let _ = ctrl.on_touch_at(TouchPhase::Up, 100.0, 150.0, Duration::from_millis(2100));
    for step in 1..=40 {
        let _ = ctrl.advance_time(Duration::from_millis(2100 + step * 32));
    }
    assert_eq!(ctrl.overscroll_offset(), (0.0, 0.0));

    // Now fling back toward top boundary with high downward finger speed so inertia hits y=0.
    let _ = ctrl.on_touch_at(TouchPhase::Down, 100.0, 120.0, Duration::from_millis(4000));
    assert!(ctrl.on_touch_at(TouchPhase::Move, 100.0, 150.0, Duration::from_millis(4010)));
    let _ = ctrl.on_touch_at(TouchPhase::Up, 100.0, 150.0, Duration::from_millis(4012));

    let mut peak_bounce = 0.0_f32;
    for step in 1..=80 {
        let _ = ctrl.advance_time(Duration::from_millis(4012 + step * 16));
        peak_bounce = peak_bounce.max(ctrl.overscroll_offset().1);
    }
    assert!(
        peak_bounce > 0.0,
        "expected inertial fling into top boundary to produce positive overscroll bounce"
    );
    assert_eq!(ctrl.overscroll_offset(), (0.0, 0.0));
    assert_eq!(ctrl.next_deadline(), None);

    // 5. FFI `ironside_app_overscroll_y` guard & live overscroll reporting.
    #[allow(unsafe_code)]
    unsafe {
        use ironside_ui::mobile_bridge::{
            IronsideAppHandle, ironside_app_advance_time, ironside_app_destroy,
            ironside_app_on_touch_at, ironside_app_overscroll_y,
        };
        assert_eq!(ironside_app_overscroll_y(ptr::null()), 0.0);

        let handle = IronsideAppHandle::from_controller(ctrl);
        assert!(ironside_app_on_touch_at(handle, 0, 100.0, 100.0, 6000) >= 0);
        assert!(ironside_app_on_touch_at(handle, 1, 100.0, 200.0, 6016) >= 0);
        assert!(
            (ironside_app_overscroll_y(handle) - expected_y).abs() < 1e-3,
            "expected FFI overscroll_y == {expected_y}"
        );
        assert!(ironside_app_on_touch_at(handle, 2, 100.0, 200.0, 6032) >= 0);
        for step in 1..=60 {
            let _ = ironside_app_advance_time(handle, 6032 + step * 16);
        }
        assert_eq!(ironside_app_overscroll_y(handle), 0.0);
        ironside_app_destroy(handle);
    }
}
