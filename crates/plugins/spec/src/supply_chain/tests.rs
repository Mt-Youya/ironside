use std::collections::BTreeMap;

use crate::error::SupplyChainError;
use crate::packaging::SlsaLevel;

use super::{
    CapabilityRiskLevel, RegistryIndex, RegistryPluginEntry, RegistryRelease, RegistrySource,
    RevocationEntry, RevocationList, TrustTier, TufMetaFile, TufRole, TufRoleThreshold,
    TufRootMetadata, TufSignature, TufSigned, TufSnapshotMetadata, TufTargetFile,
    TufTargetsMetadata, TufTimestampMetadata, evaluate_capability_risk, verify_no_rollback,
    verify_not_expired, verify_snapshot_consistency, verify_threshold,
    verify_timestamp_consistency,
};

#[test]
fn tuf_expiration_rollback_threshold_and_consistency_checks() {
    let mut roles = BTreeMap::new();
    roles.insert(
        TufRole::Targets,
        TufRoleThreshold {
            keyids: vec!["key-a".to_string(), "key-b".to_string()],
            threshold: 2,
        },
    );
    let root = TufRootMetadata {
        spec_version: "1.0.31".to_string(),
        version: 3,
        expires_unix: 2_000,
        consistent_snapshot: true,
        roles,
    };

    verify_not_expired(root.expires_unix, 1_500, TufRole::Root).expect("not expired");
    assert!(matches!(
        verify_not_expired(root.expires_unix, 2_000, TufRole::Root),
        Err(SupplyChainError::MetadataExpired { .. })
    ));

    verify_no_rollback(3, 2, TufRole::Root).expect("monotonic");
    assert!(matches!(
        verify_no_rollback(1, 2, TufRole::Root),
        Err(SupplyChainError::RollbackDetected { .. })
    ));

    let threshold = &root.roles[&TufRole::Targets];
    let duplicate_sigs = vec![
        TufSignature {
            keyid: "key-a".to_string(),
            sig: "deadbeef".to_string(),
        },
        TufSignature {
            keyid: "key-a".to_string(),
            sig: "deadbeef".to_string(),
        },
    ];
    assert!(matches!(
        verify_threshold(&duplicate_sigs, threshold, TufRole::Targets),
        Err(SupplyChainError::InsufficientSignatures {
            required: 2,
            valid: 1,
            ..
        })
    ));

    let valid_sigs = vec![
        TufSignature {
            keyid: "key-a".to_string(),
            sig: "sig-a".to_string(),
        },
        TufSignature {
            keyid: "key-b".to_string(),
            sig: "sig-b".to_string(),
        },
    ];
    verify_threshold(&valid_sigs, threshold, TufRole::Targets).expect("threshold met");

    let mut targets_map = BTreeMap::new();
    targets_map.insert(
        "dev.ironside.git-lens/1.2.3.ispkg".to_string(),
        TufTargetFile {
            length: 4096,
            hashes: BTreeMap::from([("sha256".to_string(), "a".repeat(64))]),
        },
    );
    let targets = TufSigned {
        signed: TufTargetsMetadata {
            spec_version: "1.0.31".to_string(),
            version: 5,
            expires_unix: 2_000,
            targets: targets_map,
        },
        signatures: valid_sigs,
    };
    let mut meta = BTreeMap::new();
    meta.insert(
        "targets.json".to_string(),
        TufMetaFile {
            version: 5,
            length: Some(512),
            hashes: BTreeMap::new(),
        },
    );
    let snapshot = TufSnapshotMetadata {
        spec_version: "1.0.31".to_string(),
        version: 7,
        expires_unix: 2_000,
        meta,
    };
    let timestamp = TufTimestampMetadata {
        spec_version: "1.0.31".to_string(),
        version: 11,
        expires_unix: 2_000,
        snapshot_meta: TufMetaFile {
            version: 7,
            length: Some(256),
            hashes: BTreeMap::new(),
        },
    };
    verify_snapshot_consistency(&snapshot, &targets.signed).expect("snapshot matches targets");
    verify_timestamp_consistency(&timestamp, &snapshot).expect("timestamp matches snapshot");

    let mut bad_ts = timestamp;
    bad_ts.snapshot_meta.version = 8;
    assert!(matches!(
        verify_timestamp_consistency(&bad_ts, &snapshot),
        Err(SupplyChainError::MetadataMismatch { .. })
    ));
}

#[test]
fn registry_index_resolves_highest_non_yanked_release() {
    let index = RegistryIndex {
        schema_version: 1,
        source: RegistrySource {
            name: "official".to_string(),
            url: "https://registry.ironside.dev".to_string(),
            priority: 100,
            trusted_root_sha256: None,
        },
        generated_at_unix: 1_700_000_000,
        plugins: vec![RegistryPluginEntry {
            id: "dev.ironside.git".to_string(),
            name: "Git".to_string(),
            description: Some("Git integration".to_string()),
            publisher: "ironside".to_string(),
            trust_tier: TrustTier::Official,
            latest_version: "1.3.0".to_string(),
            releases: vec![
                RegistryRelease {
                    version: "1.1.0".to_string(),
                    api_version: "^0.2.0".to_string(),
                    bundle_sha256: "1".repeat(64),
                    oci_reference: "oci://ghcr.io/ironside/git:1.1.0".to_string(),
                    yanked: false,
                    published_at_unix: 1_690_000_000,
                    slsa_level: Some(SlsaLevel::L2),
                },
                RegistryRelease {
                    version: "1.2.0".to_string(),
                    api_version: "^0.2.0".to_string(),
                    bundle_sha256: "2".repeat(64),
                    oci_reference: "oci://ghcr.io/ironside/git:1.2.0".to_string(),
                    yanked: false,
                    published_at_unix: 1_695_000_000,
                    slsa_level: Some(SlsaLevel::L3),
                },
                RegistryRelease {
                    version: "1.3.0".to_string(),
                    api_version: "^0.2.0".to_string(),
                    bundle_sha256: "3".repeat(64),
                    oci_reference: "oci://ghcr.io/ironside/git:1.3.0".to_string(),
                    yanked: true,
                    published_at_unix: 1_699_000_000,
                    slsa_level: Some(SlsaLevel::L3),
                },
            ],
        }],
    };

    let plugin = index.find_plugin("dev.ironside.git").expect("find plugin");
    let resolved = plugin
        .resolve_release("^1.0.0")
        .expect("resolve")
        .expect("matching release");
    assert_eq!(resolved.version, "1.2.0");
}

#[test]
fn capability_risk_and_revocation_list_evaluation() {
    let proc_official = evaluate_capability_risk("process:spawn", TrustTier::Official);
    assert_eq!(proc_official.level, CapabilityRiskLevel::Critical);
    assert!(proc_official.requires_explicit_consent);

    let net_verified = evaluate_capability_risk("net:https", TrustTier::Verified);
    assert_eq!(net_verified.level, CapabilityRiskLevel::High);
    assert!(net_verified.requires_explicit_consent);

    let storage_official = evaluate_capability_risk("storage:write", TrustTier::Official);
    assert_eq!(storage_official.level, CapabilityRiskLevel::Medium);
    assert!(!storage_official.requires_explicit_consent);

    let storage_community = evaluate_capability_risk("storage:write", TrustTier::Community);
    assert!(storage_community.requires_explicit_consent);

    let revocations = RevocationList {
        version: 1,
        updated_at_unix: 1_700_000_000,
        entries: vec![RevocationEntry {
            plugin_id: "com.example.leaky".to_string(),
            affected_versions: "<1.4.2".to_string(),
            reason: "CVE-2026-0001 credential disclosure".to_string(),
            revoked_at_unix: 1_699_999_000,
        }],
    };

    assert!(
        revocations
            .is_revoked("com.example.leaky", "1.4.1")
            .expect("check")
            .is_some()
    );
    assert!(
        revocations
            .is_revoked("com.example.leaky", "1.4.2")
            .expect("check")
            .is_none()
    );
    assert!(
        revocations
            .is_revoked("com.example.other", "1.0.0")
            .expect("check")
            .is_none()
    );
}
