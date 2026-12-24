use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{PackageCommand, PackageTarget, execute_package, parse_package_args, workspace_root};

static PKG_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_temp_dir(label: &str) -> PathBuf {
    let seq = PKG_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "ironside-xtask-pkg-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn args_vec(slice: &[&str]) -> Vec<String> {
    slice.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn parse_package_args_validates_targets_flags_and_scheme() {
    assert_eq!(parse_package_args(&[]), Ok(PackageCommand::Help));
    assert_eq!(
        parse_package_args(&args_vec(&["--help"])),
        Ok(PackageCommand::Help)
    );

    let parsed = parse_package_args(&args_vec(&[
        "macos-app",
        "--name",
        "IronsideDemo",
        "--bin",
        "ironside-demo",
        "--version",
        "0.6.0",
        "--bundle-id",
        "ai.yundu.demo",
        "--scheme",
        "ironside",
        "--dry-run",
    ]))
    .expect("valid args");

    match parsed {
        PackageCommand::Run(cfg) => {
            assert_eq!(cfg.target, PackageTarget::MacosApp);
            assert_eq!(cfg.name, "IronsideDemo");
            assert_eq!(cfg.bin, "ironside-demo");
            assert_eq!(cfg.version, "0.6.0");
            assert_eq!(cfg.bundle_id, "ai.yundu.demo");
            assert_eq!(cfg.scheme.as_deref(), Some("ironside"));
            assert!(cfg.dry_run);
        }
        PackageCommand::Help => panic!("expected Run"),
    }

    assert!(parse_package_args(&args_vec(&["unknown-target"])).is_err());
    assert!(
        parse_package_args(&args_vec(&[
            "macos-app",
            "--name",
            "App",
            "--bin",
            "app",
            "--version",
            "v0.6.0"
        ]))
        .is_err()
    );
    assert!(
        parse_package_args(&args_vec(&[
            "macos-app",
            "--name",
            "App",
            "--bin",
            "app",
            "--version",
            "0.6.0",
            "--scheme",
            "9invalid"
        ]))
        .is_err()
    );
}

#[test]
fn stages_macos_app_bundle_with_info_plist_and_url_scheme() {
    let root = workspace_root().expect("workspace root");
    let out = unique_temp_dir("macos");

    let PackageCommand::Run(args) = parse_package_args(&args_vec(&[
        "macos-app",
        "--name",
        "TodoStudio",
        "--bin",
        "todo-studio",
        "--version",
        "0.6.0",
        "--out",
        out.to_str().unwrap(),
        "--bundle-id",
        "ai.yundu.todostudio",
        "--scheme",
        "todostudio",
    ]))
    .unwrap() else {
        panic!("expected Run");
    };

    let report = execute_package(&root, &args).expect("stage macos-app");
    let bundle = out.join("TodoStudio.app");
    assert_eq!(report.output_path, bundle);
    assert!(bundle.join("Contents/MacOS").is_dir());
    assert!(bundle.join("Contents/Resources").is_dir());

    let plist = fs::read_to_string(bundle.join("Contents/Info.plist")).expect("read Info.plist");
    assert!(plist.contains("<string>ai.yundu.todostudio</string>"));
    assert!(plist.contains("<string>0.6.0</string>"));
    assert!(plist.contains("<key>NSHighResolutionCapable</key>\n\t<true/>"));
    assert!(plist.contains("<key>CFBundleURLTypes</key>"));
    assert!(plist.contains("<string>todostudio</string>"));

    let _ = fs::remove_dir_all(&out);
}

#[test]
fn stages_linux_appdir_with_executable_apprun_and_desktop_entry() {
    let root = workspace_root().expect("workspace root");
    let out = unique_temp_dir("linux");

    let PackageCommand::Run(args) = parse_package_args(&args_vec(&[
        "linux-appdir",
        "--name",
        "TodoStudio",
        "--bin",
        "todo-studio",
        "--version",
        "0.6.0",
        "--out",
        out.to_str().unwrap(),
        "--scheme",
        "todostudio",
    ]))
    .unwrap() else {
        panic!("expected Run");
    };

    let report = execute_package(&root, &args).expect("stage linux-appdir");
    let appdir = out.join("TodoStudio.AppDir");
    assert_eq!(report.output_path, appdir);
    assert!(appdir.join("usr/bin").is_dir());

    let apprun = appdir.join("AppRun");
    assert!(apprun.is_file());
    let apprun_body = fs::read_to_string(&apprun).expect("read AppRun");
    assert!(apprun_body.contains("exec \"$HERE/usr/bin/todo-studio\""));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&apprun)
            .expect("metadata")
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "AppRun must have executable bit set");
    }

    let desktop = fs::read_to_string(appdir.join("todo-studio.desktop")).expect("read .desktop");
    assert!(desktop.contains("[Desktop Entry]"));
    assert!(desktop.contains("Name=TodoStudio"));
    assert!(desktop.contains("Exec=todo-studio %u"));
    assert!(desktop.contains("MimeType=x-scheme-handler/todostudio;"));

    let _ = fs::remove_dir_all(&out);
}

#[test]
fn stages_windows_wix_v4_xml_manifest() {
    let root = workspace_root().expect("workspace root");
    let out = unique_temp_dir("wix");

    let PackageCommand::Run(args) = parse_package_args(&args_vec(&[
        "windows-wix",
        "--name",
        "TodoStudio",
        "--bin",
        "todo-studio",
        "--version",
        "0.6.0-beta.1",
        "--out",
        out.to_str().unwrap(),
        "--scheme",
        "todostudio",
    ]))
    .unwrap() else {
        panic!("expected Run");
    };

    let report = execute_package(&root, &args).expect("stage windows-wix");
    let wxs = out.join("TodoStudio.wxs");
    assert_eq!(report.output_path, wxs);

    let xml = fs::read_to_string(&wxs).expect("read .wxs");
    assert!(xml.contains("http://wixtoolset.org/schemas/v4/wxs"));
    assert!(xml.contains("Version=\"0.6.0\""));
    assert!(xml.contains("todo-studio.exe"));
    assert!(xml.contains("Key=\"todostudio\""));

    let _ = fs::remove_dir_all(&out);
}

#[test]
fn stages_mobile_targets_and_supports_non_mutating_dry_run() {
    let root = workspace_root().expect("workspace root");
    let out = unique_temp_dir("mobile");

    // 1. iOS XCFramework staging
    let PackageCommand::Run(ios_args) = parse_package_args(&args_vec(&[
        "ios-xcframework",
        "--name",
        "IronsideApp",
        "--bin",
        "ironside-ui",
        "--version",
        "0.6.0",
        "--out",
        out.to_str().unwrap(),
    ]))
    .unwrap() else {
        panic!("expected Run");
    };
    let ios_report = execute_package(&root, &ios_args).expect("stage ios");
    assert!(
        ios_report
            .output_path
            .join("include/IronsideBridge.h")
            .is_file()
    );
    assert!(
        ios_report
            .output_path
            .join("include/module.modulemap")
            .is_file()
    );
    assert!(ios_report.output_path.join("Package.swift").is_file());
    assert!(ios_report.output_path.join("BUILD_STEPS.txt").is_file());

    // 2. Android AAR staging
    let PackageCommand::Run(android_args) = parse_package_args(&args_vec(&[
        "android-aar",
        "--name",
        "IronsideApp",
        "--bin",
        "ironside-ui",
        "--version",
        "0.6.0",
        "--out",
        out.to_str().unwrap(),
        "--bundle-id",
        "ai.yundu.ironsideapp",
        "--scheme",
        "ironside",
    ]))
    .unwrap() else {
        panic!("expected Run");
    };
    let android_report = execute_package(&root, &android_args).expect("stage android");
    assert!(
        android_report
            .output_path
            .join("src/main/cpp/include/IronsideBridge.h")
            .is_file()
    );
    assert!(
        android_report
            .output_path
            .join("src/main/cpp/ironside_jni.c")
            .is_file()
    );
    assert!(android_report.output_path.join("jni/arm64-v8a").is_dir());
    let manifest = fs::read_to_string(android_report.output_path.join("AndroidManifest.xml"))
        .expect("read AndroidManifest.xml");
    assert!(manifest.contains("package=\"ai.yundu.ironsideapp\""));
    assert!(manifest.contains("android:scheme=\"ironside\""));

    // 3. HarmonyOS HAR staging
    let PackageCommand::Run(ohos_args) = parse_package_args(&args_vec(&[
        "harmonyos-har",
        "--name",
        "IronsideApp",
        "--bin",
        "ironside-ui",
        "--version",
        "0.6.0",
        "--out",
        out.to_str().unwrap(),
    ]))
    .unwrap() else {
        panic!("expected Run");
    };
    let ohos_report = execute_package(&root, &ohos_args).expect("stage harmonyos");
    assert!(
        ohos_report
            .output_path
            .join("src/main/cpp/include/IronsideBridge.h")
            .is_file()
    );
    assert!(
        ohos_report
            .output_path
            .join("src/main/cpp/ironside_napi.c")
            .is_file()
    );
    assert!(ohos_report.output_path.join("oh-package.json5").is_file());
    assert!(ohos_report.output_path.join("libs/arm64-v8a").is_dir());

    // 4. Dry-run must not create any files while still probing SDKs honestly.
    let dry_out = unique_temp_dir("mobile-dry");
    let dry_target_dir = dry_out.join("nested-never-created");
    let PackageCommand::Run(dry_args) = parse_package_args(&args_vec(&[
        "ios-xcframework",
        "--name",
        "DryApp",
        "--bin",
        "dry-app",
        "--version",
        "0.6.0",
        "--out",
        dry_target_dir.to_str().unwrap(),
        "--dry-run",
    ]))
    .unwrap() else {
        panic!("expected Run");
    };
    let dry_report = execute_package(&root, &dry_args).expect("dry run ios");
    assert!(dry_report.dry_run);
    assert!(!dry_target_dir.exists(), "dry-run must not write to disk");
    assert!(!dry_report.sdk_checks.is_empty());

    let _ = fs::remove_dir_all(&out);
    let _ = fs::remove_dir_all(&dry_out);
}
