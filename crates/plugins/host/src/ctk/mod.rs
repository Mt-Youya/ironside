//! Plugin Conformance Test Kit (CTK) for headless manifest and bundle compliance auditing.

mod checks;
pub mod harness;
pub mod suite;
#[cfg(test)]
mod tests;

pub use harness::{ConformanceConfig, ConformanceHarness};
pub use suite::{CheckSeverity, ConformanceCategory, ConformanceCheckResult, ConformanceReport};
