//! Six-metric performance & binary-size budget audit command (`cargo xtask budget`, ADR-0037 §4).

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::package::workspace_root;

/// Target stripped arm64 minimal native core staticlib size budget (`<= 8 MB`).
pub(crate) const ARM64_STATICLIB_BUDGET_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn print_budget_help() {
    println!(
        "Ironside 6-Metric Performance & Binary Size Budget Audit (ADR-0037 §4)\n\n\
         用法:\n  \
           cargo run -p ironside-xtask --locked -- budget [--json]\n\n\
         说明:\n  \
           1. 执行确定性性能预算测试（万级变高列表、千节点单 Signal 局部重算、静态 5 秒 0 帧、GPU 首帧/稳态探针）\n  \
           2. 核验移动端 arm64 最小静态库体积（如本机存在产物则报告相对 8 MB 目标的实际字节数）"
    );
}

pub(crate) fn run_budget(args: &[String]) -> Result<(), String> {
    let json_mode = args.iter().any(|a| a == "--json");
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_budget_help();
        return Ok(());
    }

    let root = workspace_root()?;
    let status = Command::new("cargo")
        .current_dir(&root)
        .args([
            "test",
            "-p",
            "ironside-testing",
            "--test",
            "perf_budgets",
            "--locked",
        ])
        .status()
        .map_err(|e| format!("启动 perf_budgets 测试失败: {e}"))?;
    if !status.success() {
        return Err("perf_budgets 性能预算测试未通过".to_string());
    }

    let arm64_candidates = [
        root.join("target/aarch64-apple-ios/release/libironside_ui.a"),
        root.join("platform-shells/ios/build/IronsideCore.xcframework/ios-arm64/libironside_ui.a"),
        root.join(
            "platform-shells/ios/build/IronsideCore.xcframework/ios-arm64/libironside_ui_dev.a",
        ),
    ];
    let arm64_found = arm64_candidates
        .iter()
        .find_map(|p| fs::metadata(p).ok().map(|m| (p.clone(), m.len())));

    if json_mode {
        let size_json = match &arm64_found {
            Some((path, bytes)) => format!(
                "{{\"path\":\"{}\",\"bytes\":{},\"budget_bytes\":{},\"within_budget\":{}}}",
                path.display(),
                bytes,
                ARM64_STATICLIB_BUDGET_BYTES,
                *bytes <= ARM64_STATICLIB_BUDGET_BYTES
            ),
            None => format!(
                "{{\"path\":null,\"bytes\":null,\"budget_bytes\":{},\"within_budget\":null}}",
                ARM64_STATICLIB_BUDGET_BYTES
            ),
        };
        println!("{{\"ok\":true,\"perf_budgets_passed\":true,\"arm64_staticlib\":{size_json}}}");
    } else {
        println!("[OK] 确定性 5 项运行时性能预算测试全部通过 (perf_budgets)");
        report_arm64_size(&root, arm64_found.as_ref());
    }
    Ok(())
}

fn report_arm64_size(root: &Path, found: Option<&(std::path::PathBuf, u64)>) {
    match found {
        Some((path, bytes)) => {
            let rel = path.strip_prefix(root).unwrap_or(path);
            let mb = *bytes as f64 / (1024.0 * 1024.0);
            let tag = if *bytes <= ARM64_STATICLIB_BUDGET_BYTES {
                "PASS"
            } else {
                "TRACK"
            };
            println!(
                "[{tag}] arm64 静态库 `{}` = {:.2} MB ({} bytes, 目标 <= 8.00 MB)",
                rel.display(),
                mb,
                bytes
            );
        }
        None => {
            println!(
                "[INFO] 本机尚未生成 target/aarch64-apple-ios/release/libironside_ui.a（目标 <= 8.00 MB）"
            );
        }
    }
}
