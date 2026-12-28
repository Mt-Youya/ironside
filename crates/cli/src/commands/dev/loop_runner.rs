//! Non-blocking Live Preview relay, child process supervision, and file-watch reload loop
//! for `is dev --qr` (ADR-0042).

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use ironside_protocol::cli::EXIT_OK;
use serde_json::json;

use crate::cli::output::IoContext;

use super::adapter::{CommandStep, RunningChildProcess, TargetToolchainAdapter};
use super::preview_relay::PreviewRelayHandle;
use super::watch::{ReloadKind, WorkspaceWatcher};

const RELAY_PUMP_INTERVAL: Duration = Duration::from_millis(8);
const WATCH_POLL_INTERVAL: Duration = Duration::from_millis(60);

/// Supervises the child business app process while continuously pumping Live Preview TCP/IPC
/// frames and watching workspace files for Level 1 asset reloads or incremental restarts.
pub(super) fn run_qr_dev_loop<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    steps: &[CommandStep],
    adapter: &dyn TargetToolchainAdapter,
    root: &Path,
    relay: &mut PreviewRelayHandle,
    watcher: &mut WorkspaceWatcher,
) -> u8 {
    let Some((run_step, prep_steps)) = steps.split_last() else {
        return ctx.succeed(
            "dev",
            json!({ "dry_run": false, "executed_steps": 0 }),
            "Completed 0 step(s).\n",
        );
    };

    for step in prep_steps {
        match adapter.execute_step(step, root) {
            Ok(0) => {}
            Ok(code) => {
                return ctx.fail(
                    "dev",
                    1,
                    "step_failed",
                    format!("step `{}` exited with status {code}", step.label),
                    None,
                    None,
                );
            }
            Err(err) => {
                return ctx.fail("dev", 1, "step_launch_error", err, None, None);
            }
        }
    }

    let mut child: Box<dyn RunningChildProcess> = match adapter.spawn_step(run_step, root) {
        Ok(c) => c,
        Err(err) => return ctx.fail("dev", 1, "step_launch_error", err, None, None),
    };

    let mut restarts: u32 = 0;
    let mut forwarded_total: usize = 0;
    let mut last_watch_poll = Instant::now();
    let final_code: i32;

    loop {
        forwarded_total = forwarded_total.saturating_add(relay.pump_once());

        let now = Instant::now();
        if now.saturating_duration_since(last_watch_poll) >= WATCH_POLL_INTERVAL {
            last_watch_poll = now;
            if let Some(reload_kind) = watcher.poll(now) {
                match reload_kind {
                    ReloadKind::Level1AssetHotReload(paths) => {
                        let rels = paths.into_iter().map(|p| p.display().to_string()).collect();
                        let _ = relay.notify_asset_reload(rels);
                    }
                    ReloadKind::Level2HotPatch(_) => {
                        let _ = relay.notify_rebuilding("applying level-2 view hotpatch");
                        let _ = relay.notify_shutdown();
                        let _ = child.kill_and_wait();
                        match adapter.spawn_step(run_step, root) {
                            Ok(next) => {
                                child = next;
                                restarts = restarts.saturating_add(1);
                            }
                            Err(err) => {
                                return ctx.fail("dev", 1, "step_launch_error", err, None, None);
                            }
                        }
                    }
                    ReloadKind::IncrementalRebuild(_) => {
                        let _ = relay.notify_rebuilding("rebuilding workspace after source edit");
                        let _ = relay.notify_shutdown();
                        let _ = child.kill_and_wait();
                        match adapter.spawn_step(run_step, root) {
                            Ok(next) => {
                                child = next;
                                restarts = restarts.saturating_add(1);
                            }
                            Err(err) => {
                                return ctx.fail("dev", 1, "step_launch_error", err, None, None);
                            }
                        }
                    }
                }
            }
        }

        match child.try_wait() {
            Ok(Some(code)) => {
                forwarded_total = forwarded_total.saturating_add(relay.pump_once());
                final_code = code;
                break;
            }
            Ok(None) => {}
            Err(err) => {
                let _ = child.kill_and_wait();
                return ctx.fail("dev", 1, "child_poll_error", err, None, None);
            }
        }

        std::thread::sleep(RELAY_PUMP_INTERVAL);
    }

    if final_code != 0 {
        return ctx.fail(
            "dev",
            1,
            "step_failed",
            format!("step `{}` exited with status {final_code}", run_step.label),
            None,
            None,
        );
    }

    let _ = EXIT_OK;
    ctx.succeed(
        "dev",
        json!({
            "dry_run": false,
            "executed_steps": steps.len(),
            "preview_relay_forwarded": forwarded_total,
            "watch_restarts": restarts,
        }),
        &format!(
            "Completed {} step(s) (preview forwarded {forwarded_total} message(s), {restarts} restart(s)).\n",
            steps.len()
        ),
    )
}
