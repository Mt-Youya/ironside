//! `is plugin check`, `is plugin test` (CTK), and `is plugin audit` implementations.

use std::io::Write;
use std::path::Path;

use ironside_plugin_spec::compatibility::ApiCompatibilityStatus;
use ironside_plugin_spec::manifest::{HostManifestContext, validate_manifest};
use ironside_plugin_spec::packaging::SpdxDocument;
use ironside_plugin_spec::supply_chain::{
    CapabilityRiskLevel, RevocationList, TrustTier, evaluate_capability_risk,
};
use ironside_plugins::ctk::{CheckSeverity, ConformanceCategory, ConformanceHarness};
use ironside_plugins::security::{PackageVerifier, SecurityPolicy, VerificationInput};
use ironside_protocol::cli::EXIT_USAGE_OR_CONTRACT;
use serde_json::json;

use crate::cli::output::IoContext;

use super::{load_plugin_target, resolve_manifest_path, runtime_label};

pub fn run_check<O: Write, E: Write>(ctx: &mut IoContext<'_, O, E>, path: &Path) -> u8 {
    let manifest_path = match resolve_manifest_path(path) {
        Ok(p) => p,
        Err(err) => {
            return ctx.fail(
                "plugin.check",
                EXIT_USAGE_OR_CONTRACT,
                "manifest_not_found",
                err,
                Some("Pass a plugin directory containing `ironside-plugin.toml` or a direct path to the manifest."),
                None,
            );
        }
    };

    let raw = match std::fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(err) => {
            return ctx.fail(
                "plugin.check",
                EXIT_USAGE_OR_CONTRACT,
                "read_failed",
                format!("failed to read `{}`: {err}", manifest_path.display()),
                None,
                None,
            );
        }
    };

    let manifest = match ironside_plugin_spec::manifest::PluginManifest::from_toml(&raw) {
        Ok(m) => m,
        Err(err) => {
            return ctx.fail(
                "plugin.check",
                EXIT_USAGE_OR_CONTRACT,
                "manifest_parse_failed",
                err.to_string(),
                Some("Check TOML syntax and required `[plugin]` fields in `ironside-plugin.toml`."),
                Some(json!({ "manifest_path": manifest_path.display().to_string() })),
            );
        }
    };

    let validated = match validate_manifest(&manifest, &HostManifestContext::default()) {
        Ok(v) => v,
        Err(err) => {
            return ctx.fail(
                "plugin.check",
                EXIT_USAGE_OR_CONTRACT,
                "manifest_validation_failed",
                err.to_string(),
                Some("Ensure SemVer 2.0, SPDX license, host API compatibility, capabilities, and activation events are valid."),
                Some(json!({
                    "manifest_path": manifest_path.display().to_string(),
                    "plugin_id": manifest.plugin.id,
                })),
            );
        }
    };

    let api_status = match &validated.api_compatibility {
        ApiCompatibilityStatus::Compatible { negotiated_version } => {
            json!({ "status": "compatible", "negotiated_version": negotiated_version })
        }
        ApiCompatibilityStatus::CompatibleWithDeprecation {
            negotiated_version,
            deprecated_since,
            sunset_version,
        } => json!({
            "status": "deprecated",
            "negotiated_version": negotiated_version,
            "deprecated_since": deprecated_since,
            "sunset_version": sunset_version,
        }),
        ApiCompatibilityStatus::Incompatible { reason } => {
            json!({ "status": "incompatible", "reason": reason })
        }
    };

    let human = format!(
        "Valid plugin manifest `{}` ({}@{}, runtime={}, license={})\n",
        manifest_path.display(),
        validated.plugin_id,
        validated.version,
        runtime_label(manifest.plugin.runtime),
        validated.license.as_deref().unwrap_or("NONE"),
    );

    ctx.succeed(
        "plugin.check",
        json!({
            "valid": true,
            "manifest_path": manifest_path.display().to_string(),
            "plugin_id": validated.plugin_id,
            "version": validated.version.to_string(),
            "api_version_req": validated.api_version_req.to_string(),
            "api_compatibility": api_status,
            "runtime": runtime_label(manifest.plugin.runtime),
            "license": validated.license,
            "capabilities_count": manifest.capabilities.len(),
            "contributions_count": manifest.contributions.len(),
            "activation_events_count": manifest.activation_events.len(),
        }),
        &human,
    )
}

pub fn run_test<O: Write, E: Write>(ctx: &mut IoContext<'_, O, E>, path: &Path) -> u8 {
    let loaded = match load_plugin_target(path) {
        Ok(loaded) => loaded,
        Err(err) => {
            return ctx.fail(
                "plugin.test",
                EXIT_USAGE_OR_CONTRACT,
                "load_failed",
                err,
                Some("Pass a plugin directory, `ironside-plugin.toml`, or `.ispkg` bundle."),
                None,
            );
        }
    };

    let harness = ConformanceHarness::default();
    let report = harness.run(&loaded.manifest, loaded.bundle.as_ref());
    let report_json = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));

    let mut lines = Vec::with_capacity(report.checks.len() + 2);
    lines.push(format!(
        "Conformance Test Kit: {}@{} ({} passed, {} warnings, {} failed)",
        report.plugin_id,
        report.plugin_version,
        report.passed_count,
        report.warning_count,
        report.failed_count,
    ));
    for check in &report.checks {
        let tag = match check.severity {
            CheckSeverity::Pass => "PASS",
            CheckSeverity::Warning => "WARN",
            CheckSeverity::Fail => "FAIL",
        };
        lines.push(format!("  [{tag}] {}: {}", check.id, check.message));
        if let Some(fix) = &check.remediation {
            lines.push(format!("         fix: {fix}"));
        }
    }
    let human = format!("{}\n", lines.join("\n"));

    if report.passed {
        ctx.succeed("plugin.test", report_json, &human)
    } else {
        let _ = write!(ctx.stdout, "{}", if ctx.as_json { "" } else { &human });
        ctx.fail(
            "plugin.test",
            EXIT_USAGE_OR_CONTRACT,
            "conformance_failed",
            format!(
                "plugin `{}@{}` failed {} conformance check(s)",
                report.plugin_id, report.plugin_version, report.failed_count
            ),
            Some("Inspect failed checks and remediation hints above."),
            Some(report_json),
        )
    }
}

pub fn run_audit<O: Write, E: Write>(ctx: &mut IoContext<'_, O, E>, path: &Path) -> u8 {
    let loaded = match load_plugin_target(path) {
        Ok(loaded) => loaded,
        Err(err) => {
            return ctx.fail(
                "plugin.audit",
                EXIT_USAGE_OR_CONTRACT,
                "load_failed",
                err,
                Some("Pass a plugin directory, `ironside-plugin.toml`, or `.ispkg` bundle."),
                None,
            );
        }
    };

    if let Some(bundle) = &loaded.bundle {
        let sbom = bundle
            .files
            .get("sbom.spdx.json")
            .and_then(|bytes| String::from_utf8(bytes.clone()).ok())
            .and_then(|text| SpdxDocument::from_json(&text).ok());

        let policy = SecurityPolicy {
            require_sbom: true,
            require_license: true,
            block_critical_capabilities: true,
            ..SecurityPolicy::default()
        };
        let verifier = PackageVerifier::new(policy);
        let revocations = RevocationList::default();
        let report = verifier.verify(
            VerificationInput {
                bundle,
                manifest: &loaded.manifest,
                declared_trust_tier: TrustTier::Community,
                revocations: &revocations,
                slsa_provenance: None,
                sbom: sbom.as_ref(),
                tuf: None,
            },
            None,
        );

        let mut lines = Vec::with_capacity(report.checks.len() + 2);
        lines.push(format!(
            "Plugin Supply-Chain Audit (.ispkg): {}@{} (highest_risk={:?}, passed={})",
            report.plugin_id,
            report.plugin_version,
            report.capability_risk.highest_risk,
            report.passed
        ));
        for check in &report.checks {
            let tag = if check.passed { "PASS" } else { "FAIL" };
            lines.push(format!("  [{tag}] {}: {}", check.name, check.detail));
        }
        let human = format!("{}\n", lines.join("\n"));
        let data = json!({
            "source": loaded.source_path.display().to_string(),
            "kind": "ispkg",
            "report": report,
        });

        return if report.passed {
            ctx.succeed("plugin.audit", data, &human)
        } else {
            let _ = write!(ctx.stdout, "{}", if ctx.as_json { "" } else { &human });
            ctx.fail(
                "plugin.audit",
                EXIT_USAGE_OR_CONTRACT,
                "audit_failed",
                format!(
                    "supply-chain audit failed for `.ispkg` `{}@{}`",
                    report.plugin_id, report.plugin_version
                ),
                Some("Resolve failed integrity, SBOM, license, or critical capability checks."),
                Some(data),
            )
        };
    }

    let assessments: Vec<_> = loaded
        .manifest
        .capabilities
        .iter()
        .map(|cap| evaluate_capability_risk(cap, TrustTier::Community))
        .collect();
    let highest_risk = assessments
        .iter()
        .map(|a| a.level)
        .max()
        .unwrap_or(CapabilityRiskLevel::Low);
    let requires_explicit_consent = assessments.iter().any(|a| a.requires_explicit_consent);

    let ctk_report = ConformanceHarness::default().run(&loaded.manifest, None);
    let license_check = ctk_report
        .checks
        .iter()
        .find(|c| c.category == ConformanceCategory::License);
    let license_ok = license_check.is_some_and(|c| c.severity == CheckSeverity::Pass);
    let license_detail = license_check
        .map(|c| c.message.clone())
        .unwrap_or_else(|| "license check unavailable".to_string());

    let passed = license_ok && highest_risk < CapabilityRiskLevel::Critical;
    let data = json!({
        "source": loaded.source_path.display().to_string(),
        "kind": "manifest",
        "plugin_id": loaded.manifest.plugin.id,
        "plugin_version": loaded.manifest.plugin.version,
        "passed": passed,
        "license": {
            "declared": loaded.manifest.plugin.license,
            "compliant": license_ok,
            "detail": license_detail,
        },
        "capability_risk": {
            "highest_risk": highest_risk,
            "requires_explicit_consent": requires_explicit_consent,
            "assessments": assessments,
        },
    });

    let mut lines = vec![format!(
        "Plugin Security Audit: {}@{} (highest_risk={:?}, license_ok={})",
        loaded.manifest.plugin.id, loaded.manifest.plugin.version, highest_risk, license_ok
    )];
    lines.push(format!(
        "  [{}] license: {}",
        if license_ok { "PASS" } else { "FAIL" },
        license_detail
    ));
    for item in &assessments {
        lines.push(format!(
            "  [{:?}] {} (consent={}): {}",
            item.level, item.capability, item.requires_explicit_consent, item.reason
        ));
    }
    let human = format!("{}\n", lines.join("\n"));

    if passed {
        ctx.succeed("plugin.audit", data, &human)
    } else {
        let _ = write!(ctx.stdout, "{}", if ctx.as_json { "" } else { &human });
        ctx.fail(
            "plugin.audit",
            EXIT_USAGE_OR_CONTRACT,
            "audit_failed",
            format!(
                "security audit failed for `{}@{}` (highest_risk={:?}, license_ok={})",
                loaded.manifest.plugin.id, loaded.manifest.plugin.version, highest_risk, license_ok
            ),
            Some("Fix SPDX license compliance and avoid critical capabilities."),
            Some(data),
        )
    }
}
