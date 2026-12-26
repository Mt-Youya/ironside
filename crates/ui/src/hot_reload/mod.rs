//! Two-tier development-only hot reload with zero release residue (ADR-0038 §2).
//!
//! - **Level 1 (`assets`, `parsers`, `watcher`)**: watches external theme design tokens, i18n
//!   locale bundles, and vector/image assets and pushes validated updates into reactive `Signal`s
//!   within `<= 50ms` while isolating malformed inputs so last-known-good state stays live.
//! - **Level 2 (`patch`, strictly `#[cfg(all(feature = "hot-reload", debug_assertions))]`)**:
//!   desktop development view-builder jump table (`HotPatchTable`) guarded by deterministic
//!   [`TypeLayoutFingerprint`] verification, falling back cleanly to state-preserving restart
//!   whenever struct layout, alignment, ABI version, or view signature changes.

pub mod assets;
pub(crate) mod parsers;
pub mod patch;
pub mod watcher;

#[cfg(test)]
mod tests;

pub use assets::{
    AssetEntry, AssetHotReloader, AssetKind, AssetRegistry, HotReloadError, PollSummary,
};
pub use parsers::AssetPayload;
pub use patch::{
    HotPatchError, HotPatchOutcome, HotPatchTable, HotPatchableComponent, PatchMismatchReason,
    TypeLayoutFingerprint, ViewBuilderFn,
};
pub use watcher::{DEFAULT_POLL_INTERVAL, FilePollWatcher, MAX_POLL_INTERVAL_BUDGET};

/// Deterministic 64-bit FNV-1a hash used for content change detection and layout fingerprints.
pub(crate) const fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(PRIME);
        i += 1;
    }
    hash
}
