//! Individual CTK conformance checks and JSON-serializable report models.

use std::collections::HashSet;

use ironside_plugin_spec::compatibility::{ApiCompatibilityMatrix, ApiCompatibilityStatus};
use ironside_plugin_spec::manifest::{
    HostManifestContext, PluginManifest, is_valid_identifier, validate_manifest,
};
use ironside_plugin_spec::supply_chain::{
    CapabilityRiskLevel, TrustTier, evaluate_capability_risk,
};
use semver::Version;
use serde::{Deserialize, Serialize};

/// Forbidden internal Ironside core crate prefixes that plugins must never couple to directly.
pub(crate) const FORBIDDEN_CORE_PREFIXES: &[&str] = &[
    "ironside-core",
    "ironside_core",
    "ironside-render",
    "ironside_render",
    "ironside-widget",
    "ironside_widget",
    "ironside-platform",
    "ironside_platform",
    "ironside-runtime",
    "ironside_runtime",
];

/// Logical domain of a conformance check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConformanceCategory {
    Manifest,
    License,
    SemVer,
    ApiCompatibility,
    ExtensionPoints,
    CapabilityAudit,
    ZeroCoreCoupling,
    LifecycleContract,
    BundleIntegrity,
}

/// Outcome severity of a single CTK check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckSeverity {
    Pass,
    Warning,
    Fail,
}

/// Structured result of one conformance check item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConformanceCheckResult {
    pub id: String,
    pub category: ConformanceCategory,
    pub severity: CheckSeverity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

impl ConformanceCheckResult {
    pub(crate) fn pass(id: &str, category: ConformanceCategory, msg: impl Into<String>) -> Self {
        Self {
            id: id.to_string(),
            category,
            severity: CheckSeverity::Pass,
            message: msg.into(),
            remediation: None,
        }
    }

    pub(crate) fn warn(
        id: &str,
        category: ConformanceCategory,
        msg: impl Into<String>,
        fix: &str,
    ) -> Self {
        Self {
            id: id.to_string(),
            category,
            severity: CheckSeverity::Warning,
            message: msg.into(),
            remediation: Some(fix.to_string()),
        }
    }

    pub(crate) fn fail(
        id: &str,
        category: ConformanceCategory,
        msg: impl Into<String>,
        fix: &str,
    ) -> Self {
        Self {
            id: id.to_string(),
            category,
            severity: CheckSeverity::Fail,
            message: msg.into(),
            remediation: Some(fix.to_string()),
        }
    }
}

/// Aggregated CTK conformance report consumed by `is plugin test` and CI pipelines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConformanceReport {
    pub plugin_id: String,
    pub plugin_version: String,
    pub passed: bool,
    pub passed_count: usize,
    pub warning_count: usize,
    pub failed_count: usize,
    pub checks: Vec<ConformanceCheckResult>,
}

impl ConformanceReport {
    /// Builds a summary report from an ordered list of check results.
    #[must_use]
    pub fn from_checks(
        plugin_id: impl Into<String>,
        plugin_version: impl Into<String>,
        checks: Vec<ConformanceCheckResult>,
    ) -> Self {
        let passed_count = checks
            .iter()
            .filter(|c| c.severity == CheckSeverity::Pass)
            .count();
        let warning_count = checks
            .iter()
            .filter(|c| c.severity == CheckSeverity::Warning)
            .count();
        let failed_count = checks
            .iter()
            .filter(|c| c.severity == CheckSeverity::Fail)
            .count();
        Self {
            plugin_id: plugin_id.into(),
            plugin_version: plugin_version.into(),
            passed: failed_count == 0,
            passed_count,
            warning_count,
            failed_count,
            checks,
        }
    }

    /// Serializes this report to pretty-printed JSON for CLI output.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Returns all failing checks.
    #[must_use]
    pub fn failed_checks(&self) -> Vec<&ConformanceCheckResult> {
        self.checks
            .iter()
            .filter(|c| c.severity == CheckSeverity::Fail)
            .collect()
    }

    /// Returns all warning checks.
    #[must_use]
    pub fn warning_checks(&self) -> Vec<&ConformanceCheckResult> {
        self.checks
            .iter()
            .filter(|c| c.severity == CheckSeverity::Warning)
            .collect()
    }
}

pub(crate) fn check_manifest_structure(
    manifest: &PluginManifest,
    ctx: &HostManifestContext,
) -> ConformanceCheckResult {
    match validate_manifest(manifest, ctx) {
        Ok(_) => ConformanceCheckResult::pass(
            "ctk.manifest.valid",
            ConformanceCategory::Manifest,
            "manifest passes structural and host policy validation",
        ),
        Err(err) => ConformanceCheckResult::fail(
            "ctk.manifest.valid",
            ConformanceCategory::Manifest,
            format!("manifest validation failed: {err}"),
            "fix the reported manifest fields in ironside-plugin.toml",
        ),
    }
}

pub(crate) fn check_spdx_license(
    manifest: &PluginManifest,
    require_license: bool,
) -> ConformanceCheckResult {
    match manifest.plugin.license.as_deref().map(str::trim) {
        Some(expr) if !expr.is_empty() => match spdx::Expression::parse(expr) {
            Ok(_) => ConformanceCheckResult::pass(
                "ctk.license.spdx",
                ConformanceCategory::License,
                format!("valid SPDX license expression '{expr}'"),
            ),
            Err(err) => ConformanceCheckResult::fail(
                "ctk.license.spdx",
                ConformanceCategory::License,
                format!("invalid SPDX expression '{expr}': {err}"),
                "use a valid SPDX 2.x identifier such as 'Apache-2.0 OR MIT'",
            ),
        },
        _ if require_license => ConformanceCheckResult::fail(
            "ctk.license.spdx",
            ConformanceCategory::License,
            "missing required plugin.license field",
            "declare an SPDX license expression under [plugin].license",
        ),
        _ => ConformanceCheckResult::warn(
            "ctk.license.spdx",
            ConformanceCategory::License,
            "plugin.license is omitted",
            "declare an explicit SPDX license expression before publishing",
        ),
    }
}

pub(crate) fn check_semver(manifest: &PluginManifest) -> ConformanceCheckResult {
    match Version::parse(manifest.plugin.version.trim()) {
        Ok(ver) => ConformanceCheckResult::pass(
            "ctk.version.semver",
            ConformanceCategory::SemVer,
            format!("valid SemVer 2.0 version '{ver}'"),
        ),
        Err(err) => ConformanceCheckResult::fail(
            "ctk.version.semver",
            ConformanceCategory::SemVer,
            format!("invalid SemVer '{}': {err}", manifest.plugin.version),
            "use strict MAJOR.MINOR.PATCH SemVer 2.0 formatting",
        ),
    }
}

pub(crate) fn check_api_compatibility(
    manifest: &PluginManifest,
    matrix: &ApiCompatibilityMatrix,
) -> ConformanceCheckResult {
    match matrix.negotiate(&manifest.plugin.api_version) {
        Ok(ApiCompatibilityStatus::Compatible { negotiated_version }) => {
            ConformanceCheckResult::pass(
                "ctk.api.compatibility",
                ConformanceCategory::ApiCompatibility,
                format!("negotiated active host API version '{negotiated_version}'"),
            )
        }
        Ok(ApiCompatibilityStatus::CompatibleWithDeprecation {
            negotiated_version,
            deprecated_since,
            sunset_version,
        }) => ConformanceCheckResult::warn(
            "ctk.api.compatibility",
            ConformanceCategory::ApiCompatibility,
            format!(
                "negotiated deprecated host API '{negotiated_version}' (since {deprecated_since}, sunset: {})",
                sunset_version.as_deref().unwrap_or("unscheduled")
            ),
            "upgrade plugin.api_version to target the current active host WIT API",
        ),
        Ok(ApiCompatibilityStatus::Incompatible { reason }) => ConformanceCheckResult::fail(
            "ctk.api.compatibility",
            ConformanceCategory::ApiCompatibility,
            reason,
            "update plugin.api_version to match a supported host API version",
        ),
        Err(err) => ConformanceCheckResult::fail(
            "ctk.api.compatibility",
            ConformanceCategory::ApiCompatibility,
            format!("invalid api_version requirement: {err}"),
            "specify a valid SemVer requirement such as '^0.2.0'",
        ),
    }
}

pub(crate) fn check_extension_points(
    manifest: &PluginManifest,
    known_points: &HashSet<String>,
) -> ConformanceCheckResult {
    let mut bad = Vec::new();
    for c in &manifest.contributions {
        if !is_valid_identifier(&c.extension_point) {
            bad.push(format!("invalid point '{}'", c.extension_point));
        } else if !known_points.is_empty() && !known_points.contains(&c.extension_point) {
            bad.push(format!("unknown point '{}'", c.extension_point));
        }
        if !is_valid_identifier(&c.id) {
            bad.push(format!("invalid contribution id '{}'", c.id));
        }
    }
    if bad.is_empty() {
        ConformanceCheckResult::pass(
            "ctk.extension_points.identifiers",
            ConformanceCategory::ExtensionPoints,
            format!(
                "all {} contribution identifiers are valid",
                manifest.contributions.len()
            ),
        )
    } else {
        ConformanceCheckResult::fail(
            "ctk.extension_points.identifiers",
            ConformanceCategory::ExtensionPoints,
            format!("extension point violations: {}", bad.join("; ")),
            "use valid dotted identifiers registered in the host extension catalog",
        )
    }
}

pub(crate) fn check_capability_audit(
    manifest: &PluginManifest,
    tier: TrustTier,
    fail_on_critical: bool,
) -> ConformanceCheckResult {
    let mut critical = Vec::new();
    let mut high = Vec::new();
    for cap in &manifest.capabilities {
        match evaluate_capability_risk(cap, tier).level {
            CapabilityRiskLevel::Critical => critical.push(cap.as_str()),
            CapabilityRiskLevel::High => high.push(cap.as_str()),
            CapabilityRiskLevel::Medium | CapabilityRiskLevel::Low => {}
        }
    }
    if !critical.is_empty() {
        let msg = format!("critical capabilities requested: [{}]", critical.join(", "));
        return if fail_on_critical {
            ConformanceCheckResult::fail(
                "ctk.capabilities.audit",
                ConformanceCategory::CapabilityAudit,
                msg,
                "remove native/process/shell capabilities or run inside the Wasm sandbox",
            )
        } else {
            ConformanceCheckResult::warn(
                "ctk.capabilities.audit",
                ConformanceCategory::CapabilityAudit,
                msg,
                "critical capabilities require explicit user consent and security review",
            )
        };
    }
    if !high.is_empty() {
        return ConformanceCheckResult::warn(
            "ctk.capabilities.audit",
            ConformanceCategory::CapabilityAudit,
            format!("high-risk capabilities requested: [{}]", high.join(", ")),
            "apply least-privilege scoping to fs/net/secrets capabilities",
        );
    }
    ConformanceCheckResult::pass(
        "ctk.capabilities.audit",
        ConformanceCategory::CapabilityAudit,
        format!(
            "audited {} capabilities with no high/critical findings",
            manifest.capabilities.len()
        ),
    )
}
