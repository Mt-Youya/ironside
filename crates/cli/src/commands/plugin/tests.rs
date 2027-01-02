//! Unit tests for the `is plugin` CLI subcommand family.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ironside_plugin_spec::packaging::IspkgBundle;
use ironside_protocol::cli::{EXIT_OK, EXIT_USAGE_OR_CONTRACT};
use serde_json::Value;

use crate::cli::args::{PluginCommand, PluginLangArg};
use crate::cli::output::IoContext;

use super::run;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "ironside-cli-plugin-{label}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn invoke(cmd: PluginCommand, as_json: bool) -> (u8, String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut ctx = IoContext::new(as_json, &mut stdout, &mut stderr);
    let code = run(&mut ctx, cmd);
    (
        code,
        String::from_utf8(stdout).expect("utf8 stdout"),
        String::from_utf8(stderr).expect("utf8 stderr"),
    )
}

#[test]
fn new_check_test_pack_audit_list_round_trip() {
    let root = temp_dir("roundtrip");
    let plugin_id = "org.example.hello";

    // 1. Scaffold Rust plugin
    let (code, out, _err) = invoke(
        PluginCommand::New {
            id: plugin_id.to_string(),
            lang: PluginLangArg::Rust,
            dir: Some(root.clone()),
        },
        true,
    );
    assert_eq!(code, EXIT_OK);
    let env: Value = serde_json::from_str(&out).expect("json envelope");
    assert_eq!(env["ok"], true);
    assert_eq!(env["command"], "plugin.new");
    let plugin_dir = root.join(plugin_id);
    assert!(plugin_dir.join("ironside-plugin.toml").is_file());
    assert!(plugin_dir.join("Cargo.toml").is_file());
    assert!(plugin_dir.join("src/lib.rs").is_file());

    // 2. Check manifest
    let (code, out, _err) = invoke(
        PluginCommand::Check {
            path: plugin_dir.clone(),
        },
        true,
    );
    assert_eq!(code, EXIT_OK);
    let env: Value = serde_json::from_str(&out).expect("json envelope");
    assert_eq!(env["data"]["valid"], true);
    assert_eq!(env["data"]["plugin_id"], plugin_id);

    // 3. Conformance test on directory
    let (code, out, _err) = invoke(
        PluginCommand::Test {
            path: plugin_dir.clone(),
        },
        true,
    );
    assert_eq!(code, EXIT_OK);
    let env: Value = serde_json::from_str(&out).expect("json envelope");
    assert_eq!(env["data"]["passed"], true);

    // Add dummy wasm entrypoint so packed `.ispkg` also passes bundle lifecycle CTK check.
    fs::create_dir_all(plugin_dir.join("dist")).expect("mkdir dist");
    fs::write(plugin_dir.join("dist/plugin.wasm"), b"\0asm\x01\0\0\0").expect("write wasm");

    // 4. Pack into deterministic `.ispkg`
    let out_pkg = root.join("hello-0.1.0.ispkg");
    let (code, out, _err) = invoke(
        PluginCommand::Pack {
            path: plugin_dir.clone(),
            out: Some(out_pkg.clone()),
        },
        true,
    );
    assert_eq!(code, EXIT_OK);
    let env: Value = serde_json::from_str(&out).expect("json envelope");
    assert_eq!(env["data"]["sbom_file"], "sbom.spdx.json");
    assert!(out_pkg.is_file());

    let unpacked = IspkgBundle::unpack(&fs::read(&out_pkg).expect("read ispkg")).expect("unpack");
    assert!(unpacked.files.contains_key("sbom.spdx.json"));
    assert!(unpacked.files.contains_key("ironside-plugin.toml"));

    // 5. Conformance test + Supply-chain audit on `.ispkg`
    let (code, out, _err) = invoke(
        PluginCommand::Test {
            path: out_pkg.clone(),
        },
        true,
    );
    assert_eq!(code, EXIT_OK);
    let env: Value = serde_json::from_str(&out).expect("json envelope");
    assert_eq!(env["data"]["passed"], true);

    let (code, out, _err) = invoke(
        PluginCommand::Audit {
            path: out_pkg.clone(),
        },
        true,
    );
    assert_eq!(code, EXIT_OK);
    let env: Value = serde_json::from_str(&out).expect("json envelope");
    assert_eq!(env["data"]["kind"], "ispkg");
    assert_eq!(env["data"]["report"]["passed"], true);

    // 6. List discovered plugins
    let (code, out, _err) = invoke(
        PluginCommand::List {
            dir: Some(root.clone()),
        },
        true,
    );
    assert_eq!(code, EXIT_OK);
    let env: Value = serde_json::from_str(&out).expect("json envelope");
    assert_eq!(env["data"]["count"], 1);
    assert_eq!(env["data"]["plugins"][0]["id"], plugin_id);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn new_supports_ts_and_go_and_rejects_invalid_id() {
    let root = temp_dir("langs");

    for (id, lang, expected_file) in [
        ("org.example.ts_plug", PluginLangArg::Ts, "src/plugin.ts"),
        ("org.example.go_plug", PluginLangArg::Go, "main.go"),
    ] {
        let (code, _out, _err) = invoke(
            PluginCommand::New {
                id: id.to_string(),
                lang,
                dir: Some(root.clone()),
            },
            false,
        );
        assert_eq!(code, EXIT_OK);
        let dir = root.join(id);
        assert!(dir.join(expected_file).is_file());

        let (check_code, _out, _err) = invoke(PluginCommand::Check { path: dir }, false);
        assert_eq!(check_code, EXIT_OK);
    }

    let (bad_code, out, _err) = invoke(
        PluginCommand::New {
            id: "../escape".to_string(),
            lang: PluginLangArg::Rust,
            dir: Some(root.clone()),
        },
        true,
    );
    assert_eq!(bad_code, EXIT_USAGE_OR_CONTRACT);
    let env: Value = serde_json::from_str(&out).expect("json error");
    assert_eq!(env["ok"], false);
    assert_eq!(env["error"]["code"], "invalid_plugin_id");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn audit_flags_critical_capabilities_and_missing_license() {
    let root = temp_dir("audit-fail");
    let manifest_path = root.join("ironside-plugin.toml");
    fs::write(
        &manifest_path,
        r#"
capabilities = ["shell:exec", "semantic:read"]

[plugin]
id = "org.example.risky"
name = "Risky"
version = "0.1.0"
api_version = "^0.2.0"
runtime = "wasm"
entry = "dist/plugin.wasm"
"#,
    )
    .expect("write manifest");

    let (code, out, _err) = invoke(
        PluginCommand::Audit {
            path: manifest_path,
        },
        true,
    );
    assert_eq!(code, EXIT_USAGE_OR_CONTRACT);
    let env: Value = serde_json::from_str(&out).expect("json error");
    assert_eq!(env["ok"], false);
    assert_eq!(env["error"]["code"], "audit_failed");
    assert_eq!(
        env["error"]["details"]["capability_risk"]["highest_risk"],
        "critical"
    );
    assert_eq!(env["error"]["details"]["license"]["compliant"], false);

    let _ = fs::remove_dir_all(&root);
}
