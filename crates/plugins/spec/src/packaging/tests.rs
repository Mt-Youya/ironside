use std::collections::BTreeMap;

use serde_json::json;

use crate::error::PackagingError;
use crate::manifest::{PluginDependency, PluginInfo, PluginManifest, PluginRuntimeType};

use super::{
    IspkgBundle, OCI_PLUGIN_CONFIG_MEDIA_TYPE, OCI_PLUGIN_LAYER_MEDIA_TYPE, OciArtifactManifest,
    OciDescriptor, SlsaBuildDefinition, SlsaBuilder, SlsaLevel, SlsaProvenanceStatement,
    SlsaRunDetails, SlsaSubject, SpdxDocument, generate_minimal_sbom, sha256_hex,
    validate_provenance, validate_sbom,
};

#[test]
fn sha256_matches_nist_fips_180_4_test_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        sha256_hex(
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
        ),
        "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
    );
    let million_a = vec![b'a'; 1_000_000];
    assert_eq!(
        sha256_hex(&million_a),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn ispkg_pack_unpack_is_deterministic_and_detects_tampering() {
    let mut files_a = BTreeMap::new();
    files_a.insert(
        "ironside-plugin.toml".to_string(),
        b"name = \"demo\"".to_vec(),
    );
    files_a.insert("dist/plugin.wasm".to_string(), vec![0x00, 0x61, 0x73, 0x6d]);

    let mut files_b = BTreeMap::new();
    files_b.insert("dist/plugin.wasm".to_string(), vec![0x00, 0x61, 0x73, 0x6d]);
    files_b.insert(
        "ironside-plugin.toml".to_string(),
        b"name = \"demo\"".to_vec(),
    );

    let bundle_a =
        IspkgBundle::from_files("dev.ironside.demo", "1.0.0", files_a).expect("bundle a");
    let bundle_b =
        IspkgBundle::from_files("dev.ironside.demo", "1.0.0", files_b).expect("bundle b");

    let bytes_a = bundle_a.pack().expect("pack a");
    let bytes_b = bundle_b.pack().expect("pack b");
    assert_eq!(
        bytes_a, bytes_b,
        "identical files must produce identical bytes"
    );

    let unpacked = IspkgBundle::unpack(&bytes_a).expect("unpack");
    assert_eq!(unpacked, bundle_a);

    // Flip last payload byte and verify checksum mismatch is caught.
    let mut tampered = bytes_a.clone();
    if let Some(last) = tampered.last_mut() {
        *last ^= 0xff;
    }
    assert!(matches!(
        IspkgBundle::unpack(&tampered),
        Err(PackagingError::ChecksumMismatch { .. })
    ));

    // Reject path traversal.
    let mut bad_files = BTreeMap::new();
    bad_files.insert("../escape.wasm".to_string(), vec![1, 2, 3]);
    assert!(matches!(
        IspkgBundle::from_files("dev.ironside.demo", "1.0.0", bad_files),
        Err(PackagingError::InvalidEntryPath { .. })
    ));
}

#[test]
fn oci_manifest_validates_descriptors() {
    let config_hash = sha256_hex(b"{}");
    let layer_hash = sha256_hex(b"ISPK-layer");
    let manifest = OciArtifactManifest::new(
        OciDescriptor::sha256(OCI_PLUGIN_CONFIG_MEDIA_TYPE, &config_hash, 2),
        vec![OciDescriptor::sha256(
            OCI_PLUGIN_LAYER_MEDIA_TYPE,
            &layer_hash,
            10,
        )],
    );
    manifest.validate().expect("valid oci manifest");

    let bad = OciDescriptor {
        media_type: OCI_PLUGIN_LAYER_MEDIA_TYPE.to_string(),
        digest: "sha256:not-a-valid-hex".to_string(),
        size: 10,
        annotations: BTreeMap::new(),
    };
    assert!(matches!(
        bad.validate_digest(),
        Err(PackagingError::InvalidDigest { .. })
    ));
}

#[test]
fn sbom_generation_roundtrip_and_validation() {
    let manifest = PluginManifest {
        plugin: PluginInfo {
            id: "dev.ironside.fmt".to_string(),
            name: "Formatter".to_string(),
            version: "0.4.0".to_string(),
            api_version: "^0.2.0".to_string(),
            runtime: PluginRuntimeType::Wasm,
            entry: "plugin.wasm".to_string(),
            description: None,
            authors: vec![],
            license: Some("Apache-2.0".to_string()),
            homepage: None,
            repository: Some("https://github.com/yundu-ai/ironside".to_string()),
            targets: vec![],
        },
        capabilities: vec![],
        dependencies: vec![PluginDependency {
            id: "dev.ironside.syntax".to_string(),
            version_req: "^1.0".to_string(),
            optional: false,
        }],
        contributions: vec![],
        services: vec![],
        storage: None,
        activation_events: vec![],
        config_schema: None,
    };
    let bundle_hash = sha256_hex(b"bundle-bytes");
    let sbom = generate_minimal_sbom(&manifest, &bundle_hash);
    validate_sbom(&sbom).expect("valid sbom");
    assert_eq!(sbom.packages.len(), 2);

    let json_text = sbom.to_json_pretty().expect("serialize sbom");
    let parsed = SpdxDocument::from_json(&json_text).expect("parse sbom");
    assert_eq!(parsed, sbom);
}

#[test]
fn slsa_provenance_validation() {
    assert!(SlsaLevel::L3 > SlsaLevel::L2);
    let mut digest = BTreeMap::new();
    digest.insert("sha256".to_string(), sha256_hex(b"plugin.ispkg"));

    let stmt = SlsaProvenanceStatement::new(
        vec![SlsaSubject {
            name: "plugin.ispkg".to_string(),
            digest,
        }],
        SlsaBuildDefinition {
            build_type: "https://ironside.dev/build-types/wasm-plugin/v1".to_string(),
            external_parameters: json!({ "source": "https://github.com/yundu-ai/ironside" }),
            internal_parameters: None,
        },
        SlsaRunDetails {
            builder: SlsaBuilder {
                id: "https://github.com/actions/runner/github-hosted".to_string(),
            },
            invocation_id: Some("run-42".to_string()),
            started_on: None,
            finished_on: None,
        },
    );
    validate_provenance(&stmt).expect("valid slsa provenance");

    let mut invalid = stmt;
    invalid.subject.clear();
    assert!(matches!(
        validate_provenance(&invalid),
        Err(PackagingError::InvalidProvenance { .. })
    ));
}
