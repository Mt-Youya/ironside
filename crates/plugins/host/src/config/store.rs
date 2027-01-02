//! Per-plugin isolated four-layer configuration store with versioning and change events.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::validator::{ConfigValidationError, validate_config_against_schema};

/// Configuration precedence layer ordered from lowest to highest priority.
///
/// Merge order: `Defaults < User < Workspace < Managed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfigLayer {
    /// Plugin-supplied defaults.
    Defaults = 0,
    /// Per-user settings overrides.
    User = 1,
    /// Project/workspace-scoped settings overrides.
    Workspace = 2,
    /// Enterprise or host-managed policy overrides taking highest precedence.
    Managed = 3,
}

impl ConfigLayer {
    /// Stable kebab-case label for diagnostics and snapshots.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Defaults => "defaults",
            Self::User => "user",
            Self::Workspace => "workspace",
            Self::Managed => "managed",
        }
    }
}

impl fmt::Display for ConfigLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Event emitted whenever a plugin's effective configuration changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigChangeEvent {
    /// Affected plugin identifier.
    pub plugin_id: String,
    /// Layer that triggered the change, or `None` when cleared via [`PluginConfigStore::clear_plugin`].
    pub layer: Option<ConfigLayer>,
    /// Monotonic per-plugin configuration version after this change.
    pub version: u64,
    /// Newly computed effective merged configuration.
    pub effective_config: Value,
}

/// Errors returned by [`PluginConfigStore`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// Plugin identifier was empty or whitespace.
    EmptyPluginId,
    /// Effective configuration violated the plugin's registered JSON Schema.
    ValidationFailed {
        plugin_id: String,
        errors: Vec<ConfigValidationError>,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPluginId => write!(f, "plugin id must not be empty"),
            Self::ValidationFailed { plugin_id, errors } => {
                let details: Vec<String> = errors.iter().map(ToString::to_string).collect();
                write!(
                    f,
                    "configuration validation failed for plugin '{plugin_id}': {}",
                    details.join("; ")
                )
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Deeply merges `overlay` onto `base`.
///
/// JSON objects are merged recursively key-by-key; arrays and scalar values in `overlay`
/// replace the corresponding value in `base`.
#[must_use]
pub fn deep_merge(base: &Value, overlay: &Value) -> Value {
    match (base, overlay) {
        (Value::Object(base_map), Value::Object(overlay_map)) => {
            let mut merged = base_map.clone();
            for (key, overlay_val) in overlay_map {
                match merged.get(key) {
                    Some(existing) => {
                        let combined = deep_merge(existing, overlay_val);
                        merged.insert(key.clone(), combined);
                    }
                    None => {
                        merged.insert(key.clone(), overlay_val.clone());
                    }
                }
            }
            Value::Object(merged)
        }
        (_, other) => other.clone(),
    }
}

#[derive(Debug, Clone, Default)]
struct PluginConfigEntry {
    schema: Option<Value>,
    layers: BTreeMap<ConfigLayer, Value>,
    version: u64,
}

impl PluginConfigEntry {
    fn effective_with_override(&self, target: ConfigLayer, replacement: Option<&Value>) -> Value {
        let mut effective = Value::Object(Map::new());
        for layer in [
            ConfigLayer::Defaults,
            ConfigLayer::User,
            ConfigLayer::Workspace,
            ConfigLayer::Managed,
        ] {
            let value = if layer == target {
                replacement
            } else {
                self.layers.get(&layer)
            };
            if let Some(val) = value {
                effective = deep_merge(&effective, val);
            }
        }
        effective
    }

    fn effective(&self) -> Value {
        let mut effective = Value::Object(Map::new());
        for value in self.layers.values() {
            effective = deep_merge(&effective, value);
        }
        effective
    }
}

/// Isolated per-plugin four-layer configuration store with schema validation and change events.
#[derive(Debug, Clone, Default)]
pub struct PluginConfigStore {
    plugins: BTreeMap<String, PluginConfigEntry>,
    pending_events: VecDeque<ConfigChangeEvent>,
}

impl PluginConfigStore {
    /// Creates an empty configuration store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or updates the JSON Schema used to validate `plugin_id`'s effective config.
    ///
    /// If layers have already been configured for `plugin_id`, the current effective config
    /// is validated immediately before accepting the schema.
    pub fn register_schema(
        &mut self,
        plugin_id: impl Into<String>,
        schema: Value,
    ) -> Result<(), ConfigError> {
        let plugin_id = plugin_id.into();
        if plugin_id.trim().is_empty() {
            return Err(ConfigError::EmptyPluginId);
        }

        if let Some(entry) = self.plugins.get(&plugin_id)
            && !entry.layers.is_empty()
        {
            let current = entry.effective();
            if let Err(errors) = validate_config_against_schema(&current, &schema) {
                return Err(ConfigError::ValidationFailed { plugin_id, errors });
            }
        }

        self.plugins.entry(plugin_id).or_default().schema = Some(schema);
        Ok(())
    }

    /// Sets `layer` for `plugin_id`, validates the resulting effective config, increments
    /// the plugin's config version, and queues a [`ConfigChangeEvent`].
    pub fn set_layer(
        &mut self,
        plugin_id: impl Into<String>,
        layer: ConfigLayer,
        value: Value,
    ) -> Result<u64, ConfigError> {
        let plugin_id = plugin_id.into();
        if plugin_id.trim().is_empty() {
            return Err(ConfigError::EmptyPluginId);
        }

        let candidate_effective = match self.plugins.get(&plugin_id) {
            Some(entry) => {
                let effective = entry.effective_with_override(layer, Some(&value));
                if let Some(schema) = &entry.schema
                    && let Err(errors) = validate_config_against_schema(&effective, schema)
                {
                    return Err(ConfigError::ValidationFailed { plugin_id, errors });
                }
                effective
            }
            None => deep_merge(&Value::Object(Map::new()), &value),
        };

        let entry = self.plugins.entry(plugin_id.clone()).or_default();
        entry.layers.insert(layer, value);
        entry.version += 1;
        let version = entry.version;

        self.pending_events.push_back(ConfigChangeEvent {
            plugin_id,
            layer: Some(layer),
            version,
            effective_config: candidate_effective,
        });
        Ok(version)
    }

    /// Removes a specific `layer` for `plugin_id`, re-validating the resulting effective config.
    pub fn remove_layer(
        &mut self,
        plugin_id: &str,
        layer: ConfigLayer,
    ) -> Result<Option<u64>, ConfigError> {
        let Some(entry) = self.plugins.get(plugin_id) else {
            return Ok(None);
        };
        if !entry.layers.contains_key(&layer) {
            return Ok(None);
        }

        let candidate_effective = entry.effective_with_override(layer, None);
        if let Some(schema) = &entry.schema
            && entry.layers.len() != 1
            && let Err(errors) = validate_config_against_schema(&candidate_effective, schema)
        {
            return Err(ConfigError::ValidationFailed {
                plugin_id: plugin_id.to_string(),
                errors,
            });
        }

        let entry = self.plugins.get_mut(plugin_id).expect("checked above");
        entry.layers.remove(&layer);
        entry.version += 1;
        let version = entry.version;

        self.pending_events.push_back(ConfigChangeEvent {
            plugin_id: plugin_id.to_string(),
            layer: Some(layer),
            version,
            effective_config: candidate_effective,
        });
        Ok(Some(version))
    }

    /// Returns the raw value stored at `layer` for `plugin_id`, if present.
    #[must_use]
    pub fn get_layer(&self, plugin_id: &str, layer: ConfigLayer) -> Option<&Value> {
        self.plugins
            .get(plugin_id)
            .and_then(|entry| entry.layers.get(&layer))
    }

    /// Computes the effective deep-merged configuration for `plugin_id`.
    #[must_use]
    pub fn effective_config(&self, plugin_id: &str) -> Value {
        self.plugins
            .get(plugin_id)
            .map_or_else(|| Value::Object(Map::new()), PluginConfigEntry::effective)
    }

    /// Returns the current monotonic configuration version for `plugin_id` (`0` if unset).
    #[must_use]
    pub fn version(&self, plugin_id: &str) -> u64 {
        self.plugins.get(plugin_id).map_or(0, |entry| entry.version)
    }

    /// Drains all queued [`ConfigChangeEvent`]s in emission order.
    pub fn drain_change_events(&mut self) -> Vec<ConfigChangeEvent> {
        self.pending_events.drain(..).collect()
    }

    /// Removes all configuration layers and schema metadata for `plugin_id`.
    ///
    /// Returns `true` if an entry existed for `plugin_id`.
    pub fn clear_plugin(&mut self, plugin_id: &str) -> bool {
        let Some(entry) = self.plugins.remove(plugin_id) else {
            return false;
        };
        let next_version = entry.version + 1;
        self.pending_events.push_back(ConfigChangeEvent {
            plugin_id: plugin_id.to_string(),
            layer: None,
            version: next_version,
            effective_config: Value::Object(Map::new()),
        });
        true
    }
}
