//! Mobile touch-drag scrolling, multi-touch gestures, clock-driven inertia, safe-area/soft-keyboard
//! viewport offsets, focus-driven soft-keyboard visibility, dark-mode sync, and IME preedit.

use std::cell::OnceCell;
use std::sync::Arc;
use std::time::Duration;

use ironside_core::component::{Event, GestureEvent};
use ironside_core::geometry::Point;
use ironside_core::theme::SystemColorScheme;
use ironside_engine::runtime::{
    GestureRecognizer, ImeEventKind, Modifiers as KeyModifiers, ScrollDelta,
};
use ironside_render_gpu::CosmicTextMeasurer;
use ironside_widget::{ThemeMode, set_system_color_scheme, set_theme_mode};

use super::super::{AppController, AppLifecycleState, TouchPhase};
use super::physics::{
    HapticCallback, INERTIA_FRAME_INTERVAL, OrientationCallback, ScrollPhysicsState,
};

const DRAG_SLOP_LOGICAL_PX: f32 = 4.0;

/// Physical/logical safe-area insets reported by iOS, Android, or HarmonyOS shells.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SafeAreaInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl SafeAreaInsets {
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    pub fn sanitized(self) -> Self {
        Self {
            top: sanitize_non_negative(self.top),
            right: sanitize_non_negative(self.right),
            bottom: sanitize_non_negative(self.bottom),
            left: sanitize_non_negative(self.left),
        }
    }
}

pub type SoftKeyboardCallback = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Default)]
pub(in crate::app_controller) struct MobileInputState {
    pub(in crate::app_controller) safe_area: SafeAreaInsets,
    pub(in crate::app_controller) soft_keyboard_height: f32,
    pub(in crate::app_controller) soft_keyboard_visible: bool,
    pub(in crate::app_controller) soft_keyboard_callback: Option<SoftKeyboardCallback>,
    pub(in crate::app_controller) orientation_callback: Option<OrientationCallback>,
    pub(in crate::app_controller) haptic_callback: Option<HapticCallback>,
    pub(in crate::app_controller) touch_down_pos: Option<(f32, f32)>,
    pub(in crate::app_controller) last_touch_pos: Option<(f32, f32)>,
    pub(in crate::app_controller) last_touch_time: Option<Duration>,
    pub(in crate::app_controller) dragging: bool,
    pub(super) physics: ScrollPhysicsState,
    pub(in crate::app_controller) last_clock: Duration,
    pub(in crate::app_controller) gestures: GestureRecognizer,
    pub(in crate::app_controller) text_measurer: OnceCell<CosmicTextMeasurer>,
}

impl MobileInputState {
    pub(in crate::app_controller) fn reset_interaction(&mut self) {
        self.touch_down_pos = None;
        self.last_touch_pos = None;
        self.last_touch_time = None;
        self.dragging = false;
        self.physics.reset();
    }
}

impl AppController {
    /// Updates safe-area insets (notch, home indicator, status bar) in logical pixels and applies
    /// the resulting viewport offset to `Runtime`.
    pub fn set_safe_area_insets(&mut self, insets: SafeAreaInsets) {
        self.mobile.safe_area = insets.sanitized();
        if let Some(app) = self.app.as_mut() {
            app.set_safe_area_insets(ironside_core::geometry::Insets::new(
                self.mobile.safe_area.top,
                self.mobile.safe_area.right,
                self.mobile.safe_area.bottom,
                self.mobile.safe_area.left,
            ));
        }
        self.apply_mobile_viewport_offset();
    }

    pub fn safe_area_insets(&self) -> SafeAreaInsets {
        self.mobile.safe_area
    }

    /// Updates the currently visible soft-keyboard height in logical pixels, applies viewport
    /// avoidance translation to `Runtime`, and returns the computed vertical offset.
    pub fn set_soft_keyboard_height(&mut self, logical_height: f32) -> f32 {
        self.mobile.soft_keyboard_height = sanitize_non_negative(logical_height);
        self.apply_mobile_viewport_offset()
    }

    pub fn soft_keyboard_height(&self) -> f32 {
        self.mobile.soft_keyboard_height
    }

    /// Syncs mobile OS dark/light mode into `ironside_widget` theme resolution and flushes redraw.
    pub fn set_system_color_scheme(&mut self, is_dark: bool) -> bool {
        set_theme_mode(ThemeMode::System);
        set_system_color_scheme(if is_dark {
            SystemColorScheme::Dark
        } else {
            SystemColorScheme::Light
        });
        self.app
            .as_mut()
            .is_some_and(crate::desktop_host::DesktopApp::flush_external_updates)
    }

    pub(in crate::app_controller) fn apply_mobile_viewport_offset(&mut self) -> f32 {
        let avoidance = self.keyboard_avoidance_offset();
        let (ox, oy) = self.mobile.physics.overscroll_offset;
        let offset = (
            self.mobile.safe_area.left + ox,
            self.mobile.safe_area.top - avoidance + oy,
        );
        if let Some(app) = self.app.as_mut() {
            if app.runtime().viewport_offset() != offset {
                app.runtime_mut().set_viewport_offset(offset);
                app.request_redraw();
            }
        }
        avoidance
    }

    /// Computes how many logical pixels the viewport should shift upward so the currently focused
    /// editable widget is not occluded by the soft keyboard or bottom safe area.
    pub fn keyboard_avoidance_offset(&self) -> f32 {
        let Some(app) = self.app.as_ref() else {
            return 0.0;
        };
        let Some(focused_rect) = app.ime_cursor_area() else {
            return 0.0;
        };
        let viewport_h = app.logical_size().height;
        let occluded_bottom = self
            .mobile
            .soft_keyboard_height
            .max(self.mobile.safe_area.bottom);
        let visible_bottom = (viewport_h - occluded_bottom).max(0.0);
        let focused_bottom = focused_rect.y + focused_rect.height;
        (focused_bottom - visible_bottom).max(0.0)
    }

    /// Returns whether the soft keyboard should currently be shown based on focus state.
    pub fn soft_keyboard_visible(&self) -> bool {
        self.mobile.soft_keyboard_visible
    }

    /// Registers a host callback invoked whenever soft-keyboard visibility should follow focus.
    pub fn set_soft_keyboard_visibility_callback<F>(&mut self, callback: F)
    where
        F: Fn(bool) + Send + Sync + 'static,
    {
        self.mobile.soft_keyboard_callback = Some(Arc::new(callback));
    }

    pub(in crate::app_controller) fn sync_soft_keyboard_visibility(&mut self) {
        let should_show = self
            .app
            .as_ref()
            .and_then(|app| app.ime_cursor_area())
            .is_some();
        if should_show != self.mobile.soft_keyboard_visible {
            self.mobile.soft_keyboard_visible = should_show;
            if let Some(cb) = self.mobile.soft_keyboard_callback.as_ref() {
                cb(should_show);
            }
        }
    }

    /// Dispatches IME composition (preedit) text from iOS/Android/HarmonyOS input methods.
    pub fn on_ime_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) -> bool {
        if !matches!(
            self.state,
            AppLifecycleState::Active | AppLifecycleState::StartedNoSurface
        ) {
            return false;
        }
        let changed = self.app.as_mut().is_some_and(|app| {
            app.handle_ime(ImeEventKind::Preedit {
                text: text.to_string(),
                cursor,
            })
        });
        self.sync_soft_keyboard_visibility();
        changed
    }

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
                            // Only allow vertical elastic bounce; never let horizontal drags pull
                            // the entire screen off-axis like a floating image.
                            if self.mobile.physics.accumulate_overscroll(0.0, rem_y) {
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
                if self.mobile.physics.accumulate_overscroll(0.0, -step_y) {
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

fn sanitize_non_negative(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}
