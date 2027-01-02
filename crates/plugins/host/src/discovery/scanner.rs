//! Filesystem scanner for `ironside-plugin.toml` manifests without compiling Wasm modules.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use ironside_plugin_spec::manifest::PluginManifest;
use ironside_plugin_spec::packaging::sha256_hex;
use serde::{Deserialize, Serialize};

/// Canonical manifest filename scanned in plugin directories.
pub const MANIFEST_FILE_NAME: &str = "ironside-plugin.toml";

/// Origin tier of a discovered plugin, ordered from lowest to highest precedence.
///
/// Precedence order: `DevOverride > Workspace > User > BuiltIn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiscoverySource {
    /// Bundled built-in plugins shipped with the host binary.
    BuiltIn = 0,
    /// Per-user globally installed plugins.
    User = 1,
    /// Workspace-scoped plugins checked into or configured for a project.
    Workspace = 2,
    /// Local developer overrides taking highest precedence.
    DevOverride = 3,
}

impl DiscoverySource {
    /// Numeric priority value where higher values shadow lower values.
    #[must_use]
    pub const fn priority(self) -> u8 {
        self as u8
    }

    /// Stable kebab-case label for diagnostics and snapshots.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BuiltIn => "built-in",
            Self::User => "user",
            Self::Workspace => "workspace",
            Self::DevOverride => "dev-override",
        }
    }
}

impl fmt::Display for DiscoverySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A directory paired with its [`DiscoverySource`] tier for scanning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryScanRoot {
    /// Directory containing either a single plugin manifest or plugin subdirectories.
    pub dir: PathBuf,
    /// Discovery source tier assigned to manifests found under `dir`.
    pub source: DiscoverySource,
}

impl DiscoveryScanRoot {
    /// Creates a new scan root descriptor.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>, source: DiscoverySource) -> Self {
        Self {
            dir: dir.into(),
            source,
        }
    }
}

/// Metadata captured for a single discovered plugin manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscoveredPlugin {
    /// Parsed declarative plugin manifest.
    pub manifest: PluginManifest,
    /// Directory containing the plugin manifest and assets.
    pub root_dir: PathBuf,
    /// Path to the `ironside-plugin.toml` file.
    pub manifest_path: PathBuf,
    /// Origin tier from which this plugin was discovered.
    pub source: DiscoverySource,
    /// Lowercase SHA-256 hex digest of the raw manifest bytes.
    pub manifest_sha256: String,
}

impl DiscoveredPlugin {
    /// Returns the plugin's declared identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.manifest.plugin.id
    }

    /// Returns the plugin's declared SemVer version string.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.manifest.plugin.version
    }
}

/// Errors returned while scanning directories or reading plugin manifests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryError {
    /// Filesystem I/O failure while reading a directory or manifest file.
    Io { path: PathBuf, reason: String },
    /// Failed to decode UTF-8 or parse `ironside-plugin.toml`.
    ManifestParse { path: PathBuf, reason: String },
    /// Manifest declared an empty `plugin.id`.
    EmptyPluginId { path: PathBuf },
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, reason } => {
                write!(f, "discovery I/O error at '{}': {reason}", path.display())
            }
            Self::ManifestParse { path, reason } => {
                write!(
                    f,
                    "failed to parse plugin manifest '{}': {reason}",
                    path.display()
                )
            }
            Self::EmptyPluginId { path } => {
                write!(
                    f,
                    "plugin manifest '{}' has an empty plugin.id",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for DiscoveryError {}

/// Parses a single `ironside-plugin.toml` file into a [`DiscoveredPlugin`].
pub fn scan_manifest_file(
    manifest_path: &Path,
    source: DiscoverySource,
) -> Result<DiscoveredPlugin, DiscoveryError> {
    let raw_bytes = fs::read(manifest_path).map_err(|err| DiscoveryError::Io {
        path: manifest_path.to_path_buf(),
        reason: err.to_string(),
    })?;
    let manifest_sha256 = sha256_hex(&raw_bytes);
    let raw_text = String::from_utf8(raw_bytes).map_err(|err| DiscoveryError::ManifestParse {
        path: manifest_path.to_path_buf(),
        reason: err.to_string(),
    })?;
    let manifest =
        PluginManifest::from_toml(&raw_text).map_err(|err| DiscoveryError::ManifestParse {
            path: manifest_path.to_path_buf(),
            reason: err.to_string(),
        })?;
    if manifest.plugin.id.trim().is_empty() {
        return Err(DiscoveryError::EmptyPluginId {
            path: manifest_path.to_path_buf(),
        });
    }
    let root_dir = manifest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();

    Ok(DiscoveredPlugin {
        manifest,
        root_dir,
        manifest_path: manifest_path.to_path_buf(),
        source,
        manifest_sha256,
    })
}

/// Scans `root` for `ironside-plugin.toml` either directly inside `root` or in direct child directories.
///
/// Missing root directories are treated as empty so optional user/workspace locations do not fail.
/// Entries are returned in deterministic path order.
pub fn scan_directory(
    root: &Path,
    source: DiscoverySource,
) -> Result<Vec<DiscoveredPlugin>, DiscoveryError> {
    if !root.exists() {
        return Ok(Vec::new());
    }

    let mut manifest_paths = Vec::new();
    let direct_manifest = root.join(MANIFEST_FILE_NAME);
    if direct_manifest.is_file() {
        manifest_paths.push(direct_manifest);
    }

    let entries = fs::read_dir(root).map_err(|err| DiscoveryError::Io {
        path: root.to_path_buf(),
        reason: err.to_string(),
    })?;

    let mut child_dirs = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| DiscoveryError::Io {
            path: root.to_path_buf(),
            reason: err.to_string(),
        })?;
        let path = entry.path();
        if path.is_dir() {
            child_dirs.push(path);
        }
    }
    child_dirs.sort();

    for child_dir in child_dirs {
        let candidate = child_dir.join(MANIFEST_FILE_NAME);
        if candidate.is_file() {
            manifest_paths.push(candidate);
        }
    }

    let mut discovered = Vec::with_capacity(manifest_paths.len());
    for manifest_path in manifest_paths {
        discovered.push(scan_manifest_file(&manifest_path, source)?);
    }
    Ok(discovered)
}
