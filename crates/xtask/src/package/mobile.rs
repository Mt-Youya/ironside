//! Mobile packaging staging generators (`ios-xcframework`, `android-aar`, `harmonyos-har`).
//!
//! Copies `IronsideBridge.h`, JNI/N-API glue, and platform manifests from `platform-shells/`,
//! honestly probing local mobile SDK toolchains without claiming missing SDKs passed.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::{PackageArgs, PackageReport, PackageTarget, probe_command_exists, xml_escape};

fn probe_env_dir(var: &str) -> (bool, String) {
    match env::var(var) {
        Ok(val) if !val.trim().is_empty() => {
            let exists = Path::new(&val).exists();
            if exists {
                (true, val)
            } else {
                (false, format!("{val} (path does not exist)"))
            }
        }
        _ => (false, format!("{var} is not set")),
    }
}

fn copy_if_present(
    src: &Path,
    dst: &Path,
    dry_run: bool,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    if !src.is_file() {
        return Err(format!("缺少移动端原生桥接模板文件: {}", src.display()));
    }
    if !dry_run {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录 `{}` 失败: {e}", parent.display()))?;
        }
        fs::copy(src, dst)
            .map_err(|e| format!("复制 `{}` -> `{}` 失败: {e}", src.display(), dst.display()))?;
    }
    out.push(dst.to_path_buf());
    Ok(())
}

fn write_file(
    path: &Path,
    content: &str,
    dry_run: bool,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    if !dry_run {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录 `{}` 失败: {e}", parent.display()))?;
        }
        fs::write(path, content).map_err(|e| format!("写入 `{}` 失败: {e}", path.display()))?;
    }
    out.push(path.to_path_buf());
    Ok(())
}

/// Stages an iOS XCFramework directory containing `IronsideBridge.h`, modulemap, Swift shell,
/// `Package.swift`, and exact `xcodebuild -create-xcframework` steps.
pub(crate) fn stage_ios_xcframework(
    root: &Path,
    out_dir: &Path,
    args: &PackageArgs,
) -> Result<PackageReport, String> {
    let stage = out_dir.join(format!("{}-ios-xcframework", args.name));
    let shells_ios = root.join("platform-shells").join("ios");
    let mut generated = Vec::new();

    copy_if_present(
        &shells_ios.join("IronsideBridge.h"),
        &stage.join("include").join("IronsideBridge.h"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_ios.join("IronsideViewController.swift"),
        &stage.join("swift").join("IronsideViewController.swift"),
        args.dry_run,
        &mut generated,
    )?;

    let modulemap = "module IronsideBridge {\n    header \"IronsideBridge.h\"\n    export *\n}\n";
    write_file(
        &stage.join("include").join("module.modulemap"),
        modulemap,
        args.dry_run,
        &mut generated,
    )?;

    let package_swift = format!(
        "// swift-tools-version: 5.9\n\
         import PackageDescription\n\n\
         let package = Package(\n\
         \x20   name: \"{name}\",\n\
         \x20   platforms: [.iOS(.v15)],\n\
         \x20   products: [\n\
         \x20       .library(name: \"{name}\", targets: [\"{name}Core\"]),\n\
         \x20   ],\n\
         \x20   targets: [\n\
         \x20       .binaryTarget(\n\
         \x20           name: \"{name}Core\",\n\
         \x20           path: \"{name}.xcframework\"\n\
         \x20       ),\n\
         \x20   ]\n\
         )\n",
        name = args.name,
    );
    write_file(
        &stage.join("Package.swift"),
        &package_swift,
        args.dry_run,
        &mut generated,
    )?;

    let (has_xcodebuild, xcode_detail) = probe_command_exists("xcodebuild", "-version");
    let sdk_checks = vec![("xcodebuild".to_string(), has_xcodebuild, xcode_detail)];

    let lib_name = format!("lib{}.a", args.bin.replace('-', "_"));
    let next_steps = vec![
        "cargo build --release --target aarch64-apple-ios --lib".to_string(),
        "cargo build --release --target aarch64-apple-ios-sim --lib".to_string(),
        format!(
            "xcodebuild -create-xcframework \
             -library target/aarch64-apple-ios/release/{lib_name} -headers \"{inc}\" \
             -library target/aarch64-apple-ios-sim/release/{lib_name} -headers \"{inc}\" \
             -output \"{out}/{name}.xcframework\"",
            inc = stage.join("include").display(),
            out = stage.display(),
            name = args.name,
        ),
    ];

    let steps_txt = format_build_steps("ios-xcframework", args, &sdk_checks, &next_steps);
    write_file(
        &stage.join("BUILD_STEPS.txt"),
        &steps_txt,
        args.dry_run,
        &mut generated,
    )?;

    Ok(PackageReport {
        target: PackageTarget::IosXcframework,
        output_path: stage,
        generated_files: generated,
        sdk_checks,
        next_steps,
        dry_run: args.dry_run,
    })
}

/// Stages an Android AAR project directory containing `IronsideBridge.h`, JNI glue,
/// `AndroidManifest.xml`, `build.gradle.kts`, ABI lib folders, and exact NDK/Gradle steps.
pub(crate) fn stage_android_aar(
    root: &Path,
    out_dir: &Path,
    args: &PackageArgs,
) -> Result<PackageReport, String> {
    let stage = out_dir.join(format!("{}-android-aar", args.name));
    let shells_ios = root.join("platform-shells").join("ios");
    let shells_android = root.join("platform-shells").join("android");
    let mut generated = Vec::new();

    copy_if_present(
        &shells_ios.join("IronsideBridge.h"),
        &stage.join("src/main/cpp/include/IronsideBridge.h"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_android.join("jni/ironside_jni.c"),
        &stage.join("src/main/cpp/ironside_jni.c"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_android.join("jni/CMakeLists.txt"),
        &stage.join("src/main/cpp/CMakeLists.txt"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_android.join("IronsideActivity.kt"),
        &stage.join("src/main/java/IronsideActivity.kt"),
        args.dry_run,
        &mut generated,
    )?;

    let scheme_filter = match &args.scheme {
        Some(scheme) => {
            let esc = xml_escape(scheme);
            format!(
                "            <intent-filter>\n\
                 \x20               <action android:name=\"android.intent.action.VIEW\" />\n\
                 \x20               <category android:name=\"android.intent.category.DEFAULT\" />\n\
                 \x20               <category android:name=\"android.intent.category.BROWSABLE\" />\n\
                 \x20               <data android:scheme=\"{esc}\" />\n\
                 \x20           </intent-filter>\n"
            )
        }
        None => String::new(),
    };
    let manifest_xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <manifest xmlns:android=\"http://schemas.android.com/apk/res/android\"\n\
         \x20   package=\"{bundle_id}\">\n\
         \x20   <application android:label=\"{name}\">\n\
         \x20       <activity android:name=\".IronsideActivity\" android:exported=\"true\">\n\
         {scheme_filter}\
         \x20       </activity>\n\
         \x20   </application>\n\
         </manifest>\n",
        bundle_id = xml_escape(&args.bundle_id),
        name = xml_escape(&args.name),
    );
    write_file(
        &stage.join("AndroidManifest.xml"),
        &manifest_xml,
        args.dry_run,
        &mut generated,
    )?;

    let gradle = format!(
        "plugins {{\n\
         \x20   id(\"com.android.library\")\n\
         \x20   id(\"org.jetbrains.kotlin.android\")\n\
         }}\n\n\
         android {{\n\
         \x20   namespace = \"{bundle_id}\"\n\
         \x20   compileSdk = 35\n\
         \x20   defaultConfig {{\n\
         \x20       minSdk = 26\n\
         \x20       versionName = \"{version}\"\n\
         \x20   }}\n\
         \x20   externalNativeBuild {{\n\
         \x20       cmake {{ path = file(\"src/main/cpp/CMakeLists.txt\") }}\n\
         \x20   }}\n\
         }}\n",
        bundle_id = args.bundle_id,
        version = args.version,
    );
    write_file(
        &stage.join("build.gradle.kts"),
        &gradle,
        args.dry_run,
        &mut generated,
    )?;

    for abi in ["jni/arm64-v8a", "jni/x86_64"] {
        let dir = stage.join(abi);
        if !args.dry_run {
            fs::create_dir_all(&dir).map_err(|e| format!("创建 `{}` 失败: {e}", dir.display()))?;
        }
        generated.push(dir);
    }

    let (has_ndk, ndk_detail) = probe_env_dir("ANDROID_NDK_HOME");
    let (has_cargo_ndk, cargo_ndk_detail) = probe_command_exists("cargo-ndk", "--version");
    let sdk_checks = vec![
        ("ANDROID_NDK_HOME".to_string(), has_ndk, ndk_detail),
        ("cargo-ndk".to_string(), has_cargo_ndk, cargo_ndk_detail),
    ];

    let next_steps = vec![
        format!(
            "cargo ndk -t arm64-v8a -t x86_64 -o \"{}\" build --release",
            stage.join("jni").display()
        ),
        format!("cd \"{}\" && ./gradlew assembleRelease", stage.display()),
    ];

    let steps_txt = format_build_steps("android-aar", args, &sdk_checks, &next_steps);
    write_file(
        &stage.join("BUILD_STEPS.txt"),
        &steps_txt,
        args.dry_run,
        &mut generated,
    )?;

    Ok(PackageReport {
        target: PackageTarget::AndroidAar,
        output_path: stage,
        generated_files: generated,
        sdk_checks,
        next_steps,
        dry_run: args.dry_run,
    })
}

/// Stages a HarmonyOS HAR module directory containing `IronsideBridge.h`, N-API glue,
/// `oh-package.json5`, `build-profile.json5`, ArkTS shell, and exact OHOS build steps.
pub(crate) fn stage_harmonyos_har(
    root: &Path,
    out_dir: &Path,
    args: &PackageArgs,
) -> Result<PackageReport, String> {
    let stage = out_dir.join(format!("{}-harmonyos-har", args.name));
    let shells_ios = root.join("platform-shells").join("ios");
    let shells_ohos = root.join("platform-shells").join("harmonyos");
    let mut generated = Vec::new();

    copy_if_present(
        &shells_ios.join("IronsideBridge.h"),
        &stage.join("src/main/cpp/include/IronsideBridge.h"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_ohos.join("napi/ironside_napi.c"),
        &stage.join("src/main/cpp/ironside_napi.c"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_ohos.join("napi/CMakeLists.txt"),
        &stage.join("src/main/cpp/CMakeLists.txt"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_ohos.join("IronsidePage.ets"),
        &stage.join("src/main/ets/pages/IronsidePage.ets"),
        args.dry_run,
        &mut generated,
    )?;
    copy_if_present(
        &shells_ohos.join("build-profile.json5"),
        &stage.join("build-profile.json5"),
        args.dry_run,
        &mut generated,
    )?;

    let pkg_name = args.name.to_ascii_lowercase().replace(' ', "-");
    let oh_pkg = format!(
        "{{\n\
         \x20 \"name\": \"@ironside/{pkg_name}\",\n\
         \x20 \"version\": \"{version}\",\n\
         \x20 \"description\": \"{name} HarmonyOS HAR staged by ironside-xtask ({bundle_id})\",\n\
         \x20 \"main\": \"src/main/ets/pages/IronsidePage.ets\",\n\
         \x20 \"dependencies\": {{}}\n\
         }}\n",
        version = args.version,
        name = args.name,
        bundle_id = args.bundle_id,
    );
    write_file(
        &stage.join("oh-package.json5"),
        &oh_pkg,
        args.dry_run,
        &mut generated,
    )?;

    let abi_dir = stage.join("libs/arm64-v8a");
    if !args.dry_run {
        fs::create_dir_all(&abi_dir)
            .map_err(|e| format!("创建 `{}` 失败: {e}", abi_dir.display()))?;
    }
    generated.push(abi_dir);

    let (has_ohos_ndk, ohos_ndk_detail) = probe_env_dir("OHOS_NDK_HOME");
    let (has_hvigorw, hvigor_detail) = probe_command_exists("hvigorw", "--version");
    let sdk_checks = vec![
        ("OHOS_NDK_HOME".to_string(), has_ohos_ndk, ohos_ndk_detail),
        ("hvigorw".to_string(), has_hvigorw, hvigor_detail),
    ];

    let next_steps = vec![
        "cargo build --release --target aarch64-unknown-linux-ohos".to_string(),
        format!(
            "cp target/aarch64-unknown-linux-ohos/release/lib{}.so \"{}/libs/arm64-v8a/\"",
            args.bin.replace('-', "_"),
            stage.display()
        ),
        format!(
            "cd \"{}\" && hvigorw assembleHar --mode module",
            stage.display()
        ),
    ];

    let steps_txt = format_build_steps("harmonyos-har", args, &sdk_checks, &next_steps);
    write_file(
        &stage.join("BUILD_STEPS.txt"),
        &steps_txt,
        args.dry_run,
        &mut generated,
    )?;

    Ok(PackageReport {
        target: PackageTarget::HarmonyosHar,
        output_path: stage,
        generated_files: generated,
        sdk_checks,
        next_steps,
        dry_run: args.dry_run,
    })
}

fn format_build_steps(
    target: &str,
    args: &PackageArgs,
    sdk_checks: &[(String, bool, String)],
    steps: &[String],
) -> String {
    let mut out = format!(
        "Ironside Mobile Packaging Plan ({target})\n\
         App: {} ({}) v{}\n\
         Binary/Library: {}\n\n\
         Detected SDK Status:\n",
        args.name, args.bundle_id, args.version, args.bin
    );
    for (tool, ok, detail) in sdk_checks {
        let tag = if *ok { "OK" } else { "MISSING" };
        out.push_str(&format!("  - [{tag}] {tool}: {detail}\n"));
    }
    out.push_str("\nBuild & Link Steps:\n");
    for (idx, step) in steps.iter().enumerate() {
        out.push_str(&format!("  {}. {step}\n", idx + 1));
    }
    out
}
