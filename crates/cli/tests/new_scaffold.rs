use std::fs;
use std::process::Command;

fn is_bin() -> &'static str {
    env!("CARGO_BIN_EXE_is")
}

#[test]
fn is_new_scaffolds_all_three_templates_with_valid_json_and_500_line_compliance() {
    let base = std::env::temp_dir().join(format!("ironside_is_new_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("create temp base");

    for (name, template) in [
        ("demo-min", "minimal"),
        ("demo-agent", "desktop-agent"),
        ("demo-six", "six-platform"),
    ] {
        let out = Command::new(is_bin())
            .args([
                "--json",
                "new",
                name,
                "--template",
                template,
                "--dir",
                base.to_str().unwrap(),
            ])
            .output()
            .expect("spawn is new");
        assert!(
            out.status.success(),
            "`is new {name} --template {template}` failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let json: serde_json::Value =
            serde_json::from_slice(&out.stdout).expect("valid JSON envelope");
        assert_eq!(json["ok"], true, "json={json}");

        let proj = base.join(name);
        assert!(proj.join("Cargo.toml").exists());
        assert!(proj.join("src/main.rs").exists());
        let main_src = fs::read_to_string(proj.join("src/main.rs")).unwrap();
        assert!(
            main_src.lines().count() <= 500,
            "generated src/main.rs exceeds 500 lines"
        );
    }

    // Verify ADR-0043 standard single-crate Platform Slice structure for `six-platform`.
    let six = base.join("demo-six");
    for rel in [
        "src/app/mod.rs",
        "src/app/state.rs",
        "src/app/view.rs",
        "src/platform/mod.rs",
        "src/platform/ios.rs",
        "src/platform/android.rs",
        "src/platform/harmonyos.rs",
        "src/platform/desktop.rs",
        "ironside.platforms.json",
        "assets/shared/theme.tokens.json",
    ] {
        let file = six.join(rel);
        assert!(file.exists(), "missing expected ADR-0043 file: {rel}");
        let text = fs::read_to_string(&file).expect("read scaffold file");
        assert!(
            text.lines().count() <= 500,
            "generated {rel} exceeds 500 lines"
        );
    }

    // Shared `src/app/` carries pure `KernelApp` + `rsx!` with zero compile-time OS SDK cfg gates.
    let app_state = fs::read_to_string(six.join("src/app/state.rs")).unwrap();
    let app_view = fs::read_to_string(six.join("src/app/view.rs")).unwrap();
    assert!(app_state.contains("impl KernelApp for"));
    assert!(app_view.contains("rsx!"));
    assert!(!app_state.contains("target_os"));
    assert!(!app_view.contains("target_os"));

    // Platform dispatcher strictly gates ios/android/harmonyos/desktop slices at compile time.
    let platform_mod = fs::read_to_string(six.join("src/platform/mod.rs")).unwrap();
    assert!(platform_mod.contains(r#"#[cfg(target_os = "ios")]"#));
    assert!(platform_mod.contains(r#"#[cfg(target_os = "android")]"#));
    assert!(platform_mod.contains(r#"#[cfg(target_env = "ohos")]"#));
    assert!(platform_mod.contains("mod desktop;"));

    // Cargo.toml declares target-isolated dependency tables.
    let cargo_toml = fs::read_to_string(six.join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains(r#"[target.'cfg(target_os = "ios")'.dependencies]"#));
    assert!(cargo_toml.contains(r#"[target.'cfg(target_os = "android")'.dependencies]"#));
    assert!(cargo_toml.contains(r#"[target.'cfg(target_env = "ohos")'.dependencies]"#));
    assert!(cargo_toml.contains(r#"[target.'cfg(target_os = "macos")'.dependencies]"#));
    assert!(cargo_toml.contains(r#"[target.'cfg(target_os = "windows")'.dependencies]"#));

    // Invalid project name fails cleanly with structured JSON error.
    let bad = Command::new(is_bin())
        .args([
            "--json",
            "new",
            "123-invalid",
            "--dir",
            base.to_str().unwrap(),
        ])
        .output()
        .expect("spawn bad is new");
    assert!(!bad.status.success());
    let err_json: serde_json::Value =
        serde_json::from_slice(&bad.stdout).expect("valid JSON error envelope");
    assert_eq!(err_json["ok"], false);

    let _ = fs::remove_dir_all(&base);
}
