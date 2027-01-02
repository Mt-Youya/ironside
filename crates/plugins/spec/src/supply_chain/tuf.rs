//! TUF (The Update Framework) metadata models and anti-rollback/expiration/threshold verification.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::SupplyChainError;

/// Standard TUF top-level roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TufRole {
    Root,
    Targets,
    Snapshot,
    Timestamp,
}

impl fmt::Display for TufRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Root => write!(f, "root"),
            Self::Targets => write!(f, "targets"),
            Self::Snapshot => write!(f, "snapshot"),
            Self::Timestamp => write!(f, "timestamp"),
        }
    }
}

/// Detached signature over canonicalized TUF metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufSignature {
    pub keyid: String,
    pub sig: String,
}

/// Envelope pairing a TUF metadata body with its threshold signatures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufSigned<T> {
    pub signed: T,
    pub signatures: Vec<TufSignature>,
}

/// Role key authorization and signature threshold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufRoleThreshold {
    pub keyids: Vec<String>,
    pub threshold: u32,
}

/// TUF Root metadata pinning trusted role keys and thresholds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufRootMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_unix: u64,
    pub consistent_snapshot: bool,
    pub roles: BTreeMap<TufRole, TufRoleThreshold>,
}

/// Target artifact integrity entry listed in TUF Targets metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufTargetFile {
    pub length: u64,
    /// Map of hash algorithm (e.g. `"sha256"`) to lowercase hex digest.
    pub hashes: BTreeMap<String, String>,
}

/// TUF Targets metadata mapping plugin artifact paths to verified digests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufTargetsMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_unix: u64,
    pub targets: BTreeMap<String, TufTargetFile>,
}

/// Metadata version/length reference embedded in Snapshot and Timestamp files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufMetaFile {
    pub version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hashes: BTreeMap<String, String>,
}

/// TUF Snapshot metadata pinning consistent versions of Targets metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufSnapshotMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_unix: u64,
    pub meta: BTreeMap<String, TufMetaFile>,
}

/// TUF Timestamp metadata providing short-lived freshness guarantees for Snapshot metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufTimestampMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_unix: u64,
    pub snapshot_meta: TufMetaFile,
}

/// Verifies that metadata has not expired at `now_unix`.
pub fn verify_not_expired(
    expires_unix: u64,
    now_unix: u64,
    role: TufRole,
) -> Result<(), SupplyChainError> {
    if now_unix >= expires_unix {
        return Err(SupplyChainError::MetadataExpired {
            role: role.to_string(),
            expires_unix,
            now_unix,
        });
    }
    Ok(())
}

/// Verifies that metadata version is monotonically non-decreasing (anti-rollback).
pub fn verify_no_rollback(
    new_version: u64,
    previous_version: u64,
    role: TufRole,
) -> Result<(), SupplyChainError> {
    if new_version < previous_version {
        return Err(SupplyChainError::RollbackDetected {
            role: role.to_string(),
            previous_version,
            new_version,
        });
    }
    Ok(())
}

/// Verifies that `signatures` contains at least `role_threshold.threshold` distinct,
/// authorized, non-empty signatures.
///
/// Cryptographic signature verification against the concrete public key algorithm (e.g. Ed25519)
/// is performed by the caller or via an injected verifier; this function enforces structural
/// TUF threshold and keyid authorization invariants.
pub fn verify_threshold(
    signatures: &[TufSignature],
    role_threshold: &TufRoleThreshold,
    role: TufRole,
) -> Result<(), SupplyChainError> {
    if role_threshold.threshold == 0 {
        return Err(SupplyChainError::InvalidThreshold {
            role: role.to_string(),
            reason: "threshold must be >= 1".to_string(),
        });
    }
    let authorized: HashSet<&str> = role_threshold.keyids.iter().map(String::as_str).collect();
    let mut valid_keyids = HashSet::new();
    for sig in signatures {
        if authorized.contains(sig.keyid.as_str()) && !sig.sig.trim().is_empty() {
            valid_keyids.insert(sig.keyid.as_str());
        }
    }
    let valid = valid_keyids.len() as u32;
    if valid < role_threshold.threshold {
        return Err(SupplyChainError::InsufficientSignatures {
            role: role.to_string(),
            required: role_threshold.threshold,
            valid,
        });
    }
    Ok(())
}

/// Verifies that a Snapshot metadata file matches the given Targets metadata version.
pub fn verify_snapshot_consistency(
    snapshot: &TufSnapshotMetadata,
    targets: &TufTargetsMetadata,
) -> Result<(), SupplyChainError> {
    let Some(meta) = snapshot.meta.get("targets.json") else {
        return Err(SupplyChainError::MetadataMismatch {
            role: TufRole::Snapshot.to_string(),
            reason: "snapshot.meta is missing 'targets.json' entry".to_string(),
        });
    };
    if meta.version != targets.version {
        return Err(SupplyChainError::MetadataMismatch {
            role: TufRole::Targets.to_string(),
            reason: format!(
                "snapshot expects targets.json version {}, got {}",
                meta.version, targets.version
            ),
        });
    }
    Ok(())
}

/// Verifies that a Timestamp metadata file matches the given Snapshot metadata version.
pub fn verify_timestamp_consistency(
    timestamp: &TufTimestampMetadata,
    snapshot: &TufSnapshotMetadata,
) -> Result<(), SupplyChainError> {
    if timestamp.snapshot_meta.version != snapshot.version {
        return Err(SupplyChainError::MetadataMismatch {
            role: TufRole::Snapshot.to_string(),
            reason: format!(
                "timestamp expects snapshot.json version {}, got {}",
                timestamp.snapshot_meta.version, snapshot.version
            ),
        });
    }
    Ok(())
}
