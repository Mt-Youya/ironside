use serde_json::json;

use crate::WIT_CONTRACT_SOURCE;
use crate::compatibility::ApiCompatibilityStatus;
use crate::error::ManifestValidationError;

use super::{
    ActivationEvent, HostManifestContext, PluginContribution, PluginDependency, PluginInfo,
    PluginManifest, PluginRuntimeType, ServiceDeclaration, StorageSpec, is_valid_identifier,
    validate_manifest,
};

fn sample_manifest() -> PluginManifest {
    PluginManifest {
        plugin: PluginInfo {
            id: "dev.ironside.git-lens".to_string(),
            name: "Git Lens".to_string(),
            version: "1.2.3".to_string(),
            api_version: "^0.2.0".to_string(),
            runtime: PluginRuntimeType::Wasm,
            entry: "dist/plugin.wasm".to_string(),
            description: Some("Inline git blame and history".to_string()),
            authors: vec!["Ironside Team".to_string()],
            license: Some("Apache-2.0 OR MIT".to_string()),
            homepage: Some("https://ironside.dev".to_string()),
            repository: Some("https://github.com/yundu-ai/ironside".to_string()),
            targets: vec!["macos".to_string(), "linux".to_string(), "wasm".to_string()],
        },
        capabilities: vec!["semantic:read".to_string(), "storage:write".to_string()],
        dependencies: vec![PluginDependency {
            id: "dev.ironside.icons".to_string(),
            version_req: "^1.0".to_string(),
            optional: true,
        }],
        contributions: vec![PluginContribution {
            extension_point: "workbench.sidebar".to_string(),
            id: "git-history".to_string(),
            title: "Git History".to_string(),
            config: json!({ "order": 10 }),
        }],
        services: vec![ServiceDeclaration {
            name: "git.blame".to_string(),
            version: "1.0.0".to_string(),
            schema: Some(json!({ "type": "object" })),
        }],
        storage: Some(StorageSpec {
            quota_bytes: 1024 * 1024,
            persistent: true,
        }),
        activation_events: vec![
            ActivationEvent::OnExtensionPoint("workbench.sidebar".to_string()),
            ActivationEvent::OnService("git.blame".to_string()),
            ActivationEvent::OnFilePattern("**/.git/HEAD".to_string()),
        ],
        config_schema: Some(json!({ "type": "object", "properties": {} })),
    }
}

#[test]
fn wit_contract_is_embedded() {
    assert!(WIT_CONTRACT_SOURCE.contains("package ironside:plugin@0.2.0;"));
    assert!(WIT_CONTRACT_SOURCE.contains("world ironside-plugin"));
}

#[test]
fn toml_roundtrip_and_validation_succeeds() {
    let manifest = sample_manifest();
    let toml_text = manifest.to_toml().expect("serialize manifest");
    let parsed = PluginManifest::from_toml(&toml_text).expect("parse manifest");
    assert_eq!(parsed, manifest);

    let validated =
        validate_manifest(&parsed, &HostManifestContext::default()).expect("validate manifest");
    assert_eq!(validated.plugin_id, "dev.ironside.git-lens");
    assert_eq!(
        validated.api_compatibility,
        ApiCompatibilityStatus::Compatible {
            negotiated_version: "0.2.0".to_string()
        }
    );
}

#[test]
fn rejects_invalid_spdx_expression() {
    let mut manifest = sample_manifest();
    manifest.plugin.license = Some("NOT-A-VALID-LICENSE-999".to_string());
    let err = validate_manifest(&manifest, &HostManifestContext::default())
        .expect_err("invalid license should fail");
    assert!(matches!(
        err,
        ManifestValidationError::InvalidLicense { .. }
    ));
}

#[test]
fn rejects_incompatible_api_version() {
    let mut manifest = sample_manifest();
    manifest.plugin.api_version = "^2.0.0".to_string();
    let err = validate_manifest(&manifest, &HostManifestContext::default())
        .expect_err("incompatible api_version should fail");
    assert!(matches!(
        err,
        ManifestValidationError::IncompatibleApiVersion { .. }
    ));
}

#[test]
fn rejects_self_dependency_and_duplicate_dependency() {
    let mut manifest = sample_manifest();
    manifest.dependencies.push(PluginDependency {
        id: manifest.plugin.id.clone(),
        version_req: "^1.0".to_string(),
        optional: false,
    });
    assert!(matches!(
        validate_manifest(&manifest, &HostManifestContext::default()),
        Err(ManifestValidationError::InvalidDependency { .. })
    ));

    let mut dup = sample_manifest();
    dup.dependencies.push(dup.dependencies[0].clone());
    assert!(matches!(
        validate_manifest(&dup, &HostManifestContext::default()),
        Err(ManifestValidationError::DuplicateDependency { .. })
    ));
}

#[test]
fn rejects_invalid_capability_and_target_mismatch() {
    let mut manifest = sample_manifest();
    manifest.capabilities.push("INVALID_CAP".to_string());
    assert!(matches!(
        validate_manifest(&manifest, &HostManifestContext::default()),
        Err(ManifestValidationError::InvalidCapability { .. })
    ));

    let clean = sample_manifest();
    let ctx = HostManifestContext {
        host_target: Some("windows".to_string()),
        ..HostManifestContext::default()
    };
    assert!(matches!(
        validate_manifest(&clean, &ctx),
        Err(ManifestValidationError::InvalidTargetPlatform { .. })
    ));
}

#[test]
fn activation_event_parse_and_display() {
    let cases = [
        ("on_startup", ActivationEvent::OnStartup),
        (
            "on_extension_point:sidebar.git",
            ActivationEvent::OnExtensionPoint("sidebar.git".to_string()),
        ),
        (
            "on_action:editor.format",
            ActivationEvent::OnAction("editor.format".to_string()),
        ),
        (
            "on_command:git.commit",
            ActivationEvent::OnCommand("git.commit".to_string()),
        ),
        (
            "on_service:search.v1",
            ActivationEvent::OnService("search.v1".to_string()),
        ),
        (
            "on_file_pattern:**/*.rs",
            ActivationEvent::OnFilePattern("**/*.rs".to_string()),
        ),
    ];
    for (spec, expected) in cases {
        assert_eq!(ActivationEvent::parse_spec(spec), Some(expected.clone()));
        assert_eq!(expected.to_string(), spec);
    }
    assert!(ActivationEvent::parse_spec("on_command:").is_none());
    assert!(is_valid_identifier("dev.ironside.core-v1_0"));
    assert!(!is_valid_identifier("..bad"));
}

#[cfg(feature = "schema")]
#[test]
fn exports_plugin_manifest_json_schema() {
    let schema_json = PluginManifest::json_schema_pretty().expect("generate json schema");
    assert!(schema_json.contains("PluginManifest"));
    assert!(schema_json.contains("PluginRuntimeType"));
    assert!(schema_json.contains("ActivationEvent"));
}
