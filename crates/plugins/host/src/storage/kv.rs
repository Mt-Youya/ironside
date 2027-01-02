//! Isolated per-plugin KV/Blob sandbox storage with optional disk persistence and inspector snapshots.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ironside_plugin_spec::packaging::sha256_hex;
use serde::{Deserialize, Serialize};

use super::quota::{StorageError, StorageQuota, StorageUsage, check_write_quota};

const BLOB_EXTENSION: &str = ".blob";

/// Read-only metadata snapshot for a single KV/Blob entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageEntrySnapshot {
    /// Logical key within the plugin namespace.
    pub key: String,
    /// Value payload size in bytes.
    pub size_bytes: u64,
    /// Lowercase SHA-256 hex digest of the stored bytes.
    pub sha256: String,
}

/// Read-only storage snapshot for a single plugin namespace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginStorageSnapshot {
    /// Owning plugin identifier.
    pub plugin_id: String,
    /// Active quota enforced on this plugin namespace.
    pub quota: StorageQuota,
    /// Current byte and entry usage.
    pub usage: StorageUsage,
    /// Deterministic sorted list of stored entry descriptors.
    pub entries: Vec<StorageEntrySnapshot>,
}

/// Pure-data read-only snapshot ready to feed DevTools `StorageInspectorProvider`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageInspectorSnapshot {
    /// Optional disk directory backing persistent storage (`None` for pure in-memory mode).
    pub persistent_root: Option<PathBuf>,
    /// Number of plugin namespaces tracked.
    pub total_plugins: usize,
    /// Aggregate entry count across all plugins.
    pub total_entries: usize,
    /// Aggregate bytes stored across all plugins.
    pub total_bytes: u64,
    /// Per-plugin snapshots in deterministic plugin ID order.
    pub plugins: Vec<PluginStorageSnapshot>,
}

#[derive(Debug, Clone)]
struct PluginNamespace {
    quota: StorageQuota,
    entries: BTreeMap<String, Vec<u8>>,
    usage: StorageUsage,
}

impl PluginNamespace {
    fn new(quota: StorageQuota) -> Self {
        Self {
            quota,
            entries: BTreeMap::new(),
            usage: StorageUsage::default(),
        }
    }
}

/// Sandbox KV/Blob storage manager strictly isolated by `plugin_id`.
#[derive(Debug, Clone)]
pub struct PluginStorageManager {
    default_quota: StorageQuota,
    persistent_root: Option<PathBuf>,
    namespaces: BTreeMap<String, PluginNamespace>,
}

impl Default for PluginStorageManager {
    fn default() -> Self {
        Self::in_memory(StorageQuota::default())
    }
}

impl PluginStorageManager {
    /// Creates an in-memory storage manager with `default_quota` applied to new namespaces.
    #[must_use]
    pub fn in_memory(default_quota: StorageQuota) -> Self {
        Self {
            default_quota,
            persistent_root: None,
            namespaces: BTreeMap::new(),
        }
    }

    /// Creates a disk-backed storage manager rooted at `root`, loading any existing persisted entries.
    pub fn with_persistent_dir(
        root: impl Into<PathBuf>,
        default_quota: StorageQuota,
    ) -> Result<Self, StorageError> {
        let root = root.into();
        fs::create_dir_all(&root).map_err(|err| StorageError::Io {
            path: root.clone(),
            reason: err.to_string(),
        })?;

        let mut manager = Self {
            default_quota,
            persistent_root: Some(root.clone()),
            namespaces: BTreeMap::new(),
        };
        manager.load_from_disk(&root)?;
        Ok(manager)
    }

    /// Configures a custom [`StorageQuota`] for `plugin_id`.
    pub fn set_plugin_quota(
        &mut self,
        plugin_id: impl Into<String>,
        quota: StorageQuota,
    ) -> Result<(), StorageError> {
        let plugin_id = plugin_id.into();
        validate_plugin_id(&plugin_id)?;
        let ns = self
            .namespaces
            .entry(plugin_id)
            .or_insert_with(|| PluginNamespace::new(quota));
        ns.quota = quota;
        Ok(())
    }

    /// Writes `value` under `(plugin_id, key)` after enforcing the plugin's [`StorageQuota`].
    pub fn put(&mut self, plugin_id: &str, key: &str, value: &[u8]) -> Result<(), StorageError> {
        validate_plugin_id(plugin_id)?;
        validate_key(key)?;

        let default_quota = self.default_quota;
        let persistent_root = self.persistent_root.clone();
        let ns = self
            .namespaces
            .entry(plugin_id.to_string())
            .or_insert_with(|| PluginNamespace::new(default_quota));

        let existing_len = ns.entries.get(key).map(|bytes| bytes.len() as u64);
        let next_usage = check_write_quota(
            plugin_id,
            key,
            value.len() as u64,
            existing_len,
            ns.usage,
            ns.quota,
        )?;

        if let Some(root) = persistent_root {
            let plugin_dir = root.join(plugin_id);
            fs::create_dir_all(&plugin_dir).map_err(|err| StorageError::Io {
                path: plugin_dir.clone(),
                reason: err.to_string(),
            })?;
            let blob_path = entry_blob_path(&plugin_dir, key);
            fs::write(&blob_path, value).map_err(|err| StorageError::Io {
                path: blob_path,
                reason: err.to_string(),
            })?;
        }

        ns.entries.insert(key.to_string(), value.to_vec());
        ns.usage = next_usage;
        Ok(())
    }

    /// Reads the stored bytes for `(plugin_id, key)`, if present.
    #[must_use]
    pub fn get(&self, plugin_id: &str, key: &str) -> Option<&[u8]> {
        self.namespaces
            .get(plugin_id)
            .and_then(|ns| ns.entries.get(key))
            .map(Vec::as_slice)
    }

    /// Deletes `(plugin_id, key)`, returning `true` if the key existed.
    pub fn delete(&mut self, plugin_id: &str, key: &str) -> Result<bool, StorageError> {
        validate_plugin_id(plugin_id)?;
        validate_key(key)?;

        let Some(ns) = self.namespaces.get_mut(plugin_id) else {
            return Ok(false);
        };
        let Some(removed) = ns.entries.remove(key) else {
            return Ok(false);
        };

        ns.usage.total_bytes = ns.usage.total_bytes.saturating_sub(removed.len() as u64);
        ns.usage.entry_count = ns.usage.entry_count.saturating_sub(1);

        if let Some(root) = &self.persistent_root {
            let blob_path = entry_blob_path(&root.join(plugin_id), key);
            if blob_path.exists() {
                fs::remove_file(&blob_path).map_err(|err| StorageError::Io {
                    path: blob_path,
                    reason: err.to_string(),
                })?;
            }
        }
        Ok(true)
    }

    /// Lists all keys currently stored in `plugin_id`'s namespace in sorted order.
    #[must_use]
    pub fn list_keys(&self, plugin_id: &str) -> Vec<String> {
        self.namespaces
            .get(plugin_id)
            .map(|ns| ns.entries.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Returns the current [`StorageUsage`] for `plugin_id`.
    #[must_use]
    pub fn usage(&self, plugin_id: &str) -> StorageUsage {
        self.namespaces
            .get(plugin_id)
            .map_or_else(StorageUsage::default, |ns| ns.usage)
    }

    /// Purges all in-memory and on-disk data for `plugin_id` (used on plugin uninstall).
    ///
    /// Returns `true` if any in-memory namespace or disk directory was removed.
    pub fn purge_plugin(&mut self, plugin_id: &str) -> Result<bool, StorageError> {
        validate_plugin_id(plugin_id)?;
        let mut removed = self.namespaces.remove(plugin_id).is_some();

        if let Some(root) = &self.persistent_root {
            let plugin_dir = root.join(plugin_id);
            if plugin_dir.exists() {
                fs::remove_dir_all(&plugin_dir).map_err(|err| StorageError::Io {
                    path: plugin_dir,
                    reason: err.to_string(),
                })?;
                removed = true;
            }
        }
        Ok(removed)
    }

    /// Produces a pure-data read-only snapshot suitable for DevTools `StorageInspectorProvider`.
    #[must_use]
    pub fn inspect_snapshot(&self) -> StorageInspectorSnapshot {
        let mut total_entries = 0usize;
        let mut total_bytes = 0u64;
        let mut plugins = Vec::with_capacity(self.namespaces.len());

        for (plugin_id, ns) in &self.namespaces {
            total_entries += ns.usage.entry_count;
            total_bytes += ns.usage.total_bytes;

            let entries = ns
                .entries
                .iter()
                .map(|(key, bytes)| StorageEntrySnapshot {
                    key: key.clone(),
                    size_bytes: bytes.len() as u64,
                    sha256: sha256_hex(bytes),
                })
                .collect();

            plugins.push(PluginStorageSnapshot {
                plugin_id: plugin_id.clone(),
                quota: ns.quota,
                usage: ns.usage,
                entries,
            });
        }

        StorageInspectorSnapshot {
            persistent_root: self.persistent_root.clone(),
            total_plugins: plugins.len(),
            total_entries,
            total_bytes,
            plugins,
        }
    }

    fn load_from_disk(&mut self, root: &Path) -> Result<(), StorageError> {
        let dir_entries = fs::read_dir(root).map_err(|err| StorageError::Io {
            path: root.to_path_buf(),
            reason: err.to_string(),
        })?;

        let mut plugin_dirs = Vec::new();
        for entry in dir_entries {
            let entry = entry.map_err(|err| StorageError::Io {
                path: root.to_path_buf(),
                reason: err.to_string(),
            })?;
            let path = entry.path();
            if path.is_dir() {
                plugin_dirs.push(path);
            }
        }
        plugin_dirs.sort();

        for plugin_dir in plugin_dirs {
            let Some(plugin_id) = plugin_dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if validate_plugin_id(plugin_id).is_err() {
                continue;
            }

            let mut ns = PluginNamespace::new(self.default_quota);
            let files = fs::read_dir(&plugin_dir).map_err(|err| StorageError::Io {
                path: plugin_dir.clone(),
                reason: err.to_string(),
            })?;

            for file in files {
                let file = file.map_err(|err| StorageError::Io {
                    path: plugin_dir.clone(),
                    reason: err.to_string(),
                })?;
                let file_path = file.path();
                let Some(file_name) = file_path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let Some(encoded_key) = file_name.strip_suffix(BLOB_EXTENSION) else {
                    continue;
                };
                let Some(key) = decode_hex_string(encoded_key) else {
                    continue;
                };
                let bytes = fs::read(&file_path).map_err(|err| StorageError::Io {
                    path: file_path,
                    reason: err.to_string(),
                })?;
                ns.usage.total_bytes = ns.usage.total_bytes.saturating_add(bytes.len() as u64);
                ns.usage.entry_count += 1;
                ns.entries.insert(key, bytes);
            }

            self.namespaces.insert(plugin_id.to_string(), ns);
        }
        Ok(())
    }
}

fn validate_plugin_id(plugin_id: &str) -> Result<(), StorageError> {
    if plugin_id.trim().is_empty()
        || plugin_id.contains('/')
        || plugin_id.contains('\\')
        || plugin_id.contains("..")
        || plugin_id.contains('\0')
    {
        return Err(StorageError::InvalidPluginId {
            plugin_id: plugin_id.to_string(),
        });
    }
    Ok(())
}

fn validate_key(key: &str) -> Result<(), StorageError> {
    if key.is_empty() {
        return Err(StorageError::InvalidKey {
            key: key.to_string(),
            reason: "storage key must not be empty".to_string(),
        });
    }
    if key.contains('\0') {
        return Err(StorageError::InvalidKey {
            key: key.to_string(),
            reason: "storage key must not contain NUL byte".to_string(),
        });
    }
    Ok(())
}

fn entry_blob_path(plugin_dir: &Path, key: &str) -> PathBuf {
    plugin_dir.join(format!("{}{BLOB_EXTENSION}", encode_hex(key.as_bytes())))
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex_string(encoded: &str) -> Option<String> {
    if encoded.len() % 2 != 0 {
        return None;
    }
    let raw = encoded.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks_exact(2) {
        let hi = decode_nibble(pair[0])?;
        let lo = decode_nibble(pair[1])?;
        bytes.push((hi << 4) | lo);
    }
    String::from_utf8(bytes).ok()
}

fn decode_nibble(ch: u8) -> Option<u8> {
    match ch {
        b'0'..=b'9' => Some(ch - b'0'),
        b'a'..=b'f' => Some(ch - b'a' + 10),
        b'A'..=b'F' => Some(ch - b'A' + 10),
        _ => None,
    }
}
