//! Plugin supply-chain security: TUF metadata, federated registry indexes, trust tiers, and revocation.

mod governance;
mod registry;
#[cfg(test)]
mod tests;
mod tuf;

pub use governance::{
    CapabilityRiskAssessment, CapabilityRiskLevel, RevocationEntry, RevocationList, TrustTier,
    evaluate_capability_risk,
};
pub use registry::{RegistryIndex, RegistryPluginEntry, RegistryRelease, RegistrySource};
pub use tuf::{
    TufMetaFile, TufRole, TufRoleThreshold, TufRootMetadata, TufSignature, TufSigned,
    TufSnapshotMetadata, TufTargetFile, TufTargetsMetadata, TufTimestampMetadata,
    verify_no_rollback, verify_not_expired, verify_snapshot_consistency, verify_threshold,
    verify_timestamp_consistency,
};
