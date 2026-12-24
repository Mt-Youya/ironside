use super::layering::{
    extract_normal_dep_names, validate_layer4_deps, verify_layer4_no_lateral_deps,
};
use super::residue::{
    find_debug_in_cargo_tree, scan_bytes_for_debug_residue, verify_binary_no_debug_residue,
};
use super::version::{
    CliCommand, ReleaseArgs, bump_workspace_cargo_toml, parse_args, validate_semver,
};

#[test]
fn validate_semver_accepts_valid_and_rejects_invalid() {
    assert!(validate_semver("0.3.0").is_ok());
    assert!(validate_semver("1.2.3-alpha.1").is_ok());
    assert!(validate_semver("0.10.0-rc.2").is_ok());

    let err = validate_semver("v0.3.0").unwrap_err();
    assert!(err.contains("0.3.0"));
    for bad in ["0.3", "0.3.x", "0.3.0-", ""] {
        assert!(validate_semver(bad).is_err(), "expected error for `{bad}`");
    }
}

#[test]
fn parse_args_handles_help_flags_and_conflicts() {
    assert_eq!(parse_args(&[]), Ok(CliCommand::Help));
    assert_eq!(
        parse_args(&["release".into(), "0.3.0".into(), "--dry-run".into()]),
        Ok(CliCommand::Release(ReleaseArgs {
            version: "0.3.0".into(),
            dry_run: true,
            push: false,
        }))
    );
    assert_eq!(
        parse_args(&["release".into(), "0.3.0-alpha.1".into(), "--push".into()]),
        Ok(CliCommand::Release(ReleaseArgs {
            version: "0.3.0-alpha.1".into(),
            dry_run: false,
            push: true,
        }))
    );
    assert!(
        parse_args(&[
            "release".into(),
            "0.3.0".into(),
            "--dry-run".into(),
            "--push".into()
        ])
        .is_err()
    );
    assert!(parse_args(&["unknown".into()]).is_err());
}

#[test]
fn bump_workspace_cargo_toml_updates_only_workspace_and_ironside_deps() {
    let sample = "\
[workspace]
resolver = \"3\"

[workspace.package]
version = \"0.2.0\"
edition = \"2024\"
rust-version = \"1.85\"

[workspace.dependencies]
# Internal
ironside-types = { path = \"crates/foundation/ironside-types\", version = \"0.2.0\" }
ironside-runtime = { path = \"crates/runtime/ironside-runtime\", version = \"0.2.0\" }

# External (must stay untouched)
winit = \"0.30\"
some-dep = { version = \"1.2.3\" }
";

    let (updated, count) = bump_workspace_cargo_toml(sample, "0.3.0").unwrap();
    assert_eq!(count, 2);
    assert!(updated.contains("version = \"0.3.0\"\nedition = \"2024\""));
    assert!(updated.contains(
        "ironside-types = { path = \"crates/foundation/ironside-types\", version = \"0.3.0\" }"
    ));
    assert!(updated.contains(
        "ironside-runtime = { path = \"crates/runtime/ironside-runtime\", version = \"0.3.0\" }"
    ));
    assert!(updated.contains("winit = \"0.30\""));
    assert!(updated.contains("some-dep = { version = \"1.2.3\" }"));
    assert!(updated.contains("# External (must stay untouched)"));
}

#[test]
fn release_residue_scanner_detects_debug_markers_and_passes_clean_artifacts() {
    let clean_tree = "ironside-reactivity v0.6.0\nironside-core v0.6.0\n└── serde v1.0.0\n";
    assert!(find_debug_in_cargo_tree(clean_tree).is_empty());

    let leaky_tree = "ironside-core v0.6.0\n└── ironside-debug v0.6.0\n";
    let hits = find_debug_in_cargo_tree(leaky_tree);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].contains("ironside-debug"));

    assert!(scan_bytes_for_debug_residue(b"normal release binary payload").is_empty());
    let byte_hits = scan_bytes_for_debug_residue(b"prefix ironside_debug::ring DebugRingBuffer");
    assert!(byte_hits.contains(&"ironside_debug::"));
    assert!(byte_hits.contains(&"DebugRingBuffer"));

    // Verify file-based helper catches dirty bytes and passes clean bytes.
    let tmp =
        std::env::temp_dir().join(format!("ironside-residue-test-{}.bin", std::process::id()));
    std::fs::write(&tmp, b"clean release executable bytes").expect("write clean file");
    assert!(verify_binary_no_debug_residue(&tmp).is_ok());

    std::fs::write(&tmp, b"leaked IRONSIDE_DEBUG env marker").expect("write dirty file");
    assert!(verify_binary_no_debug_residue(&tmp).is_err());

    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn layer4_topology_guard_allows_widget_macros_and_blocks_lateral_or_upward_deps() {
    let sample = r#"
[package]
name = "ironside-widget"

[dependencies]
ironside-core = { workspace = true }
ironside-widget-macros = { workspace = true }

[dev-dependencies]
ironside-devtools = { workspace = true }
"#;
    let deps = extract_normal_dep_names(sample);
    assert_eq!(deps, vec!["ironside-core", "ironside-widget-macros"]);
    assert!(validate_layer4_deps("ironside-widget", &deps).is_empty());

    let bad_lateral = vec!["ironside-render-gpu".to_string()];
    assert!(!validate_layer4_deps("ironside-widget", &bad_lateral).is_empty());

    let bad_upward = vec!["ironside-devtools".to_string()];
    assert!(!validate_layer4_deps("ironside-protocol", &bad_upward).is_empty());

    let workspace_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    verify_layer4_no_lateral_deps(&workspace_root).expect("real workspace Layer 4 must be clean");
}
