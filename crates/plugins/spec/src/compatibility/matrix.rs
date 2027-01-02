//! Host/plugin WIT API compatibility matrix with deprecation and sunset signaling.

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::WIT_PACKAGE_VERSION;
use crate::error::CompatibilityError;

/// A single WIT/Host API version supported by a host runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SupportedApiVersion {
    /// SemVer 2.0 version string (e.g. `"0.2.0"`).
    pub version: String,
    /// Optional host version in which this API version was deprecated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated_since: Option<String>,
    /// Optional planned host version in which support will be removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sunset_version: Option<String>,
}

impl SupportedApiVersion {
    /// Creates an active (non-deprecated) supported API version entry.
    #[must_use]
    pub fn active(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            deprecated_since: None,
            sunset_version: None,
        }
    }

    /// Creates a deprecated supported API version entry.
    #[must_use]
    pub fn deprecated(
        version: impl Into<String>,
        deprecated_since: impl Into<String>,
        sunset_version: Option<String>,
    ) -> Self {
        Self {
            version: version.into(),
            deprecated_since: Some(deprecated_since.into()),
            sunset_version,
        }
    }
}

/// Outcome of negotiating a plugin's `api_version` requirement against the host matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ApiCompatibilityStatus {
    /// Matched an active, non-deprecated host API version.
    Compatible { negotiated_version: String },
    /// Matched a supported but deprecated host API version.
    CompatibleWithDeprecation {
        negotiated_version: String,
        deprecated_since: String,
        sunset_version: Option<String>,
    },
    /// No supported host API version satisfies the plugin requirement.
    Incompatible { reason: String },
}

impl ApiCompatibilityStatus {
    /// Returns `true` when the plugin may load (either active or deprecated match).
    #[must_use]
    pub fn is_compatible(&self) -> bool {
        !matches!(self, Self::Incompatible { .. })
    }

    /// Returns the negotiated host API version if compatible.
    #[must_use]
    pub fn negotiated_version(&self) -> Option<&str> {
        match self {
            Self::Compatible { negotiated_version }
            | Self::CompatibleWithDeprecation {
                negotiated_version, ..
            } => Some(negotiated_version.as_str()),
            Self::Incompatible { .. } => None,
        }
    }
}

/// Host capability table of supported WIT/plugin API versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ApiCompatibilityMatrix {
    supported: Vec<SupportedApiVersion>,
}

impl ApiCompatibilityMatrix {
    /// Builds a validated compatibility matrix from supported host API versions.
    pub fn new(supported: Vec<SupportedApiVersion>) -> Result<Self, CompatibilityError> {
        for entry in &supported {
            Version::parse(&entry.version).map_err(|err| {
                CompatibilityError::InvalidHostVersion {
                    version: entry.version.clone(),
                    reason: err.to_string(),
                }
            })?;
        }
        Ok(Self { supported })
    }

    /// Returns the default Ironside host matrix supporting `0.2.0` (active) and `0.1.0` (deprecated).
    #[must_use]
    pub fn default_host_matrix() -> Self {
        Self {
            supported: vec![
                SupportedApiVersion::deprecated("0.1.0", "0.2.0", Some("0.3.0".to_string())),
                SupportedApiVersion::active(WIT_PACKAGE_VERSION),
            ],
        }
    }

    /// Returns all supported API version descriptors.
    #[must_use]
    pub fn supported_versions(&self) -> &[SupportedApiVersion] {
        &self.supported
    }

    /// Returns the version strings supported by this matrix.
    #[must_use]
    pub fn version_strings(&self) -> Vec<String> {
        self.supported.iter().map(|v| v.version.clone()).collect()
    }

    /// Negotiates the highest matching host API version for a plugin's SemVer `VersionReq`.
    ///
    /// Active versions are preferred over deprecated versions when both match; within the same
    /// status tier, the highest SemVer version is selected.
    pub fn negotiate(
        &self,
        plugin_api_req: &str,
    ) -> Result<ApiCompatibilityStatus, CompatibilityError> {
        let req = VersionReq::parse(plugin_api_req.trim()).map_err(|err| {
            CompatibilityError::InvalidVersionReq {
                req: plugin_api_req.to_string(),
                reason: err.to_string(),
            }
        })?;

        let mut best_active: Option<(Version, &SupportedApiVersion)> = None;
        let mut best_deprecated: Option<(Version, &SupportedApiVersion)> = None;

        for entry in &self.supported {
            let parsed = Version::parse(&entry.version).map_err(|err| {
                CompatibilityError::InvalidHostVersion {
                    version: entry.version.clone(),
                    reason: err.to_string(),
                }
            })?;
            if !req.matches(&parsed) {
                continue;
            }
            if entry.deprecated_since.is_none() {
                let replace = best_active
                    .as_ref()
                    .is_none_or(|(current, _)| parsed > *current);
                if replace {
                    best_active = Some((parsed, entry));
                }
            } else {
                let replace = best_deprecated
                    .as_ref()
                    .is_none_or(|(current, _)| parsed > *current);
                if replace {
                    best_deprecated = Some((parsed, entry));
                }
            }
        }

        if let Some((_, entry)) = best_active {
            return Ok(ApiCompatibilityStatus::Compatible {
                negotiated_version: entry.version.clone(),
            });
        }

        if let Some((_, entry)) = best_deprecated {
            return Ok(ApiCompatibilityStatus::CompatibleWithDeprecation {
                negotiated_version: entry.version.clone(),
                deprecated_since: entry.deprecated_since.clone().unwrap_or_default(),
                sunset_version: entry.sunset_version.clone(),
            });
        }

        let versions = self.version_strings();
        Ok(ApiCompatibilityStatus::Incompatible {
            reason: format!(
                "requirement '{plugin_api_req}' matches none of host API versions [{}]",
                versions.join(", ")
            ),
        })
    }
}

impl Default for ApiCompatibilityMatrix {
    fn default() -> Self {
        Self::default_host_matrix()
    }
}
