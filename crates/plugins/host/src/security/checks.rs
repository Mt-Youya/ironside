//! SLSA provenance, SPDX SBOM, license policy, and capability risk check helpers.

use ironside_plugin_spec::packaging::{
    SlsaLevel, SlsaProvenanceStatement, SpdxDocument, validate_provenance, validate_sbom,
};
use ironside_plugin_spec::supply_chain::{
    CapabilityRiskLevel, TrustTier, evaluate_capability_risk,
};

use super::verifier::{CapabilityRiskReport, LicensePolicy, VerificationCheck};

pub(crate) fn check_slsa(
    min_level: SlsaLevel,
    provenance: Option<(&SlsaProvenanceStatement, SlsaLevel)>,
    bundle_sha256: Option<&str>,
    root_sha256: &str,
) -> (SlsaLevel, VerificationCheck) {
    let Some((statement, level)) = provenance else {
        let passed = min_level == SlsaLevel::L0;
        let detail = if passed {
            "SLSA provenance optional under L0 policy".to_string()
        } else {
            format!("SLSA provenance required (minimum {min_level:?}), but none provided")
        };
        return (
            SlsaLevel::L0,
            VerificationCheck::new("slsa_provenance", passed, detail),
        );
    };

    if let Err(err) = validate_provenance(statement) {
        return (
            SlsaLevel::L0,
            VerificationCheck::new(
                "slsa_provenance",
                false,
                format!("invalid provenance: {err}"),
            ),
        );
    }

    let matched = statement.subject.iter().any(|subj| {
        subj.digest
            .get("sha256")
            .is_some_and(|d| bundle_sha256 == Some(d.as_str()) || d == root_sha256)
    });
    if !matched {
        return (
            SlsaLevel::L0,
            VerificationCheck::new(
                "slsa_provenance",
                false,
                "SLSA subject digest does not match bundle SHA-256 or root_sha256",
            ),
        );
    }

    let ok = level >= min_level;
    let detail = if ok {
        format!("SLSA provenance verified at level {level:?}")
    } else {
        format!("SLSA level {level:?} is below required minimum {min_level:?}")
    };
    (level, VerificationCheck::new("slsa_provenance", ok, detail))
}

pub(crate) fn check_sbom(
    require_sbom: bool,
    sbom: Option<&SpdxDocument>,
    plugin_id: &str,
    plugin_version: &str,
) -> VerificationCheck {
    let Some(doc) = sbom else {
        return VerificationCheck::new(
            "spdx_sbom",
            !require_sbom,
            if require_sbom {
                "SPDX 2.3 SBOM is required by security policy but missing"
            } else {
                "SPDX 2.3 SBOM not required by policy"
            },
        );
    };
    if let Err(err) = validate_sbom(doc) {
        return VerificationCheck::new("spdx_sbom", false, format!("invalid SPDX 2.3 SBOM: {err}"));
    }
    let matches_pkg = doc
        .packages
        .iter()
        .any(|pkg| pkg.name == plugin_id && pkg.version_info == plugin_version);
    if !matches_pkg {
        return VerificationCheck::new(
            "spdx_sbom",
            false,
            format!("SBOM does not describe package {plugin_id}@{plugin_version}"),
        );
    }
    VerificationCheck::new(
        "spdx_sbom",
        true,
        format!("SPDX 2.3 SBOM verified ({} packages)", doc.packages.len()),
    )
}

pub(crate) fn check_license(
    policy: &LicensePolicy,
    require_license: bool,
    license: Option<&str>,
) -> VerificationCheck {
    let Some(raw) = license.map(str::trim).filter(|s| !s.is_empty()) else {
        let required = require_license || matches!(policy, LicensePolicy::AllowList { .. });
        return VerificationCheck::new(
            "license_compliance",
            !required,
            if required {
                "plugin manifest is missing a required SPDX license expression"
            } else {
                "no license declared (optional under current policy)"
            },
        );
    };
    if let Err(err) = spdx::Expression::parse(raw) {
        return VerificationCheck::new(
            "license_compliance",
            false,
            format!("invalid SPDX expression '{raw}': {err}"),
        );
    }
    match policy {
        LicensePolicy::AnyValidSpdx => VerificationCheck::new(
            "license_compliance",
            true,
            format!("valid SPDX license '{raw}'"),
        ),
        LicensePolicy::AllowList { allowed } => {
            let ok = allowed.iter().any(|item| item.eq_ignore_ascii_case(raw));
            VerificationCheck::new(
                "license_compliance",
                ok,
                if ok {
                    format!("license '{raw}' is in allowlist")
                } else {
                    format!("license '{raw}' is not permitted by allowlist")
                },
            )
        }
        LicensePolicy::DenyList { denied } => {
            let lower = raw.to_ascii_lowercase();
            match denied
                .iter()
                .find(|item| lower.contains(&item.to_ascii_lowercase()))
            {
                Some(hit) => VerificationCheck::new(
                    "license_compliance",
                    false,
                    format!("license '{raw}' matches denied license '{hit}'"),
                ),
                None => VerificationCheck::new(
                    "license_compliance",
                    true,
                    format!("license '{raw}' passed denylist"),
                ),
            }
        }
    }
}

pub(crate) fn evaluate_capabilities(
    capabilities: &[String],
    tier: TrustTier,
) -> CapabilityRiskReport {
    let mut assessments = Vec::with_capacity(capabilities.len());
    let mut highest_risk = CapabilityRiskLevel::Low;
    let mut requires_explicit_consent = false;

    for cap in capabilities {
        let assessment = evaluate_capability_risk(cap, tier);
        if assessment.level > highest_risk {
            highest_risk = assessment.level;
        }
        requires_explicit_consent |= assessment.requires_explicit_consent;
        assessments.push(assessment);
    }

    CapabilityRiskReport {
        assessments,
        highest_risk,
        requires_explicit_consent,
    }
}
