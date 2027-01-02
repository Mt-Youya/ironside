//! TUF (The Update Framework) verification guard with monotonic anti-rollback watermark tracking.

use std::collections::BTreeMap;

use ironside_plugin_spec::SupplyChainError;
use ironside_plugin_spec::packaging::sha256_hex;
use ironside_plugin_spec::supply_chain::{
    TufRole, TufRootMetadata, TufSigned, TufSnapshotMetadata, TufTargetsMetadata,
    TufTimestampMetadata, verify_no_rollback, verify_not_expired, verify_snapshot_consistency,
    verify_threshold, verify_timestamp_consistency,
};
use serde::{Deserialize, Serialize};

/// Persisted or in-memory watermark store recording the highest verified TUF version per role.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TufStateStore {
    highest_versions: BTreeMap<TufRole, u64>,
}

impl TufStateStore {
    /// Creates an empty watermark store with all role versions initialized to `0`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the highest previously verified metadata version for `role` (`0` if unseen).
    #[must_use]
    pub fn highest_version(&self, role: TufRole) -> u64 {
        self.highest_versions.get(&role).copied().unwrap_or(0)
    }

    /// Advances the recorded watermark for `role` if `version` is strictly greater.
    pub fn record_version(&mut self, role: TufRole, version: u64) {
        let entry = self.highest_versions.entry(role).or_insert(0);
        if version > *entry {
            *entry = version;
        }
    }
}

/// Complete set of signed TUF metadata documents required for end-to-end target verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TufMetadataBundle {
    pub root: TufSigned<TufRootMetadata>,
    pub timestamp: TufSigned<TufTimestampMetadata>,
    pub snapshot: TufSigned<TufSnapshotMetadata>,
    pub targets: TufSigned<TufTargetsMetadata>,
}

/// Verified artifact integrity record produced by [`TufVerificationGuard::verify_target`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TufVerifiedTarget {
    pub target_path: String,
    pub length: u64,
    pub sha256: String,
    pub root_version: u64,
    pub timestamp_version: u64,
    pub snapshot_version: u64,
    pub targets_version: u64,
}

/// End-to-end TUF verification guard enforcing expiration, thresholds, anti-rollback,
/// snapshot consistency, and target digest integrity.
#[derive(Debug, Clone, Default)]
pub struct TufVerificationGuard {
    state: TufStateStore,
}

impl TufVerificationGuard {
    /// Creates a new guard with an empty [`TufStateStore`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a guard initialized from an existing [`TufStateStore`].
    #[must_use]
    pub fn with_state(state: TufStateStore) -> Self {
        Self { state }
    }

    /// Returns a read-only reference to the internal anti-rollback watermark store.
    #[must_use]
    pub fn state(&self) -> &TufStateStore {
        &self.state
    }

    /// Verifies `bundle` and `artifact_bytes` for `target_path` at `now_unix`.
    ///
    /// Watermarks in [`TufStateStore`] are updated only after every check succeeds.
    pub fn verify_target(
        &mut self,
        bundle: &TufMetadataBundle,
        target_path: &str,
        artifact_bytes: &[u8],
        now_unix: u64,
    ) -> Result<TufVerifiedTarget, SupplyChainError> {
        let root = &bundle.root.signed;
        let timestamp = &bundle.timestamp.signed;
        let snapshot = &bundle.snapshot.signed;
        let targets = &bundle.targets.signed;

        // 1. Expiration checks across all top-level roles.
        verify_not_expired(root.expires_unix, now_unix, TufRole::Root)?;
        verify_not_expired(timestamp.expires_unix, now_unix, TufRole::Timestamp)?;
        verify_not_expired(snapshot.expires_unix, now_unix, TufRole::Snapshot)?;
        verify_not_expired(targets.expires_unix, now_unix, TufRole::Targets)?;

        // 2. Role signature threshold checks pinned by Root metadata.
        verify_role_threshold(root, TufRole::Root, &bundle.root.signatures)?;
        verify_role_threshold(root, TufRole::Timestamp, &bundle.timestamp.signatures)?;
        verify_role_threshold(root, TufRole::Snapshot, &bundle.snapshot.signatures)?;
        verify_role_threshold(root, TufRole::Targets, &bundle.targets.signatures)?;

        // 3. Anti-rollback checks against local monotonic watermarks.
        verify_no_rollback(
            root.version,
            self.state.highest_version(TufRole::Root),
            TufRole::Root,
        )?;
        verify_no_rollback(
            timestamp.version,
            self.state.highest_version(TufRole::Timestamp),
            TufRole::Timestamp,
        )?;
        verify_no_rollback(
            snapshot.version,
            self.state.highest_version(TufRole::Snapshot),
            TufRole::Snapshot,
        )?;
        verify_no_rollback(
            targets.version,
            self.state.highest_version(TufRole::Targets),
            TufRole::Targets,
        )?;

        // 4. Cross-metadata consistency (Timestamp -> Snapshot -> Targets).
        verify_timestamp_consistency(timestamp, snapshot)?;
        verify_snapshot_consistency(snapshot, targets)?;

        // 5. Target artifact length & SHA-256 hash verification.
        let target_meta =
            targets
                .targets
                .get(target_path)
                .ok_or_else(|| SupplyChainError::MetadataMismatch {
                    role: TufRole::Targets.to_string(),
                    reason: format!("target '{target_path}' is not listed in targets.json"),
                })?;

        let actual_len = artifact_bytes.len() as u64;
        if actual_len != target_meta.length {
            return Err(SupplyChainError::MetadataMismatch {
                role: TufRole::Targets.to_string(),
                reason: format!(
                    "target '{target_path}' length mismatch: expected {}, got {actual_len}",
                    target_meta.length
                ),
            });
        }

        let expected_sha256 =
            target_meta
                .hashes
                .get("sha256")
                .ok_or_else(|| SupplyChainError::MetadataMismatch {
                    role: TufRole::Targets.to_string(),
                    reason: format!("target '{target_path}' is missing a 'sha256' hash entry"),
                })?;
        let actual_sha256 = sha256_hex(artifact_bytes);
        if actual_sha256 != expected_sha256.to_ascii_lowercase() {
            return Err(SupplyChainError::MetadataMismatch {
                role: TufRole::Targets.to_string(),
                reason: format!(
                    "target '{target_path}' sha256 mismatch: expected {expected_sha256}, got {actual_sha256}"
                ),
            });
        }

        // 6. Atomically advance watermarks only after all checks pass.
        self.state.record_version(TufRole::Root, root.version);
        self.state
            .record_version(TufRole::Timestamp, timestamp.version);
        self.state
            .record_version(TufRole::Snapshot, snapshot.version);
        self.state.record_version(TufRole::Targets, targets.version);

        Ok(TufVerifiedTarget {
            target_path: target_path.to_string(),
            length: actual_len,
            sha256: actual_sha256,
            root_version: root.version,
            timestamp_version: timestamp.version,
            snapshot_version: snapshot.version,
            targets_version: targets.version,
        })
    }
}

fn verify_role_threshold(
    root: &TufRootMetadata,
    role: TufRole,
    signatures: &[ironside_plugin_spec::supply_chain::TufSignature],
) -> Result<(), SupplyChainError> {
    let threshold = root
        .roles
        .get(&role)
        .ok_or_else(|| SupplyChainError::MetadataMismatch {
            role: TufRole::Root.to_string(),
            reason: format!("root metadata is missing threshold definition for role '{role}'"),
        })?;
    verify_threshold(signatures, threshold, role)
}
