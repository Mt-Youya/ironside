//! Headless UI tree diagnostics (`TreeDoctor`), frame performance profiling (`FrameAnalyzer`),
//! and single-frame causal narrative synthesis (`explain_frame`).

pub mod frame;
pub mod tree;

pub use frame::{CausalStep, FrameAnalyzer, FrameCausalChain, FrameReport, explain_frame};
pub use tree::{
    DoctorFinding, DoctorSeverity, TreeDoctor, UiDebugSnapshot, UiNodeSnapshot, capture_ui_snapshot,
};
