use std::time::Duration;

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::style::Color;
use ironside_engine::runtime::{
    DisplayRefreshRate, Easing, Keyframe, KeyframeTrack, ReducedMotionPolicy, Runtime,
    SpringConfig, StaggerDirection, StaggerSequence, TransitionSpec,
};

struct Dummy;
impl Component for Dummy {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::text("anim")
    }
}

#[test]
fn transitions_interpolate_color_size_opacity_and_clear_next_deadline_when_done() {
    let mut rt = Runtime::new();
    let id = rt.mount(Dummy);
    rt.set_display_refresh_rate(DisplayRefreshRate::Hz120);

    rt.advance_time(Duration::from_millis(100));
    rt.start_scalar_transition(
        id,
        "opacity",
        0.0,
        1.0,
        TransitionSpec::new(Duration::from_millis(200), Easing::Linear),
    );
    rt.start_color_transition(
        id,
        "background",
        Color::rgba(0, 0, 0, 255),
        Color::rgba(200, 100, 50, 255),
        TransitionSpec::new(Duration::from_millis(200), Easing::EaseInOut),
    );

    assert!(rt.has_active_transitions());
    assert_eq!(
        rt.next_deadline_ns(),
        Some(100_000_000 + DisplayRefreshRate::Hz120.frame_interval_ns())
    );
    // Compositor-only properties mark compositor dirty while skipping layout relayout.
    let dirty = rt.take_motion_dirty_state();
    assert!(dirty.is_compositor_only());

    // Midpoint (t = 0.5 -> EaseInOut(0.5) = 0.5)
    rt.advance_time(Duration::from_millis(200));
    let op = rt.sample_scalar_transition(id, "opacity").unwrap();
    assert!((op - 0.5).abs() < 1e-4);
    assert_eq!(
        rt.sample_color_transition(id, "background"),
        Some(Color::rgba(100, 50, 25, 255))
    );
    assert!(rt.has_active_transitions());
    assert_eq!(
        rt.next_deadline_ns(),
        Some(200_000_000 + DisplayRefreshRate::Hz120.frame_interval_ns())
    );

    // After completion (t >= 300ms): transitions pruned, next_deadline stops (zero idle frames).
    rt.advance_time(Duration::from_millis(300));
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);
    assert_eq!(rt.next_deadline(), None);
    assert_eq!(rt.next_deadline_ms(), None);
}

#[test]
fn adaptive_refresh_rates_60_to_240hz_and_velocity_inheriting_spring_retarget() {
    let mut rt = Runtime::new();
    let id = rt.mount(Dummy);

    for rate in [
        DisplayRefreshRate::Hz60,
        DisplayRefreshRate::Hz90,
        DisplayRefreshRate::Hz120,
        DisplayRefreshRate::Hz144,
        DisplayRefreshRate::Hz240,
    ] {
        rt.set_display_refresh_rate(rate);
        let base_ns = rt.now_ns();
        rt.start_scalar_transition(
            id,
            "translate_x",
            0.0,
            100.0,
            TransitionSpec::new(Duration::from_millis(300), Easing::Linear),
        );
        assert_eq!(
            rt.next_deadline_ns(),
            Some(base_ns + rate.frame_interval_ns())
        );
        rt.advance_to_ns(base_ns + 350_000_000);
        assert_eq!(rt.next_deadline_ns(), None);
    }

    // Interruptible velocity-inheriting spring retargeting:
    let start_ns = rt.now_ns();
    rt.start_spring_transition(id, "translate_y", 0.0, 200.0, SpringConfig::snappy());
    rt.advance_to_ns(start_ns + 40_000_000);
    let mid_pos = rt.sample_scalar_transition(id, "translate_y").unwrap();
    let mid_vel = rt.sample_spring_velocity(id, "translate_y").unwrap();
    assert!(mid_pos > 10.0 && mid_pos < 190.0);
    assert!(
        mid_vel > 0.0,
        "spring must have positive velocity mid-flight"
    );

    // Retarget back to 0.0 mid-flight: position and velocity must stay continuous (no teleport).
    let retarget_ns = rt.now_ns();
    rt.start_spring_transition(id, "translate_y", 0.0, 0.0, SpringConfig::snappy());
    let after_pos = rt.sample_scalar_transition(id, "translate_y").unwrap();
    let after_vel = rt.sample_spring_velocity(id, "translate_y").unwrap();
    assert!((after_pos - mid_pos).abs() < 0.05);
    assert!((after_vel - mid_vel).abs() < 1.0);

    // Settles cleanly and drops deadline to None.
    rt.advance_to_ns(retarget_ns + 2_000_000_000);
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);
}

#[test]
fn keyframes_stagger_compositor_layer_skip_and_reduced_motion_downgrade() {
    let mut rt = Runtime::new();
    let id = rt.mount(Dummy);

    // Keyframe + stagger schedule:
    let track = KeyframeTrack::new(
        Duration::from_millis(200),
        vec![
            Keyframe::new(0.0, 0.0),
            Keyframe::new(0.5, 50.0),
            Keyframe::new(1.0, 100.0),
        ],
    );
    rt.start_keyframe_scalar(id, "opacity", track);
    let _ = rt.take_motion_dirty_state();
    rt.advance_to_ns(100_000_000);
    assert!((rt.sample_scalar_transition(id, "opacity").unwrap() - 50.0).abs() < 1e-3);
    assert!(rt.take_motion_dirty_state().is_compositor_only());

    // Layout property marks layout_dirty = true:
    rt.start_scalar_transition(
        id,
        "width",
        100.0,
        200.0,
        TransitionSpec::new(Duration::from_millis(100), Easing::Linear),
    );
    assert!(rt.take_motion_dirty_state().layout_dirty);

    // Stagger choreography:
    let seq = StaggerSequence::new(1, Duration::from_millis(100), Duration::from_millis(25))
        .with_direction(StaggerDirection::Forward);
    rt.start_stagger_scalar(&[(id, 0.0, 1.0)], "alpha", seq);
    assert!(rt.has_active_transitions());

    // Global prefers-reduced-motion automatically degrades displacement/spring to instant
    // and caps cross-fade under ShortCrossFade (or 0ms under Instant).
    rt.set_reduced_motion_policy(ReducedMotionPolicy::ShortCrossFade {
        max_duration: Duration::from_millis(50),
    });
    rt.set_reduced_motion(true);
    let t0 = rt.now_ns();
    rt.start_scalar_transition(
        id,
        "translate_x",
        0.0,
        300.0,
        TransitionSpec::new(Duration::from_millis(400), Easing::EaseOut),
    );
    assert_eq!(rt.sample_scalar_transition(id, "translate_x"), Some(300.0));
    rt.start_spring_transition(id, "scale", 0.5, 1.0, SpringConfig::bouncy());
    assert_eq!(rt.sample_scalar_transition(id, "scale"), Some(1.0));
    rt.start_scalar_transition(
        id,
        "opacity",
        0.0,
        1.0,
        TransitionSpec::new(Duration::from_millis(400), Easing::EaseInOut),
    );
    rt.advance_to_ns(t0 + 60_000_000);
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);
}
