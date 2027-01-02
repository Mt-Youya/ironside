//! Structural and policy validation for [`PluginManifest`].

use std::collections::HashSet;

use semver::{Version, VersionReq};

use crate::WIT_PACKAGE_VERSION;
use crate::compatibility::{ApiCompatibilityMatrix, ApiCompatibilityStatus};
use crate::error::ManifestValidationError;

use super::{ActivationEvent, PluginManifest};

/// Current host plugin API version matching [`WIT_PACKAGE_VERSION`].
pub const HOST_PLUGIN_API_VERSION: &str = WIT_PACKAGE_VERSION;

/// Canonical set of Ironside target platforms accepted in `plugin.targets`.
pub const KNOWN_TARGET_PLATFORMS: &[&str] = &[
    "macos",
    "windows",
    "linux",
    "ios",
    "android",
    "harmonyos",
    "embedded",
    "wasm",
];

/// Host-side policy context supplied when validating a [`PluginManifest`].
#[derive(Debug, Clone)]
pub struct HostManifestContext {
    /// Supported WIT/host API version matrix.
    pub api_matrix: ApiCompatibilityMatrix,
    /// Optional capability allowlist. Empty means any syntactically valid capability is allowed.
    pub allowed_capabilities: HashSet<String>,
    /// Optional known extension point allowlist. Empty means any syntactically valid point is allowed.
    pub known_extension_points: HashSet<String>,
    /// Optional target platform filter for the current host (e.g. `"macos"`).
    pub host_target: Option<String>,
    /// Maximum allowed per-plugin storage quota in bytes (default: 64 MiB).
    pub max_storage_quota_bytes: u64,
}

impl Default for HostManifestContext {
    fn default() -> Self {
        Self {
            api_matrix: ApiCompatibilityMatrix::default_host_matrix(),
            allowed_capabilities: HashSet::new(),
            known_extension_points: HashSet::new(),
            host_target: None,
            max_storage_quota_bytes: 64 * 1024 * 1024,
        }
    }
}

impl HostManifestContext {
    /// Creates a context targeting a single active host API version.
    pub fn with_host_api_version(
        version: impl Into<String>,
    ) -> Result<Self, ManifestValidationError> {
        let version_str = version.into();
        let matrix =
            ApiCompatibilityMatrix::new(vec![crate::compatibility::SupportedApiVersion::active(
                version_str.clone(),
            )])
            .map_err(|err| ManifestValidationError::InvalidVersion {
                field: "host.api_version",
                value: version_str,
                reason: err.to_string(),
            })?;
        Ok(Self {
            api_matrix: matrix,
            ..Self::default()
        })
    }
}

/// Parsed and verified metadata extracted from a valid [`PluginManifest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedManifest {
    pub plugin_id: String,
    pub version: Version,
    pub api_version_req: VersionReq,
    pub api_compatibility: ApiCompatibilityStatus,
    pub license: Option<String>,
}

/// Checks whether `value` is a valid dotted/hyphenated identifier segment
/// (`[a-zA-Z0-9][a-zA-Z0-9._-]*`, no leading/trailing `.` or `..`).
#[must_use]
pub fn is_valid_identifier(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    if value.starts_with('.') || value.ends_with('.') || value.contains("..") {
        return false;
    }
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

fn is_valid_capability(cap: &str) -> bool {
    if cap.is_empty() || cap.len() > 128 {
        return false;
    }
    let Some((namespace, action)) = cap.split_once(':') else {
        return false;
    };
    if namespace.is_empty() || action.is_empty() {
        return false;
    }
    let valid_ns = namespace
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
    let valid_action = action.chars().all(|c| {
        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_' | '*' | ':')
    });
    valid_ns && valid_action
}

/// Validates a slice of declarative [`ActivationEvent`] entries.
pub fn validate_activation_events(
    events: &[ActivationEvent],
) -> Result<(), ManifestValidationError> {
    let mut seen = HashSet::new();
    for event in events {
        if !seen.insert(event) {
            return Err(ManifestValidationError::InvalidActivationEvent {
                event: event.to_string(),
                reason: "duplicate activation event".to_string(),
            });
        }
        match event {
            ActivationEvent::OnStartup => {}
            ActivationEvent::OnExtensionPoint(target)
            | ActivationEvent::OnAction(target)
            | ActivationEvent::OnCommand(target)
            | ActivationEvent::OnService(target) => {
                if !is_valid_identifier(target) {
                    return Err(ManifestValidationError::InvalidActivationEvent {
                        event: event.to_string(),
                        reason: format!("invalid target identifier '{target}'"),
                    });
                }
            }
            ActivationEvent::OnFilePattern(pattern) => {
                let trimmed = pattern.trim();
                if trimmed.is_empty() || trimmed.contains('\0') {
                    return Err(ManifestValidationError::InvalidActivationEvent {
                        event: event.to_string(),
                        reason: "file pattern must be non-empty and free of NUL bytes".to_string(),
                    });
                }
            }
        }
    }
    Ok(())
}

/// Validates a [`PluginManifest`] against structural rules and a [`HostManifestContext`].
pub fn validate_manifest(
    manifest: &PluginManifest,
    ctx: &HostManifestContext,
) -> Result<ValidatedManifest, ManifestValidationError> {
    let info = &manifest.plugin;

    if !is_valid_identifier(&info.id) {
        return Err(ManifestValidationError::InvalidPluginId {
            id: info.id.clone(),
        });
    }
    if info.name.trim().is_empty() {
        return Err(ManifestValidationError::EmptyField {
            field: "plugin.name",
        });
    }
    if info.entry.trim().is_empty() {
        return Err(ManifestValidationError::EmptyField {
            field: "plugin.entry",
        });
    }

    let version = Version::parse(info.version.trim()).map_err(|err| {
        ManifestValidationError::InvalidVersion {
            field: "plugin.version",
            value: info.version.clone(),
            reason: err.to_string(),
        }
    })?;

    let api_version_req = VersionReq::parse(info.api_version.trim()).map_err(|err| {
        ManifestValidationError::InvalidVersionReq {
            field: "plugin.api_version",
            value: info.api_version.clone(),
            reason: err.to_string(),
        }
    })?;

    let api_compatibility = ctx.api_matrix.negotiate(&info.api_version).map_err(|err| {
        ManifestValidationError::InvalidVersionReq {
            field: "plugin.api_version",
            value: info.api_version.clone(),
            reason: err.to_string(),
        }
    })?;
    if let ApiCompatibilityStatus::Incompatible { reason } = &api_compatibility {
        return Err(ManifestValidationError::IncompatibleApiVersion {
            required: info.api_version.clone(),
            host_versions: ctx.api_matrix.version_strings(),
            reason: reason.clone(),
        });
    }

    let normalized_license = if let Some(expr) = &info.license {
        let trimmed = expr.trim();
        spdx::Expression::parse(trimmed).map_err(|err| {
            ManifestValidationError::InvalidLicense {
                expression: expr.clone(),
                reason: err.to_string(),
            }
        })?;
        Some(trimmed.to_string())
    } else {
        None
    };

    validate_targets(&info.targets, ctx)?;
    validate_dependencies(&info.id, &manifest.dependencies)?;
    validate_capabilities(&manifest.capabilities, ctx)?;
    validate_contributions(&manifest.contributions, ctx)?;
    validate_services(&manifest.services)?;

    if let Some(storage) = &manifest.storage
        && storage.quota_bytes > ctx.max_storage_quota_bytes
    {
        return Err(ManifestValidationError::InvalidStorageQuota {
            quota_bytes: storage.quota_bytes,
            max_quota_bytes: ctx.max_storage_quota_bytes,
        });
    }

    validate_activation_events(&manifest.activation_events)?;

    Ok(ValidatedManifest {
        plugin_id: info.id.clone(),
        version,
        api_version_req,
        api_compatibility,
        license: normalized_license,
    })
}

fn validate_targets(
    targets: &[String],
    ctx: &HostManifestContext,
) -> Result<(), ManifestValidationError> {
    let mut seen = HashSet::new();
    for target in targets {
        if !KNOWN_TARGET_PLATFORMS.contains(&target.as_str()) {
            return Err(ManifestValidationError::InvalidTargetPlatform {
                target: target.clone(),
                reason: format!(
                    "unknown target platform; expected one of {}",
                    KNOWN_TARGET_PLATFORMS.join(", ")
                ),
            });
        }
        if !seen.insert(target.as_str()) {
            return Err(ManifestValidationError::InvalidTargetPlatform {
                target: target.clone(),
                reason: "duplicate target platform".to_string(),
            });
        }
    }
    if let Some(host_target) = &ctx.host_target
        && !targets.is_empty()
        && !targets.iter().any(|t| t == host_target)
    {
        return Err(ManifestValidationError::InvalidTargetPlatform {
            target: host_target.clone(),
            reason: format!(
                "plugin targets [{}] do not include host target '{host_target}'",
                targets.join(", ")
            ),
        });
    }
    Ok(())
}

fn validate_dependencies(
    self_id: &str,
    dependencies: &[super::PluginDependency],
) -> Result<(), ManifestValidationError> {
    let mut seen = HashSet::new();
    for dep in dependencies {
        if !is_valid_identifier(&dep.id) {
            return Err(ManifestValidationError::InvalidDependency {
                dependency_id: dep.id.clone(),
                reason: "invalid plugin identifier".to_string(),
            });
        }
        if dep.id == self_id {
            return Err(ManifestValidationError::InvalidDependency {
                dependency_id: dep.id.clone(),
                reason: "plugin cannot depend on itself".to_string(),
            });
        }
        if !seen.insert(dep.id.as_str()) {
            return Err(ManifestValidationError::DuplicateDependency {
                dependency_id: dep.id.clone(),
            });
        }
        VersionReq::parse(dep.version_req.trim()).map_err(|err| {
            ManifestValidationError::InvalidDependency {
                dependency_id: dep.id.clone(),
                reason: format!("invalid version_req '{}': {err}", dep.version_req),
            }
        })?;
    }
    Ok(())
}

fn validate_capabilities(
    capabilities: &[String],
    ctx: &HostManifestContext,
) -> Result<(), ManifestValidationError> {
    for cap in capabilities {
        if !is_valid_capability(cap) {
            return Err(ManifestValidationError::InvalidCapability {
                capability: cap.clone(),
                reason: "expected '<namespace>:<action>' using lowercase ASCII characters"
                    .to_string(),
            });
        }
        if !ctx.allowed_capabilities.is_empty() && !ctx.allowed_capabilities.contains(cap) {
            return Err(ManifestValidationError::DisallowedCapability {
                capability: cap.clone(),
            });
        }
    }
    Ok(())
}

fn validate_contributions(
    contributions: &[super::PluginContribution],
    ctx: &HostManifestContext,
) -> Result<(), ManifestValidationError> {
    let mut seen = HashSet::new();
    for contrib in contributions {
        if !is_valid_identifier(&contrib.extension_point) {
            return Err(ManifestValidationError::InvalidContribution {
                extension_point: contrib.extension_point.clone(),
                contribution_id: contrib.id.clone(),
                reason: "invalid extension_point identifier".to_string(),
            });
        }
        if !is_valid_identifier(&contrib.id) {
            return Err(ManifestValidationError::InvalidContribution {
                extension_point: contrib.extension_point.clone(),
                contribution_id: contrib.id.clone(),
                reason: "invalid contribution id".to_string(),
            });
        }
        if contrib.title.trim().is_empty() {
            return Err(ManifestValidationError::InvalidContribution {
                extension_point: contrib.extension_point.clone(),
                contribution_id: contrib.id.clone(),
                reason: "contribution title must not be empty".to_string(),
            });
        }
        if !seen.insert((contrib.extension_point.as_str(), contrib.id.as_str())) {
            return Err(ManifestValidationError::InvalidContribution {
                extension_point: contrib.extension_point.clone(),
                contribution_id: contrib.id.clone(),
                reason: "duplicate contribution for extension point".to_string(),
            });
        }
        if !ctx.known_extension_points.is_empty()
            && !ctx
                .known_extension_points
                .contains(&contrib.extension_point)
        {
            return Err(ManifestValidationError::InvalidContribution {
                extension_point: contrib.extension_point.clone(),
                contribution_id: contrib.id.clone(),
                reason: "unknown host extension point".to_string(),
            });
        }
    }
    Ok(())
}

fn validate_services(
    services: &[super::ServiceDeclaration],
) -> Result<(), ManifestValidationError> {
    let mut seen = HashSet::new();
    for svc in services {
        if !is_valid_identifier(&svc.name) {
            return Err(ManifestValidationError::InvalidService {
                name: svc.name.clone(),
                reason: "invalid service name identifier".to_string(),
            });
        }
        if !seen.insert(svc.name.as_str()) {
            return Err(ManifestValidationError::InvalidService {
                name: svc.name.clone(),
                reason: "duplicate service declaration".to_string(),
            });
        }
        Version::parse(svc.version.trim()).map_err(|err| {
            ManifestValidationError::InvalidService {
                name: svc.name.clone(),
                reason: format!("invalid SemVer '{}': {err}", svc.version),
            }
        })?;
    }
    Ok(())
}
