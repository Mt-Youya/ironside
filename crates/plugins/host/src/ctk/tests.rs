//! Unit tests for the Plugin Conformance Test Kit (CTK).

use std::collections::BTreeMap;

use ironside_plugin_spec::manifest::{
    ActivationEvent, PluginContribution, PluginDependency, PluginInfo, PluginManifest,
    PluginRuntimeType,
};
use ironside_plugin_spec::packaging::IspkgBundle;
use serde_json::json;

use super::{
    CheckSeverity, ConformanceCategory, ConformanceConfig, ConformanceHarness, ConformanceReport,
};

fn compliant_manifest() -> PluginManifest {
    PluginManifest {
        plugin: PluginInfo {
            id: "dev.ironside.formatter".to_string(),
            name: "Code Formatter".to_string(),
            version: "1.2.3".to_string(),
            api_version: "^0.2.0".to_string(),
            runtime: PluginRuntimeType::Wasm,
            entry: "dist/formatter.wasm".to_string(),
            description: Some("Formats source code".to_string()),
            authors: vec!["Ironside".to_string()],
            license: Some("Apache-2.0".to_string()),
            homepage: None,
            repository: None,
            targets: vec!["macos".to_string(), "linux".to_string()],
        },
        capabilities: vec!["semantic:read".to_string()],
        dependencies: Vec::new(),
        contributions: vec![PluginContribution {
            extension_point: "workbench.commands".to_string(),
            id: "format.document".to_string(),
            title: "Format Document".to_string(),
            config: json!({}),
        }],
        services: Vec::new(),
        storage: None,
        activation_events: vec![ActivationEvent::OnCommand("format.document".to_string())],
        config_schema: None,
    }
}

#[test]
fn compliant_plugin_with_bundle_passes_all_ctk_checks_and_serializes_json() {
    let manifest = compliant_manifest();
    let mut files = BTreeMap::new();
    files.insert(
        "dist/formatter.wasm".to_string(),
        b"\0asm\x01\0\0\0".to_vec(),
    );
    let bundle = IspkgBundle::from_files(&manifest.plugin.id, &manifest.plugin.version, files)
        .expect("create bundle");

    let harness = ConformanceHarness::default();
    let report = harness.run(&manifest, Some(&bundle));

    assert!(report.passed, "expected CTK pass: {report:?}");
    assert_eq!(report.failed_count, 0);
    assert_eq!(report.checks.len(), 9);

    let json = report.to_json_pretty().expect("serialize CTK report");
    let decoded: ConformanceReport = serde_json::from_str(&json).expect("deserialize CTK report");
    assert_eq!(decoded, report);
}

#[test]
fn ctk_catches_core_coupling_critical_capability_and_missing_wasm_entry() {
    let mut manifest = compliant_manifest();
    manifest.plugin.api_version = "^9.0.0".to_string();
    manifest.plugin.entry = "dist/not_wasm.js".to_string();
    manifest.capabilities.push("shell:exec".to_string());
    manifest.dependencies.push(PluginDependency {
        id: "ironside-core".to_string(),
        version_req: "^0.1.0".to_string(),
        optional: false,
    });

    let harness = ConformanceHarness::new(ConformanceConfig::default());
    let report = harness.run(&manifest, None);

    assert!(!report.passed);
    let failed = report.failed_checks();
    assert!(
        failed
            .iter()
            .any(|c| c.category == ConformanceCategory::ApiCompatibility)
    );
    assert!(
        failed
            .iter()
            .any(|c| c.category == ConformanceCategory::CapabilityAudit)
    );
    assert!(
        failed
            .iter()
            .any(|c| c.category == ConformanceCategory::ZeroCoreCoupling)
    );
    assert!(
        failed
            .iter()
            .any(|c| c.category == ConformanceCategory::LifecycleContract)
    );
}

#[test]
fn ctk_flags_deprecated_api_and_high_risk_capability_as_warnings() {
    let mut manifest = compliant_manifest();
    manifest.plugin.api_version = "^0.1.0".to_string();
    manifest.capabilities.push("net:https".to_string());

    let harness = ConformanceHarness::default();
    let report = harness.run(&manifest, None);

    assert!(report.passed, "warnings should not fail CTK: {report:?}");
    assert!(report.warning_count >= 2);
    assert!(
        report
            .warning_checks()
            .iter()
            .any(|c| c.category == ConformanceCategory::ApiCompatibility
                && c.severity == CheckSeverity::Warning)
    );
    assert!(
        report
            .warning_checks()
            .iter()
            .any(|c| c.category == ConformanceCategory::CapabilityAudit
                && c.severity == CheckSeverity::Warning)
    );
}
