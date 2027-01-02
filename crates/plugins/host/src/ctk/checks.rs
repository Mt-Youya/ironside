//! Architecture, lifecycle, and `.ispkg` bundle integrity checks for the CTK suite.

use ironside_plugin_spec::manifest::{
    PluginManifest, PluginRuntimeType, validate_activation_events,
};
use ironside_plugin_spec::packaging::IspkgBundle;

use super::suite::{ConformanceCategory, ConformanceCheckResult, FORBIDDEN_CORE_PREFIXES};

pub(crate) fn check_zero_core_coupling(
    manifest: &PluginManifest,
    bundle: Option<&IspkgBundle>,
) -> ConformanceCheckResult {
    let mut violations = Vec::new();
    for dep in &manifest.dependencies {
        if has_forbidden_core_ref(&dep.id) {
            violations.push(format!("dependency '{}'", dep.id));
        }
    }
    for svc in &manifest.services {
        if has_forbidden_core_ref(&svc.name) {
            violations.push(format!("service '{}'", svc.name));
        }
    }
    if has_forbidden_core_ref(&manifest.plugin.entry) {
        violations.push(format!("entry '{}'", manifest.plugin.entry));
    }
    if let Some(ispkg) = bundle {
        for path in ispkg.files.keys() {
            if has_forbidden_core_ref(path) {
                violations.push(format!("bundle entry '{path}'"));
            }
        }
    }
    if violations.is_empty() {
        ConformanceCheckResult::pass(
            "ctk.architecture.zero_core_coupling",
            ConformanceCategory::ZeroCoreCoupling,
            "no direct coupling to internal Ironside core crates detected",
        )
    } else {
        ConformanceCheckResult::fail(
            "ctk.architecture.zero_core_coupling",
            ConformanceCategory::ZeroCoreCoupling,
            format!(
                "forbidden core coupling detected: {}",
                violations.join(", ")
            ),
            "depend only on ironside-plugin-spec / WIT host interfaces",
        )
    }
}

pub(crate) fn check_lifecycle_contract(
    manifest: &PluginManifest,
    bundle: Option<&IspkgBundle>,
) -> ConformanceCheckResult {
    if let Err(err) = validate_activation_events(&manifest.activation_events) {
        return ConformanceCheckResult::fail(
            "ctk.lifecycle.contract",
            ConformanceCategory::LifecycleContract,
            format!("invalid activation events: {err}"),
            "ensure activation_events are unique and use valid identifiers",
        );
    }
    if manifest.plugin.runtime == PluginRuntimeType::Wasm
        && !manifest.plugin.entry.ends_with(".wasm")
    {
        return ConformanceCheckResult::fail(
            "ctk.lifecycle.contract",
            ConformanceCategory::LifecycleContract,
            format!(
                "wasm runtime entry '{}' must point to a .wasm module",
                manifest.plugin.entry
            ),
            "set plugin.entry to a relative '.wasm' component path",
        );
    }
    if let Some(ispkg) = bundle
        && matches!(
            manifest.plugin.runtime,
            PluginRuntimeType::Wasm | PluginRuntimeType::Static
        )
        && !ispkg.files.contains_key(&manifest.plugin.entry)
    {
        return ConformanceCheckResult::fail(
            "ctk.lifecycle.contract",
            ConformanceCategory::LifecycleContract,
            format!(
                "bundle is missing declared entry file '{}'",
                manifest.plugin.entry
            ),
            "include plugin.entry inside the packaged .ispkg archive",
        );
    }
    ConformanceCheckResult::pass(
        "ctk.lifecycle.contract",
        ConformanceCategory::LifecycleContract,
        format!(
            "lifecycle contract verified for runtime {:?} ({} activation events)",
            manifest.plugin.runtime,
            manifest.activation_events.len()
        ),
    )
}

pub(crate) fn check_bundle_integrity(
    manifest: &PluginManifest,
    bundle: &IspkgBundle,
) -> ConformanceCheckResult {
    if bundle.manifest.plugin_id != manifest.plugin.id
        || bundle.manifest.plugin_version != manifest.plugin.version
    {
        return ConformanceCheckResult::fail(
            "ctk.bundle.integrity",
            ConformanceCategory::BundleIntegrity,
            format!(
                "bundle {}@{} mismatches manifest {}@{}",
                bundle.manifest.plugin_id,
                bundle.manifest.plugin_version,
                manifest.plugin.id,
                manifest.plugin.version
            ),
            "re-pack the .ispkg bundle from the current ironside-plugin.toml",
        );
    }
    match bundle.pack().and_then(|bytes| IspkgBundle::unpack(&bytes)) {
        Ok(_) => ConformanceCheckResult::pass(
            "ctk.bundle.integrity",
            ConformanceCategory::BundleIntegrity,
            format!(
                "bundle round-trip SHA-256 verification passed ({} entries)",
                bundle.manifest.entries.len()
            ),
        ),
        Err(err) => ConformanceCheckResult::fail(
            "ctk.bundle.integrity",
            ConformanceCategory::BundleIntegrity,
            format!("bundle integrity check failed: {err}"),
            "re-generate deterministic .ispkg archive via `is plugin pack`",
        ),
    }
}

fn has_forbidden_core_ref(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    FORBIDDEN_CORE_PREFIXES
        .iter()
        .any(|prefix| lower.contains(prefix))
}
