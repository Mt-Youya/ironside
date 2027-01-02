//! Static and hot-reloadable plugin discovery across prioritized root directories.

mod index;
mod scanner;
#[cfg(test)]
mod tests;

pub use index::{DiscoveryDiff, DiscoveryIndex, ShadowedPlugin};
pub use scanner::{
    DiscoveredPlugin, DiscoveryError, DiscoveryScanRoot, DiscoverySource, MANIFEST_FILE_NAME,
    scan_directory, scan_manifest_file,
};
