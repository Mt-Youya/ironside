//! Core data structures for `ironside-plugin.toml` plugin manifests.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ManifestValidationError;

use super::ActivationEvent;

/// Execution model used to host a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum PluginRuntimeType {
    /// WebAssembly Component Model (`.wasm`) sandboxed runtime.
    Wasm,
    /// Isolated OS child process communicating over IPC.
    OutOfProcess,
    /// Model Context Protocol (MCP) external tool/resource server.
    Mcp,
    /// Language Server Protocol (LSP) server.
    Lsp,
    /// Declarative OpenAPI HTTP integration.
    OpenApi,
    /// Static asset / theme / grammar / declarative-only bundle.
    Static,
    /// Trusted native dynamic library or embedded host module.
    Native,
}

/// Dependency on another plugin identified by plugin ID and SemVer requirement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginDependency {
    /// Target plugin identifier (e.g. `"com.ironside.markdown"`).
    pub id: String,
    /// SemVer 2.0 requirement (e.g. `"^1.2.0"`).
    pub version_req: String,
    /// Whether the plugin can still activate when this dependency is absent.
    #[serde(default)]
    pub optional: bool,
}

/// Contribution registered against a host extension point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginContribution {
    /// Target host extension point identifier (e.g. `"workbench.sidebar"`).
    pub extension_point: String,
    /// Unique contribution identifier within this plugin.
    pub id: String,
    /// Human-readable display title.
    pub title: String,
    /// Extension-point specific JSON configuration payload.
    #[serde(default)]
    pub config: Value,
}

/// Typed service exported by the plugin on the inter-plugin service bus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ServiceDeclaration {
    /// Service identifier (e.g. `"ironside.search"`).
    pub name: String,
    /// SemVer 2.0 service contract version (e.g. `"1.0.0"`).
    pub version: String,
    /// Optional JSON Schema describing the service request/response contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
}

/// Scoped key-value storage requirements declared by a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageSpec {
    /// Maximum storage budget requested in bytes.
    pub quota_bytes: u64,
    /// Whether stored data should persist across host restarts.
    #[serde(default = "default_persistent")]
    pub persistent: bool,
}

fn default_persistent() -> bool {
    true
}

/// Primary `[plugin]` metadata table inside a manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginInfo {
    /// Globally unique reverse-DNS or namespaced identifier (e.g. `"dev.ironside.git"`).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// SemVer 2.0 plugin version.
    pub version: String,
    /// Required host plugin API SemVer requirement (e.g. `"^0.2.0"`).
    pub api_version: String,
    /// Execution runtime for this plugin.
    pub runtime: PluginRuntimeType,
    /// Relative entrypoint path, binary name, or endpoint URI depending on runtime.
    pub entry: String,
    /// Short human-readable summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Plugin authors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    /// SPDX 2.x license expression (e.g. `"Apache-2.0 OR MIT"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Project homepage URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Source repository URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// Supported target platforms (empty means platform-independent).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
}

/// Complete declarative manifest for an Ironside plugin (`ironside-plugin.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginManifest {
    /// Core plugin identity and runtime metadata.
    pub plugin: PluginInfo,
    /// Requested host capability scopes (e.g. `"semantic:read"`, `"storage:write"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    /// Other plugins required or optionally used by this plugin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<PluginDependency>,
    /// Contributions registered against host extension points.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<PluginContribution>,
    /// Services exposed to the host or other plugins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ServiceDeclaration>,
    /// Optional scoped storage specification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<StorageSpec>,
    /// Declarative events controlling eager or lazy activation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activation_events: Vec<ActivationEvent>,
    /// Optional JSON Schema describing user-editable plugin settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_schema: Option<Value>,
}

impl PluginManifest {
    /// Parses a [`PluginManifest`] from TOML text.
    pub fn from_toml(raw: &str) -> Result<Self, ManifestValidationError> {
        toml::from_str(raw).map_err(|err| ManifestValidationError::TomlParse {
            reason: err.to_string(),
        })
    }

    /// Serializes this [`PluginManifest`] to pretty-printed TOML.
    pub fn to_toml(&self) -> Result<String, ManifestValidationError> {
        toml::to_string_pretty(self).map_err(|err| ManifestValidationError::TomlSerialize {
            reason: err.to_string(),
        })
    }

    /// Generates the JSON Schema Draft 2020-12 definition for [`PluginManifest`].
    #[cfg(feature = "schema")]
    #[must_use]
    pub fn json_schema() -> schemars::Schema {
        schemars::schema_for!(Self)
    }

    /// Generates a pretty-printed JSON Schema string for [`PluginManifest`].
    #[cfg(feature = "schema")]
    pub fn json_schema_pretty() -> Result<String, ManifestValidationError> {
        let schema = Self::json_schema();
        serde_json::to_string_pretty(&schema).map_err(|err| {
            ManifestValidationError::SchemaSerialize {
                reason: err.to_string(),
            }
        })
    }
}
