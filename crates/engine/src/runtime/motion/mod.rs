//! Deterministic 120Hz spring physics solver, FLIP list reordering, Coverflow carousel poses,
//! sheet/page transitions, easing curves, and clock-driven style transitions
//! (ADR-0032 / ADR-0033 / Ticket 05 / Ticket 32).

mod easing;
pub mod layout;
pub mod spring;
mod style;

pub use easing::{Easing, lerp_color, lerp_f32};
pub use layout::{
    AnimatedReorderState, CoverflowCardPose, CoverflowCarouselState, SheetTransitionState,
};
pub use spring::{SpringConfig, SpringState};
pub(crate) use style::TransitionManager;
pub use style::TransitionSpec;

#[cfg(test)]
mod tests;
