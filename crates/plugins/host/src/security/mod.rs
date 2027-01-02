//! Supply-chain security verification: TUF anti-rollback guard, SLSA/SPDX/revocation gate.

mod checks;
#[cfg(test)]
mod tests;
pub mod tuf_guard;
pub mod verifier;

pub use tuf_guard::{TufMetadataBundle, TufStateStore, TufVerificationGuard, TufVerifiedTarget};
pub use verifier::{
    CapabilityRiskReport, LicensePolicy, PackageVerifier, SecurityPolicy, TufVerificationContext,
    VerificationCheck, VerificationInput, VerificationReport,
};
