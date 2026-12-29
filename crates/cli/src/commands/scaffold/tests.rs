use std::fs;

use crate::cli::args::ProjectTemplate;
use crate::cli::output::IoContext;

use super::{run_new_in, validate_project_name};

#[test]
fn validates_crate_names_strictly() {
    assert_eq!(validate_project_name("my-app").unwrap(), "my-app");
    assert_eq!(validate_project_name("Demo_1").unwrap(), "demo_1");
    assert!(validate_project_name("").is_err());
    assert!(validate_project_name("123bad").is_err());
    assert!(validate_project_name("../escape").is_err());
}

#[test]
fn scaffolds_all_three_templates_with_files_strictly_under_500_lines() {
    let tmp = std::env::temp_dir().join(format!("ironside_scaffold_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    for (name, tpl) in [
        ("app_min", ProjectTemplate::Minimal),
        ("app_agent", ProjectTemplate::DesktopAgent),
        ("app_six", ProjectTemplate::SixPlatform),
    ] {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut ctx = IoContext::new(true, &mut out, &mut err);
        let code = run_new_in(&mut ctx, name, tpl, &tmp);
        assert_eq!(code, 0, "stderr: {}", String::from_utf8_lossy(&err));
        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed["ok"], true);
        let proj = tmp.join(name);
        assert!(proj.join("Cargo.toml").exists());
        let main_src = fs::read_to_string(proj.join("src/main.rs")).unwrap();
        assert!(main_src.lines().count() <= 500);
    }

    assert!(tmp.join("app_six/ironside.platforms.json").exists());
    assert!(tmp.join("app_six/assets/shared/theme.tokens.json").exists());
    for rel in [
        "src/app/mod.rs",
        "src/app/state.rs",
        "src/app/view.rs",
        "src/platform/mod.rs",
        "src/platform/ios.rs",
        "src/platform/android.rs",
        "src/platform/harmonyos.rs",
        "src/platform/desktop.rs",
    ] {
        let p = tmp.join("app_six").join(rel);
        assert!(p.exists(), "missing six-platform slice file {rel}");
        assert!(fs::read_to_string(&p).unwrap().lines().count() <= 500);
    }
    let _ = fs::remove_dir_all(&tmp);
}
