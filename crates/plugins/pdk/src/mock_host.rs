//! In-memory mock host context for local unit testing of external plugins.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Standard capability name for reading plugin configuration JSON.
pub const CAP_CONFIG_READ: &str = "config.read";
/// Standard capability name for reading host-managed secret values.
pub const CAP_SECRET_READ: &str = "secret.read";
/// Standard capability name for reading from the plugin KV store.
pub const CAP_KV_READ: &str = "kv.read";
/// Standard capability name for mutating the plugin KV store.
pub const CAP_KV_WRITE: &str = "kv.write";
/// Standard capability name for publishing events to the host event bus.
pub const CAP_EVENT_PUBLISH: &str = "event.publish";
/// Standard capability name for polling events from the host event bus.
pub const CAP_EVENT_SUBSCRIBE: &str = "event.subscribe";

/// Diagnostic log severity mirroring `ironside:ext/types.log-level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// Structured host error code mirroring `ironside:ext/types.host-error-code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostErrorCode {
    PermissionDenied,
    InvalidArgument,
    NotFound,
    RevisionConflict,
    LeaseConflict,
    PayloadTooLarge,
    QuotaExceeded,
    ExtensionPointNotFound,
    HostUnavailable,
    Timeout,
    Internal,
}

/// Structured error returned by host capability calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostError {
    pub code: HostErrorCode,
    pub message: String,
}

impl HostError {
    pub fn new(code: HostErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn permission_denied(plugin_id: &str, capability: &str) -> Self {
        Self::new(
            HostErrorCode::PermissionDenied,
            format!("plugin `{plugin_id}` lacks required capability `{capability}`"),
        )
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(HostErrorCode::InvalidArgument, message)
    }
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for HostError {}

/// Runtime context delivered to [`crate::PluginGuest::on_init`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginContext {
    pub plugin_id: String,
    pub plugin_version: String,
    pub host_api_version: String,
    pub granted_capabilities: Vec<String>,
}

/// Event message envelope mirroring `ironside:ext/types.event-envelope`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub topic: String,
    pub source_plugin: String,
    pub payload_json: String,
}

/// Recorded diagnostic log entry captured by [`MockHostContext`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogRecord {
    pub level: LogLevel,
    pub message: String,
}

/// Zero-dependency in-memory mock host simulating `config`, `kv_store`, `event_bus`,
/// `diagnostics`, and Default-Deny `granted_capabilities` checks.
#[derive(Debug, Clone)]
pub struct MockHostContext {
    plugin_id: String,
    plugin_version: String,
    host_api_version: String,
    granted_capabilities: BTreeSet<String>,
    config: Value,
    secrets: BTreeMap<String, String>,
    kv_store: BTreeMap<String, Vec<u8>>,
    event_bus: BTreeMap<String, VecDeque<EventEnvelope>>,
    diagnostics: Vec<LogRecord>,
}

impl MockHostContext {
    /// Creates a new mock host with Default-Deny capabilities and an empty JSON object config.
    pub fn new(plugin_id: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            plugin_version: "0.1.0".to_string(),
            host_api_version: env!("CARGO_PKG_VERSION").to_string(),
            granted_capabilities: BTreeSet::new(),
            config: Value::Object(serde_json::Map::new()),
            secrets: BTreeMap::new(),
            kv_store: BTreeMap::new(),
            event_bus: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.plugin_version = version.into();
        self
    }

    pub fn with_host_api_version(mut self, version: impl Into<String>) -> Self {
        self.host_api_version = version.into();
        self
    }

    pub fn with_capability(mut self, capability: impl Into<String>) -> Self {
        self.granted_capabilities.insert(capability.into());
        self
    }

    pub fn with_capabilities<I, S>(mut self, capabilities: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        for cap in capabilities {
            self.granted_capabilities.insert(cap.into());
        }
        self
    }

    pub fn with_config(mut self, config: Value) -> Self {
        self.config = config;
        self
    }

    pub fn with_secret(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.secrets.insert(key.into(), value.into());
        self
    }

    /// Grants an additional capability at runtime.
    pub fn grant_capability(&mut self, capability: impl Into<String>) {
        self.granted_capabilities.insert(capability.into());
    }

    /// Revokes a previously granted capability.
    pub fn revoke_capability(&mut self, capability: &str) -> bool {
        self.granted_capabilities.remove(capability)
    }

    /// Returns `true` if `required` is satisfied by an exact grant, `<prefix>.*` wildcard, or `*`.
    pub fn has_capability(&self, required: &str) -> bool {
        if self.granted_capabilities.contains("*") || self.granted_capabilities.contains(required) {
            return true;
        }
        self.granted_capabilities.iter().any(|granted| {
            granted.strip_suffix(".*").is_some_and(|prefix| {
                required
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('.'))
            })
        })
    }

    /// Enforces a Default-Deny capability check.
    pub fn require_capability(&self, required: &str) -> Result<(), HostError> {
        if self.has_capability(required) {
            Ok(())
        } else {
            Err(HostError::permission_denied(&self.plugin_id, required))
        }
    }

    /// Builds the [`PluginContext`] snapshot passed into [`crate::PluginGuest::on_init`].
    pub fn plugin_context(&self) -> PluginContext {
        PluginContext {
            plugin_id: self.plugin_id.clone(),
            plugin_version: self.plugin_version.clone(),
            host_api_version: self.host_api_version.clone(),
            granted_capabilities: self.granted_capabilities.iter().cloned().collect(),
        }
    }

    /// Reads the serialized plugin configuration JSON (requires [`CAP_CONFIG_READ`]).
    pub fn get_config_json(&self) -> Result<String, HostError> {
        self.require_capability(CAP_CONFIG_READ)?;
        serde_json::to_string(&self.config)
            .map_err(|err| HostError::new(HostErrorCode::Internal, err.to_string()))
    }

    /// Reads a secret by key from the mock secret store (requires [`CAP_SECRET_READ`]).
    pub fn get_secret(&self, key: &str) -> Result<Option<String>, HostError> {
        self.require_capability(CAP_SECRET_READ)?;
        if key.is_empty() {
            return Err(HostError::invalid_argument("secret key must not be empty"));
        }
        Ok(self.secrets.get(key).cloned())
    }

    /// Reads raw bytes from the mock KV store (requires [`CAP_KV_READ`]).
    pub fn kv_get(&self, key: &str) -> Result<Option<Vec<u8>>, HostError> {
        self.require_capability(CAP_KV_READ)?;
        if key.is_empty() {
            return Err(HostError::invalid_argument("kv key must not be empty"));
        }
        Ok(self.kv_store.get(key).cloned())
    }

    /// Writes raw bytes to the mock KV store (requires [`CAP_KV_WRITE`]).
    pub fn kv_set(
        &mut self,
        key: impl Into<String>,
        value: impl Into<Vec<u8>>,
    ) -> Result<(), HostError> {
        self.require_capability(CAP_KV_WRITE)?;
        let key = key.into();
        if key.is_empty() {
            return Err(HostError::invalid_argument("kv key must not be empty"));
        }
        self.kv_store.insert(key, value.into());
        Ok(())
    }

    /// Deletes a key from the mock KV store, returning whether it existed (requires [`CAP_KV_WRITE`]).
    pub fn kv_delete(&mut self, key: &str) -> Result<bool, HostError> {
        self.require_capability(CAP_KV_WRITE)?;
        if key.is_empty() {
            return Err(HostError::invalid_argument("kv key must not be empty"));
        }
        Ok(self.kv_store.remove(key).is_some())
    }

    /// Lists KV store keys filtered by an optional prefix (requires [`CAP_KV_READ`]).
    pub fn kv_list_keys(&self, prefix: Option<&str>) -> Result<Vec<String>, HostError> {
        self.require_capability(CAP_KV_READ)?;
        let keys = match prefix {
            Some(prefix) => self
                .kv_store
                .keys()
                .filter(|k| k.starts_with(prefix))
                .cloned()
                .collect(),
            None => self.kv_store.keys().cloned().collect(),
        };
        Ok(keys)
    }

    /// Publishes a JSON event envelope onto a topic (requires [`CAP_EVENT_PUBLISH`]).
    pub fn publish_event(
        &mut self,
        topic: impl Into<String>,
        payload_json: impl Into<String>,
    ) -> Result<(), HostError> {
        self.require_capability(CAP_EVENT_PUBLISH)?;
        let topic = topic.into();
        if topic.is_empty() {
            return Err(HostError::invalid_argument("event topic must not be empty"));
        }
        let payload_json = payload_json.into();
        if serde_json::from_str::<Value>(&payload_json).is_err() {
            return Err(HostError::invalid_argument(
                "event payload must be valid JSON",
            ));
        }
        let envelope = EventEnvelope {
            topic: topic.clone(),
            source_plugin: self.plugin_id.clone(),
            payload_json,
        };
        self.event_bus.entry(topic).or_default().push_back(envelope);
        Ok(())
    }

    /// Injects an external event directly into the mock bus for test setup.
    pub fn inject_event(&mut self, envelope: EventEnvelope) {
        self.event_bus
            .entry(envelope.topic.clone())
            .or_default()
            .push_back(envelope);
    }

    /// Drains up to `limit` queued events from `topic` (requires [`CAP_EVENT_SUBSCRIBE`]).
    pub fn poll_events(
        &mut self,
        topic: &str,
        limit: usize,
    ) -> Result<Vec<EventEnvelope>, HostError> {
        self.require_capability(CAP_EVENT_SUBSCRIBE)?;
        if topic.is_empty() {
            return Err(HostError::invalid_argument("event topic must not be empty"));
        }
        let Some(queue) = self.event_bus.get_mut(topic) else {
            return Ok(Vec::new());
        };
        let count = limit.min(queue.len());
        let mut drained = Vec::with_capacity(count);
        for _ in 0..count {
            if let Some(ev) = queue.pop_front() {
                drained.push(ev);
            }
        }
        Ok(drained)
    }

    /// Inspects currently queued events on `topic` without consuming them.
    pub fn queued_events(&self, topic: &str) -> Vec<&EventEnvelope> {
        self.event_bus
            .get(topic)
            .map(|q| q.iter().collect())
            .unwrap_or_default()
    }

    /// Records a diagnostic log entry (always permitted, mirroring `ironside:ext/diagnostics`).
    pub fn log(&mut self, level: LogLevel, message: impl Into<String>) {
        self.diagnostics.push(LogRecord {
            level,
            message: message.into(),
        });
    }

    /// Returns all captured diagnostic log entries.
    pub fn logs(&self) -> &[LogRecord] {
        &self.diagnostics
    }

    /// Clears all captured diagnostic log entries.
    pub fn clear_logs(&mut self) {
        self.diagnostics.clear();
    }
}
