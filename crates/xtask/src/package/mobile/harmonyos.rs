//! HarmonyOS HAR/HAP packaging staging aligned with N-API & `hvigorw` verification contract.

use std::fs;
use std::path::Path;

use crate::package::manifest::{ArtifactManifestSpec, render_artifact_manifest_json};
use crate::package::{
    PackageArgs, PackageReport, PackageTarget, probe_command_exists, run_checked_command,
    write_exec_script, write_text_file,
};

use super::{copy_if_present, format_build_steps, probe_env_dir, relative_staged_list};

/// Stages a HarmonyOS HAR/HAP module aligned with N-API & `hvigorw` build verification contract
/// and writes structured `artifact-manifest.json` + executable `verify-and-build.sh`.
pub(crate) fn stage_harmonyos_har(
    root: &Path,
    out_dir: &Path,
    args: &PackageArgs,
) -> Result<PackageReport, String> {
    let stage = out_dir.join(format!("{}-harmonyos-har", args.name));
    let shells_ios = root.join("platform-shells/ios");
    let shells_ohos = root.join("platform-shells/harmonyos");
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
         \x20 \"modelVersion\": \"5.0.0\",\n\
         \x20 \"name\": \"@ironside/{pkg_name}\",\n\
         \x20 \"version\": \"{version}\",\n\
         \x20 \"description\": \"{name} HarmonyOS HAR/HAP staged by ironside-xtask ({bundle_id})\",\n\
         \x20 \"main\": \"src/main/ets/pages/IronsidePage.ets\",\n\
         \x20 \"dependencies\": {{}}\n\
         }}\n",
        version = args.version,
        name = args.name,
        bundle_id = args.bundle_id,
    );
    write_text_file(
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
    let contract_ok = shells_ohos.join("build-profile.json5").is_file()
        && shells_ohos.join("oh-package.json5").is_file()
        && shells_ohos.join("napi/ironside_napi.c").is_file();
    let sdk_checks = vec![
        ("OHOS_NDK_HOME".to_string(), has_ohos_ndk, ohos_ndk_detail),
        ("hvigorw".to_string(), has_hvigorw, hvigor_detail),
        (
            "harmonyos-har-hap-contract".to_string(),
            contract_ok,
            if contract_ok {
                "oh-package.json5 + build-profile.json5 + N-API verified".to_string()
            } else {
                "missing HarmonyOS shell contract files".to_string()
            },
        ),
    ];

    let lib_so = format!("lib{}.so", args.bin.replace('-', "_"));
    let next_steps = vec![
        format!(
            "cargo build -p {} --release --target aarch64-unknown-linux-ohos --no-default-features --features bitmap --locked",
            args.bin
        ),
        format!(
            "cp target/aarch64-unknown-linux-ohos/release/{lib_so} \"{}/libs/arm64-v8a/\"",
            stage.display()
        ),
        format!(
            "cd \"{}\" && hvigorw assembleHar --mode module && hvigorw assembleHap --mode module",
            stage.display()
        ),
    ];

    let verify_script = format!(
        "#!/bin/sh\n\
         set -eu\n\
         ROOT_DIR=\"${{ROOT_DIR:-{root}}}\"\n\
         STAGE_DIR=\"${{STAGE_DIR:-{stage}}}\"\n\
         test -f \"$STAGE_DIR/oh-package.json5\"\n\
         test -f \"$STAGE_DIR/build-profile.json5\"\n\
         test -f \"$STAGE_DIR/src/main/cpp/ironside_napi.c\"\n\
         cargo build -p {bin} --release --target aarch64-unknown-linux-ohos --no-default-features --features bitmap --locked\n\
         cp \"$ROOT_DIR/target/aarch64-unknown-linux-ohos/release/{lib_so}\" \"$STAGE_DIR/libs/arm64-v8a/\"\n\
         (cd \"$STAGE_DIR\" && hvigorw assembleHar --mode module && hvigorw assembleHap --mode module)\n",
        root = root.display(),
        stage = stage.display(),
        bin = args.bin,
    );
    write_exec_script(
        &stage.join("verify-and-build.sh"),
        &verify_script,
        args.dry_run,
        &mut generated,
    )?;

    let expected_artifacts = vec![
        format!("{pkg_name}.har"),
        format!("{pkg_name}.hap"),
        format!("libs/arm64-v8a/{lib_so}"),
        "oh-package.json5".to_string(),
        "build-profile.json5".to_string(),
    ];
    let staged_rel = relative_staged_list(&stage, &generated);
    let manifest_json = render_artifact_manifest_json(&ArtifactManifestSpec {
        target: "harmonyos-har",
        args,
        build_script: "hvigorw assembleHar --mode module && hvigorw assembleHap --mode module",
        script_present: has_hvigorw,
        env_check_script: "platform-shells/scripts/check-mobile-env.sh",
        cargo_targets: &["aarch64-unknown-linux-ohos"],
        expected_artifacts: &expected_artifacts,
        contract_files: &[
            "oh-package.json5",
            "build-profile.json5",
            "src/main/cpp/include/IronsideBridge.h",
            "src/main/cpp/ironside_napi.c",
            "src/main/cpp/CMakeLists.txt",
            "src/main/ets/pages/IronsidePage.ets",
        ],
        sdk_checks: &sdk_checks,
        staged_files: &staged_rel,
    });
    write_text_file(
        &stage.join("artifact-manifest.json"),
        &manifest_json,
        args.dry_run,
        &mut generated,
    )?;

    let steps_txt = format_build_steps("harmonyos-har", args, &sdk_checks, &next_steps);
    write_text_file(
        &stage.join("BUILD_STEPS.txt"),
        &steps_txt,
        args.dry_run,
        &mut generated,
    )?;

    if args.bundle && !args.dry_run {
        if !has_ohos_ndk || !has_hvigorw {
            return Err(
                "HarmonyOS `--bundle` 需要本机配置 `OHOS_NDK_HOME` 与 `hvigorw` 工具链".to_string(),
            );
        }
        let script_s = stage
            .join("verify-and-build.sh")
            .to_string_lossy()
            .into_owned();
        run_checked_command("sh", &[&script_s], Some(&stage))?;
    }

    Ok(PackageReport {
        target: PackageTarget::HarmonyosHar,
        output_path: stage,
        extra_audit_paths: Vec::new(),
        generated_files: generated,
        sdk_checks,
        next_steps,
        dry_run: args.dry_run,
    })
}
