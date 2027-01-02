//! Deterministic dependency and host API compatibility solver for plugin manifests.

use std::collections::BTreeMap;
use std::fmt;

use ironside_plugin_spec::compatibility::{ApiCompatibilityMatrix, ApiCompatibilityStatus};
use ironside_plugin_spec::manifest::PluginManifest;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use super::graph::DependencyGraph;

/// Record of an optional dependency omitted from the resolution graph because it is absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedOptionalDependency {
    /// Plugin declaring the optional dependency.
    pub plugin_id: String,
    /// Missing optional dependency ID.
    pub dependency_id: String,
    /// SemVer requirement declared by `plugin_id`.
    pub version_req: String,
    /// Human-readable reason why the optional dependency was skipped.
    pub reason: String,
}

/// Resolution metadata for a single validated plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedPlugin {
    /// Plugin identifier.
    pub id: String,
    /// Resolved plugin SemVer version string.
    pub version: String,
    /// Negotiated host API version.
    pub negotiated_api_version: String,
    /// Full API compatibility status (active or deprecated).
    pub api_status: ApiCompatibilityStatus,
}

/// Deterministic activation and deactivation plan produced by [`DependencyResolver`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionPlan {
    /// Deterministic topological order in which plugins must activate (dependencies first).
    pub activation_order: Vec<String>,
    /// Deterministic reverse order in which plugins must deactivate (dependents first).
    pub deactivation_order: Vec<String>,
    /// Resolved metadata per plugin ID.
    pub resolved_plugins: BTreeMap<String, ResolvedPlugin>,
    /// Optional dependencies that were absent and therefore skipped without error.
    pub skipped_optional: Vec<SkippedOptionalDependency>,
}

/// Errors returned by [`DependencyResolver::resolve`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionError {
    /// Two manifests declared the same `plugin.id`.
    DuplicatePlugin { plugin_id: String },
    /// A manifest declared an invalid SemVer string in `plugin.version`.
    InvalidPluginVersion {
        plugin_id: String,
        version: String,
        reason: String,
    },
    /// A manifest declared an invalid SemVer requirement in `plugin.api_version`.
    InvalidApiVersionReq {
        plugin_id: String,
        api_version: String,
        reason: String,
    },
    /// No host API version satisfies `plugin.api_version`.
    IncompatibleApiVersion {
        plugin_id: String,
        required: String,
        reason: String,
    },
    /// A dependency entry declared an invalid SemVer requirement.
    InvalidDependencyReq {
        plugin_id: String,
        dependency_id: String,
        version_req: String,
        reason: String,
    },
    /// A required dependency is not present in the candidate plugin set.
    MissingDependency {
        plugin_id: String,
        dependency_id: String,
        version_req: String,
    },
    /// A dependency is present, but its version does not satisfy `version_req`.
    IncompatibleDependencyVersion {
        plugin_id: String,
        dependency_id: String,
        required: String,
        found: String,
    },
    /// A plugin declared a dependency on itself.
    SelfDependency { plugin_id: String },
    /// A cycle was detected in the plugin dependency graph.
    CircularDependency(Vec<String>),
}

impl fmt::Display for ResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicatePlugin { plugin_id } => {
                write!(f, "duplicate plugin id '{plugin_id}' in resolution input")
            }
            Self::InvalidPluginVersion {
                plugin_id,
                version,
                reason,
            } => write!(
                f,
                "plugin '{plugin_id}' has invalid SemVer version '{version}': {reason}"
            ),
            Self::InvalidApiVersionReq {
                plugin_id,
                api_version,
                reason,
            } => write!(
                f,
                "plugin '{plugin_id}' has invalid api_version requirement '{api_version}': {reason}"
            ),
            Self::IncompatibleApiVersion {
                plugin_id,
                required,
                reason,
            } => write!(
                f,
                "plugin '{plugin_id}' requires incompatible host API '{required}': {reason}"
            ),
            Self::InvalidDependencyReq {
                plugin_id,
                dependency_id,
                version_req,
                reason,
            } => write!(
                f,
                "plugin '{plugin_id}' has invalid SemVer requirement '{version_req}' for dependency '{dependency_id}': {reason}"
            ),
            Self::MissingDependency {
                plugin_id,
                dependency_id,
                version_req,
            } => write!(
                f,
                "plugin '{plugin_id}' requires missing dependency '{dependency_id}' ({version_req})"
            ),
            Self::IncompatibleDependencyVersion {
                plugin_id,
                dependency_id,
                required,
                found,
            } => write!(
                f,
                "plugin '{plugin_id}' requires '{dependency_id}' matching '{required}', but found '{found}'"
            ),
            Self::SelfDependency { plugin_id } => {
                write!(f, "plugin '{plugin_id}' cannot depend on itself")
            }
            Self::CircularDependency(cycle) => {
                write!(
                    f,
                    "circular plugin dependency detected: {}",
                    cycle.join(" -> ")
                )
            }
        }
    }
}

impl std::error::Error for ResolutionError {}

/// Stateless deterministic plugin dependency and host API solver.
#[derive(Debug, Clone, Copy, Default)]
pub struct DependencyResolver;

impl DependencyResolver {
    /// Resolves host API compatibility, validates SemVer dependencies, detects cycles,
    /// and returns deterministic activation and deactivation orders.
    pub fn resolve(
        manifests: &[PluginManifest],
        matrix: &ApiCompatibilityMatrix,
    ) -> Result<ResolutionPlan, ResolutionError> {
        let mut by_id: BTreeMap<&str, (&PluginManifest, Version)> = BTreeMap::new();
        for manifest in manifests {
            let id = manifest.plugin.id.as_str();
            if by_id.contains_key(id) {
                return Err(ResolutionError::DuplicatePlugin {
                    plugin_id: id.to_string(),
                });
            }
            let version = Version::parse(manifest.plugin.version.trim()).map_err(|err| {
                ResolutionError::InvalidPluginVersion {
                    plugin_id: id.to_string(),
                    version: manifest.plugin.version.clone(),
                    reason: err.to_string(),
                }
            })?;
            by_id.insert(id, (manifest, version));
        }

        let mut resolved_plugins = BTreeMap::new();
        for (&id, (manifest, _)) in &by_id {
            let api_status = matrix
                .negotiate(&manifest.plugin.api_version)
                .map_err(|err| ResolutionError::InvalidApiVersionReq {
                    plugin_id: id.to_string(),
                    api_version: manifest.plugin.api_version.clone(),
                    reason: err.to_string(),
                })?;

            let negotiated_api_version = match &api_status {
                ApiCompatibilityStatus::Compatible { negotiated_version }
                | ApiCompatibilityStatus::CompatibleWithDeprecation {
                    negotiated_version, ..
                } => negotiated_version.clone(),
                ApiCompatibilityStatus::Incompatible { reason } => {
                    return Err(ResolutionError::IncompatibleApiVersion {
                        plugin_id: id.to_string(),
                        required: manifest.plugin.api_version.clone(),
                        reason: reason.clone(),
                    });
                }
            };

            resolved_plugins.insert(
                id.to_string(),
                ResolvedPlugin {
                    id: id.to_string(),
                    version: manifest.plugin.version.clone(),
                    negotiated_api_version,
                    api_status,
                },
            );
        }

        let mut graph = DependencyGraph::new();
        let mut skipped_optional = Vec::new();

        for (&id, (manifest, _)) in &by_id {
            graph.add_node(id);
            for dep in &manifest.dependencies {
                if dep.id == id {
                    return Err(ResolutionError::SelfDependency {
                        plugin_id: id.to_string(),
                    });
                }
                let req = VersionReq::parse(dep.version_req.trim()).map_err(|err| {
                    ResolutionError::InvalidDependencyReq {
                        plugin_id: id.to_string(),
                        dependency_id: dep.id.clone(),
                        version_req: dep.version_req.clone(),
                        reason: err.to_string(),
                    }
                })?;

                match by_id.get(dep.id.as_str()) {
                    None => {
                        if dep.optional {
                            skipped_optional.push(SkippedOptionalDependency {
                                plugin_id: id.to_string(),
                                dependency_id: dep.id.clone(),
                                version_req: dep.version_req.clone(),
                                reason: "optional dependency not installed".to_string(),
                            });
                        } else {
                            return Err(ResolutionError::MissingDependency {
                                plugin_id: id.to_string(),
                                dependency_id: dep.id.clone(),
                                version_req: dep.version_req.clone(),
                            });
                        }
                    }
                    Some((target_manifest, target_version)) => {
                        if !req.matches(target_version) {
                            return Err(ResolutionError::IncompatibleDependencyVersion {
                                plugin_id: id.to_string(),
                                dependency_id: dep.id.clone(),
                                required: dep.version_req.clone(),
                                found: target_manifest.plugin.version.clone(),
                            });
                        }
                        graph.add_dependency(id, &dep.id);
                    }
                }
            }
        }

        let activation_order = graph
            .topological_order()
            .map_err(ResolutionError::CircularDependency)?;
        let deactivation_order = activation_order.iter().rev().cloned().collect();

        Ok(ResolutionPlan {
            activation_order,
            deactivation_order,
            resolved_plugins,
            skipped_optional,
        })
    }
}
