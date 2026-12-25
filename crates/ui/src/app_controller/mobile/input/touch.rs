//! Mobile touch-drag scrolling, multi-touch gestures, and clock-driven inertia.

use std::time::Duration;

use ironside_core::component::{Event, GestureEvent};
use ironside_core::geometry::Point;
use ironside_engine::runtime::{Modifiers as KeyModifiers, ScrollDelta};

use super::super::super::{AppController, AppLifecycleState, TouchPhase};
use super::super::physics::INERTIA_FRAME_INTERVAL;

const DRAG_SLOP_LOGICAL_PX: f32 = 4.0;

impl AppController {
    /// Injects a multi-touch pointer event (`pointer_id`), running [`GestureRecognizer`] to emit
    /// Pinch / Rotate / Pan / Swipe [`GestureEvent`]s alongside primary single-touch drag/inertia.
    pub fn on_multi_touch(
        &mut self,
        pointer_id: u64,
        phase: TouchPhase,
        physical_x: f32,
        physical_y: f32,
        timestamp: Duration,
    ) -> bool {
        if self.state != AppLifecycleState::Active {
            return false;
        }
        let scale = self
            .app
            .as_ref()
            .map(|a| a.scale_factor().max(0.01))
            .unwrap_or(1.0);
        let logical = (physical_x / scale, physical_y / scale);

        let gestures = match phase {
            TouchPhase::Down => {
                self.mobile
                    .gestures
                    .on_touch_down(pointer_id, logical, timestamp);
                Vec::new()
            }
            TouchPhase::Move => self
                .mobile
                .gestures
                .on_touch_move(pointer_id, logical, timestamp),
            TouchPhase::Up => self
                .mobile
                .gestures
                .on_touch_up(pointer_id, logical, timestamp),
            TouchPhase::Cancel => {
                self.mobile.gestures.on_touch_cancel(pointer_id);
                Vec::new()
            }
        };

        let mut gesture_changed = false;
        if !gestures.is_empty()
            && let Some(app) = self.app.as_mut()
        {
            let (vx, vy) = app.runtime().viewport_offset();
            let target = app
                .runtime()
                .hit_test_with_overlays(app.layout(), Point::new(logical.0 - vx, logical.1 - vy))
                .or_else(|| app.runtime().widget_tree().map(|t| t.root().id()));
            if let Some(widget_id) = target {
                for kind in gestures {
                    let _ = app.runtime().dispatch_event(Event::Gesture(GestureEvent {
                        widget_id,
                        kind,
                        modifiers: KeyModifiers::default(),
                    }));
                }
                gesture_changed = app.flush_external_updates();
            }
        }

        let single_changed = if self.mobile.gestures.active_touch_count() <= 1 && pointer_id == 0 {
            self.on_touch_at(phase, physical_x, physical_y, timestamp)
        } else {
            false
        };
        gesture_changed || single_changed
    }

    /// Injects a timestamped single-touch event supporting touch-drag scrolling and clock-driven
    /// inertial fling on release (issue 39). Suppresses spurious child clicks while dragging.
    pub fn on_touch_at(
        &mut self,
        phase: TouchPhase,
        physical_x: f32,
        physical_y: f32,
        timestamp: Duration,
    ) -> bool {
        if self.state != AppLifecycleState::Active {
            return false;
        }
        self.mobile.last_clock = self.mobile.last_clock.max(timestamp);

        let scale = self
            .app
            .as_ref()
            .map(|a| a.scale_factor().max(0.01))
            .unwrap_or(1.0);
        let lx = physical_x / scale;
        let ly = physical_y / scale;

        let mut scrolled = false;
        let mut entered_drag = false;
        let mut was_dragging_on_up = false;
        let has_pointer_capture = self
            .app
            .as_ref()
            .is_some_and(|app| app.runtime().pointer_capture(0).is_some());

        if has_pointer_capture && phase != TouchPhase::Down {
            if matches!(phase, TouchPhase::Up | TouchPhase::Cancel) {
                self.mobile.touch_down_pos = None;
                self.mobile.last_touch_pos = None;
                self.mobile.last_touch_time = None;
                self.mobile.dragging = false;
            }
            let pointer_changed = self.on_touch(phase, physical_x, physical_y);
            self.sync_soft_keyboard_visibility();
            return pointer_changed;
        }

        match phase {
            TouchPhase::Down => {
                self.mobile.touch_down_pos = Some((lx, ly));
                self.mobile.last_touch_pos = Some((lx, ly));
                self.mobile.last_touch_time = Some(timestamp);
                self.mobile.dragging = false;
                self.mobile.physics.velocity_px_per_sec = (0.0, 0.0);
                self.mobile.physics.inertia_anchor_pos =
                    (f64::from(physical_x), f64::from(physical_y));
            }
            TouchPhase::Move => {
                if let Some((start_x, start_y)) = self.mobile.touch_down_pos {
                    if !self.mobile.dragging
                        && (lx - start_x).hypot(ly - start_y) >= DRAG_SLOP_LOGICAL_PX
                    {
                        self.mobile.dragging = true;
                        entered_drag = true;
                    }
                }
                if self.mobile.dragging
                    && let Some((prev_x, prev_y)) = self.mobile.last_touch_pos
                {
                    let dx = lx - prev_x;
                    let dy = ly - prev_y;
                    let dt = self
                        .mobile
                        .last_touch_time
                        .and_then(|t| timestamp.checked_sub(t))
                        .map(|d| d.as_secs_f32())
                        .unwrap_or(0.0);
                    self.mobile.physics.inertia_anchor_pos =
                        (f64::from(physical_x), f64::from(physical_y));

                    let (rem_x, rem_y, retracted) = self.mobile.physics.retract_overscroll(dx, dy);
                    if retracted {
                        let _ = self.apply_mobile_viewport_offset();
                        scrolled = true;
                    }
                    if rem_x != 0.0 || rem_y != 0.0 {
                        let wheel_scrolled = self.app.as_mut().is_some_and(|app| {
                            app.handle_physical_wheel(
                                f64::from(physical_x),
                                f64::from(physical_y),
                                ScrollDelta::Pixels(-rem_x, -rem_y),
                                KeyModifiers::default(),
                            )
                        });
                        if wheel_scrolled {
                            scrolled = true;
                            if dt > 1e-4 {
                                self.mobile.physics.velocity_px_per_sec =
                                    (-rem_x / dt, -rem_y / dt);
                            }
                        } else {
                            self.mobile.physics.velocity_px_per_sec = (0.0, 0.0);
                            // Never let root viewport overscroll drag pages that pin fixed floating
                            // chrome (e.g. bottom floating TabBar via Position::Absolute) off-screen.
                            let allowed_y = if self.has_fixed_chrome() {
                                0.0
                            } else {
                                rem_y.max(0.0)
                            };
                            if allowed_y > 0.0
                                && self.mobile.physics.accumulate_overscroll(0.0, allowed_y)
                            {
                                let _ = self.apply_mobile_viewport_offset();
                                scrolled = true;
                            }
                        }
                    }
                }
                self.mobile.last_touch_pos = Some((lx, ly));
                self.mobile.last_touch_time = Some(timestamp);
            }
            TouchPhase::Up => {
                was_dragging_on_up = self.mobile.dragging;
                if !self.mobile.dragging || self.mobile.physics.has_active_overscroll() {
                    self.mobile.physics.velocity_px_per_sec = (0.0, 0.0);
                }
                self.mobile.touch_down_pos = None;
                self.mobile.last_touch_pos = None;
                self.mobile.last_touch_time = None;
                self.mobile.dragging = false;
                if self.mobile.physics.settle_small_overscroll() {
                    let _ = self.apply_mobile_viewport_offset();
                    scrolled = true;
                }
            }
            TouchPhase::Cancel => {
                self.mobile.touch_down_pos = None;
                self.mobile.last_touch_pos = None;
                self.mobile.last_touch_time = None;
                self.mobile.dragging = false;
                self.mobile.physics.velocity_px_per_sec = (0.0, 0.0);
                if self.mobile.physics.settle_small_overscroll() {
                    let _ = self.apply_mobile_viewport_offset();
                    scrolled = true;
                }
            }
        }

        let pointer_changed = if entered_drag {
            self.on_touch(TouchPhase::Cancel, physical_x, physical_y)
        } else if self.mobile.dragging || was_dragging_on_up {
            false
        } else {
            self.on_touch(phase, physical_x, physical_y)
        };
        self.sync_soft_keyboard_visibility();
        scrolled || pointer_changed
    }

    /// Advances the Sans-I/O runtime clock, long-press gesture timers, and touch-scroll inertia.
    pub fn advance_time(&mut self, now: Duration) -> bool {
        let dt = now
            .checked_sub(self.mobile.last_clock)
            .map(|d| d.as_secs_f32())
            .unwrap_or(0.0);
        self.mobile.last_clock = self.mobile.last_clock.max(now);

        let mut changed = self.app.as_mut().is_some_and(|app| app.advance_time(now));

        let timed_gestures = self.mobile.gestures.poll_time(now);
        if !timed_gestures.is_empty()
            && let Some(app) = self.app.as_mut()
            && let Some(root_id) = app.runtime().widget_tree().map(|t| t.root().id())
        {
            for kind in timed_gestures {
                let _ = app.runtime().dispatch_event(Event::Gesture(GestureEvent {
                    widget_id: root_id,
                    kind,
                    modifiers: KeyModifiers::default(),
                }));
            }
            changed |= app.flush_external_updates();
        }

        let mut inertia_bounced = false;
        if let Some((step_x, step_y)) = self.mobile.physics.step_inertia(dt) {
            let (ax, ay) = self.mobile.physics.inertia_anchor_pos;
            let wheel_scrolled = self.app.as_mut().is_some_and(|app| {
                app.handle_physical_wheel(
                    ax,
                    ay,
                    ScrollDelta::Pixels(step_x, step_y),
                    KeyModifiers::default(),
                )
            });
            if wheel_scrolled {
                changed = true;
            } else {
                self.mobile.physics.velocity_px_per_sec = (0.0, 0.0);
                let allowed_y = if self.has_fixed_chrome() {
                    0.0
                } else {
                    (-step_y).max(0.0)
                };
                if allowed_y > 0.0 && self.mobile.physics.accumulate_overscroll(0.0, allowed_y) {
                    let _ = self.apply_mobile_viewport_offset();
                    changed = true;
                    inertia_bounced = true;
                }
            }
        }

        if !inertia_bounced
            && self.mobile.touch_down_pos.is_none()
            && self.mobile.physics.step_overscroll_spring(dt)
        {
            let _ = self.apply_mobile_viewport_offset();
            changed = true;
        }

        changed
    }

    /// Returns the next wakeup deadline (merging runtime timers/transitions, long-press, inertia,
    /// and overscroll spring return).
    pub fn next_deadline(&self) -> Option<Duration> {
        let runtime_deadline = self.app.as_ref().and_then(|app| app.next_deadline());
        let physics_active = self.mobile.physics.has_active_inertia()
            || (self.mobile.touch_down_pos.is_none()
                && self.mobile.physics.has_active_overscroll());
        let physics_deadline =
            physics_active.then(|| self.mobile.last_clock + INERTIA_FRAME_INTERVAL);
        let gesture_deadline = self.mobile.gestures.next_deadline();
        [runtime_deadline, physics_deadline, gesture_deadline]
            .into_iter()
            .flatten()
            .min()
    }
}
