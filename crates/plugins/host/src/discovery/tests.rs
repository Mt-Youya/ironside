//! Unit tests for plugin discovery scanning, priority shadowing, and hot-discovery diffing.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    DiscoveryError, DiscoveryIndex, DiscoveryScanRoot, DiscoverySource, MANIFEST_FILE_NAME,
    scan_directory,
};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ironside-plugins-discovery-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test directory");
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

fn write_manifest(dir: &Path, id: &str, version: &str) -> PathBuf {
    fs::create_dir_all(dir).expect("create plugin dir");
    let manifest_path = dir.join(MANIFEST_FILE_NAME);
    let content = format!(
        r#"[plugin]
id = "{id}"
name = "Plugin {id}"
version = "{version}"
api_version = "^0.2.0"
runtime = "wasm"
entry = "plugin.wasm"
"#
    );
    fs::write(&manifest_path, content).expect("write manifest");
    manifest_path
}

#[test]
fn source_precedence_matches_expected_order() {
    assert!(DiscoverySource::DevOverride > DiscoverySource::Workspace);
    assert!(DiscoverySource::Workspace > DiscoverySource::User);
    assert!(DiscoverySource::User > DiscoverySource::BuiltIn);
    assert_eq!(DiscoverySource::DevOverride.priority(), 3);
    assert_eq!(DiscoverySource::BuiltIn.priority(), 0);
}

#[test]
fn scan_roots_deduplicates_by_priority_and_tracks_shadowed_entries() {
    let temp = TempDirGuard::new("precedence");
    let builtin_dir = temp.path().join("builtin");
    let user_dir = temp.path().join("user");
    let workspace_dir = temp.path().join("workspace");
    let dev_dir = temp.path().join("dev");

    write_manifest(&builtin_dir.join("alpha"), "dev.ironside.alpha", "1.0.0");
    write_manifest(&user_dir.join("alpha"), "dev.ironside.alpha", "1.1.0");
    write_manifest(&workspace_dir.join("alpha"), "dev.ironside.alpha", "1.2.0");
    let dev_manifest = write_manifest(&dev_dir.join("alpha"), "dev.ironside.alpha", "1.3.0");
    write_manifest(&builtin_dir.join("beta"), "dev.ironside.beta", "0.5.0");

    let index = DiscoveryIndex::scan_roots(&[
        DiscoveryScanRoot::new(&builtin_dir, DiscoverySource::BuiltIn),
        DiscoveryScanRoot::new(&user_dir, DiscoverySource::User),
        DiscoveryScanRoot::new(&workspace_dir, DiscoverySource::Workspace),
        DiscoveryScanRoot::new(&dev_dir, DiscoverySource::DevOverride),
    ])
    .expect("scan roots");

    assert_eq!(index.len(), 2);
    let alpha = index.get("dev.ironside.alpha").expect("alpha active");
    assert_eq!(alpha.source, DiscoverySource::DevOverride);
    assert_eq!(alpha.version(), "1.3.0");
    assert_eq!(alpha.manifest_path, dev_manifest);
    assert_eq!(alpha.manifest_sha256.len(), 64);

    let shadowed = index.shadowed_for("dev.ironside.alpha");
    assert_eq!(shadowed.len(), 3);
    assert_eq!(shadowed[0].plugin.source, DiscoverySource::BuiltIn);
    assert_eq!(shadowed[1].plugin.source, DiscoverySource::User);
    assert_eq!(shadowed[2].plugin.source, DiscoverySource::Workspace);

    let beta = index.get("dev.ironside.beta").expect("beta active");
    assert_eq!(beta.source, DiscoverySource::BuiltIn);
    assert!(index.shadowed_for("dev.ironside.beta").is_empty());
}

#[test]
fn diff_reports_added_updated_and_removed_plugins() {
    let temp = TempDirGuard::new("diff");
    let root = temp.path().join("plugins");

    write_manifest(&root.join("alpha"), "dev.ironside.alpha", "1.0.0");
    write_manifest(&root.join("beta"), "dev.ironside.beta", "1.0.0");

    let roots = [DiscoveryScanRoot::new(&root, DiscoverySource::Workspace)];
    let before = DiscoveryIndex::scan_roots(&roots).expect("initial scan");

    // Update alpha, remove beta, add gamma.
    write_manifest(&root.join("alpha"), "dev.ironside.alpha", "1.1.0");
    fs::remove_dir_all(root.join("beta")).expect("remove beta");
    write_manifest(&root.join("gamma"), "dev.ironside.gamma", "0.1.0");

    let after = DiscoveryIndex::scan_roots(&roots).expect("second scan");
    let diff = before.diff(&after);

    assert!(!diff.is_empty());
    assert_eq!(diff.added.len(), 1);
    assert_eq!(diff.added[0].id(), "dev.ironside.gamma");
    assert_eq!(diff.updated.len(), 1);
    assert_eq!(diff.updated[0].id(), "dev.ironside.alpha");
    assert_eq!(diff.updated[0].version(), "1.1.0");
    assert_eq!(diff.removed, vec!["dev.ironside.beta".to_string()]);

    let empty_diff = after.diff(&after);
    assert!(empty_diff.is_empty());
}

#[test]
fn missing_directory_scans_cleanly_as_empty_and_invalid_toml_errors() {
    let temp = TempDirGuard::new("errors");
    let missing = temp.path().join("does-not-exist");
    let empty = scan_directory(&missing, DiscoverySource::User).expect("missing dir ok");
    assert!(empty.is_empty());

    let broken = temp.path().join("broken");
    fs::create_dir_all(&broken).expect("create broken dir");
    fs::write(broken.join(MANIFEST_FILE_NAME), "not valid [toml").expect("write broken toml");

    let err = scan_directory(&broken, DiscoverySource::Workspace).unwrap_err();
    assert!(matches!(err, DiscoveryError::ManifestParse { .. }));
}
