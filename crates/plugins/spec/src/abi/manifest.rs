//! Core-decoupled declarative plugin manifest, activation events, and trust contracts.

use std::fmt;
use std::ops::{Deref, DerefMut};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Declarative plugin manifest contract exported as JSON Schema Draft 2020-12.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub plugin: PluginInfo,
    #[serde(default)]
    pub dependencies: Vec<PluginDependency>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub contributes: Vec<PluginContribution>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PluginInfo {
    /// Plugin identifier using lowercase ASCII alphanumerics separated by single `.`, `_`, or `-`.
    #[cfg_attr(feature = "schema", schemars(schema_with = "plugin_id_schema"))]
    pub id: String,
    /// Non-empty display name.
    #[cfg_attr(feature = "schema", schemars(schema_with = "non_empty_string_schema"))]
    pub name: String,
    /// Strict SemVer 2.0.0 version string.
    #[cfg_attr(feature = "schema", schemars(schema_with = "semver_schema"))]
    pub version: String,
    /// Compatible host plugin API range (`SemVer VersionReq`).
    #[cfg_attr(feature = "schema", schemars(schema_with = "api_version_req_schema"))]
    pub api: String,
    /// SPDX license identifier or expression (e.g. `Apache-2.0`, `MIT OR Apache-2.0`).
    #[cfg_attr(feature = "schema", schemars(schema_with = "spdx_license_schema"))]
    pub license: String,
    /// Non-empty plugin entry path, command, URL, or symbol name.
    #[cfg_attr(feature = "schema", schemars(schema_with = "non_empty_string_schema"))]
    pub entry: String,
    pub runtime: PluginRuntimeType,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// Supported plugin execution / transport runtimes across desktop, mobile, and CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum PluginRuntimeType {
    /// Local WebAssembly Component Model (WASI 0.2/0.3) sandboxed binary.
    Wasm,
    /// Native OS host extension (restricted to platform-signed / built-in targets).
    Native,
    /// Statically linked Rust extension (used for tests or explicitly embedded plugins).
    Static,
    /// Out-of-process local sidecar communicating over JSON-RPC 2.0 / MCP stdio.
    McpStdio,
    /// Remote or LAN HTTP / Streamable HTTP MCP or OpenAPI plugin (App Store compliant on iOS).
    McpHttp,
    /// Zero-code declarative data/theme/rule bundle (App Store compliant on all platforms).
    Declarative,
}

impl PluginRuntimeType {
    /// Returns `true` when this runtime requires no local JIT or dynamic code execution,
    /// making it compliant with strict mobile app-store policies (e.g. Apple App Store 2.5.2).
    pub const fn is_mobile_store_compliant(self) -> bool {
        matches!(self, Self::Declarative | Self::McpHttp | Self::Static)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PluginDependency {
    #[cfg_attr(feature = "schema", schemars(schema_with = "plugin_id_schema"))]
    pub name: String,
    #[cfg_attr(feature = "schema", schemars(schema_with = "api_version_req_schema"))]
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PluginContribution {
    #[cfg_attr(feature = "schema", schemars(schema_with = "plugin_id_schema"))]
    pub extension_point: String,
    pub data: Value,
}

/// Governance trust tier assigned to a plugin after supply-chain verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum PluginTrustTier {
    /// Maintained by the host vendor with SLSA Level 3 provenance and official TUF key.
    Official,
    /// Community plugin verified with open-source audit, SPDX SBOM, and SLSA Level 2+.
    Verified,
    /// Locally sideloaded or unsigned plugin requiring explicit user consent.
    LocalUnverified,
}

/// Declarative condition controlling when a lazily registered plugin is instantiated and activated.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", content = "target", rename_all = "snake_case")]
pub enum ActivationEvent {
    /// Activate eagerly during application startup.
    OnStartup,
    /// Activate lazily when the specified extension point is first rendered or queried.
    OnExtensionPoint(String),
    /// Activate lazily when the specified semantic action is first dispatched.
    OnAction(String),
    /// Activate lazily when the specified user/palette command is first triggered.
    OnCommand(String),
    /// Activate lazily when an external URL scheme or host matches.
    OnScheme(String),
}

impl ActivationEvent {
    pub fn is_startup(&self) -> bool {
        matches!(self, Self::OnStartup)
    }

    pub fn target(&self) -> Option<&str> {
        match self {
            Self::OnStartup => None,
            Self::OnExtensionPoint(name)
            | Self::OnAction(name)
            | Self::OnCommand(name)
            | Self::OnScheme(name) => Some(name.as_str()),
        }
    }

    pub fn parse_spec(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed == "on_startup" {
            return Some(Self::OnStartup);
        }
        let (kind, target) = trimmed.split_once(':')?;
        if target.is_empty() {
            return None;
        }
        match kind {
            "on_extension_point" => Some(Self::OnExtensionPoint(target.to_string())),
            "on_action" => Some(Self::OnAction(target.to_string())),
            "on_command" => Some(Self::OnCommand(target.to_string())),
            "on_scheme" => Some(Self::OnScheme(target.to_string())),
            _ => None,
        }
    }
}

impl fmt::Display for ActivationEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OnStartup => write!(f, "on_startup"),
            Self::OnExtensionPoint(id) => write!(f, "on_extension_point:{id}"),
            Self::OnAction(name) => write!(f, "on_action:{name}"),
            Self::OnCommand(name) => write!(f, "on_command:{name}"),
            Self::OnScheme(scheme) => write!(f, "on_scheme:{scheme}"),
        }
    }
}

/// Backward-compatible plugin manifest envelope extending [`PluginManifest`] with declarative
/// `activation_events`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LazyPluginManifest {
    #[serde(flatten)]
    pub manifest: PluginManifest,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activation_events: Vec<ActivationEvent>,
    /// Optional JSON Schema Draft 2020-12 describing plugin configuration fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_schema: Option<Value>,
    /// Optional list of secret configuration keys stored in OS Keychain / SecretStore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secret_keys: Vec<String>,
    /// Optional OSGi-style exported service interfaces (`name@version`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides_services: Vec<String>,
}

impl LazyPluginManifest {
    pub fn new(manifest: PluginManifest) -> Self {
        Self {
            manifest,
            activation_events: Vec::new(),
            config_schema: None,
            secret_keys: Vec::new(),
            provides_services: Vec::new(),
        }
    }

    pub fn with_config_schema(mut self, schema: Value) -> Self {
        self.config_schema = Some(schema);
        self
    }

    pub fn with_secret_keys(mut self, keys: Vec<String>) -> Self {
        self.secret_keys = keys;
        self
    }

    pub fn with_provides_services(mut self, services: Vec<String>) -> Self {
        self.provides_services = services;
        self
    }

    pub fn with_activation_events(mut self, events: Vec<ActivationEvent>) -> Self {
        self.activation_events = events;
        self
    }

    pub fn with_activation_event(mut self, event: ActivationEvent) -> Self {
        self.activation_events.push(event);
        self
    }

    pub fn should_activate_eagerly(&self) -> bool {
        self.activation_events.is_empty()
            || self
                .activation_events
                .iter()
                .any(ActivationEvent::is_startup)
    }

    pub fn matches_event(&self, event: &ActivationEvent) -> bool {
        self.activation_events.iter().any(|ev| ev == event)
    }
}

impl From<PluginManifest> for LazyPluginManifest {
    fn from(manifest: PluginManifest) -> Self {
        Self::new(manifest)
    }
}

impl Deref for LazyPluginManifest {
    type Target = PluginManifest;

    fn deref(&self) -> &Self::Target {
        &self.manifest
    }
}

impl DerefMut for LazyPluginManifest {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.manifest
    }
}

#[cfg(feature = "schema")]
fn plugin_id_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "string",
        "minLength": 1,
        "pattern": "^[a-z0-9]+([._-][a-z0-9]+)*$",
        "description": "Lowercase plugin or extension point identifier separated by `.`, `_`, or `-`"
    })
}

#[cfg(feature = "schema")]
fn semver_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "string",
        "minLength": 5,
        "pattern": "^(0|[1-9]\\d*)\\.(0|[1-9]\\d*)\\.(0|[1-9]\\d*)(?:-((?:0|[1-9]\\d*|\\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\\.(?:0|[1-9]\\d*|\\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\\+([0-9a-zA-Z-]+(?:\\.[0-9a-zA-Z-]+)*))?$",
        "description": "Strict SemVer 2.0.0 version string"
    })
}

#[cfg(feature = "schema")]
fn api_version_req_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "string",
        "minLength": 1,
        "description": "SemVer VersionReq range specifying compatible host plugin API or dependency versions"
    })
}

#[cfg(feature = "schema")]
fn spdx_license_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "string",
        "minLength": 1,
        "description": "SPDX license identifier or expression (e.g., Apache-2.0 or MIT OR Apache-2.0)"
    })
}

#[cfg(feature = "schema")]
fn non_empty_string_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "string",
        "minLength": 1
    })
}
