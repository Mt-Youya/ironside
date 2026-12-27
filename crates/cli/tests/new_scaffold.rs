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
