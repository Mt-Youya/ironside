//! Zero-host, core-decoupled Plugin Development Kit (`ironside-plugin-pdk`).
//!
//! External plugin authors only need to depend on this crate to declare manifests,
//! implement the pure [`PluginGuest`] lifecycle contract, and unit-test their plugins
//! locally against [`MockHostContext`] without pulling in any Ironside host or UI runtime.

pub mod builder;
pub mod mock_host;
#[cfg(test)]
mod tests;

pub use ironside_plugin_spec::abi;
pub use ironside_plugin_spec::abi::{
    ActivationEvent, CryptographicSignature, LazyPluginManifest, PluginContribution,
    PluginDependency, PluginInfo, PluginManifest, PluginRuntimeType, PluginTrustTier,
    RevokedPluginEntry, SlsaBuildDefinition, SlsaProvenancePredicate, SlsaProvenanceStatement,
    SlsaResourceDescriptor, SlsaRunDetails, SlsaSubject, SpdxPackage, SpdxSbomDocument,
    TufRoleKeys, TufRootMetadata, TufSigned, TufTargetEntry, TufTargetsMetadata, WIT_EXT_V1_SOURCE,
};

pub use builder::PluginManifestBuilder;
pub use mock_host::{
    CAP_CONFIG_READ, CAP_EVENT_PUBLISH, CAP_EVENT_SUBSCRIBE, CAP_KV_READ, CAP_KV_WRITE,
    CAP_SECRET_READ, EventEnvelope, HostError, HostErrorCode, LogLevel, LogRecord, MockHostContext,
    PluginContext,
};

/// Pure contract lifecycle trait implemented by Ironside plugin guests.
///
/// Mirrors the `lifecycle` interface in `ironside:ext@1.0.0` WIT without coupling
/// guest code to any concrete host runtime.
pub trait PluginGuest {
    /// Called once when the plugin is instantiated with its granted host context.
    fn on_init(&mut self, ctx: &PluginContext) -> Result<(), String>;

    /// Called when the plugin transitions from initialized/inactive to active.
    fn on_activate(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Called when the plugin is deactivated before unloading or hibernation.
    fn on_deactivate(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Called right before the plugin instance is dropped by the host.
    fn on_unload(&mut self) {}
}
