//! Critically/under-damped deterministic spring solver with interruptible retargeting and
//! zero-idle settlement for 120Hz ProMotion displays.

const SUBSTEP_SEC: f32 = 0.004;
const FRAME_INTERVAL_120HZ_MS: u64 = 8;

/// Physical parameters of a 1D mass-spring-damper system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    pub mass: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub rest_displacement: f32,
    pub rest_velocity: f32,
}

impl SpringConfig {
    /// Crisp, fast critically damped spring for pills, indicators, and taps.
    pub const fn snappy() -> Self {
        Self {
            mass: 1.0,
            stiffness: 420.0,
            damping: 36.0,
            rest_displacement: 0.002,
            rest_velocity: 0.01,
        }
    }

    /// Playful tactile spring with subtle overshoot for cards, sleeves, and hero badges.
    pub const fn bouncy() -> Self {
        Self {
            mass: 1.0,
            stiffness: 320.0,
            damping: 22.0,
            rest_displacement: 0.002,
            rest_velocity: 0.01,
        }
    }

    /// Smooth spring for sheets, drawers, and horizontal page pushes.
    pub const fn gentle() -> Self {
        Self {
            mass: 1.0,
            stiffness: 260.0,
            damping: 30.0,
            rest_displacement: 0.002,
            rest_velocity: 0.01,
        }
    }

    /// Spring tuned for FLIP list row reordering in logical pixels.
    pub const fn reorder() -> Self {
        Self {
            mass: 1.0,
            stiffness: 340.0,
            damping: 32.0,
            rest_displacement: 0.25,
            rest_velocity: 0.5,
        }
    }
}

/// Deterministic 1D spring animation state preserving velocity across retargeting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringState {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub config: SpringConfig,
    last_ms: Option<u64>,
}

impl SpringState {
    pub fn settled(value: f32, config: SpringConfig) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            config,
            last_ms: None,
        }
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() <= self.config.rest_displacement
            && self.velocity.abs() <= self.config.rest_velocity
    }

    /// Returns the next 120Hz tick deadline while animating, or `None` when settled (zero idle GPU).
    pub fn next_deadline_ms(&self, now_ms: u64) -> Option<u64> {
        if self.is_settled() {
            None
        } else {
            Some(now_ms.saturating_add(FRAME_INTERVAL_120HZ_MS))
        }
    }

    /// Retargets the spring while preserving current position and velocity (zero jump).
    pub fn set_target(&mut self, target: f32, now_ms: u64) {
        if target.is_finite() {
            self.target = target;
            self.last_ms = Some(now_ms);
        }
    }

    /// Retargets the spring and injects an initial gesture velocity (e.g. on touch release).
    pub fn set_target_with_velocity(&mut self, target: f32, velocity: f32, now_ms: u64) {
        if target.is_finite() {
            self.target = target;
        }
        if velocity.is_finite() {
            self.velocity = velocity;
        }
        self.last_ms = Some(now_ms);
    }

    /// Snaps immediately to `value` with zero velocity (used during direct finger tracking).
    pub fn snap(&mut self, value: f32, now_ms: u64) {
        if value.is_finite() {
            self.value = value;
            self.target = value;
            self.velocity = 0.0;
            self.last_ms = Some(now_ms);
        }
    }

    /// Advances the spring simulation to monotonic timestamp `now_ms`.
    /// Returns `true` if `value` changed.
    pub fn step(&mut self, now_ms: u64) -> bool {
        if self.is_settled() {
            let changed = self.value != self.target || self.velocity != 0.0;
            self.value = self.target;
            self.velocity = 0.0;
            self.last_ms = Some(now_ms);
            return changed;
        }
        let prev_ms = self.last_ms.unwrap_or(now_ms);
        self.last_ms = Some(now_ms);
        let total_dt = (now_ms.saturating_sub(prev_ms) as f32 / 1000.0).min(0.1);
        if total_dt <= 0.0 {
            return false;
        }

        let mass = self.config.mass.max(0.01);
        let k = self.config.stiffness.max(1.0);
        let c = self.config.damping.max(0.1);
        let prev_val = self.value;

        let mut remaining = total_dt;
        while remaining > 0.0 {
            let dt = remaining.min(SUBSTEP_SEC);
            let displacement = self.value - self.target;
            let force = -k * displacement - c * self.velocity;
            let accel = force / mass;
            self.velocity += accel * dt;
            self.value += self.velocity * dt;
            remaining -= dt;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }

        (self.value - prev_val).abs() > 1e-6 || self.value == self.target
    }
}
