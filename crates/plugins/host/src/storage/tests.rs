//! Unit tests for isolated plugin KV/Blob storage, quota enforcement, persistence, and snapshots.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{PluginStorageManager, StorageError, StorageQuota};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ironside-plugins-storage-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp storage dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn isolates_namespaces_and_enforces_entry_total_and_count_quotas() {
    let mut storage = PluginStorageManager::in_memory(StorageQuota::new(10, 6, 2));

    storage.put("plugin.a", "k1", b"12345").expect("put k1");
    storage.put("plugin.b", "k1", b"abcde").expect("put b k1");

    // Strict isolation between plugins.
    assert_eq!(storage.get("plugin.a", "k1"), Some(b"12345".as_slice()));
    assert_eq!(storage.get("plugin.b", "k1"), Some(b"abcde".as_slice()));

    // Exceeds max_entry_bytes (7 > 6).
    let err = storage.put("plugin.a", "big", b"1234567").unwrap_err();
    assert!(matches!(err, StorageError::EntryTooLarge { .. }));

    // Exceeds max_total_bytes (5 + 6 = 11 > 10).
    let err = storage.put("plugin.a", "k2", b"123456").unwrap_err();
    assert!(matches!(err, StorageError::QuotaExceeded { .. }));

    // Fits within quota (5 + 5 = 10, 2 entries).
    storage.put("plugin.a", "k2", b"67890").expect("put k2");

    // Exceeds max_entries (3 > 2).
    let err = storage.put("plugin.a", "k3", b"").unwrap_err();
    assert!(matches!(err, StorageError::TooManyEntries { .. }));

    // Overwriting existing key recalculates quota accurately.
    storage.put("plugin.a", "k1", b"12").expect("overwrite k1");
    assert_eq!(storage.usage("plugin.a").total_bytes, 7);
    assert_eq!(storage.usage("plugin.a").entry_count, 2);
}

#[test]
fn persists_reloads_purges_and_produces_inspector_snapshot() {
    let temp = TempDirGuard::new("persist");
    let quota = StorageQuota::new(1024, 512, 16);

    {
        let mut storage =
            PluginStorageManager::with_persistent_dir(temp.path(), quota).expect("open storage");
        storage
            .put("dev.ironside.notes", "folder/note:1", b"hello ironside")
            .expect("put note");
        storage
            .put("dev.ironside.cache", "index", b"\x00\x01\x02")
            .expect("put cache");

        let snapshot = storage.inspect_snapshot();
        assert_eq!(snapshot.total_plugins, 2);
        assert_eq!(snapshot.total_entries, 2);
        assert_eq!(snapshot.total_bytes, 17);
        assert_eq!(snapshot.plugins[0].plugin_id, "dev.ironside.cache");
        assert_eq!(snapshot.plugins[1].plugin_id, "dev.ironside.notes");
        assert_eq!(snapshot.plugins[1].entries[0].sha256.len(), 64);
    }

    // Re-open from disk and verify data survived.
    let mut reloaded =
        PluginStorageManager::with_persistent_dir(temp.path(), quota).expect("reload storage");
    assert_eq!(
        reloaded.get("dev.ironside.notes", "folder/note:1"),
        Some(b"hello ironside".as_slice())
    );
    assert_eq!(
        reloaded.get("dev.ironside.cache", "index"),
        Some(b"\x00\x01\x02".as_slice())
    );

    // Purge removes both memory and disk directory.
    assert!(
        reloaded
            .purge_plugin("dev.ironside.notes")
            .expect("purge notes")
    );
    assert!(
        reloaded
            .get("dev.ironside.notes", "folder/note:1")
            .is_none()
    );
    assert!(!temp.path().join("dev.ironside.notes").exists());
    assert!(temp.path().join("dev.ironside.cache").exists());
}
