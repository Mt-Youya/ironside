//! Minimal SPDX 2.3 Software Bill of Materials (SBOM) generation and validation.

use serde::{Deserialize, Serialize};

use crate::error::PackagingError;
use crate::manifest::PluginManifest;

/// Canonical SPDX 2.3 specification version string.
pub const SPDX_VERSION_2_3: &str = "SPDX-2.3";

/// SPDX 2.3 document creation metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpdxCreationInfo {
    pub created: String,
    pub creators: Vec<String>,
}

/// SPDX package checksum entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpdxChecksum {
    pub algorithm: String,
    #[serde(rename = "checksumValue")]
    pub checksum_value: String,
}

/// SPDX 2.3 package entry describing the plugin or one of its dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpdxPackage {
    #[serde(rename = "SPDXID")]
    pub spdx_id: String,
    pub name: String,
    #[serde(rename = "versionInfo")]
    pub version_info: String,
    #[serde(rename = "downloadLocation")]
    pub download_location: String,
    #[serde(rename = "filesAnalyzed")]
    pub files_analyzed: bool,
    #[serde(rename = "licenseConcluded")]
    pub license_concluded: String,
    #[serde(rename = "licenseDeclared")]
    pub license_declared: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checksums: Vec<SpdxChecksum>,
}

/// SPDX 2.3 relationship edge between two SPDX elements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpdxRelationship {
    #[serde(rename = "spdxElementId")]
    pub spdx_element_id: String,
    #[serde(rename = "relationshipType")]
    pub relationship_type: String,
    #[serde(rename = "relatedSpdxElement")]
    pub related_spdx_element: String,
}

/// Minimal SPDX 2.3 JSON SBOM document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpdxDocument {
    #[serde(rename = "spdxVersion")]
    pub spdx_version: String,
    #[serde(rename = "dataLicense")]
    pub data_license: String,
    #[serde(rename = "SPDXID")]
    pub spdx_id: String,
    pub name: String,
    #[serde(rename = "documentNamespace")]
    pub document_namespace: String,
    #[serde(rename = "creationInfo")]
    pub creation_info: SpdxCreationInfo,
    pub packages: Vec<SpdxPackage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relationships: Vec<SpdxRelationship>,
}

impl SpdxDocument {
    /// Serializes this SBOM to pretty-printed JSON.
    pub fn to_json_pretty(&self) -> Result<String, PackagingError> {
        serde_json::to_string_pretty(self).map_err(|err| PackagingError::JsonError {
            context: "spdx sbom",
            reason: err.to_string(),
        })
    }

    /// Parses an [`SpdxDocument`] from JSON.
    pub fn from_json(raw: &str) -> Result<Self, PackagingError> {
        serde_json::from_str(raw).map_err(|err| PackagingError::JsonError {
            context: "spdx sbom",
            reason: err.to_string(),
        })
    }
}

/// Generates a minimal, spec-compliant SPDX 2.3 SBOM for a [`PluginManifest`] and bundle SHA-256.
#[must_use]
pub fn generate_minimal_sbom(manifest: &PluginManifest, bundle_sha256: &str) -> SpdxDocument {
    let license = manifest
        .plugin
        .license
        .clone()
        .unwrap_or_else(|| "NOASSERTION".to_string());
    let root_pkg_id = format!("SPDXRef-Package-{}", sanitize_spdx_id(&manifest.plugin.id));

    let mut packages = vec![SpdxPackage {
        spdx_id: root_pkg_id.clone(),
        name: manifest.plugin.id.clone(),
        version_info: manifest.plugin.version.clone(),
        download_location: manifest
            .plugin
            .repository
            .clone()
            .unwrap_or_else(|| "NOASSERTION".to_string()),
        files_analyzed: false,
        license_concluded: license.clone(),
        license_declared: license,
        checksums: vec![SpdxChecksum {
            algorithm: "SHA256".to_string(),
            checksum_value: bundle_sha256.to_string(),
        }],
    }];

    let mut relationships = vec![SpdxRelationship {
        spdx_element_id: "SPDXRef-DOCUMENT".to_string(),
        relationship_type: "DESCRIBES".to_string(),
        related_spdx_element: root_pkg_id.clone(),
    }];

    for dep in &manifest.dependencies {
        let dep_id = format!("SPDXRef-Dep-{}", sanitize_spdx_id(&dep.id));
        packages.push(SpdxPackage {
            spdx_id: dep_id.clone(),
            name: dep.id.clone(),
            version_info: dep.version_req.clone(),
            download_location: "NOASSERTION".to_string(),
            files_analyzed: false,
            license_concluded: "NOASSERTION".to_string(),
            license_declared: "NOASSERTION".to_string(),
            checksums: Vec::new(),
        });
        relationships.push(SpdxRelationship {
            spdx_element_id: root_pkg_id.clone(),
            relationship_type: if dep.optional {
                "OPTIONAL_DEPENDENCY_OF".to_string()
            } else {
                "DEPENDS_ON".to_string()
            },
            related_spdx_element: dep_id,
        });
    }

    SpdxDocument {
        spdx_version: SPDX_VERSION_2_3.to_string(),
        data_license: "CC0-1.0".to_string(),
        spdx_id: "SPDXRef-DOCUMENT".to_string(),
        name: format!("{}@{}", manifest.plugin.id, manifest.plugin.version),
        document_namespace: format!(
            "https://ironside.dev/spdx/{}/{}/{}",
            manifest.plugin.id, manifest.plugin.version, bundle_sha256
        ),
        creation_info: SpdxCreationInfo {
            created: "1970-01-01T00:00:00Z".to_string(),
            creators: vec![format!(
                "Tool: ironside-plugin-spec-{}",
                env!("CARGO_PKG_VERSION")
            )],
        },
        packages,
        relationships,
    }
}

/// Validates structural invariants of an [`SpdxDocument`].
pub fn validate_sbom(doc: &SpdxDocument) -> Result<(), PackagingError> {
    if doc.spdx_version != SPDX_VERSION_2_3 {
        return Err(PackagingError::InvalidSbom {
            reason: format!(
                "expected spdxVersion '{SPDX_VERSION_2_3}', got '{}'",
                doc.spdx_version
            ),
        });
    }
    if doc.data_license != "CC0-1.0" {
        return Err(PackagingError::InvalidSbom {
            reason: format!("expected dataLicense 'CC0-1.0', got '{}'", doc.data_license),
        });
    }
    if doc.spdx_id != "SPDXRef-DOCUMENT" {
        return Err(PackagingError::InvalidSbom {
            reason: format!("expected SPDXID 'SPDXRef-DOCUMENT', got '{}'", doc.spdx_id),
        });
    }
    if doc.packages.is_empty() {
        return Err(PackagingError::InvalidSbom {
            reason: "SBOM must contain at least one package".to_string(),
        });
    }
    if doc.document_namespace.trim().is_empty() {
        return Err(PackagingError::InvalidSbom {
            reason: "documentNamespace must not be empty".to_string(),
        });
    }
    Ok(())
}

fn sanitize_spdx_id(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect()
}
