//! Federated plugin registry index models.

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::error::SupplyChainError;
use crate::packaging::SlsaLevel;

use super::TrustTier;

/// Origin configuration for a federated plugin registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RegistrySource {
    /// Human-readable registry alias (e.g. `"official"`, `"corp-internal"`).
    pub name: String,
    /// Base HTTPS or OCI registry URL.
    pub url: String,
    /// Resolution priority (higher takes precedence when resolving federated collisions).
    #[serde(default)]
    pub priority: i32,
    /// Optional SHA-256 hash pinning the registry's TUF root metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_root_sha256: Option<String>,
}

/// A single immutable release entry published for a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RegistryRelease {
    /// SemVer 2.0 plugin version.
    pub version: String,
    /// Required host plugin API SemVer requirement.
    pub api_version: String,
    /// Lowercase hex SHA-256 of the `.ispkg` bundle.
    pub bundle_sha256: String,
    /// OCI reference or download URI (e.g. `"oci://ghcr.io/ironside/git-lens:1.2.3"`).
    pub oci_reference: String,
    /// Whether this release has been yanked from new installations.
    #[serde(default)]
    pub yanked: bool,
    /// Publication timestamp in Unix epoch seconds.
    pub published_at_unix: u64,
    /// Optional verified SLSA build assurance level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slsa_level: Option<SlsaLevel>,
}

/// Index record describing a plugin and all of its published releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RegistryPluginEntry {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub publisher: String,
    pub trust_tier: TrustTier,
    pub latest_version: String,
    pub releases: Vec<RegistryRelease>,
}

impl RegistryPluginEntry {
    /// Resolves the highest non-yanked release matching `version_req`.
    pub fn resolve_release(
        &self,
        version_req: &str,
    ) -> Result<Option<&RegistryRelease>, SupplyChainError> {
        let req = VersionReq::parse(version_req.trim()).map_err(|err| {
            SupplyChainError::InvalidVersionReq {
                value: version_req.to_string(),
                reason: err.to_string(),
            }
        })?;

        let mut best: Option<(Version, &RegistryRelease)> = None;
        for release in &self.releases {
            if release.yanked {
                continue;
            }
            let parsed = Version::parse(release.version.trim()).map_err(|err| {
                SupplyChainError::InvalidVersion {
                    value: release.version.clone(),
                    reason: err.to_string(),
                }
            })?;
            if req.matches(&parsed) && best.as_ref().is_none_or(|(current, _)| parsed > *current) {
                best = Some((parsed, release));
            }
        }
        Ok(best.map(|(_, r)| r))
    }
}

/// Federated registry index document listing available plugins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RegistryIndex {
    pub schema_version: u32,
    pub source: RegistrySource,
    pub generated_at_unix: u64,
    pub plugins: Vec<RegistryPluginEntry>,
}

impl RegistryIndex {
    /// Finds a plugin entry by exact `plugin_id`.
    #[must_use]
    pub fn find_plugin(&self, plugin_id: &str) -> Option<&RegistryPluginEntry> {
        self.plugins.iter().find(|entry| entry.id == plugin_id)
    }
}
