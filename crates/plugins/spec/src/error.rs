//! Error types for manifest validation, API compatibility, packaging, and supply-chain checks.

use std::fmt;

/// Errors returned while parsing, serializing, or validating a [`crate::manifest::PluginManifest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestValidationError {
    TomlParse {
        reason: String,
    },
    TomlSerialize {
        reason: String,
    },
    SchemaSerialize {
        reason: String,
    },
    InvalidPluginId {
        id: String,
    },
    EmptyField {
        field: &'static str,
    },
    InvalidVersion {
        field: &'static str,
        value: String,
        reason: String,
    },
    InvalidVersionReq {
        field: &'static str,
        value: String,
        reason: String,
    },
    IncompatibleApiVersion {
        required: String,
        host_versions: Vec<String>,
        reason: String,
    },
    InvalidLicense {
        expression: String,
        reason: String,
    },
    InvalidDependency {
        dependency_id: String,
        reason: String,
    },
    DuplicateDependency {
        dependency_id: String,
    },
    InvalidCapability {
        capability: String,
        reason: String,
    },
    DisallowedCapability {
        capability: String,
    },
    InvalidContribution {
        extension_point: String,
        contribution_id: String,
        reason: String,
    },
    InvalidService {
        name: String,
        reason: String,
    },
    InvalidStorageQuota {
        quota_bytes: u64,
        max_quota_bytes: u64,
    },
    InvalidActivationEvent {
        event: String,
        reason: String,
    },
    InvalidTargetPlatform {
        target: String,
        reason: String,
    },
}

impl fmt::Display for ManifestValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TomlParse { reason } => {
                write!(f, "failed to parse plugin manifest TOML: {reason}")
            }
            Self::TomlSerialize { reason } => {
                write!(f, "failed to serialize plugin manifest TOML: {reason}")
            }
            Self::SchemaSerialize { reason } => {
                write!(
                    f,
                    "failed to serialize plugin manifest JSON Schema: {reason}"
                )
            }
            Self::InvalidPluginId { id } => write!(f, "invalid plugin id '{id}'"),
            Self::EmptyField { field } => write!(f, "required manifest field '{field}' is empty"),
            Self::InvalidVersion {
                field,
                value,
                reason,
            } => write!(f, "invalid SemVer in '{field}' ('{value}'): {reason}"),
            Self::InvalidVersionReq {
                field,
                value,
                reason,
            } => write!(
                f,
                "invalid SemVer requirement in '{field}' ('{value}'): {reason}"
            ),
            Self::IncompatibleApiVersion {
                required,
                host_versions,
                reason,
            } => write!(
                f,
                "plugin api_version '{required}' is incompatible with host versions [{}]: {reason}",
                host_versions.join(", ")
            ),
            Self::InvalidLicense { expression, reason } => {
                write!(
                    f,
                    "invalid SPDX license expression '{expression}': {reason}"
                )
            }
            Self::InvalidDependency {
                dependency_id,
                reason,
            } => write!(f, "invalid dependency '{dependency_id}': {reason}"),
            Self::DuplicateDependency { dependency_id } => {
                write!(f, "duplicate dependency '{dependency_id}'")
            }
            Self::InvalidCapability { capability, reason } => {
                write!(f, "invalid capability '{capability}': {reason}")
            }
            Self::DisallowedCapability { capability } => {
                write!(f, "capability '{capability}' is not allowed by host policy")
            }
            Self::InvalidContribution {
                extension_point,
                contribution_id,
                reason,
            } => write!(
                f,
                "invalid contribution '{contribution_id}' for extension point '{extension_point}': {reason}"
            ),
            Self::InvalidService { name, reason } => {
                write!(f, "invalid service declaration '{name}': {reason}")
            }
            Self::InvalidStorageQuota {
                quota_bytes,
                max_quota_bytes,
            } => write!(
                f,
                "storage quota {quota_bytes} bytes exceeds host limit {max_quota_bytes} bytes"
            ),
            Self::InvalidActivationEvent { event, reason } => {
                write!(f, "invalid activation event '{event}': {reason}")
            }
            Self::InvalidTargetPlatform { target, reason } => {
                write!(f, "invalid target platform '{target}': {reason}")
            }
        }
    }
}

impl std::error::Error for ManifestValidationError {}

/// Errors returned while constructing or evaluating an [`crate::compatibility::ApiCompatibilityMatrix`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatibilityError {
    InvalidHostVersion { version: String, reason: String },
    InvalidVersionReq { req: String, reason: String },
}

impl fmt::Display for CompatibilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHostVersion { version, reason } => {
                write!(f, "invalid host API version '{version}': {reason}")
            }
            Self::InvalidVersionReq { req, reason } => {
                write!(f, "invalid API version requirement '{req}': {reason}")
            }
        }
    }
}

impl std::error::Error for CompatibilityError {}

/// Errors returned during `.ispkg` bundling, OCI descriptor checks, SBOM, or SLSA provenance validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackagingError {
    InvalidMagic,
    UnsupportedFormatVersion {
        version: u16,
    },
    TruncatedArchive {
        expected: usize,
        actual: usize,
    },
    TrailingData {
        extra_bytes: usize,
    },
    InvalidEntryPath {
        path: String,
        reason: String,
    },
    NonDeterministicOrder {
        previous: String,
        current: String,
    },
    ChecksumMismatch {
        target: String,
        expected: String,
        actual: String,
    },
    JsonError {
        context: &'static str,
        reason: String,
    },
    InvalidDigest {
        digest: String,
        reason: String,
    },
    InvalidSbom {
        reason: String,
    },
    InvalidProvenance {
        reason: String,
    },
}

impl fmt::Display for PackagingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic => write!(f, "invalid .ispkg archive magic header"),
            Self::UnsupportedFormatVersion { version } => {
                write!(f, "unsupported .ispkg archive format version {version}")
            }
            Self::TruncatedArchive { expected, actual } => {
                write!(
                    f,
                    "truncated .ispkg archive: expected at least {expected} bytes, got {actual}"
                )
            }
            Self::TrailingData { extra_bytes } => {
                write!(
                    f,
                    "unexpected {extra_bytes} trailing bytes in .ispkg archive"
                )
            }
            Self::InvalidEntryPath { path, reason } => {
                write!(f, "invalid archive entry path '{path}': {reason}")
            }
            Self::NonDeterministicOrder { previous, current } => {
                write!(
                    f,
                    "archive entries not in deterministic sorted order: '{previous}' before '{current}'"
                )
            }
            Self::ChecksumMismatch {
                target,
                expected,
                actual,
            } => write!(
                f,
                "SHA-256 mismatch for '{target}': expected {expected}, got {actual}"
            ),
            Self::JsonError { context, reason } => {
                write!(f, "JSON error in {context}: {reason}")
            }
            Self::InvalidDigest { digest, reason } => {
                write!(f, "invalid digest '{digest}': {reason}")
            }
            Self::InvalidSbom { reason } => write!(f, "invalid SPDX 2.3 SBOM: {reason}"),
            Self::InvalidProvenance { reason } => write!(f, "invalid SLSA provenance: {reason}"),
        }
    }
}

impl std::error::Error for PackagingError {}

/// Errors returned by TUF metadata checks, registry resolution, or revocation checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupplyChainError {
    MetadataExpired {
        role: String,
        expires_unix: u64,
        now_unix: u64,
    },
    RollbackDetected {
        role: String,
        previous_version: u64,
        new_version: u64,
    },
    InvalidThreshold {
        role: String,
        reason: String,
    },
    InsufficientSignatures {
        role: String,
        required: u32,
        valid: u32,
    },
    MetadataMismatch {
        role: String,
        reason: String,
    },
    InvalidVersion {
        value: String,
        reason: String,
    },
    InvalidVersionReq {
        value: String,
        reason: String,
    },
}

impl fmt::Display for SupplyChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MetadataExpired {
                role,
                expires_unix,
                now_unix,
            } => write!(
                f,
                "TUF {role} metadata expired at {expires_unix} (current time {now_unix})"
            ),
            Self::RollbackDetected {
                role,
                previous_version,
                new_version,
            } => write!(
                f,
                "TUF {role} rollback detected: version {new_version} is lower than previous {previous_version}"
            ),
            Self::InvalidThreshold { role, reason } => {
                write!(f, "invalid TUF {role} threshold configuration: {reason}")
            }
            Self::InsufficientSignatures {
                role,
                required,
                valid,
            } => write!(
                f,
                "TUF {role} metadata has {valid} valid signatures, but threshold requires {required}"
            ),
            Self::MetadataMismatch { role, reason } => {
                write!(f, "TUF {role} metadata consistency mismatch: {reason}")
            }
            Self::InvalidVersion { value, reason } => {
                write!(f, "invalid SemVer '{value}': {reason}")
            }
            Self::InvalidVersionReq { value, reason } => {
                write!(f, "invalid SemVer requirement '{value}': {reason}")
            }
        }
    }
}

impl std::error::Error for SupplyChainError {}
