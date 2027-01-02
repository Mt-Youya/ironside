//! Fluent builder for [`PluginManifest`] and [`LazyPluginManifest`].

use ironside_plugin_spec::abi::{
    ActivationEvent, LazyPluginManifest, PluginContribution, PluginDependency, PluginInfo,
    PluginManifest, PluginRuntimeType,
};
use serde_json::Value;

/// Fluent builder for constructing valid [`PluginManifest`] and [`LazyPluginManifest`] values.
#[derive(Debug, Clone)]
pub struct PluginManifestBuilder {
    info: PluginInfo,
    dependencies: Vec<PluginDependency>,
    capabilities: Vec<String>,
    contributes: Vec<PluginContribution>,
    activation_events: Vec<ActivationEvent>,
    config_schema: Option<Value>,
    secret_keys: Vec<String>,
    provides_services: Vec<String>,
}

impl PluginManifestBuilder {
    /// Creates a new manifest builder with sensible defaults:
    /// - `version`: `"0.1.0"`
    /// - `api`: `"^0.8"`
    /// - `license`: `"Apache-2.0"`
    /// - `entry`: `"plugin.wasm"`
    /// - `runtime`: [`PluginRuntimeType::Wasm`]
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            info: PluginInfo {
                id: id.into(),
                name: name.into(),
                version: "0.1.0".to_string(),
                api: "^0.8".to_string(),
                license: "Apache-2.0".to_string(),
                entry: "plugin.wasm".to_string(),
                runtime: PluginRuntimeType::Wasm,
                targets: Vec::new(),
                description: None,
                author: None,
            },
            dependencies: Vec::new(),
            capabilities: Vec::new(),
            contributes: Vec::new(),
            activation_events: Vec::new(),
            config_schema: None,
            secret_keys: Vec::new(),
            provides_services: Vec::new(),
        }
    }

    /// Sets the plugin SemVer 2.0.0 version string.
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.info.version = version.into();
        self
    }

    /// Sets the compatible host plugin API SemVer range.
    pub fn api(mut self, api: impl Into<String>) -> Self {
        self.info.api = api.into();
        self
    }

    /// Sets the SPDX license identifier or expression.
    pub fn license(mut self, license: impl Into<String>) -> Self {
        self.info.license = license.into();
        self
    }

    /// Sets the plugin entry path, command, URL, or symbol name.
    pub fn entry(mut self, entry: impl Into<String>) -> Self {
        self.info.entry = entry.into();
        self
    }

    /// Sets the plugin execution / transport runtime.
    pub fn runtime(mut self, runtime: PluginRuntimeType) -> Self {
        self.info.runtime = runtime;
        self
    }

    /// Appends a supported target platform identifier (e.g. `"macos"`, `"ios"`, `"wasm32"`).
    pub fn target(mut self, target: impl Into<String>) -> Self {
        self.info.targets.push(target.into());
        self
    }

    /// Sets an optional human-readable plugin description.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.info.description = Some(description.into());
        self
    }

    /// Sets an optional plugin author string.
    pub fn author(mut self, author: impl Into<String>) -> Self {
        self.info.author = Some(author.into());
        self
    }

    /// Declares a required capability (e.g. `"kv.read"`, `"event.*"`).
    pub fn capability(mut self, capability: impl Into<String>) -> Self {
        self.capabilities.push(capability.into());
        self
    }

    /// Declares a dependency on another plugin with a SemVer requirement.
    pub fn dependency(mut self, name: impl Into<String>, version: impl Into<String>) -> Self {
        self.dependencies.push(PluginDependency {
            name: name.into(),
            version: version.into(),
        });
        self
    }

    /// Declares a static contribution targeting an extension point.
    pub fn contribute(mut self, extension_point: impl Into<String>, data: Value) -> Self {
        self.contributes.push(PluginContribution {
            extension_point: extension_point.into(),
            data,
        });
        self
    }

    /// Appends a declarative lazy activation event.
    pub fn activation_event(mut self, event: ActivationEvent) -> Self {
        self.activation_events.push(event);
        self
    }

    /// Sets the optional JSON Schema Draft 2020-12 configuration schema.
    pub fn config_schema(mut self, schema: Value) -> Self {
        self.config_schema = Some(schema);
        self
    }

    /// Declares a secret configuration key stored in the host secret store.
    pub fn secret_key(mut self, key: impl Into<String>) -> Self {
        self.secret_keys.push(key.into());
        self
    }

    /// Declares an exported OSGi-style service interface (`name@version`).
    pub fn provides_service(mut self, service: impl Into<String>) -> Self {
        self.provides_services.push(service.into());
        self
    }

    /// Builds a core [`PluginManifest`] (dropping lazy-envelope-only metadata).
    pub fn build_manifest(self) -> PluginManifest {
        PluginManifest {
            plugin: self.info,
            dependencies: self.dependencies,
            capabilities: self.capabilities,
            contributes: self.contributes,
        }
    }

    /// Builds a full [`LazyPluginManifest`] envelope including activation events,
    /// config schema, secret keys, and provided services.
    pub fn build_lazy_manifest(self) -> LazyPluginManifest {
        let mut lazy = LazyPluginManifest::new(PluginManifest {
            plugin: self.info,
            dependencies: self.dependencies,
            capabilities: self.capabilities,
            contributes: self.contributes,
        })
        .with_activation_events(self.activation_events)
        .with_secret_keys(self.secret_keys)
        .with_provides_services(self.provides_services);

        if let Some(schema) = self.config_schema {
            lazy = lazy.with_config_schema(schema);
        }
        lazy
    }
}
