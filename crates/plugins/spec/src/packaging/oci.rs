//! OCI Artifact v1.1 media-type constants and manifest descriptor models.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::PackagingError;

/// OCI Image Manifest v1 media type.
pub const OCI_IMAGE_MANIFEST_MEDIA_TYPE: &str = "application/vnd.oci.image.manifest.v1+json";

/// Ironside plugin OCI config blob media type.
pub const OCI_PLUGIN_CONFIG_MEDIA_TYPE: &str = "application/vnd.ironside.plugin.config.v1+json";

/// Ironside plugin `.ispkg` OCI layer media type.
pub const OCI_PLUGIN_LAYER_MEDIA_TYPE: &str = "application/vnd.ironside.plugin.bundle.v1.ispkg";

/// SPDX 2.3 JSON SBOM OCI artifact media type.
pub const OCI_SBOM_MEDIA_TYPE: &str = "application/spdx+json";

/// SLSA in-toto provenance attestation OCI artifact media type.
pub const OCI_PROVENANCE_MEDIA_TYPE: &str = "application/vnd.in-toto+json";

/// OCI Content Descriptor referencing a content-addressable blob.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OciDescriptor {
    pub media_type: String,
    pub digest: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub annotations: BTreeMap<String, String>,
}

impl OciDescriptor {
    /// Creates an [`OciDescriptor`] with a `"sha256:<hex>"` digest.
    #[must_use]
    pub fn sha256(media_type: impl Into<String>, sha256_hex: &str, size: u64) -> Self {
        Self {
            media_type: media_type.into(),
            digest: format!("sha256:{sha256_hex}"),
            size,
            annotations: BTreeMap::new(),
        }
    }

    /// Validates that `digest` follows `"sha256:<64-lowercase-hex>"`.
    pub fn validate_digest(&self) -> Result<(), PackagingError> {
        let Some(hex) = self.digest.strip_prefix("sha256:") else {
            return Err(PackagingError::InvalidDigest {
                digest: self.digest.clone(),
                reason: "expected 'sha256:<64-hex>' prefix".to_string(),
            });
        };
        if hex.len() != 64 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(PackagingError::InvalidDigest {
                digest: self.digest.clone(),
                reason: "digest must contain exactly 64 lowercase hexadecimal characters"
                    .to_string(),
            });
        }
        Ok(())
    }
}

/// OCI Artifact v1.1 manifest describing a distributed Ironside plugin bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OciArtifactManifest {
    pub schema_version: u32,
    pub media_type: String,
    pub artifact_type: String,
    pub config: OciDescriptor,
    pub layers: Vec<OciDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<OciDescriptor>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub annotations: BTreeMap<String, String>,
}

impl OciArtifactManifest {
    /// Constructs an OCI v1.1 manifest for an Ironside plugin config + `.ispkg` layer.
    #[must_use]
    pub fn new(config: OciDescriptor, layers: Vec<OciDescriptor>) -> Self {
        Self {
            schema_version: 2,
            media_type: OCI_IMAGE_MANIFEST_MEDIA_TYPE.to_string(),
            artifact_type: OCI_PLUGIN_LAYER_MEDIA_TYPE.to_string(),
            config,
            layers,
            subject: None,
            annotations: BTreeMap::new(),
        }
    }

    /// Validates all embedded descriptors in the OCI manifest.
    pub fn validate(&self) -> Result<(), PackagingError> {
        self.config.validate_digest()?;
        for layer in &self.layers {
            layer.validate_digest()?;
        }
        if let Some(subject) = &self.subject {
            subject.validate_digest()?;
        }
        Ok(())
    }
}
