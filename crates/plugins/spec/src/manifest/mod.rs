//! Declarative plugin manifest, activation events, TOML codec, and validation.

mod activation;
#[cfg(test)]
mod tests;
mod types;
mod validator;

pub use activation::ActivationEvent;
pub use types::{
    PluginContribution, PluginDependency, PluginInfo, PluginManifest, PluginRuntimeType,
    ServiceDeclaration, StorageSpec,
};
pub use validator::{
    HOST_PLUGIN_API_VERSION, HostManifestContext, KNOWN_TARGET_PLATFORMS, ValidatedManifest,
    is_valid_identifier, validate_activation_events, validate_manifest,
};
