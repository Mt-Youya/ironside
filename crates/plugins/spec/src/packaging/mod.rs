//! Deterministic `.ispkg` bundling, SHA-256, OCI Artifact v1.1, SPDX 2.3 SBOM, and SLSA v1.0 provenance.

mod archive;
mod oci;
mod provenance;
mod sbom;
mod sha256;
#[cfg(test)]
mod tests;

pub use archive::{ISPKG_FORMAT_VERSION, ISPKG_MAGIC, IspkgBundle, PackageEntry, PackageManifest};
pub use oci::{
    OCI_IMAGE_MANIFEST_MEDIA_TYPE, OCI_PLUGIN_CONFIG_MEDIA_TYPE, OCI_PLUGIN_LAYER_MEDIA_TYPE,
    OCI_PROVENANCE_MEDIA_TYPE, OCI_SBOM_MEDIA_TYPE, OciArtifactManifest, OciDescriptor,
};
pub use provenance::{
    IN_TOTO_STATEMENT_TYPE_V1, SLSA_PROVENANCE_PREDICATE_TYPE_V1, SlsaBuildDefinition, SlsaBuilder,
    SlsaLevel, SlsaPredicate, SlsaProvenanceStatement, SlsaRunDetails, SlsaSubject,
    validate_provenance,
};
pub use sbom::{
    SPDX_VERSION_2_3, SpdxChecksum, SpdxCreationInfo, SpdxDocument, SpdxPackage, SpdxRelationship,
    generate_minimal_sbom, validate_sbom,
};
pub use sha256::{Sha256, sha256, sha256_hex};
