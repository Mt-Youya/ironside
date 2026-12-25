//! Easing curves and scalar/color interpolation helpers for runtime transitions.

use ironside_core::style::{Color, TransitionEasing};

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
