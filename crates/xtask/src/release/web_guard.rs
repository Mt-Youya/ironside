//! Production zero Web-DOM / zero WebView guard (ADR-0024 §1, ADR-0026 §2).
//!
//! Ensures six native production targets never pull browser DOM / WebView crates into their
//! dependency graphs and never ship `.html`/`.css`/`.js`/`.wasm` browser runtime glue in staged
//! application packages.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Forbidden browser DOM / WebView crate prefixes that must not appear in production native builds.
pub(crate) const FORBIDDEN_WEB_DOM_DEPS: &[&str] = &[
    "web-sys ",
    "wasm-bindgen ",
    "wasm-bindgen-futures ",
    "js-sys ",
    "wry ",
    "webkit2gtk ",
    "webview2-com ",
    "tauri-runtime-wry ",
];

/// Forbidden browser-runtime artifact extensions in native six-platform staged package outputs.
pub(crate) const FORBIDDEN_WEB_ARTIFACT_EXTENSIONS: &[&str] =
    &["html", "htm", "css", "js", "mjs", "cjs", "wasm"];

/// Scans `cargo tree` output lines and returns lines referencing forbidden Web DOM / WebView deps.
pub(crate) fn find_forbidden_web_deps_in_cargo_tree(tree_output: &str) -> Vec<String> {
    tree_output
        .lines()
        .filter(|line| {
            FORBIDDEN_WEB_DOM_DEPS
                .iter()
                .any(|marker| line.contains(marker))
        })
        .map(|line| line.trim().to_string())
        .collect()
}

/// Recursively scans a staged native package output path for forbidden browser runtime artifacts.
pub(crate) fn scan_package_dir_for_web_artifacts(path: &Path) -> Result<Vec<PathBuf>, String> {
    let mut offenders = Vec::new();
    collect_web_artifacts(path, &mut offenders)?;
    offenders.sort();
    Ok(offenders)
}

fn collect_web_artifacts(path: &Path, offenders: &mut Vec<PathBuf>) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    if path.is_file() {
        if has_forbidden_web_extension(path) {
            offenders.push(path.to_path_buf());
        }
        return Ok(());
    }
    let entries = fs::read_dir(path)
        .map_err(|e| format!("扫描打包产物目录 `{}` 失败: {e}", path.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取打包目录项失败: {e}"))?;
        collect_web_artifacts(&entry.path(), offenders)?;
    }
    Ok(())
}

fn has_forbidden_web_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            FORBIDDEN_WEB_ARTIFACT_EXTENSIONS
                .iter()
                .any(|forbidden| ext.eq_ignore_ascii_case(forbidden))
        })
}

/// Verifies a staged native package output contains zero browser runtime files.
pub(crate) fn verify_package_output_no_web_artifacts(path: &Path) -> Result<(), String> {
    let offenders = scan_package_dir_for_web_artifacts(path)?;
    if !offenders.is_empty() {
        let listed: Vec<String> = offenders.iter().map(|p| p.display().to_string()).collect();
        return Err(format!(
            "原生生产打包产物 `{}` 检测到禁止的浏览器 DOM/Web 运行时文件: {:?}",
            path.display(),
            listed
        ));
    }
    Ok(())
}

/// Verifies via `cargo tree --edges normal` that `package` (with optional extra Cargo flags)
/// contains zero forbidden browser DOM or WebView dependencies.
pub(crate) fn verify_package_no_web_dom_dep(
    root: &Path,
    package: &str,
    extra_args: &[&str],
) -> Result<(), String> {
    let mut args = vec!["tree", "-p", package, "--edges", "normal", "--locked"];
    args.extend_from_slice(extra_args);
    let output = Command::new("cargo")
        .args(&args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("执行 `cargo {}` 失败: {e}", args.join(" ")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("`cargo {}` 失败: {stderr}", args.join(" ")));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let offenders = find_forbidden_web_deps_in_cargo_tree(&stdout);
    if !offenders.is_empty() {
        return Err(format!(
            "包 `{package}` ({:?}) 在生产构建中检测到禁止的 Web DOM/WebView 依赖: {:?}",
            extra_args, offenders
        ));
    }
    Ok(())
}

/// Audits all production native packages (including default desktop and minimal mobile/OHOS
/// configurations) to guarantee zero Web DOM / WebView dependencies (ADR-0026 §2).
pub(crate) fn verify_workspace_no_web_dom_deps(root: &Path) -> Result<(), String> {
    const CHECKS: &[(&str, &[&str])] = &[
        ("ironside-reactivity", &[]),
        ("ironside-core", &[]),
        ("ironside-kernel", &[]),
        ("ironside-engine", &[]),
        ("ironside-platform", &[]),
        ("ironside-platform", &["--no-default-features"]),
        ("ironside-render-gpu", &[]),
        ("ironside-render-terminal", &[]),
        ("ironside-widget", &[]),
        ("ironside-protocol", &[]),
        ("ironside-ui", &[]),
        (
            "ironside-ui",
            &["--no-default-features", "--features", "bitmap"],
        ),
        ("ironside-cli", &[]),
    ];

    for &(pkg, extra_args) in CHECKS {
        verify_package_no_web_dom_dep(root, pkg, extra_args)?;
    }
    Ok(())
}
