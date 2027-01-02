//! Multi-version host/plugin API compatibility negotiation.

mod matrix;
#[cfg(test)]
mod tests;

pub use matrix::{ApiCompatibilityMatrix, ApiCompatibilityStatus, SupportedApiVersion};
