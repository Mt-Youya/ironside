//! Automated 5-layer workspace topology guard enforcing zero lateral dependencies across Layer 4
//! crates (with the single ADR-0015 exemption `ironside-widget -> ironside-widget-macros`) and
//! preventing Layer 4 crates from depending upward on Layer 5 (`ironside-ui`, `ironside-devtools`,
//! `ironside-cli`, `ironside-xtask`).

use std::fs;
use std::path::Path;

const LAYER_4_CRATES: &[(&str, &str)] = &[
    ("platform", "ironside-platform"),
    ("render/embedded", "ironside-render-embedded"),
    ("render/gpu", "ironside-render-gpu"),
    ("render/pdf", "ironside-render-pdf"),
    ("render/software", "ironside-render-software"),
    ("render/terminal", "ironside-render-terminal"),
    ("widget", "ironside-widget"),
    ("widget-macros", "ironside-widget-macros"),
    ("plugins", "ironside-plugins"),
    ("protocol", "ironside-protocol"),
];

const LAYER_5_CRATES: &[&str] = &[
    "ironside",
    "ironside-ui",
    "ironside-devtools",
    "ironside-cli",
    "ironside-testing",
    "ironside-xtask",
];

/// Parses `[dependencies]` (and `[target.*.dependencies]`) keys from a Cargo.toml string without
/// external TOML crates, ignoring `[dev-dependencies]` and `[build-dependencies]`.
pub(crate) fn extract_normal_dep_names(cargo_toml: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_normal_deps = false;

    for raw_line in cargo_toml.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let header = &line[1..line.len() - 1].trim();
            in_normal_deps = *header == "dependencies"
                || (header.starts_with("target.") && header.ends_with(".dependencies"));
            continue;
        }
        if !in_normal_deps {
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            let name = key.trim().trim_matches('"').trim_matches('\'');
            if !name.is_empty() {
                deps.push(name.to_string());
            }
        }
    }

    deps
}

/// Validates a single Layer 4 crate's normal dependencies against the 5-layer topology rules.
pub(crate) fn validate_layer4_deps(crate_name: &str, deps: &[String]) -> Vec<String> {
    let mut violations = Vec::new();
    for dep in deps {
        if LAYER_5_CRATES.contains(&dep.as_str()) {
            violations.push(format!(
                "Layer 4 crate `{crate_name}` must not depend on Layer 5 crate `{dep}`"
            ));
            continue;
        }
        let is_layer4_peer = LAYER_4_CRATES
            .iter()
            .any(|(_, peer)| *peer == dep.as_str() && *peer != crate_name);
        if is_layer4_peer {
            let exempt = crate_name == "ironside-widget" && dep == "ironside-widget-macros";
            if !exempt {
                violations.push(format!(
                    "Layer 4 lateral dependency forbidden: `{crate_name}` -> `{dep}`"
                ));
            }
        }
    }
    violations
}

/// Verifies all Layer 4 crates in the workspace have zero forbidden lateral or upward dependencies.
pub(crate) fn verify_layer4_no_lateral_deps(root: &Path) -> Result<(), String> {
    let mut all_violations = Vec::new();
    for &(dir, crate_name) in LAYER_4_CRATES {
        let manifest_path = root.join("crates").join(dir).join("Cargo.toml");
        let content = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("读取 `{}` 失败: {e}", manifest_path.display()))?;
        let deps = extract_normal_dep_names(&content);
        all_violations.extend(validate_layer4_deps(crate_name, &deps));
    }

    if !all_violations.is_empty() {
        return Err(format!(
            "五层单向依赖门禁失败:\n  - {}",
            all_violations.join("\n  - ")
        ));
    }
    Ok(())
}
