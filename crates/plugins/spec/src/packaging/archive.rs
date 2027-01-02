//! Deterministic `.ispkg` binary bundle format with per-entry and root SHA-256 verification.
//!
//! Wire layout (big-endian):
//! - `0..4`: Magic bytes `b"ISPK"`
//! - `4..6`: Format version `u16` (`1`)
//! - `6..10`: Manifest JSON byte length `u32`
//! - `10..10+manifest_len`: Canonical JSON [`PackageManifest`]
//! - Remaining bytes: Raw file payloads concatenated in lexicographical path order matching
//!   `manifest.entries`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::PackagingError;

use super::{Sha256, sha256_hex};

/// Four-byte magic header identifying an Ironside `.ispkg` bundle.
pub const ISPKG_MAGIC: &[u8; 4] = b"ISPK";

/// Current `.ispkg` binary wire format version.
pub const ISPKG_FORMAT_VERSION: u16 = 1;

const HEADER_LEN: usize = 4 + 2 + 4;

/// Metadata record for a single file stored inside an `.ispkg` bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PackageEntry {
    /// Forward-slash relative path inside the bundle (e.g. `"dist/plugin.wasm"`).
    pub path: String,
    /// Exact payload length in bytes.
    pub size: u64,
    /// Lowercase hex SHA-256 digest of the raw entry bytes.
    pub sha256: String,
    /// Whether the entry carries an executable bit.
    #[serde(default)]
    pub executable: bool,
}

/// Deterministic manifest embedded at the front of an `.ispkg` archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PackageManifest {
    pub format_version: u16,
    pub plugin_id: String,
    pub plugin_version: String,
    pub entries: Vec<PackageEntry>,
    /// Deterministic root SHA-256 over the sorted `(path, size, sha256, executable)` table.
    pub root_sha256: String,
}

/// Unpacked or ready-to-pack `.ispkg` bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IspkgBundle {
    pub manifest: PackageManifest,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl IspkgBundle {
    /// Builds a deterministic [`IspkgBundle`] from a map of relative paths to file payloads.
    pub fn from_files(
        plugin_id: impl Into<String>,
        plugin_version: impl Into<String>,
        files: BTreeMap<String, Vec<u8>>,
    ) -> Result<Self, PackagingError> {
        let mut entries = Vec::with_capacity(files.len());
        for (path, data) in &files {
            validate_entry_path(path)?;
            entries.push(PackageEntry {
                path: path.clone(),
                size: data.len() as u64,
                sha256: sha256_hex(data),
                executable: false,
            });
        }
        let root_sha256 = compute_root_sha256(&entries);
        let manifest = PackageManifest {
            format_version: ISPKG_FORMAT_VERSION,
            plugin_id: plugin_id.into(),
            plugin_version: plugin_version.into(),
            entries,
            root_sha256,
        };
        Ok(Self { manifest, files })
    }

    /// Serializes this bundle into a deterministic `.ispkg` byte stream.
    pub fn pack(&self) -> Result<Vec<u8>, PackagingError> {
        let manifest_bytes =
            serde_json::to_vec(&self.manifest).map_err(|err| PackagingError::JsonError {
                context: "ispkg manifest",
                reason: err.to_string(),
            })?;
        let manifest_len =
            u32::try_from(manifest_bytes.len()).map_err(|_| PackagingError::JsonError {
                context: "ispkg manifest",
                reason: "manifest exceeds u32::MAX bytes".to_string(),
            })?;

        let payload_len: usize = self.files.values().map(Vec::len).sum();
        let mut out = Vec::with_capacity(HEADER_LEN + manifest_bytes.len() + payload_len);
        out.extend_from_slice(ISPKG_MAGIC);
        out.extend_from_slice(&ISPKG_FORMAT_VERSION.to_be_bytes());
        out.extend_from_slice(&manifest_len.to_be_bytes());
        out.extend_from_slice(&manifest_bytes);

        for entry in &self.manifest.entries {
            let data =
                self.files
                    .get(&entry.path)
                    .ok_or_else(|| PackagingError::InvalidEntryPath {
                        path: entry.path.clone(),
                        reason: "manifest entry missing from bundle files map".to_string(),
                    })?;
            out.extend_from_slice(data);
        }

        Ok(out)
    }

    /// Unpacks and cryptographically verifies an `.ispkg` byte stream.
    pub fn unpack(bytes: &[u8]) -> Result<Self, PackagingError> {
        if bytes.len() < HEADER_LEN {
            return Err(PackagingError::TruncatedArchive {
                expected: HEADER_LEN,
                actual: bytes.len(),
            });
        }
        if &bytes[0..4] != ISPKG_MAGIC {
            return Err(PackagingError::InvalidMagic);
        }
        let format_version = u16::from_be_bytes([bytes[4], bytes[5]]);
        if format_version != ISPKG_FORMAT_VERSION {
            return Err(PackagingError::UnsupportedFormatVersion {
                version: format_version,
            });
        }
        let manifest_len = u32::from_be_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as usize;
        let manifest_end =
            HEADER_LEN
                .checked_add(manifest_len)
                .ok_or(PackagingError::TruncatedArchive {
                    expected: usize::MAX,
                    actual: bytes.len(),
                })?;
        if bytes.len() < manifest_end {
            return Err(PackagingError::TruncatedArchive {
                expected: manifest_end,
                actual: bytes.len(),
            });
        }

        let manifest: PackageManifest = serde_json::from_slice(&bytes[HEADER_LEN..manifest_end])
            .map_err(|err| PackagingError::JsonError {
                context: "ispkg manifest",
                reason: err.to_string(),
            })?;
        if manifest.format_version != ISPKG_FORMAT_VERSION {
            return Err(PackagingError::UnsupportedFormatVersion {
                version: manifest.format_version,
            });
        }

        let mut prev_path: Option<&str> = None;
        for entry in &manifest.entries {
            validate_entry_path(&entry.path)?;
            if let Some(prev) = prev_path
                && entry.path.as_str() <= prev
            {
                return Err(PackagingError::NonDeterministicOrder {
                    previous: prev.to_string(),
                    current: entry.path.clone(),
                });
            }
            prev_path = Some(entry.path.as_str());
        }

        let expected_root = compute_root_sha256(&manifest.entries);
        if manifest.root_sha256 != expected_root {
            return Err(PackagingError::ChecksumMismatch {
                target: "manifest.root_sha256".to_string(),
                expected: manifest.root_sha256,
                actual: expected_root,
            });
        }

        let mut cursor = manifest_end;
        let mut files = BTreeMap::new();
        for entry in &manifest.entries {
            let size =
                usize::try_from(entry.size).map_err(|_| PackagingError::TruncatedArchive {
                    expected: usize::MAX,
                    actual: bytes.len(),
                })?;
            let next = cursor
                .checked_add(size)
                .ok_or(PackagingError::TruncatedArchive {
                    expected: usize::MAX,
                    actual: bytes.len(),
                })?;
            if bytes.len() < next {
                return Err(PackagingError::TruncatedArchive {
                    expected: next,
                    actual: bytes.len(),
                });
            }
            let slice = &bytes[cursor..next];
            let actual_hash = sha256_hex(slice);
            if actual_hash != entry.sha256 {
                return Err(PackagingError::ChecksumMismatch {
                    target: entry.path.clone(),
                    expected: entry.sha256.clone(),
                    actual: actual_hash,
                });
            }
            files.insert(entry.path.clone(), slice.to_vec());
            cursor = next;
        }

        if cursor != bytes.len() {
            return Err(PackagingError::TrailingData {
                extra_bytes: bytes.len() - cursor,
            });
        }

        Ok(Self { manifest, files })
    }
}

fn validate_entry_path(path: &str) -> Result<(), PackagingError> {
    if path.is_empty() || path.starts_with('/') || path.ends_with('/') {
        return Err(PackagingError::InvalidEntryPath {
            path: path.to_string(),
            reason: "path must be a non-empty relative path without leading/trailing '/'"
                .to_string(),
        });
    }
    if path.contains('\\') || path.contains('\0') {
        return Err(PackagingError::InvalidEntryPath {
            path: path.to_string(),
            reason: "path must use '/' separators and contain no NUL bytes".to_string(),
        });
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(PackagingError::InvalidEntryPath {
                path: path.to_string(),
                reason: "path must not contain empty, '.', or '..' segments".to_string(),
            });
        }
    }
    Ok(())
}

fn compute_root_sha256(entries: &[PackageEntry]) -> String {
    let mut hasher = Sha256::new();
    for entry in entries {
        hasher.update(entry.path.as_bytes());
        hasher.update(b"\0");
        hasher.update(&entry.size.to_be_bytes());
        hasher.update(entry.sha256.as_bytes());
        hasher.update(&[u8::from(entry.executable)]);
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
