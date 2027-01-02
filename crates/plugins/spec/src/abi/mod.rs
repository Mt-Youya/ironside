//! Core-Schema-compatible plugin ABI types (`PluginManifest`, `LazyPluginManifest`,
//! `ActivationEvent`, `PluginRuntimeType`, and supply-chain wire DTOs) shared with
//! `ironside-protocol`, `ironside-plugin-pdk`, and `ironside-plugins`.

pub mod manifest;
pub mod supply_chain;

pub const WIT_EXT_V1_SOURCE: &str = include_str!("../../wit/ironside-ext.wit");

pub use manifest::{
    ActivationEvent, LazyPluginManifest, PluginContribution, PluginDependency, PluginInfo,
    PluginManifest, PluginRuntimeType, PluginTrustTier,
};
pub use supply_chain::{
    CryptographicSignature, RevokedPluginEntry, SlsaBuildDefinition, SlsaProvenancePredicate,
    SlsaProvenanceStatement, SlsaResourceDescriptor, SlsaRunDetails, SlsaSubject, SpdxPackage,
    SpdxSbomDocument, TufRoleKeys, TufRootMetadata, TufSigned, TufTargetEntry, TufTargetsMetadata,
};
