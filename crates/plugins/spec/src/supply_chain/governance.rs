//! Plugin trust tiers, high-risk capability assessment, and version revocation lists.

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::error::SupplyChainError;

/// Publisher trust classification assigned by registry governance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TrustTier {
    /// Unverified third-party community publisher.
    Community,
    /// Organization or author with verified cryptographic identity.
    Verified,
    /// First-party Ironside maintained plugin.
    Official,
}

/// Risk level assigned to a requested host capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CapabilityRiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

/// Outcome of evaluating a capability request under a publisher [`TrustTier`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CapabilityRiskAssessment {
    pub capability: String,
    pub level: CapabilityRiskLevel,
    pub reason: String,
    pub requires_explicit_consent: bool,
}

/// Evaluates the security risk of granting `capability` to a plugin of `tier`.
#[must_use]
pub fn evaluate_capability_risk(capability: &str, tier: TrustTier) -> CapabilityRiskAssessment {
    let normalized = capability.trim();
    let (level, reason) = if normalized.starts_with("process:")
        || normalized.starts_with("native:")
        || normalized.starts_with("shell:")
        || normalized == "*:*"
    {
        (
            CapabilityRiskLevel::Critical,
            "grants arbitrary native, process, or shell execution outside the Wasm sandbox",
        )
    } else if normalized.starts_with("fs:write")
        || normalized.starts_with("fs:*")
        || normalized.starts_with("net:")
        || normalized.starts_with("secrets:")
        || normalized.starts_with("clipboard:read")
    {
        (
            CapabilityRiskLevel::High,
            "allows host filesystem mutation, outbound network access, or sensitive secret/clipboard reads",
        )
    } else if normalized.starts_with("fs:read")
        || normalized.starts_with("action:")
        || normalized.starts_with("service:")
        || normalized.starts_with("storage:write")
    {
        (
            CapabilityRiskLevel::Medium,
            "mutates scoped storage or dispatches host actions/services",
        )
    } else {
        (
            CapabilityRiskLevel::Low,
            "read-only or narrowly scoped sandbox capability",
        )
    };

    let requires_explicit_consent = match tier {
        TrustTier::Official => level >= CapabilityRiskLevel::Critical,
        TrustTier::Verified => level >= CapabilityRiskLevel::High,
        TrustTier::Community => level >= CapabilityRiskLevel::Medium,
    };

    CapabilityRiskAssessment {
        capability: normalized.to_string(),
        level,
        reason: reason.to_string(),
        requires_explicit_consent,
    }
}

/// Single revocation rule targeting a plugin ID and SemVer range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RevocationEntry {
    pub plugin_id: String,
    /// SemVer requirement describing all revoked versions (e.g. `"<1.2.4"` or `"=0.9.0"`).
    pub affected_versions: String,
    pub reason: String,
    pub revoked_at_unix: u64,
}

/// Signed/versioned list of revoked plugin releases.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RevocationList {
    pub version: u64,
    pub updated_at_unix: u64,
    pub entries: Vec<RevocationEntry>,
}

impl RevocationList {
    /// Checks whether `(plugin_id, plugin_version)` matches any entry in this revocation list.
    pub fn is_revoked(
        &self,
        plugin_id: &str,
        plugin_version: &str,
    ) -> Result<Option<&RevocationEntry>, SupplyChainError> {
        let parsed_version = Version::parse(plugin_version.trim()).map_err(|err| {
            SupplyChainError::InvalidVersion {
                value: plugin_version.to_string(),
                reason: err.to_string(),
            }
        })?;

        for entry in &self.entries {
            if entry.plugin_id != plugin_id {
                continue;
            }
            let req = VersionReq::parse(entry.affected_versions.trim()).map_err(|err| {
                SupplyChainError::InvalidVersionReq {
                    value: entry.affected_versions.clone(),
                    reason: err.to_string(),
                }
            })?;
            if req.matches(&parsed_version) {
                return Ok(Some(entry));
            }
        }
        Ok(None)
    }
}
