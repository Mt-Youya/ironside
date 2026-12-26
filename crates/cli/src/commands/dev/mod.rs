//! Unified `is doctor --target`, `is run`, `is dev`, and `is package` orchestration (ADR-0034).

pub mod adapter;
pub mod preview_relay;
pub mod qr;
pub mod reload;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::{Path, PathBuf};

use ironside_protocol::cli::EXIT_OK;
use serde_json::json;

use crate::cli::args::DevTarget;
use crate::cli::output::IoContext;

use adapter::{RunPlanOptions, SystemToolchainAdapter, TargetToolchainAdapter};
use preview_relay::{
    PreviewRelayConfig, PreviewRelayHandle, detect_custom_native_bridges,
    format_custom_bridge_fallback_notice,
};
use reload::{DevReloadSnapshot, load_reload_snapshot, save_reload_snapshot};

/// Options parsed for `is dev`.
#[derive(Debug, Clone)]
pub struct DevCommandOptions {
    pub target: DevTarget,
    pub device: Option<String>,
    pub state_file: Option<PathBuf>,
    pub once: bool,
    pub qr: bool,
    pub host: Option<String>,
    pub port: u16,
    pub usb: bool,
}

const EXIT_DEV_FAILURE: u8 = 1;

fn workspace_root() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Runs platform-targeted diagnostics (`is doctor --target <desktop|ios|...>`).
pub fn run_target_doctor<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    target: DevTarget,
) -> u8 {
    run_target_doctor_with(ctx, target, &SystemToolchainAdapter, &workspace_root())
}

pub fn run_target_doctor_with<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    target: DevTarget,
    adapter: &dyn TargetToolchainAdapter,
    root: &Path,
) -> u8 {
    let report = adapter.probe_doctor(target, root);
    let mut human = format!(
        "Ironside Doctor [{}] — {}\n",
        report.target,
        if report.ready {
            "READY"
        } else {
            "ACTION REQUIRED"
        }
    );
    for check in &report.checks {
        let tag = if check.ok { "PASS" } else { "FAIL" };
        human.push_str(&format!("  [{tag}] {}: {}\n", check.name, check.detail));
        if let Some(hint) = &check.fix_hint {
            human.push_str(&format!("         Fix: {hint}\n"));
        }
    }
    if !report.detected_devices.is_empty() {
        human.push_str("  Devices:\n");
        for d in &report.detected_devices {
            human.push_str(&format!("    - {d}\n"));
        }
    }
    if report.ready {
        ctx.succeed("doctor", json!(report), &human)
    } else {
        let _ = write!(ctx.stdout, "{human}");
        ctx.fail(
            "doctor",
            EXIT_DEV_FAILURE,
            "toolchain_not_ready",
            format!("target `{}` has failing doctor checks", report.target),
            None,
            Some(json!(report)),
        )
    }
}

/// Executes `is run --target <...> [--device <id>] [--release] [--dry-run]`.
pub fn run_app<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    target: DevTarget,
    device: Option<String>,
    release: bool,
    dry_run: bool,
) -> u8 {
    let opts = RunPlanOptions {
        target,
        device,
        release,
        dev_reload_state: None,
        swift_only_fast_path: false,
    };
    execute_plan_with(
        ctx,
        "run",
        &opts,
        dry_run,
        &SystemToolchainAdapter,
        &workspace_root(),
    )
}

/// Executes `is dev --target <...> [--device <id>] [--state-file <path>] [--once] [--qr] [--host <ip>] [--port <u16>] [--usb]`.
pub fn dev_app<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    dev_opts: DevCommandOptions,
) -> u8 {
    dev_app_with(ctx, dev_opts, &SystemToolchainAdapter, &workspace_root())
}

pub fn dev_app_with<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    dev_opts: DevCommandOptions,
    adapter: &dyn TargetToolchainAdapter,
    root: &Path,
) -> u8 {
    let state_path = dev_opts
        .state_file
        .unwrap_or_else(|| root.join(".scratch/dev-reload-state.json"));
    let restored = match load_reload_snapshot(&state_path) {
        Ok(Some(snap)) => snap,
        Ok(None) => {
            let fresh = DevReloadSnapshot::default();
            let _ = save_reload_snapshot(&state_path, &fresh);
            fresh
        }
        Err(err) => {
            return ctx.fail("dev", EXIT_DEV_FAILURE, "dev_reload_error", err, None, None);
        }
    };

    let mut relay = if dev_opts.qr {
        match PreviewRelayHandle::start(PreviewRelayConfig {
            host: dev_opts.host.clone(),
            port: dev_opts.port,
            usb: dev_opts.usb,
            token: None,
        }) {
            Ok(handle) => Some(handle),
            Err(err) => {
                return ctx.fail(
                    "dev",
                    EXIT_DEV_FAILURE,
                    "preview_relay_error",
                    err,
                    None,
                    None,
                );
            }
        }
    } else {
        None
    };

    let bridge_report = if dev_opts.qr {
        Some(detect_custom_native_bridges(root))
    } else {
        None
    };

    if let Some(handle) = &relay {
        if !ctx.as_json {
            let _ = write!(ctx.stdout, "{}", handle.format_banner());
            if let Some(notice) = bridge_report
                .as_ref()
                .and_then(format_custom_bridge_fallback_notice)
            {
                let _ = write!(ctx.stdout, "{notice}");
            }
        }
        if !dev_opts.once {
            let _ = handle.notify_rebuilding("rebuilding workspace");
        }
    }

    let opts = RunPlanOptions {
        target: dev_opts.target,
        device: dev_opts.device,
        release: false,
        dev_reload_state: Some(state_path.clone()),
        swift_only_fast_path: false,
    };

    let steps = match adapter.plan_run(&opts, root) {
        Ok(s) => s,
        Err(err) => {
            return ctx.fail("dev", EXIT_DEV_FAILURE, "plan_failed", err, None, None);
        }
    };

    if dev_opts.once {
        let mut human = String::new();
        for (idx, step) in steps.iter().enumerate() {
            human.push_str(&format!(
                "[{}/{}] {} -> {} {}\n",
                idx + 1,
                steps.len(),
                step.label,
                step.program,
                step.args.join(" ")
            ));
        }
        human.push_str(&format!(
            "State-preserving dev reload ready (route=`{}`, revision={}, state={})\n",
            restored.active_route,
            restored.kernel_revision,
            state_path.display()
        ));
        let mut payload = json!({
            "dry_run": true,
            "steps": steps,
            "reload_route": restored.active_route,
            "reload_revision": restored.kernel_revision,
        });
        if let Some(handle) = &relay {
            payload["preview_relay"] = json!({
                "uri": handle.uri_string(),
                "port": handle.local_port(),
                "usb": dev_opts.usb,
                "qr_version": handle.qr_code().version(),
                "custom_native_bridges": bridge_report,
            });
        }
        return ctx.succeed("dev", payload, &human);
    }

    let code = run_steps(ctx, "dev", &steps, false, adapter, root);
    if let Some(handle) = &mut relay {
        if code == EXIT_OK {
            let _ = handle.publish_frame(
                restored.kernel_revision,
                &ironside_core::scene::RenderScene::default(),
                &[],
            );
        }
        handle.stop();
    }
    if !ctx.as_json && code == EXIT_OK {
        let _ = writeln!(
            ctx.stdout,
            "State-preserving dev reload ready (route=`{}`, revision={}, state={})",
            restored.active_route,
            restored.kernel_revision,
            state_path.display()
        );
    }
    code
}

/// Executes `is package --target <...> [--dry-run]`.
pub fn package_app<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    target: DevTarget,
    dry_run: bool,
) -> u8 {
    package_app_with(
        ctx,
        target,
        dry_run,
        &SystemToolchainAdapter,
        &workspace_root(),
    )
}

pub fn package_app_with<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    target: DevTarget,
    dry_run: bool,
    adapter: &dyn TargetToolchainAdapter,
    root: &Path,
) -> u8 {
    let steps = match adapter.plan_package(target, root) {
        Ok(s) => s,
        Err(err) => {
            return ctx.fail("package", EXIT_DEV_FAILURE, "plan_failed", err, None, None);
        }
    };
    run_steps(ctx, "package", &steps, dry_run, adapter, root)
}

pub fn execute_plan_with<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    cmd_name: &str,
    opts: &RunPlanOptions,
    dry_run: bool,
    adapter: &dyn TargetToolchainAdapter,
    root: &Path,
) -> u8 {
    let steps = match adapter.plan_run(opts, root) {
        Ok(s) => s,
        Err(err) => {
            return ctx.fail(cmd_name, EXIT_DEV_FAILURE, "plan_failed", err, None, None);
        }
    };
    run_steps(ctx, cmd_name, &steps, dry_run, adapter, root)
}

fn run_steps<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    cmd_name: &str,
    steps: &[adapter::CommandStep],
    dry_run: bool,
    adapter: &dyn TargetToolchainAdapter,
    root: &Path,
) -> u8 {
    if dry_run {
        let mut human = String::new();
        for (idx, step) in steps.iter().enumerate() {
            human.push_str(&format!(
                "[{}/{}] {} -> {} {}\n",
                idx + 1,
                steps.len(),
                step.label,
                step.program,
                step.args.join(" ")
            ));
        }
        return ctx.succeed(cmd_name, json!({ "dry_run": true, "steps": steps }), &human);
    }

    for step in steps {
        match adapter.execute_step(step, root) {
            Ok(0) => {}
            Ok(code) => {
                return ctx.fail(
                    cmd_name,
                    EXIT_DEV_FAILURE,
                    "step_failed",
                    format!("step `{}` exited with status {code}", step.label),
                    None,
                    None,
                );
            }
            Err(err) => {
                return ctx.fail(
                    cmd_name,
                    EXIT_DEV_FAILURE,
                    "step_launch_error",
                    err,
                    None,
                    None,
                );
            }
        }
    }

    ctx.succeed(
        cmd_name,
        json!({ "dry_run": false, "executed_steps": steps.len() }),
        &format!("Completed {} step(s).\n", steps.len()),
    )
}
