//! Mobile screen orientation, haptic feedback hooks, and scroll/overscroll bounce physics.

use std::sync::Arc;
use std::time::Duration;

use super::super::AppController;

pub(super) const INERTIA_FRICTION_PER_SEC: f32 = 5.0;
pub(super) const INERTIA_MIN_VELOCITY_PX_PER_SEC: f32 = 25.0;
pub(super) const INERTIA_FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// Maximum rubber-band overscroll displacement in logical pixels.
pub const OVERSCROLL_MAX_LOGICAL_PX: f32 = 96.0;
/// Rubber-band resistance factor applied when dragging or flinging past a scroll boundary.
pub const OVERSCROLL_RESISTANCE: f32 = 0.35;
/// Exponential spring-return decay rate (per second) once touch releases.
pub const OVERSCROLL_SPRING_DECAY_PER_SEC: f32 = 10.0;
/// Overscroll magnitude threshold (logical pixels) below which spring return snaps to zero.
pub const OVERSCROLL_SETTLE_THRESHOLD_PX: f32 = 0.5;

/// Logical screen orientation derived from viewport `(width, height)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenOrientation {
    Portrait,
    Landscape,
}

impl ScreenOrientation {
    /// Derives orientation from logical dimensions (`width > height => Landscape`, else `Portrait`).
    pub fn from_dimensions(width: f32, height: f32) -> Self {
        if width > height {
            Self::Landscape
        } else {
            Self::Portrait
        }
    }

    /// Encodes orientation for C-FFI (`0=Portrait, 1=Landscape`).
    pub const fn to_code(self) -> i32 {
        match self {
            Self::Portrait => 0,
            Self::Landscape => 1,
        }
    }
}

/// Host callback invoked whenever [`AppController::resize`] crosses `Portrait <-> Landscape`.
pub type OrientationCallback = Arc<dyn Fn(ScreenOrientation) + Send + Sync>;

/// Platform-independent tactile haptic feedback category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HapticFeedbackKind {
    Light,
    Medium,
    Heavy,
    Selection,
    Success,
    Warning,
    Error,
}

impl HapticFeedbackKind {
    /// Decodes a C-FFI haptic kind code (`0=Light, 1=Medium, 2=Heavy, 3=Selection, 4=Success,
    /// 5=Warning, 6=Error`).
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Light),
            1 => Some(Self::Medium),
            2 => Some(Self::Heavy),
            3 => Some(Self::Selection),
            4 => Some(Self::Success),
            5 => Some(Self::Warning),
            6 => Some(Self::Error),
            _ => None,
        }
    }

    /// Encodes a haptic kind for C-FFI (`0..=6`).
    pub const fn to_code(self) -> i32 {
        match self {
            Self::Light => 0,
            Self::Medium => 1,
            Self::Heavy => 2,
            Self::Selection => 3,
            Self::Success => 4,
            Self::Warning => 5,
            Self::Error => 6,
        }
    }
}

/// Host callback invoked when the UI requests platform haptic feedback.
pub type HapticCallback = Arc<dyn Fn(HapticFeedbackKind) + Send + Sync>;

#[derive(Default)]
pub(super) struct ScrollPhysicsState {
    pub(super) velocity_px_per_sec: (f32, f32),
    pub(super) inertia_anchor_pos: (f64, f64),
    pub(super) overscroll_offset: (f32, f32),
}

impl ScrollPhysicsState {
    pub(super) fn has_active_inertia(&self) -> bool {
        self.velocity_px_per_sec.0.hypot(self.velocity_px_per_sec.1)
            >= INERTIA_MIN_VELOCITY_PX_PER_SEC
    }

    pub(super) fn has_active_overscroll(&self) -> bool {
        self.overscroll_offset.0.hypot(self.overscroll_offset.1) >= OVERSCROLL_SETTLE_THRESHOLD_PX
    }

    pub(super) fn accumulate_overscroll(&mut self, dx: f32, dy: f32) -> bool {
        let prev = self.overscroll_offset;
        let next_x = (prev.0 + sanitize_finite(dx) * OVERSCROLL_RESISTANCE)
            .clamp(-OVERSCROLL_MAX_LOGICAL_PX, OVERSCROLL_MAX_LOGICAL_PX);
        let next_y = (prev.1 + sanitize_finite(dy) * OVERSCROLL_RESISTANCE)
            .clamp(-OVERSCROLL_MAX_LOGICAL_PX, OVERSCROLL_MAX_LOGICAL_PX);
        self.overscroll_offset = (next_x, next_y);
        self.overscroll_offset != prev
    }

    pub(super) fn retract_overscroll(&mut self, dx: f32, dy: f32) -> (f32, f32, bool) {
        let prev = self.overscroll_offset;
        let rem_x =
            consume_overscroll_retraction(&mut self.overscroll_offset.0, sanitize_finite(dx));
        let rem_y =
            consume_overscroll_retraction(&mut self.overscroll_offset.1, sanitize_finite(dy));
        (rem_x, rem_y, self.overscroll_offset != prev)
    }

    pub(super) fn step_inertia(&mut self, dt: f32) -> Option<(f32, f32)> {
        if dt <= 0.0 || !self.has_active_inertia() {
            return None;
        }
        let (vx, vy) = self.velocity_px_per_sec;
        let decay = (-INERTIA_FRICTION_PER_SEC * dt).exp();
        let step_x = vx * (1.0 + decay) * 0.5 * dt;
        let step_y = vy * (1.0 + decay) * 0.5 * dt;
        self.velocity_px_per_sec = (vx * decay, vy * decay);
        if !self.has_active_inertia() {
            self.velocity_px_per_sec = (0.0, 0.0);
        }
        Some((step_x, step_y))
    }

    pub(super) fn step_overscroll_spring(&mut self, dt: f32) -> bool {
        if dt <= 0.0 || (self.overscroll_offset.0 == 0.0 && self.overscroll_offset.1 == 0.0) {
            return false;
        }
        let decay = (-OVERSCROLL_SPRING_DECAY_PER_SEC * dt).exp();
        let next_x = self.overscroll_offset.0 * decay;
        let next_y = self.overscroll_offset.1 * decay;
        if next_x.hypot(next_y) < OVERSCROLL_SETTLE_THRESHOLD_PX {
            self.overscroll_offset = (0.0, 0.0);
        } else {
            self.overscroll_offset = (next_x, next_y);
        }
        true
    }

    pub(super) fn settle_small_overscroll(&mut self) -> bool {
        let (ox, oy) = self.overscroll_offset;
        if (ox != 0.0 || oy != 0.0) && !self.has_active_overscroll() {
            self.overscroll_offset = (0.0, 0.0);
            true
        } else {
            false
        }
    }

    pub(super) fn reset(&mut self) {
        self.velocity_px_per_sec = (0.0, 0.0);
        self.overscroll_offset = (0.0, 0.0);
    }
}

impl AppController {
    /// Returns the current logical screen orientation (`width > height => Landscape`, else
    /// `Portrait`).
    pub fn orientation(&self) -> ScreenOrientation {
        self.app
            .as_ref()
            .map(|app| {
                let size = app.logical_size();
                ScreenOrientation::from_dimensions(size.width, size.height)
            })
            .unwrap_or(ScreenOrientation::Portrait)
    }

    /// Registers a callback invoked whenever [`Self::resize`] crosses `Portrait <-> Landscape`.
    pub fn set_orientation_callback<F>(&mut self, callback: F)
    where
        F: Fn(ScreenOrientation) + Send + Sync + 'static,
    {
        self.mobile.orientation_callback = Some(Arc::new(callback));
    }

    /// Unregisters the orientation change callback.
    pub fn clear_orientation_callback(&mut self) {
        self.mobile.orientation_callback = None;
    }

    pub(in crate::app_controller) fn notify_orientation_change(
        &self,
        orientation: ScreenOrientation,
    ) {
        if let Some(cb) = self.mobile.orientation_callback.as_ref() {
            cb(orientation);
        }
    }

    /// Registers or replaces the platform haptic feedback callback.
    pub fn set_haptic_callback<F>(&mut self, callback: F)
    where
        F: Fn(HapticFeedbackKind) + Send + Sync + 'static,
    {
        self.mobile.haptic_callback = Some(Arc::new(callback));
    }

    /// Unregisters the platform haptic feedback callback.
    pub fn clear_haptic_callback(&mut self) {
        self.mobile.haptic_callback = None;
    }

    /// Triggers platform haptic feedback via the registered host callback.
    /// Returns `true` when a callback was registered and invoked, `false` otherwise.
    pub fn trigger_haptic(&self, kind: HapticFeedbackKind) -> bool {
        if let Some(cb) = self.mobile.haptic_callback.as_ref() {
            cb(kind);
            true
        } else {
            false
        }
    }

    /// Returns the current elastic overscroll bounce offset in logical pixels `(x, y)`.
    pub fn overscroll_offset(&self) -> (f32, f32) {
        self.mobile.physics.overscroll_offset
    }
}

fn consume_overscroll_retraction(offset: &mut f32, delta: f32) -> f32 {
    if (*offset > 0.0 && delta < 0.0) || (*offset < 0.0 && delta > 0.0) {
        let damped = delta * OVERSCROLL_RESISTANCE;
        if damped.abs() <= offset.abs() {
            *offset += damped;
            return 0.0;
        }
        let consumed_delta = -(*offset) / OVERSCROLL_RESISTANCE;
        *offset = 0.0;
        delta - consumed_delta
    } else {
        delta
    }
}

fn sanitize_finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}
