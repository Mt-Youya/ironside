//! Release-artifact zero-residue guard verifying `ironside-debug` is neither linked nor
//! present as symbols/strings when the `debug` feature is disabled (ADR-0019 §2).

use std::fs;
use std::path::Path;
use std::process::Command;

/// Forbidden debug-runtime symbols and environment markers that must not leak into release builds.
pub(crate) const FORBIDDEN_DEBUG_MARKERS: &[&str] = &[
    "ironside_debug::",
    "ironside-debug",
    "IRONSIDE_DEBUG",
    "DebugRingBuffer",
    "flush_to_sinks",
];

/// Result of checking a package's release dependency graph for `ironside-debug` linkage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResidueCheckReport {
    pub(crate) package: String,
    pub(crate) offending_tree_lines: Vec<String>,
}

impl ResidueCheckReport {
    pub(crate) fn is_clean(&self) -> bool {
        self.offending_tree_lines.is_empty()
    }
}

/// Scans `cargo tree` output lines and returns every line referencing `ironside-debug`.
pub(crate) fn find_debug_in_cargo_tree(tree_output: &str) -> Vec<String> {
    tree_output
        .lines()
        .filter(|line| line.contains("ironside-debug"))
        .map(|line| line.trim().to_string())
        .collect()
}

/// Scans raw binary or symbol-dump bytes for forbidden `ironside-debug` markers using zero deps.
pub(crate) fn scan_bytes_for_debug_residue(bytes: &[u8]) -> Vec<&'static str> {
    let mut hits = Vec::new();
    for &marker in FORBIDDEN_DEBUG_MARKERS {
        let needle = marker.as_bytes();
        if !needle.is_empty() && bytes.windows(needle.len()).any(|w| w == needle) {
            hits.push(marker);
        }
    }
    hits
}

/// Scans an on-disk compiled release artifact for any forbidden `ironside-debug` markers.
#[allow(dead_code)]
pub(crate) fn verify_binary_no_debug_residue(
    binary_path: &Path,
) -> Result<Vec<&'static str>, String> {
    let bytes = fs::read(binary_path)
        .map_err(|e| format!("读取 release 产物 `{}` 失败: {e}", binary_path.display()))?;
    let hits = scan_bytes_for_debug_residue(&bytes);
    if !hits.is_empty() {
        return Err(format!(
            "release 产物 `{}` 检测到调试残留符号/字符串: {:?}",
            binary_path.display(),
            hits
        ));
    }
    Ok(hits)
}

/// Verifies via `cargo tree --edges normal` that `package` does not link `ironside-debug`
/// under default features (when `debug` feature is off).
pub(crate) fn verify_package_no_debug_dep(
    root: &Path,
    package: &str,
) -> Result<ResidueCheckReport, String> {
    let output = Command::new("cargo")
        .args([
            "tree",
            "-p",
            package,
            "--edges",
            "normal",
            "--no-dedupe",
            "--locked",
        ])
        .current_dir(root)
        .output()
        .map_err(|e| format!("执行 `cargo tree -p {package}` 失败: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("`cargo tree -p {package}` 失败: {stderr}"));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let offending_tree_lines = find_debug_in_cargo_tree(&stdout);
    let report = ResidueCheckReport {
        package: package.to_string(),
        offending_tree_lines,
    };

    if !report.is_clean() {
        return Err(format!(
            "包 `{package}` 在关闭 `debug` feature 时仍链接了 `ironside-debug`: {:?}",
            report.offending_tree_lines
        ));
    }

    Ok(report)
}

/// Checks all default-release library crates to ensure `ironside-debug` is never linked by default.
pub(crate) fn verify_workspace_release_residue(root: &Path) -> Result<(), String> {
    const RELEASE_PACKAGES: &[&str] = &[
        "ironside-reactivity",
        "ironside-core",
        "ironside-kernel",
        "ironside-engine",
        "ironside-widget",
        "ironside-protocol",
    ];
    for pkg in RELEASE_PACKAGES {
        verify_package_no_debug_dep(root, pkg)?;
    }
    Ok(())
}
