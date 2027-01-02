//! Pre-installation security gate evaluating `.ispkg` bundles against TUF, SLSA, SPDX,
//! revocation lists, trust tiers, and capability risk policies.

use ironside_plugin_spec::manifest::PluginManifest;
use ironside_plugin_spec::packaging::{
    IspkgBundle, SlsaLevel, SlsaProvenanceStatement, SpdxDocument, sha256_hex,
};
use ironside_plugin_spec::supply_chain::{
    CapabilityRiskAssessment, CapabilityRiskLevel, RevocationList, TrustTier,
};
use serde::{Deserialize, Serialize};

use super::checks::{check_license, check_sbom, check_slsa, evaluate_capabilities};
use super::tuf_guard::{TufMetadataBundle, TufVerificationGuard};

/// Policy constraining SPDX license expressions declared in plugin manifests.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum LicensePolicy {
    /// Accept any syntactically valid SPDX expression (or missing license if not required).
    #[default]
    AnyValidSpdx,
    /// Require the declared SPDX expression to appear in `allowed` (case-insensitive).
    AllowList { allowed: Vec<String> },
    /// Reject any plugin whose declared SPDX expression contains a token in `denied`.
    DenyList { denied: Vec<String> },
}

/// Configurable host security policy enforced by [`PackageVerifier`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityPolicy {
    pub min_trust_tier: TrustTier,
    pub min_slsa_level: SlsaLevel,
    pub license_policy: LicensePolicy,
    pub require_sbom: bool,
    pub require_tuf: bool,
    pub require_license: bool,
    pub block_critical_capabilities: bool,
}

impl Default for SecurityPolicy {
    fn default() -> Self {
        Self {
            min_trust_tier: TrustTier::Community,
            min_slsa_level: SlsaLevel::L0,
            license_policy: LicensePolicy::AnyValidSpdx,
            require_sbom: false,
            require_tuf: false,
            require_license: false,
            block_critical_capabilities: false,
        }
    }
}

impl SecurityPolicy {
    /// Hardened preset requiring Verified tier, SLSA L2, SBOM, TUF, valid SPDX license,
    /// and blocking critical capabilities.
    #[must_use]
    pub fn strict() -> Self {
        Self {
            min_trust_tier: TrustTier::Verified,
            min_slsa_level: SlsaLevel::L2,
            license_policy: LicensePolicy::AnyValidSpdx,
            require_sbom: true,
            require_tuf: true,
            require_license: true,
            block_critical_capabilities: true,
        }
    }
}

/// Result of a single security gate check inside [`VerificationReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationCheck {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

impl VerificationCheck {
    pub(crate) fn new(name: &str, passed: bool, detail: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            passed,
            detail: detail.into(),
        }
    }
}

/// Aggregated risk evaluation over all capabilities declared by a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityRiskReport {
    pub assessments: Vec<CapabilityRiskAssessment>,
    pub highest_risk: CapabilityRiskLevel,
    pub requires_explicit_consent: bool,
}

/// Optional TUF verification parameters passed into [`VerificationInput`].
#[derive(Debug, Clone, Copy)]
pub struct TufVerificationContext<'a> {
    pub metadata: &'a TufMetadataBundle,
    pub target_path: &'a str,
    pub now_unix: u64,
}

/// All artifacts and metadata evaluated during a single [`PackageVerifier::verify`] pass.
pub struct VerificationInput<'a> {
    pub bundle: &'a IspkgBundle,
    pub manifest: &'a PluginManifest,
    pub declared_trust_tier: TrustTier,
    pub revocations: &'a RevocationList,
    pub slsa_provenance: Option<(&'a SlsaProvenanceStatement, SlsaLevel)>,
    pub sbom: Option<&'a SpdxDocument>,
    pub tuf: Option<TufVerificationContext<'a>>,
}

/// Detailed pre-installation security report returned by [`PackageVerifier`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReport {
    pub plugin_id: String,
    pub plugin_version: String,
    pub passed: bool,
    pub trust_tier: TrustTier,
    pub achieved_slsa_level: SlsaLevel,
    pub checks: Vec<VerificationCheck>,
    pub capability_risk: CapabilityRiskReport,
}

/// Pre-installation package verifier executing full supply-chain security checks.
#[derive(Debug, Clone)]
pub struct PackageVerifier {
    policy: SecurityPolicy,
}

impl PackageVerifier {
    /// Creates a new [`PackageVerifier`] governed by `policy`.
    #[must_use]
    pub fn new(policy: SecurityPolicy) -> Self {
        Self { policy }
    }

    /// Returns the active [`SecurityPolicy`].
    #[must_use]
    pub fn policy(&self) -> &SecurityPolicy {
        &self.policy
    }

    /// Runs the complete pre-installation security pipeline over `input`.
    pub fn verify(
        &self,
        input: VerificationInput<'_>,
        tuf_guard: Option<&mut TufVerificationGuard>,
    ) -> VerificationReport {
        let mut checks = Vec::with_capacity(8);
        let plugin_id = input.manifest.plugin.id.clone();
        let plugin_version = input.manifest.plugin.version.clone();

        let packed = verify_bundle_integrity(input.bundle, input.manifest, &mut checks);
        let bundle_sha = packed.as_deref().map(sha256_hex);

        checks.push(check_revocation(
            input.revocations,
            &plugin_id,
            &plugin_version,
        ));

        let trust_tier = input.declared_trust_tier;
        let trust_ok = trust_tier >= self.policy.min_trust_tier;
        checks.push(VerificationCheck::new(
            "trust_tier",
            trust_ok,
            format!(
                "trust tier {trust_tier:?} {} minimum {:?}",
                if trust_ok { "satisfies" } else { "is below" },
                self.policy.min_trust_tier
            ),
        ));

        checks.push(check_tuf(
            self.policy.require_tuf,
            input.tuf,
            tuf_guard,
            packed.as_deref(),
        ));

        let (achieved_slsa_level, slsa_check) = check_slsa(
            self.policy.min_slsa_level,
            input.slsa_provenance,
            bundle_sha.as_deref(),
            &input.bundle.manifest.root_sha256,
        );
        checks.push(slsa_check);

        checks.push(check_sbom(
            self.policy.require_sbom,
            input.sbom,
            &plugin_id,
            &plugin_version,
        ));

        checks.push(check_license(
            &self.policy.license_policy,
            self.policy.require_license,
            input.manifest.plugin.license.as_deref(),
        ));

        let capability_risk = evaluate_capabilities(&input.manifest.capabilities, trust_tier);
        let cap_blocked = self.policy.block_critical_capabilities
            && capability_risk.highest_risk == CapabilityRiskLevel::Critical;
        checks.push(VerificationCheck::new(
            "capability_risk",
            !cap_blocked,
            if cap_blocked {
                "plugin requests critical capabilities blocked by security policy".to_string()
            } else {
                format!(
                    "highest risk {:?} (explicit consent: {})",
                    capability_risk.highest_risk, capability_risk.requires_explicit_consent
                )
            },
        ));

        let passed = checks.iter().all(|c| c.passed);
        VerificationReport {
            plugin_id,
            plugin_version,
            passed,
            trust_tier,
            achieved_slsa_level,
            checks,
            capability_risk,
        }
    }
}

fn verify_bundle_integrity(
    bundle: &IspkgBundle,
    manifest: &PluginManifest,
    checks: &mut Vec<VerificationCheck>,
) -> Option<Vec<u8>> {
    if bundle.manifest.plugin_id != manifest.plugin.id
        || bundle.manifest.plugin_version != manifest.plugin.version
    {
        checks.push(VerificationCheck::new(
            "bundle_integrity",
            false,
            format!(
                "bundle {}@{} does not match manifest {}@{}",
                bundle.manifest.plugin_id,
                bundle.manifest.plugin_version,
                manifest.plugin.id,
                manifest.plugin.version
            ),
        ));
        return None;
    }
    match bundle.pack().and_then(|bytes| {
        IspkgBundle::unpack(&bytes)?;
        Ok(bytes)
    }) {
        Ok(bytes) => {
            checks.push(VerificationCheck::new(
                "bundle_integrity",
                true,
                format!(
                    "verified deterministic .ispkg ({} bytes, root_sha256={})",
                    bytes.len(),
                    bundle.manifest.root_sha256
                ),
            ));
            Some(bytes)
        }
        Err(err) => {
            checks.push(VerificationCheck::new(
                "bundle_integrity",
                false,
                format!("bundle integrity check failed: {err}"),
            ));
            None
        }
    }
}

fn check_revocation(
    revocations: &RevocationList,
    plugin_id: &str,
    plugin_version: &str,
) -> VerificationCheck {
    match revocations.is_revoked(plugin_id, plugin_version) {
        Ok(Some(entry)) => VerificationCheck::new(
            "revocation_list",
            false,
            format!(
                "plugin {plugin_id}@{plugin_version} revoked ({}): {}",
                entry.affected_versions, entry.reason
            ),
        ),
        Ok(None) => {
            VerificationCheck::new("revocation_list", true, "plugin version is not revoked")
        }
        Err(err) => VerificationCheck::new(
            "revocation_list",
            false,
            format!("failed to evaluate revocation list: {err}"),
        ),
    }
}

fn check_tuf(
    require_tuf: bool,
    tuf_ctx: Option<TufVerificationContext<'_>>,
    tuf_guard: Option<&mut TufVerificationGuard>,
    packed_bytes: Option<&[u8]>,
) -> VerificationCheck {
    match (tuf_ctx, tuf_guard, packed_bytes) {
        (Some(ctx), Some(guard), Some(bytes)) => {
            match guard.verify_target(ctx.metadata, ctx.target_path, bytes, ctx.now_unix) {
                Ok(v) => VerificationCheck::new(
                    "tuf_metadata",
                    true,
                    format!(
                        "TUF verified '{}' (targets v{}, snapshot v{})",
                        v.target_path, v.targets_version, v.snapshot_version
                    ),
                ),
                Err(err) => VerificationCheck::new(
                    "tuf_metadata",
                    false,
                    format!("TUF verification failed: {err}"),
                ),
            }
        }
        (Some(_), None, _) => VerificationCheck::new(
            "tuf_metadata",
            false,
            "TUF metadata supplied without an active TufVerificationGuard",
        ),
        (Some(_), Some(_), None) => VerificationCheck::new(
            "tuf_metadata",
            false,
            "cannot verify TUF target digest because bundle packing failed",
        ),
        (None, _, _) if require_tuf => VerificationCheck::new(
            "tuf_metadata",
            false,
            "TUF verification is required by security policy but no TUF metadata was provided",
        ),
        (None, _, _) => VerificationCheck::new(
            "tuf_metadata",
            true,
            "TUF verification not required by policy",
        ),
    }
}
