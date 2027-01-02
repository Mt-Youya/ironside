//! Headless Conformance Test Kit (CTK) runner orchestrating all standard plugin compliance checks.

use ironside_plugin_spec::ManifestValidationError;
use ironside_plugin_spec::manifest::{HostManifestContext, PluginManifest};
use ironside_plugin_spec::packaging::IspkgBundle;
use ironside_plugin_spec::supply_chain::TrustTier;

use super::checks::{check_bundle_integrity, check_lifecycle_contract, check_zero_core_coupling};
use super::suite::{
    ConformanceReport, check_api_compatibility, check_capability_audit, check_extension_points,
    check_manifest_structure, check_semver, check_spdx_license,
};

/// Configuration controlling how [`ConformanceHarness`] evaluates a plugin.
#[derive(Debug, Clone)]
pub struct ConformanceConfig {
    pub host_context: HostManifestContext,
    pub trust_tier: TrustTier,
    pub require_license: bool,
    pub fail_on_critical_capabilities: bool,
}

impl Default for ConformanceConfig {
    fn default() -> Self {
        Self {
            host_context: HostManifestContext::default(),
            trust_tier: TrustTier::Community,
            require_license: true,
            fail_on_critical_capabilities: true,
        }
    }
}

/// Headless conformance test runner invoked by `is plugin test` and CI pipelines.
#[derive(Debug, Clone, Default)]
pub struct ConformanceHarness {
    config: ConformanceConfig,
}

impl ConformanceHarness {
    /// Creates a new [`ConformanceHarness`] with the supplied configuration.
    #[must_use]
    pub fn new(config: ConformanceConfig) -> Self {
        Self { config }
    }

    /// Returns the active [`ConformanceConfig`].
    #[must_use]
    pub fn config(&self) -> &ConformanceConfig {
        &self.config
    }

    /// Executes the full CTK check suite against `manifest` and an optional `.ispkg` `bundle`.
    #[must_use]
    pub fn run(
        &self,
        manifest: &PluginManifest,
        bundle: Option<&IspkgBundle>,
    ) -> ConformanceReport {
        let mut checks = vec![
            check_manifest_structure(manifest, &self.config.host_context),
            check_spdx_license(manifest, self.config.require_license),
            check_semver(manifest),
            check_api_compatibility(manifest, &self.config.host_context.api_matrix),
            check_extension_points(manifest, &self.config.host_context.known_extension_points),
            check_capability_audit(
                manifest,
                self.config.trust_tier,
                self.config.fail_on_critical_capabilities,
            ),
            check_zero_core_coupling(manifest, bundle),
            check_lifecycle_contract(manifest, bundle),
        ];

        if let Some(ispkg) = bundle {
            checks.push(check_bundle_integrity(manifest, ispkg));
        }

        ConformanceReport::from_checks(
            manifest.plugin.id.clone(),
            manifest.plugin.version.clone(),
            checks,
        )
    }

    /// Parses raw `ironside-plugin.toml` text and runs the full CTK suite.
    pub fn run_toml(
        &self,
        manifest_toml: &str,
        bundle: Option<&IspkgBundle>,
    ) -> Result<ConformanceReport, ManifestValidationError> {
        let manifest = PluginManifest::from_toml(manifest_toml)?;
        Ok(self.run(&manifest, bundle))
    }
}
