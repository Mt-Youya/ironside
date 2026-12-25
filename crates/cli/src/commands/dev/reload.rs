//! Script-free, Action-Log-backed State-Preserving Dev Reload snapshots for `is dev` (Ticket 08).
//!
//! Strictly limited to development builds; `--release` and `is package` strip all dev reload hooks.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Deterministic snapshot persisted across `is dev` incremental rebuild restarts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DevReloadSnapshot {
    pub schema_version: u32,
    pub kernel_revision: u64,
    pub active_route: String,
    pub scroll_offset_y: f32,
    pub draft_text: String,
    pub action_log_tail: Vec<Value>,
}

impl Default for DevReloadSnapshot {
    fn default() -> Self {
        Self {
            schema_version: 1,
            kernel_revision: 0,
            active_route: "today".to_string(),
            scroll_offset_y: 0.0,
            draft_text: String::new(),
            action_log_tail: Vec::new(),
        }
    }
}

/// Atomically writes `snapshot` to `path` via a sibling temporary file + rename.
pub fn save_reload_snapshot(path: &Path, snapshot: &DevReloadSnapshot) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create dev-reload parent dir failed: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(snapshot)
        .map_err(|e| format!("serialize dev-reload snapshot failed: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &bytes).map_err(|e| format!("write temp dev-reload snapshot failed: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("commit dev-reload snapshot failed: {e}"))?;
    Ok(())
}

/// Loads and validates a persisted [`DevReloadSnapshot`] on dev-mode restart.
pub fn load_reload_snapshot(path: &Path) -> Result<Option<DevReloadSnapshot>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let raw =
        fs::read_to_string(path).map_err(|e| format!("read dev-reload snapshot failed: {e}"))?;
    let snap: DevReloadSnapshot =
        serde_json::from_str(&raw).map_err(|e| format!("parse dev-reload snapshot failed: {e}"))?;
    if snap.schema_version != 1 {
        return Err(format!(
            "unsupported dev-reload snapshot schema_version: {}",
            snap.schema_version
        ));
    }
    Ok(Some(snap))
}
