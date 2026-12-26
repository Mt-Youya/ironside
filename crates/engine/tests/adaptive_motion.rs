//! Integration tests for ADR-0036 §3 Adaptive High-Refresh Physical Motion Engine:
//! multi-refresh-rate trajectory parity (60/90/120/144/240Hz), interruptible velocity-inheriting
//! analytical springs, cubic-bezier/keyframe/stagger choreography, compositor-layer dirty tracking,
//! global reduced-motion downgrade, and strict zero idle wakeups.

use std::time::Duration;

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::Transform;
use ironside_core::style::{Color, Style, StyleTransition, TransitionEasing};
use ironside_core::types::WidgetId;
use ironside_engine::runtime::{
    AnimatedReorderState, CoverflowCarouselState, DisplayRefreshRate, Easing, Keyframe,
    KeyframeTrack, ReducedMotionPolicy, Runtime, RuntimeDirtyFlags, SheetTransitionState,
    SpringConfig, StaggerDirection, StaggerSequence, TransitionSpec, animation_layer_for_property,
    is_compositor_property,
};
use ironside_reactivity::Signal;

const NS_PER_MS: u64 = 1_000_000;

struct DummyRoot;
impl Component for DummyRoot {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::text("motion-host")
    }
}

struct DeclarativeCard {
    active: Signal<bool>,
}
impl Component for DeclarativeCard {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let on = self.active.get();
        let style = Style {
            opacity: Some(if on { 1.0 } else { 0.25 }),
            background_color: Some(if on {
                Color::rgb(220, 40, 60)
            } else {
                Color::rgb(20, 40, 60)
            }),
            transform: Some(if on {
                Transform::translate(48.0, 0.0)
            } else {
                Transform::identity()
            }),
            transition: Some(StyleTransition::new(200, TransitionEasing::EaseInOut)),
            ..Style::default()
        };
        WidgetNode::container(vec![WidgetNode::text("card")]).with_style(style)
    }
}

fn step_runtime_at_rate_to(rt: &mut Runtime, rate: DisplayRefreshRate, target_ns: u64) {
    let step = rate.frame_interval_ns();
    while rt.now_ns() < target_ns {
        let next = rt.now_ns().saturating_add(step).min(target_ns);
        rt.advance_to_ns(next);
    }
}

#[test]
fn multi_refresh_rate_spring_trajectory_parity_60_90_120_144_240hz() {
    let rates = [
        DisplayRefreshRate::Hz60,
        DisplayRefreshRate::Hz90,
        DisplayRefreshRate::Hz120,
        DisplayRefreshRate::Hz144,
        DisplayRefreshRate::Hz240,
    ];
    let configs = [
        SpringConfig::bouncy(),
        SpringConfig::critically_damped(320.0),
        SpringConfig::overdamped(320.0, 1.45),
        SpringConfig::from_response_damping(0.32, 0.85),
    ];
    let checkpoints_ns = [100 * NS_PER_MS, 250 * NS_PER_MS, 450 * NS_PER_MS];

    for config in configs {
        let mut baseline: Vec<(f32, f32)> = Vec::new();
        for (rate_idx, &rate) in rates.iter().enumerate() {
            let mut rt = Runtime::new();
            let id = rt.mount(DummyRoot);
            rt.set_display_refresh_rate(rate);
            rt.start_spring_transition(id, "translate_x", 0.0, 200.0, config);

            // First deadline must match the exact configured display refresh interval.
            assert_eq!(rt.next_deadline_ns(), Some(rate.frame_interval_ns()));

            let mut samples = Vec::with_capacity(checkpoints_ns.len());
            for &cp in &checkpoints_ns {
                step_runtime_at_rate_to(&mut rt, rate, cp);
                let pos = rt
                    .sample_scalar_transition(id, "translate_x")
                    .unwrap_or(200.0);
                let vel = rt.sample_spring_velocity(id, "translate_x").unwrap_or(0.0);
                samples.push((pos, vel));
            }
            if rate_idx == 0 {
                baseline = samples;
            } else {
                for (i, (&(b_pos, b_vel), &(s_pos, s_vel))) in
                    baseline.iter().zip(samples.iter()).enumerate()
                {
                    assert!(
                        (b_pos - s_pos).abs() < 1e-4,
                        "position mismatch for {rate:?} at checkpoint {i}: baseline={b_pos}, got={s_pos}"
                    );
                    assert!(
                        (b_vel - s_vel).abs() < 1e-3,
                        "velocity mismatch for {rate:?} at checkpoint {i}: baseline={b_vel}, got={s_vel}"
                    );
                }
            }
        }

        // Dynamic ProMotion refresh-rate switches mid-flight must match the same trajectory.
        let mut promo = Runtime::new();
        let id = promo.mount(DummyRoot);
        promo.start_spring_transition(id, "translate_x", 0.0, 200.0, config);
        step_runtime_at_rate_to(&mut promo, DisplayRefreshRate::Hz240, 100 * NS_PER_MS);
        let p0 = promo
            .sample_scalar_transition(id, "translate_x")
            .unwrap_or(200.0);
        step_runtime_at_rate_to(&mut promo, DisplayRefreshRate::Hz60, 250 * NS_PER_MS);
        let p1 = promo
            .sample_scalar_transition(id, "translate_x")
            .unwrap_or(200.0);
        step_runtime_at_rate_to(&mut promo, DisplayRefreshRate::Hz144, 450 * NS_PER_MS);
        let p2 = promo
            .sample_scalar_transition(id, "translate_x")
            .unwrap_or(200.0);
        assert!((p0 - baseline[0].0).abs() < 1e-4);
        assert!((p1 - baseline[1].0).abs() < 1e-4);
        assert!((p2 - baseline[2].0).abs() < 1e-4);
    }
}

#[test]
fn multi_refresh_rate_bezier_keyframe_parity_and_sans_io_deterministic_replay() {
    let rates = [
        DisplayRefreshRate::Hz60,
        DisplayRefreshRate::Hz90,
        DisplayRefreshRate::Hz120,
        DisplayRefreshRate::Hz144,
        DisplayRefreshRate::Hz240,
    ];
    let overshoot_curve = Easing::CubicBezier(0.34, 1.56, 0.64, 1.0);
    assert!(overshoot_curve.sample(0.6) > 1.0);
    assert_eq!(Easing::standard().sample(0.0), 0.0);
    assert_eq!(Easing::standard().sample(1.0), 1.0);

    let make_kf = || {
        KeyframeTrack::new(
            Duration::from_millis(400),
            vec![
                Keyframe::new(0.0, 0.0_f32).with_easing(Easing::standard()),
                Keyframe::new(0.5, 120.0_f32).with_easing(Easing::decelerate()),
                Keyframe::new(1.0, 100.0_f32),
            ],
        )
    };
    let make_tr_kf = || {
        KeyframeTrack::new(
            Duration::from_millis(400),
            vec![
                Keyframe::new(0.0, Transform::identity()).with_easing(Easing::ease()),
                Keyframe::new(1.0, Transform::rotate(std::f32::consts::FRAC_PI_2)),
            ],
        )
    };

    let mut expected_bezier = None;
    let mut expected_kf = None;
    let mut expected_tr = None;

    for rate in rates {
        let mut rt = Runtime::new();
        let id = rt.mount(DummyRoot);
        rt.set_display_refresh_rate(rate);
        rt.start_scalar_transition(
            id,
            "opacity",
            0.0,
            1.0,
            TransitionSpec::new(Duration::from_millis(400), Easing::standard()),
        );
        rt.start_keyframe_scalar(id, "scale", make_kf());
        rt.start_keyframe_transform(id, "transform", make_tr_kf());

        step_runtime_at_rate_to(&mut rt, rate, 220 * NS_PER_MS);
        let bz = rt.sample_scalar_transition(id, "opacity").unwrap();
        let kf = rt.sample_scalar_transition(id, "scale").unwrap();
        let tr = rt.sample_transform_transition(id, "transform").unwrap();

        // Orthogonal rotation interpolation preserves unit scale (never collapses mid-flight).
        let scale_x = tr.a.hypot(tr.b);
        let scale_y = tr.c.hypot(tr.d);
        assert!((scale_x - 1.0).abs() < 1e-4);
        assert!((scale_y - 1.0).abs() < 1e-4);

        match expected_bezier {
            None => {
                expected_bezier = Some(bz);
                expected_kf = Some(kf);
                expected_tr = Some(tr);
            }
            Some(eb) => {
                assert!((eb - bz).abs() < 1e-6);
                assert!((expected_kf.unwrap() - kf).abs() < 1e-5);
                let et = expected_tr.unwrap();
                assert!((et.a - tr.a).abs() < 1e-5 && (et.b - tr.b).abs() < 1e-5);
            }
        }
    }

    // 100% Sans-I/O deterministic offline replay across two independent runtimes.
    let run_script = || {
        let mut rt = Runtime::new();
        let id = rt.mount(DummyRoot);
        rt.start_spring_transition(id, "translate_x", 0.0, 150.0, SpringConfig::snappy());
        rt.advance_to_ns(37_123_456);
        rt.start_spring_transition(id, "translate_x", 0.0, 40.0, SpringConfig::gentle());
        rt.advance_to_ns(112_987_654);
        (
            rt.sample_scalar_transition(id, "translate_x").unwrap(),
            rt.sample_spring_velocity(id, "translate_x").unwrap(),
        )
    };
    assert_eq!(run_script(), run_script());
}

#[test]
fn adaptive_pacer_learns_host_refresh_cadence_without_hardcoded_16ms_step() {
    let mut rt = Runtime::new();
    let id = rt.mount(DummyRoot);

    for (rate, step_ns) in [
        (DisplayRefreshRate::Hz240, 4_166_667_u64),
        (DisplayRefreshRate::Hz144, 6_944_444_u64),
        (DisplayRefreshRate::Hz120, 8_333_333_u64),
        (DisplayRefreshRate::Hz90, 11_111_111_u64),
        (DisplayRefreshRate::Hz60, 16_666_667_u64),
    ] {
        let next_now = rt.now_ns() + step_ns;
        rt.advance_to_ns(next_now);
        assert_eq!(rt.display_refresh_rate(), rate);
        assert_eq!(rt.frame_interval_ns(), step_ns);

        rt.start_scalar_transition(
            id,
            "opacity",
            0.0,
            1.0,
            TransitionSpec::new(Duration::from_millis(200), Easing::Linear),
        );
        assert_eq!(rt.next_deadline_ns(), Some(next_now + step_ns));
    }

    // Large idle gap (> 50ms) does not corrupt observed display refresh cadence.
    let prev_interval = rt.frame_interval_ns();
    let after_idle = rt.now_ns() + 500 * NS_PER_MS;
    rt.advance_to_ns(after_idle);
    assert_eq!(rt.frame_interval_ns(), prev_interval);
    assert_eq!(rt.next_deadline_ns(), None);

    // Invalid Hz falls back cleanly to adaptive mode instead of diverging clock/engine.
    rt.set_display_refresh_rate_hz(Some(f32::NAN));
    assert_eq!(rt.display_refresh_rate_hz(), None);
    rt.set_display_refresh_rate_hz(Some(144.0));
    assert_eq!(rt.display_refresh_rate(), DisplayRefreshRate::Hz144);
    assert_eq!(rt.display_refresh_rate_hz(), Some(144.0));
}

#[test]
fn mid_flight_retargeting_preserves_position_and_velocity_continuity() {
    let mut rt = Runtime::new();
    let id = rt.mount(DummyRoot);
    rt.set_display_refresh_rate(DisplayRefreshRate::Hz120);

    rt.start_spring_transition(id, "translate_x", 0.0, 200.0, SpringConfig::bouncy());
    rt.advance_to_ns(60 * NS_PER_MS);
    let pos_before = rt.sample_scalar_transition(id, "translate_x").unwrap();
    let vel_before = rt.sample_spring_velocity(id, "translate_x").unwrap();
    assert!(pos_before > 20.0 && pos_before < 190.0);
    assert!(
        vel_before > 100.0,
        "expected strong forward velocity, got {vel_before}"
    );

    // Retarget backwards while switching SpringConfig mid-flight: zero position/velocity jump!
    rt.start_spring_transition(id, "translate_x", 0.0, 30.0, SpringConfig::gentle());
    let pos_after = rt.sample_scalar_transition(id, "translate_x").unwrap();
    let vel_after = rt.sample_spring_velocity(id, "translate_x").unwrap();
    assert!((pos_after - pos_before).abs() < 1e-4);
    assert!((vel_after - vel_before).abs() < 1e-3);

    // Positive momentum carries slightly past pos_before right after retargeting before reversing.
    rt.advance_to_ns(64 * NS_PER_MS);
    let pos_carry = rt.sample_scalar_transition(id, "translate_x").unwrap();
    assert!(pos_carry > pos_before);

    // Settles cleanly at new target 30.0 with zero idle deadline.
    step_runtime_at_rate_to(&mut rt, DisplayRefreshRate::Hz120, 2_500 * NS_PER_MS);
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);

    // Interrupting a timed cubic-bezier transition with a spring inherits instantaneous velocity.
    let start_ns = rt.now_ns();
    rt.start_scalar_transition(
        id,
        "translate_y",
        0.0,
        200.0,
        TransitionSpec::new(Duration::from_millis(200), Easing::Linear),
    );
    rt.advance_to_ns(start_ns + 100 * NS_PER_MS);
    let timed_pos = rt.sample_scalar_transition(id, "translate_y").unwrap();
    assert!((timed_pos - 100.0).abs() < 1e-3);
    rt.start_spring_transition(id, "translate_y", 0.0, 20.0, SpringConfig::snappy());
    let handoff_pos = rt.sample_scalar_transition(id, "translate_y").unwrap();
    let handoff_vel = rt.sample_spring_velocity(id, "translate_y").unwrap();
    assert!((handoff_pos - timed_pos).abs() < 1e-3);
    assert!(
        (handoff_vel - 1000.0).abs() < 5.0,
        "expected ~1000 units/s inherited velocity from linear 200u/0.2s track, got {handoff_vel}"
    );
}

#[test]
fn stagger_choreography_directions_and_zero_spurious_gap_redraws() {
    let forward = StaggerSequence::new(4, Duration::from_millis(50), Duration::from_millis(100))
        .with_easing(Easing::Linear);
    assert_eq!(forward.item_start_ns(0), 0);
    assert_eq!(forward.item_start_ns(1), 100 * NS_PER_MS);
    assert_eq!(forward.total_duration_ns(), 350 * NS_PER_MS);

    let reverse = forward.with_direction(StaggerDirection::Reverse);
    assert_eq!(reverse.item_start_ns(3), 0);
    assert_eq!(reverse.item_start_ns(0), 300 * NS_PER_MS);

    let center = StaggerSequence::new(5, Duration::from_millis(50), Duration::from_millis(40))
        .with_direction(StaggerDirection::FromCenter);
    assert_eq!(center.item_start_ns(2), 0);
    assert_eq!(center.item_start_ns(1), center.item_start_ns(3));
    assert_eq!(center.item_start_ns(0), center.item_start_ns(4));
    assert!(center.item_start_ns(0) > center.item_start_ns(1));

    // Gap test: item 0 runs [0, 50ms], item 1 runs [100ms, 150ms].
    let mut rt = Runtime::new();
    let _ = rt.mount(DummyRoot);
    let _ = rt.take_dirty_flags();
    let ids = [WidgetId::new(10), WidgetId::new(11)];
    let gap_seq = StaggerSequence::new(2, Duration::from_millis(50), Duration::from_millis(100));
    rt.start_stagger_scalar(
        &[(ids[0], 0.0, 1.0), (ids[1], 0.0, 1.0)],
        "opacity",
        gap_seq,
    );
    let _ = rt.take_dirty_flags();

    // At 50ms item 0 finishes; next deadline must jump straight to item 1's start (100ms).
    rt.advance_to_ns(50 * NS_PER_MS);
    assert!(
        rt.take_dirty_flags()
            .contains(RuntimeDirtyFlags::TRANSITION)
    );
    assert_eq!(rt.next_deadline_ns(), Some(100 * NS_PER_MS));

    // Ticking inside the idle gap [50ms, 100ms) emits zero spurious redraw dirty flags.
    rt.advance_to_ns(75 * NS_PER_MS);
    assert!(!rt.has_visual_dirty());
    assert_eq!(rt.sample_scalar_transition(ids[1], "opacity"), Some(0.0));

    // At 125ms item 1 is halfway; at 150ms all done with zero idle deadline.
    rt.advance_to_ns(125 * NS_PER_MS);
    assert!((rt.sample_scalar_transition(ids[1], "opacity").unwrap() - 0.5).abs() < 1e-4);
    rt.advance_to_ns(150 * NS_PER_MS);
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);
}

#[test]
fn compositor_layer_animations_skip_relayout_while_layout_properties_mark_layout_dirty() {
    assert!(is_compositor_property("opacity"));
    assert!(is_compositor_property("transform"));
    assert!(is_compositor_property("background_color"));
    assert!(!is_compositor_property("width"));
    assert_ne!(
        animation_layer_for_property("opacity"),
        animation_layer_for_property("height")
    );

    let active = Signal::new(false);
    let mut rt = Runtime::new();
    let root_id = rt.mount(DeclarativeCard {
        active: active.clone(),
    });
    let _ = rt.take_dirty_flags();

    // Flip reactive signal to trigger declarative opacity/background_color/transform transitions.
    active.set(true);
    rt.update();
    let _ = rt.take_dirty_flags();

    // Subsequent transition frames MUST NOT request layout recomputation!
    rt.advance_to_ns(100 * NS_PER_MS);
    let dirty = rt.dirty_flags();
    let motion_dirty = rt.motion_dirty_state();
    assert!(dirty.contains(RuntimeDirtyFlags::TRANSITION));
    assert!(
        !dirty.needs_layout(),
        "compositor transition must skip Taffy relayout"
    );
    assert!(motion_dirty.is_compositor_only());
    assert!(rt.sample_scalar_transition(root_id, "opacity").is_some());
    assert!(
        rt.sample_color_transition(root_id, "background_color")
            .is_some()
    );
    assert!(
        rt.sample_transform_transition(root_id, "transform")
            .is_some()
    );
    let _ = rt.take_dirty_flags();

    // Layout-affecting property ("width") marks layout_dirty = true.
    rt.start_scalar_transition(
        root_id,
        "width",
        100.0,
        240.0,
        TransitionSpec::new(Duration::from_millis(200), Easing::Linear),
    );
    let _ = rt.take_dirty_flags();
    rt.advance_to_ns(150 * NS_PER_MS);
    let width_dirty = rt.motion_dirty_state();
    assert!(width_dirty.layout_dirty);
    assert!(!width_dirty.is_compositor_only());
}

#[test]
fn reduced_motion_downgrades_displacements_springs_and_midflight_tracks() {
    let mut rt = Runtime::new();
    let id = rt.mount(DummyRoot);
    rt.set_reduced_motion(true);
    assert!(rt.reduced_motion());

    // 1. Default ShortCrossFade policy: displacements & springs snap in 0ms; opacity caps <= 80ms.
    rt.start_spring_transition(id, "translate_x", 0.0, 240.0, SpringConfig::bouncy());
    rt.start_transform_transition(
        id,
        "transform",
        Transform::identity(),
        Transform::translate(80.0, 20.0),
        TransitionSpec::new(Duration::from_millis(300), Easing::EaseOut),
    );
    assert_eq!(rt.sample_scalar_transition(id, "translate_x"), Some(240.0));
    assert_eq!(rt.sample_spring_velocity(id, "translate_x"), Some(0.0));
    assert_eq!(
        rt.sample_transform_transition(id, "transform"),
        Some(Transform::translate(80.0, 20.0))
    );
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);

    // Opacity & color degrade to ultra-short <= 80ms linear fade.
    rt.start_scalar_transition(
        id,
        "opacity",
        0.0,
        1.0,
        TransitionSpec::new(Duration::from_millis(400), Easing::EaseInOut),
    );
    assert!(rt.has_active_transitions());
    rt.advance_to_ns(40 * NS_PER_MS);
    let mid_op = rt.sample_scalar_transition(id, "opacity").unwrap();
    assert!(
        (mid_op - 0.5).abs() < 1e-4,
        "expected linear 80ms fade midpoint 0.5, got {mid_op}"
    );
    rt.advance_to_ns(80 * NS_PER_MS);
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);

    // 2. Dynamic mid-flight toggle: start full animations, then enable reduced motion mid-flight.
    rt.set_reduced_motion(false);
    let t0 = rt.now_ns();
    rt.start_spring_transition(id, "translate_x", 0.0, 300.0, SpringConfig::bouncy());
    rt.start_scalar_transition(
        id,
        "opacity",
        0.0,
        1.0,
        TransitionSpec::new(Duration::from_millis(500), Easing::EaseOut),
    );
    rt.advance_to_ns(t0 + 50 * NS_PER_MS);
    assert!(rt.has_active_transitions());

    rt.set_reduced_motion(true);
    assert_eq!(rt.sample_scalar_transition(id, "translate_x"), Some(300.0));
    assert_eq!(rt.sample_spring_velocity(id, "translate_x"), Some(0.0));
    // Opacity still finishes within <= 80ms, and switching policy to Instant settles it immediately!
    assert!(rt.has_active_transitions());
    rt.set_reduced_motion_policy(ReducedMotionPolicy::Instant);
    assert_eq!(rt.sample_scalar_transition(id, "opacity"), Some(1.0));
    assert!(!rt.has_active_transitions());
    assert_eq!(rt.next_deadline_ns(), None);

    // 3. Layout motion states honor reduced motion with zero idle deadlines.
    let mut reorder = AnimatedReorderState::new();
    reorder.set_reduced_motion(true);
    reorder.reconcile_ns(&[("a", 0.0), ("b", 64.0)], 0);
    reorder.reconcile_ns(&[("b", 0.0), ("a", 64.0)], 10 * NS_PER_MS);
    assert!(!reorder.is_animating());
    assert_eq!(reorder.visual_y("b"), Some(0.0));
    assert_eq!(reorder.next_deadline_ns(10 * NS_PER_MS, 8_333_333), None);

    let mut carousel = CoverflowCarouselState::new(3);
    carousel.set_reduced_motion(true);
    carousel.select_ns(2, 0);
    assert_eq!(carousel.position(), 2.0);
    assert_eq!(carousel.next_deadline_ns(0, 8_333_333), None);

    let mut sheet = SheetTransitionState::new();
    sheet.set_reduced_motion(true);
    sheet.open_ns(0);
    assert_eq!(sheet.progress(), 1.0);
    assert_eq!(sheet.next_deadline_ns(0, 8_333_333), None);
}

#[test]
fn strict_zero_idle_wakeups_when_no_animations_or_timers_are_active() {
    let mut rt = Runtime::new();
    let id = rt.mount(DummyRoot);
    let _ = rt.take_dirty_flags();

    assert_eq!(rt.next_deadline(), None);
    assert_eq!(rt.next_deadline_ns(), None);
    assert_eq!(rt.next_deadline_ms(), None);

    rt.start_scalar_transition(
        id,
        "opacity",
        0.2,
        1.0,
        TransitionSpec::new(Duration::from_millis(60), Easing::Linear),
    );
    assert!(rt.next_deadline().is_some());
    let _ = rt.take_dirty_flags();

    rt.advance_to_ns(60 * NS_PER_MS);
    assert!(
        rt.take_dirty_flags()
            .contains(RuntimeDirtyFlags::TRANSITION)
    );
    assert_eq!(rt.next_deadline(), None);
    assert_eq!(rt.next_deadline_ns(), None);
    assert_eq!(rt.next_deadline_ms(), None);

    // Subsequent idle ticks never emit spurious dirty flags or wakeups.
    for step in 1..=10 {
        rt.advance_to_ns((60 + step * 16) * NS_PER_MS);
        assert!(!rt.has_visual_dirty());
        assert_eq!(rt.next_deadline_ns(), None);
    }
}
