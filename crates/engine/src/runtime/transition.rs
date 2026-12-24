//! Sans-I/O style transitions driven by [`Runtime`]'s host-supplied clock (Ticket 32).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use ironside_core::style::{Color, TransitionEasing};
use ironside_core::types::WidgetId;

use super::Runtime;
use super::dirty::DeferredTimerQueue;

const FRAME_STEP: Duration = Duration::from_millis(16);

/// Easing curve applied to normalized transition progress `t ∈ [0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Easing {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier(f32, f32, f32, f32),
    Spring {
        stiffness: f32,
        damping: f32,
    },
}

impl From<TransitionEasing> for Easing {
    fn from(value: TransitionEasing) -> Self {
        match value {
            TransitionEasing::Linear => Self::Linear,
            TransitionEasing::EaseIn => Self::EaseIn,
            TransitionEasing::EaseOut => Self::EaseOut,
            TransitionEasing::EaseInOut => Self::EaseInOut,
            TransitionEasing::CubicBezier(x1, y1, x2, y2) => Self::CubicBezier(x1, y1, x2, y2),
            TransitionEasing::Spring { stiffness, damping } => Self::Spring { stiffness, damping },
        }
    }
}

impl Easing {
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Self::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) * 0.5
                }
            }
            Self::CubicBezier(x1, y1, x2, y2) => sample_cubic_bezier(x1, y1, x2, y2, t),
            Self::Spring { stiffness, damping } => sample_spring(stiffness, damping, t),
        }
    }
}

fn cubic_bezier_coord(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

fn sample_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, target_x: f32) -> f32 {
    if target_x <= 0.0 {
        return 0.0;
    }
    if target_x >= 1.0 {
        return 1.0;
    }
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    let mut u = target_x;
    for _ in 0..12 {
        let x = cubic_bezier_coord(x1, x2, u);
        if (x - target_x).abs() < 1e-4 {
            break;
        }
        if x < target_x {
            lo = u;
        } else {
            hi = u;
        }
        u = (lo + hi) * 0.5;
    }
    cubic_bezier_coord(y1, y2, u)
}

fn sample_spring(stiffness: f32, damping: f32, t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let k = stiffness.max(1.0);
    let c = damping.max(0.1);
    let omega = k.sqrt();
    let zeta = c / (2.0 * omega);
    let decay = (-zeta * omega * t).exp();
    let response = if zeta < 1.0 {
        let wd = omega * (1.0 - zeta * zeta).sqrt();
        1.0 - decay * ((wd * t).cos() + (zeta * omega / wd) * (wd * t).sin())
    } else {
        1.0 - decay * (1.0 + omega * t)
    };
    response.clamp(0.0, 1.25)
}

/// Interpolates two finite scalars linearly at `t ∈ [0.0, 1.0]` (spring overshoot allowed).
pub fn lerp_f32(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Interpolates two RGBA colors channel-by-channel at `t ∈ [0.0, 1.0]`.
pub fn lerp_color(from: Color, to: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let ch = |a: u8, b: u8| -> u8 {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgba(
        ch(from.r, to.r),
        ch(from.g, to.g),
        ch(from.b, to.b),
        ch(from.a, to.a),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionSpec {
    pub duration: Duration,
    pub easing: Easing,
}

impl TransitionSpec {
    pub const fn new(duration: Duration, easing: Easing) -> Self {
        Self { duration, easing }
    }
}

#[derive(Debug, Clone, Copy)]
enum TransitionValue {
    Scalar { from: f32, to: f32 },
    Color { from: Color, to: Color },
}

#[derive(Debug, Clone, Copy)]
struct ActiveTransition {
    started_at: Duration,
    spec: TransitionSpec,
    value: TransitionValue,
}

impl ActiveTransition {
    fn ends_at(&self) -> Duration {
        self.started_at.saturating_add(self.spec.duration)
    }

    fn progress(&self, now: Duration) -> f32 {
        let total = self.spec.duration.as_secs_f32();
        if total <= 0.0 {
            return 1.0;
        }
        let elapsed = now.saturating_sub(self.started_at).as_secs_f32();
        self.spec.easing.sample((elapsed / total).clamp(0.0, 1.0))
    }

    fn is_finished(&self, now: Duration) -> bool {
        now >= self.ends_at()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct LastObservedStyle {
    opacity: f32,
    background_color: Option<Color>,
}

#[derive(Default)]
pub(crate) struct TransitionManager {
    tracks: HashMap<(WidgetId, String), ActiveTransition>,
    observed: HashMap<WidgetId, LastObservedStyle>,
    dirty: bool,
    last_tick_at: Option<Duration>,
    deferred_timers: Rc<RefCell<DeferredTimerQueue>>,
}

impl TransitionManager {
    pub(crate) fn with_deferred_timers(deferred_timers: Rc<RefCell<DeferredTimerQueue>>) -> Self {
        Self {
            tracks: HashMap::new(),
            observed: HashMap::new(),
            dirty: false,
            last_tick_at: None,
            deferred_timers,
        }
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    pub(crate) fn clear(&mut self) {
        if !self.tracks.is_empty() {
            self.dirty = true;
        }
        self.tracks.clear();
        self.observed.clear();
        self.last_tick_at = None;
    }

    pub(crate) fn remove_widget(&mut self, id: WidgetId) {
        let before = self.tracks.len();
        self.tracks.retain(|(w, _), _| *w != id);
        if self.tracks.len() != before {
            self.dirty = true;
        }
        self.observed.remove(&id);
    }

    pub(crate) fn start_scalar(
        &mut self,
        now: Duration,
        id: WidgetId,
        property: String,
        from: f32,
        to: f32,
        spec: TransitionSpec,
    ) {
        self.tracks.insert(
            (id, property),
            ActiveTransition {
                started_at: now,
                spec,
                value: TransitionValue::Scalar { from, to },
            },
        );
        self.dirty = true;
        self.last_tick_at = Some(now);
    }

    pub(crate) fn start_color(
        &mut self,
        now: Duration,
        id: WidgetId,
        property: String,
        from: Color,
        to: Color,
        spec: TransitionSpec,
    ) {
        self.tracks.insert(
            (id, property),
            ActiveTransition {
                started_at: now,
                spec,
                value: TransitionValue::Color { from, to },
            },
        );
        self.dirty = true;
        self.last_tick_at = Some(now);
    }

    pub(crate) fn observe_declarative(
        &mut self,
        now: Duration,
        id: WidgetId,
        opacity: f32,
        background_color: Option<Color>,
        spec: TransitionSpec,
    ) {
        let current = LastObservedStyle {
            opacity,
            background_color,
        };
        if let Some(prev) = self.observed.insert(id, current) {
            if (prev.opacity - opacity).abs() > 1e-3 {
                let start = self
                    .sample_scalar(now, id, "opacity")
                    .unwrap_or(prev.opacity);
                self.start_scalar(now, id, "opacity".to_string(), start, opacity, spec);
            }
            if let (Some(prev_bg), Some(next_bg)) = (prev.background_color, background_color)
                && prev_bg != next_bg
            {
                let start = self
                    .sample_color(now, id, "background_color")
                    .unwrap_or(prev_bg);
                self.start_color(
                    now,
                    id,
                    "background_color".to_string(),
                    start,
                    next_bg,
                    spec,
                );
            }
        }
    }

    pub(crate) fn sample_scalar(&self, now: Duration, id: WidgetId, property: &str) -> Option<f32> {
        let track = self.tracks.get(&(id, property.to_string()))?;
        match track.value {
            TransitionValue::Scalar { from, to } => Some(lerp_f32(from, to, track.progress(now))),
            TransitionValue::Color { .. } => None,
        }
    }

    pub(crate) fn sample_color(
        &self,
        now: Duration,
        id: WidgetId,
        property: &str,
    ) -> Option<Color> {
        let track = self.tracks.get(&(id, property.to_string()))?;
        match track.value {
            TransitionValue::Color { from, to } => Some(lerp_color(from, to, track.progress(now))),
            TransitionValue::Scalar { .. } => None,
        }
    }

    pub(crate) fn has_active(&self, now: Duration) -> bool {
        self.tracks.values().any(|t| !t.is_finished(now))
    }

    pub(crate) fn next_deadline(&self, now: Duration) -> Option<Duration> {
        let mut earliest_end: Option<Duration> = None;
        for track in self.tracks.values() {
            if !track.is_finished(now) {
                let end = track.ends_at();
                earliest_end = Some(earliest_end.map_or(end, |prev| prev.min(end)));
            }
        }
        let transition_step = earliest_end.map(|end| now.saturating_add(FRAME_STEP).min(end));
        let deferred = self.deferred_timers.borrow().earliest_pending_deadline();
        [transition_step, deferred].into_iter().flatten().min()
    }

    pub(crate) fn advance_to(&mut self, now: Duration) -> usize {
        let expired = self.deferred_timers.borrow_mut().take_expired_pending(now);
        let deferred_fired = expired.len();
        for entry in expired {
            (entry.callback)();
        }
        let active_count = self.tracks.len();
        self.tracks.retain(|_, track| !track.is_finished(now));
        if active_count > 0 && (self.last_tick_at != Some(now) || self.tracks.len() != active_count)
        {
            self.dirty = true;
            self.last_tick_at = Some(now);
        }
        active_count + deferred_fired
    }
}

impl Runtime {
    pub fn start_scalar_transition(
        &mut self,
        id: WidgetId,
        property: impl Into<String>,
        from: f32,
        to: f32,
        spec: TransitionSpec,
    ) {
        let now = self.clock.now();
        self.transitions
            .start_scalar(now, id, property.into(), from, to, spec);
    }

    pub fn start_color_transition(
        &mut self,
        id: WidgetId,
        property: impl Into<String>,
        from: Color,
        to: Color,
        spec: TransitionSpec,
    ) {
        let now = self.clock.now();
        self.transitions
            .start_color(now, id, property.into(), from, to, spec);
    }

    pub fn sample_scalar_transition(&self, id: WidgetId, property: &str) -> Option<f32> {
        self.transitions
            .sample_scalar(self.clock.now(), id, property)
    }

    pub fn sample_color_transition(&self, id: WidgetId, property: &str) -> Option<Color> {
        self.transitions
            .sample_color(self.clock.now(), id, property)
    }

    pub fn has_active_transitions(&self) -> bool {
        self.transitions.has_active(self.clock.now())
    }

    /// Scans the mounted widget tree for widgets with declarative [`ironside_core::style::StyleTransition`]
    /// and starts/updates animations whenever their resolved `opacity` or `background_color` changes.
    pub fn sync_declarative_transitions(&mut self) {
        let Some(tree) = self.widget_tree() else {
            return;
        };
        let now = self.clock.now();
        let mut stack = vec![tree.root_id()];
        let mut updates = Vec::new();
        while let Some(id) = stack.pop() {
            let Some(widget) = tree.get(id) else {
                continue;
            };
            stack.extend_from_slice(widget.children());
            let Some(style) = widget.style() else {
                continue;
            };
            let resolved = if style.states.is_some() {
                style.resolve_for_state(self.widget_state(id))
            } else {
                style.clone()
            };
            if let Some(tr) = resolved.transition
                && tr.duration_ms > 0
            {
                let spec = TransitionSpec::new(
                    Duration::from_millis(u64::from(tr.duration_ms)),
                    Easing::from(tr.easing),
                );
                updates.push((
                    id,
                    resolved.opacity.unwrap_or(1.0),
                    resolved.background_color,
                    spec,
                ));
            }
        }
        for (id, opacity, bg, spec) in updates {
            self.transitions
                .observe_declarative(now, id, opacity, bg, spec);
        }
    }
}
