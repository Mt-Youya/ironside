//! Per-plugin isolated KV/Blob sandbox storage with quota enforcement and DevTools snapshots.

mod kv;
mod quota;
#[cfg(test)]
mod tests;

pub use kv::{
    PluginStorageManager, PluginStorageSnapshot, StorageEntrySnapshot, StorageInspectorSnapshot,
};
pub use quota::{StorageError, StorageQuota, StorageUsage, check_write_quota};
