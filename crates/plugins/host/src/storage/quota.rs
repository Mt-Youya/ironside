//! Storage quota limits, usage accounting, and pre-write quota validation.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Per-plugin storage budget enforced before every write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageQuota {
    /// Maximum aggregate value bytes stored across all keys for one plugin.
    pub max_total_bytes: u64,
    /// Maximum value size in bytes for a single key.
    pub max_entry_bytes: u64,
    /// Maximum number of distinct keys stored for one plugin.
    pub max_entries: usize,
}

impl StorageQuota {
    /// Creates a quota with explicit total, per-entry, and entry-count limits.
    #[must_use]
    pub const fn new(max_total_bytes: u64, max_entry_bytes: u64, max_entries: usize) -> Self {
        Self {
            max_total_bytes,
            max_entry_bytes,
            max_entries,
        }
    }

    /// Creates a quota from a total byte budget, clamping `max_entry_bytes` to `max_total_bytes`.
    #[must_use]
    pub const fn from_total_bytes(max_total_bytes: u64) -> Self {
        Self {
            max_total_bytes,
            max_entry_bytes: max_total_bytes,
            max_entries: 1024,
        }
    }
}

impl Default for StorageQuota {
    fn default() -> Self {
        Self {
            max_total_bytes: 16 * 1024 * 1024,
            max_entry_bytes: 1024 * 1024,
            max_entries: 1024,
        }
    }
}

/// Current storage consumption for a single plugin namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StorageUsage {
    /// Aggregate bytes currently stored across all entries.
    pub total_bytes: u64,
    /// Number of stored key-value entries.
    pub entry_count: usize,
}

/// Errors returned by [`crate::storage::PluginStorageManager`] and quota checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    /// Plugin identifier was empty or contained unsafe path characters.
    InvalidPluginId { plugin_id: String },
    /// Storage key was empty or invalid.
    InvalidKey { key: String, reason: String },
    /// Single value exceeded `quota.max_entry_bytes`.
    EntryTooLarge {
        plugin_id: String,
        key: String,
        size_bytes: u64,
        max_entry_bytes: u64,
    },
    /// Aggregate bytes after write would exceed `quota.max_total_bytes`.
    QuotaExceeded {
        plugin_id: String,
        projected_bytes: u64,
        max_total_bytes: u64,
    },
    /// Inserting a new key would exceed `quota.max_entries`.
    TooManyEntries {
        plugin_id: String,
        max_entries: usize,
    },
    /// Persistent filesystem I/O failure.
    Io { path: PathBuf, reason: String },
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPluginId { plugin_id } => {
                write!(f, "invalid storage plugin id '{plugin_id}'")
            }
            Self::InvalidKey { key, reason } => {
                write!(f, "invalid storage key '{key}': {reason}")
            }
            Self::EntryTooLarge {
                plugin_id,
                key,
                size_bytes,
                max_entry_bytes,
            } => write!(
                f,
                "storage entry '{key}' for plugin '{plugin_id}' ({size_bytes} bytes) exceeds max_entry_bytes ({max_entry_bytes})"
            ),
            Self::QuotaExceeded {
                plugin_id,
                projected_bytes,
                max_total_bytes,
            } => write!(
                f,
                "storage write for plugin '{plugin_id}' would use {projected_bytes} bytes, exceeding max_total_bytes ({max_total_bytes})"
            ),
            Self::TooManyEntries {
                plugin_id,
                max_entries,
            } => write!(
                f,
                "storage write for plugin '{plugin_id}' exceeds max_entries ({max_entries})"
            ),
            Self::Io { path, reason } => {
                write!(f, "storage I/O error at '{}': {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for StorageError {}

/// Validates a write against `quota` and returns the projected [`StorageUsage`] on success.
pub fn check_write_quota(
    plugin_id: &str,
    key: &str,
    new_len: u64,
    existing_len: Option<u64>,
    current: StorageUsage,
    quota: StorageQuota,
) -> Result<StorageUsage, StorageError> {
    if new_len > quota.max_entry_bytes {
        return Err(StorageError::EntryTooLarge {
            plugin_id: plugin_id.to_string(),
            key: key.to_string(),
            size_bytes: new_len,
            max_entry_bytes: quota.max_entry_bytes,
        });
    }

    let next_entry_count = if existing_len.is_some() {
        current.entry_count
    } else {
        let next = current.entry_count.saturating_add(1);
        if next > quota.max_entries {
            return Err(StorageError::TooManyEntries {
                plugin_id: plugin_id.to_string(),
                max_entries: quota.max_entries,
            });
        }
        next
    };

    let base_bytes = current
        .total_bytes
        .saturating_sub(existing_len.unwrap_or(0));
    let projected_bytes = base_bytes.saturating_add(new_len);
    if projected_bytes > quota.max_total_bytes {
        return Err(StorageError::QuotaExceeded {
            plugin_id: plugin_id.to_string(),
            projected_bytes,
            max_total_bytes: quota.max_total_bytes,
        });
    }

    Ok(StorageUsage {
        total_bytes: projected_bytes,
        entry_count: next_entry_count,
    })
}
