//! Four-layer plugin configuration store with deep merge, JSON Schema subset validation, and change events.

mod store;
#[cfg(test)]
mod tests;
mod validator;

pub use store::{ConfigChangeEvent, ConfigError, ConfigLayer, PluginConfigStore, deep_merge};
pub use validator::{ConfigValidationError, validate_config_against_schema};
