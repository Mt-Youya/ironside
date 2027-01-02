//! Unit tests for supply-chain security verification (TUF guard, SLSA, SPDX, revocations).

use std::collections::BTreeMap;

use ironside_plugin_spec::SupplyChainError;
use ironside_plugin_spec::manifest::{PluginInfo, PluginManifest, PluginRuntimeType};
use ironside_plugin_spec::packaging::{
    IspkgBundle, SlsaBuildDefinition, SlsaBuilder, SlsaLevel, SlsaProvenanceStatement,
    SlsaRunDetails, SlsaSubject, generate_minimal_sbom, sha256_hex,
};
use ironside_plugin_spec::supply_chain::{
    CapabilityRiskLevel, RevocationEntry, RevocationList, TrustTier, TufMetaFile, TufRole,
    TufRoleThreshold, TufRootMetadata, TufSignature, TufSigned, TufSnapshotMetadata, TufTargetFile,
    TufTargetsMetadata, TufTimestampMetadata,
};
use serde_json::json;

use super::{
    LicensePolicy, PackageVerifier, SecurityPolicy, TufMetadataBundle, TufVerificationContext,
    TufVerificationGuard, VerificationInput,
};

fn sample_manifest() -> PluginManifest {
    PluginManifest {
        plugin: PluginInfo {
            id: "dev.ironside.demo".to_string(),
            name: "Demo Plugin".to_string(),
            version: "1.0.0".to_string(),
            api_version: "^0.2.0".to_string(),
            runtime: PluginRuntimeType::Wasm,
            entry: "dist/plugin.wasm".to_string(),
            description: Some("Demo plugin".to_string()),
            authors: vec!["Ironside Team".to_string()],
            license: Some("Apache-2.0 OR MIT".to_string()),
            homepage: None,
            repository: Some("https://github.com/ironside/demo".to_string()),
            targets: vec!["macos".to_string()],
        },
        capabilities: vec!["semantic:read".to_string(), "storage:write".to_string()],
        dependencies: Vec::new(),
        contributions: Vec::new(),
        services: Vec::new(),
        storage: None,
        activation_events: Vec::new(),
        config_schema: None,
    }
}

fn sample_bundle(manifest: &PluginManifest) -> IspkgBundle {
    let mut files = BTreeMap::new();
    files.insert("dist/plugin.wasm".to_string(), b"\0asm\x01\0\0\0".to_vec());
    files.insert(
        "ironside-plugin.toml".to_string(),
        manifest.to_toml().expect("toml").into_bytes(),
    );
    IspkgBundle::from_files(&manifest.plugin.id, &manifest.plugin.version, files)
        .expect("create bundle")
}

fn sample_tuf_bundle(
    version: u64,
    expires_unix: u64,
    target_path: &str,
    artifact_bytes: &[u8],
) -> TufMetadataBundle {
    let mut roles = BTreeMap::new();
    for role in [
        TufRole::Root,
        TufRole::Timestamp,
        TufRole::Snapshot,
        TufRole::Targets,
    ] {
        roles.insert(
            role,
            TufRoleThreshold {
                keyids: vec!["key-1".to_string()],
                threshold: 1,
            },
        );
    }
    let sig = || {
        vec![TufSignature {
            keyid: "key-1".to_string(),
            sig: "deadbeef".to_string(),
        }]
    };

    let mut hashes = BTreeMap::new();
    hashes.insert("sha256".to_string(), sha256_hex(artifact_bytes));

    let mut targets_map = BTreeMap::new();
    targets_map.insert(
        target_path.to_string(),
        TufTargetFile {
            length: artifact_bytes.len() as u64,
            hashes,
        },
    );

    let mut snapshot_meta = BTreeMap::new();
    snapshot_meta.insert(
        "targets.json".to_string(),
        TufMetaFile {
            version,
            length: None,
            hashes: BTreeMap::new(),
        },
    );

    TufMetadataBundle {
        root: TufSigned {
            signed: TufRootMetadata {
                spec_version: "1.0.31".to_string(),
                version,
                expires_unix,
                consistent_snapshot: true,
                roles,
            },
            signatures: sig(),
        },
        timestamp: TufSigned {
            signed: TufTimestampMetadata {
                spec_version: "1.0.31".to_string(),
                version,
                expires_unix,
                snapshot_meta: TufMetaFile {
                    version,
                    length: None,
                    hashes: BTreeMap::new(),
                },
            },
            signatures: sig(),
        },
        snapshot: TufSigned {
            signed: TufSnapshotMetadata {
                spec_version: "1.0.31".to_string(),
                version,
                expires_unix,
                meta: snapshot_meta,
            },
            signatures: sig(),
        },
        targets: TufSigned {
            signed: TufTargetsMetadata {
                spec_version: "1.0.31".to_string(),
                version,
                expires_unix,
                targets: targets_map,
            },
            signatures: sig(),
        },
    }
}

fn sample_provenance(target_name: &str, bundle_sha: &str) -> SlsaProvenanceStatement {
    let mut digest = BTreeMap::new();
    digest.insert("sha256".to_string(), bundle_sha.to_string());
    SlsaProvenanceStatement::new(
        vec![SlsaSubject {
            name: target_name.to_string(),
            digest,
        }],
        SlsaBuildDefinition {
            build_type: "https://ironside.dev/build/wasm/v1".to_string(),
            external_parameters: json!({"ref": "refs/tags/v1.0.0"}),
            internal_parameters: None,
        },
        SlsaRunDetails {
            builder: SlsaBuilder {
                id: "https://github.com/actions/runner".to_string(),
            },
            invocation_id: Some("run-123".to_string()),
            started_on: None,
            finished_on: None,
        },
    )
}

#[test]
fn tuf_guard_enforces_monotonic_watermarks_and_rejects_rollback() {
    let payload = b"plugin-bytes";
    let mut guard = TufVerificationGuard::new();

    let v2 = sample_tuf_bundle(2, 2000, "demo-1.0.0.ispkg", payload);
    let verified = guard
        .verify_target(&v2, "demo-1.0.0.ispkg", payload, 1000)
        .expect("v2 passes");
    assert_eq!(verified.targets_version, 2);
    assert_eq!(guard.state().highest_version(TufRole::Targets), 2);

    let v1 = sample_tuf_bundle(1, 2000, "demo-1.0.0.ispkg", payload);
    let err = guard
        .verify_target(&v1, "demo-1.0.0.ispkg", payload, 1000)
        .expect_err("rollback must be rejected");
    assert!(matches!(err, SupplyChainError::RollbackDetected { .. }));
}

#[test]
fn package_verifier_strict_policy_passes_full_supply_chain() {
    let manifest = sample_manifest();
    let bundle = sample_bundle(&manifest);
    let packed = bundle.pack().expect("pack");
    let bundle_sha = sha256_hex(&packed);

    let tuf_bundle = sample_tuf_bundle(1, 5000, "dev.ironside.demo-1.0.0.ispkg", &packed);
    let provenance = sample_provenance("dev.ironside.demo-1.0.0.ispkg", &bundle_sha);
    let sbom = generate_minimal_sbom(&manifest, &bundle_sha);
    let revocations = RevocationList::default();
    let mut guard = TufVerificationGuard::new();

    let verifier = PackageVerifier::new(SecurityPolicy::strict());
    let report = verifier.verify(
        VerificationInput {
            bundle: &bundle,
            manifest: &manifest,
            declared_trust_tier: TrustTier::Verified,
            revocations: &revocations,
            slsa_provenance: Some((&provenance, SlsaLevel::L2)),
            sbom: Some(&sbom),
            tuf: Some(TufVerificationContext {
                metadata: &tuf_bundle,
                target_path: "dev.ironside.demo-1.0.0.ispkg",
                now_unix: 1000,
            }),
        },
        Some(&mut guard),
    );

    assert!(
        report.passed,
        "expected strict verification to pass: {report:?}"
    );
    assert_eq!(report.trust_tier, TrustTier::Verified);
    assert_eq!(report.achieved_slsa_level, SlsaLevel::L2);
    assert_eq!(
        report.capability_risk.highest_risk,
        CapabilityRiskLevel::Medium
    );
}

#[test]
fn package_verifier_blocks_revoked_and_disallowed_license() {
    let manifest = sample_manifest();
    let bundle = sample_bundle(&manifest);
    let revocations = RevocationList {
        version: 1,
        updated_at_unix: 100,
        entries: vec![RevocationEntry {
            plugin_id: "dev.ironside.demo".to_string(),
            affected_versions: "=1.0.0".to_string(),
            reason: "CVE-2027-0001".to_string(),
            revoked_at_unix: 100,
        }],
    };

    let policy = SecurityPolicy {
        license_policy: LicensePolicy::AllowList {
            allowed: vec!["BSD-3-Clause".to_string()],
        },
        ..SecurityPolicy::default()
    };
    let verifier = PackageVerifier::new(policy);
    let report = verifier.verify(
        VerificationInput {
            bundle: &bundle,
            manifest: &manifest,
            declared_trust_tier: TrustTier::Community,
            revocations: &revocations,
            slsa_provenance: None,
            sbom: None,
            tuf: None,
        },
        None,
    );

    assert!(!report.passed);
    assert!(
        report
            .checks
            .iter()
            .any(|c| c.name == "revocation_list" && !c.passed)
    );
    assert!(
        report
            .checks
            .iter()
            .any(|c| c.name == "license_compliance" && !c.passed)
    );
}
