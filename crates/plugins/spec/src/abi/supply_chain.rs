//! Supply-chain security contract types aligned with SPDX 3.0, SLSA v1.0, and CNCF TUF.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// SPDX 3.0 JSON-LD Software Bill of Materials (SBOM) document embedded in plugin packages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpdxSbomDocument {
    #[serde(rename = "@context")]
    pub context: String,
    pub spdx_version: String,
    pub document_id: String,
    pub name: String,
    pub created_at: String,
    pub creator: String,
    pub packages: Vec<SpdxPackage>,
}

impl SpdxSbomDocument {
    pub const CONTEXT_V3: &'static str = "https://spdx.org/rdf/3.0.1/spdx-context.jsonld";
    pub const VERSION_V3: &'static str = "SPDX-3.0.1";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpdxPackage {
    pub spdx_id: String,
    pub name: String,
    pub version: String,
    pub license_concluded: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_location: Option<String>,
}

/// in-toto Statement wrapping an SLSA v1.0 Provenance predicate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaProvenanceStatement {
    #[serde(rename = "_type")]
    pub statement_type: String,
    #[serde(rename = "predicateType")]
    pub predicate_type: String,
    pub subject: Vec<SlsaSubject>,
    pub predicate: SlsaProvenancePredicate,
}

impl SlsaProvenanceStatement {
    pub const STATEMENT_TYPE_V1: &'static str = "https://in-toto.io/Statement/v1";
    pub const PREDICATE_TYPE_V1: &'static str = "https://slsa.dev/provenance/v1";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaSubject {
    pub name: String,
    pub digest: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaProvenancePredicate {
    #[serde(rename = "buildDefinition")]
    pub build_definition: SlsaBuildDefinition,
    #[serde(rename = "runDetails")]
    pub run_details: SlsaRunDetails,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaBuildDefinition {
    #[serde(rename = "buildType")]
    pub build_type: String,
    #[serde(rename = "externalParameters")]
    pub external_parameters: Value,
    #[serde(default, rename = "resolvedDependencies")]
    pub resolved_dependencies: Vec<SlsaResourceDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaResourceDescriptor {
    pub uri: String,
    pub digest: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaRunDetails {
    pub builder_id: String,
    pub invocation_id: String,
    pub started_on: String,
    pub finished_on: String,
}

/// Detached cryptographic signature envelope for plugin packages or TUF metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CryptographicSignature {
    pub key_id: String,
    pub algorithm: String,
    pub signature_hex: String,
}

/// CNCF TUF signed metadata envelope (`signed` payload + threshold `signatures`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufSigned<T> {
    pub signed: T,
    pub signatures: Vec<CryptographicSignature>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufRoleKeys {
    pub key_ids: Vec<String>,
    pub threshold: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufRootMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_epoch_secs: u64,
    pub keys: BTreeMap<String, String>,
    pub roles: BTreeMap<String, TufRoleKeys>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufTargetEntry {
    pub plugin_id: String,
    pub plugin_version: String,
    pub length: u64,
    pub sha256: String,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TufTargetsMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_epoch_secs: u64,
    pub targets: BTreeMap<String, TufTargetEntry>,
    #[serde(default)]
    pub revoked_plugins: Vec<RevokedPluginEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RevokedPluginEntry {
    pub plugin_id: String,
    /// SemVer version requirement describing revoked versions (e.g. `<=1.2.3` or `*`).
    pub version_req: String,
    pub advisory_id: String,
    pub reason: String,
}
