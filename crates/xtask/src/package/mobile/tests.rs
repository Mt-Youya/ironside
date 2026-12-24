use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::package::{
    PackageArgs, PackageCommand, execute_package, parse_package_args, workspace_root,
};

static MOBILE_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> PathBuf {
    let seq = MOBILE_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "ironside-xtask-mobile-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn mobile_args(target: &str, name: &str, out: &Path, extra: &[&str]) -> PackageArgs {
    let mut raw = vec![
        target.to_string(),
        "--name".to_string(),
        name.to_string(),
        "--bin".to_string(),
        "ironside-ui".to_string(),
        "--version".to_string(),
        "0.6.0".to_string(),
        "--out".to_string(),
        out.to_string_lossy().into_owned(),
    ];
    raw.extend(extra.iter().map(|s| (*s).to_string()));
    match parse_package_args(&raw).expect("valid mobile args") {
        PackageCommand::Run(cfg) => cfg,
        PackageCommand::Help => panic!("expected Run"),
    }
}

#[test]
fn stages_mobile_targets_with_unified_scripts_and_structured_manifests() {
    let root = workspace_root().expect("workspace root");
    let out = temp_dir("all");

    let ios_report = execute_package(
        &root,
        &mobile_args("ios-xcframework", "IronsideApp", &out, &[]),
    )
    .expect("stage ios");
    for rel in [
        "include/IronsideBridge.h",
        "include/module.modulemap",
        "Package.swift",
        "BUILD_STEPS.txt",
        "verify-and-build.sh",
    ] {
        assert!(ios_report.output_path.join(rel).is_file(), "missing {rel}");
    }
    let ios_json =
        fs::read_to_string(ios_report.output_path.join("artifact-manifest.json")).unwrap();
    for expected in [
        "platform-shells/scripts/build-ios.sh",
        "\"script_present\": true",
        "IronsideCore.xcframework",
        "--no-default-features",
        "\"zero_web_dom_artifacts\": \"enforced\"",
    ] {
        assert!(
            ios_json.contains(expected),
            "iOS manifest missing {expected}"
        );
    }

    let android_args = mobile_args(
        "android-aar",
        "IronsideApp",
        &out,
        &[
            "--bundle-id",
            "ai.yundu.ironsideapp",
            "--scheme",
            "ironside",
        ],
    );
    let android_report = execute_package(&root, &android_args).expect("stage android");
    for rel in [
        "src/main/cpp/include/IronsideBridge.h",
        "src/main/cpp/ironside_jni.c",
        "verify-and-build.sh",
    ] {
        assert!(
            android_report.output_path.join(rel).is_file(),
            "missing {rel}"
        );
    }
    assert!(android_report.output_path.join("jni/arm64-v8a").is_dir());
    let manifest = fs::read_to_string(android_report.output_path.join("AndroidManifest.xml"))
        .expect("read AndroidManifest.xml");
    assert!(manifest.contains("package=\"ai.yundu.ironsideapp\""));
    assert!(manifest.contains("android:scheme=\"ironside\""));
    let android_json =
        fs::read_to_string(android_report.output_path.join("artifact-manifest.json")).unwrap();
    for expected in [
        "platform-shells/scripts/build-android.sh",
        ".aar",
        ".apk",
        "arm64-v8a",
    ] {
        assert!(
            android_json.contains(expected),
            "Android manifest missing {expected}"
        );
    }

    let ohos_report = execute_package(
        &root,
        &mobile_args("harmonyos-har", "IronsideApp", &out, &[]),
    )
    .expect("stage harmonyos");
    for rel in [
        "src/main/cpp/include/IronsideBridge.h",
        "src/main/cpp/ironside_napi.c",
        "oh-package.json5",
        "verify-and-build.sh",
    ] {
        assert!(ohos_report.output_path.join(rel).is_file(), "missing {rel}");
    }
    assert!(ohos_report.output_path.join("libs/arm64-v8a").is_dir());
    let ohos_json =
        fs::read_to_string(ohos_report.output_path.join("artifact-manifest.json")).unwrap();
    for expected in ["hvigorw", ".har", ".hap", "build-profile.json5"] {
        assert!(
            ohos_json.contains(expected),
            "HarmonyOS manifest missing {expected}"
        );
    }

    let dry_out = temp_dir("dry");
    let dry_target = dry_out.join("nested-never-created");
    let dry_args = mobile_args("ios-xcframework", "DryApp", &dry_target, &["--dry-run"]);
    let dry_report = execute_package(&root, &dry_args).expect("dry run ios");
    assert!(dry_report.dry_run);
    assert!(!dry_target.exists(), "dry-run must not write to disk");
    assert!(!dry_report.sdk_checks.is_empty());

    let _ = fs::remove_dir_all(&out);
    let _ = fs::remove_dir_all(&dry_out);
}
