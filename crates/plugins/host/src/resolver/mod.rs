//! Deterministic plugin dependency resolution, cycle detection, and API compatibility checking.

mod graph;
mod solver;
#[cfg(test)]
mod tests;

pub use graph::DependencyGraph;
pub use solver::{
    DependencyResolver, ResolutionError, ResolutionPlan, ResolvedPlugin, SkippedOptionalDependency,
};
