//! Zero-core-dependency plugin contract source of truth for Ironside.
//!
//! This crate defines:
//! - The canonical WIT contract (`WIT_CONTRACT_SOURCE`, `WIT_PACKAGE_VERSION`)
//! - Declarative plugin manifests, activation events, and validation (`manifest`)
//! - Multi-version host/plugin API compatibility negotiation (`compatibility`)
//! - Deterministic `.ispkg` bundling, SHA-256, OCI Artifact v1.1, SPDX 2.3 SBOM, and SLSA v1.0 provenance (`packaging`)
//! - TUF metadata verification, federated registry indexes, trust tiers, and revocation lists (`supply_chain`)

pub mod abi;
pub mod compatibility;
pub mod error;
pub mod manifest;
pub mod packaging;
pub mod supply_chain;

/// Canonical version of the `ironside:plugin` WIT package embedded in this crate.
pub const WIT_PACKAGE_VERSION: &str = "0.2.0";

/// Raw WIT source for `package ironside:plugin@0.2.0;`.
pub const WIT_CONTRACT_SOURCE: &str = include_str!("../wit/ironside-plugin.wit");

pub use error::{CompatibilityError, ManifestValidationError, PackagingError, SupplyChainError};
