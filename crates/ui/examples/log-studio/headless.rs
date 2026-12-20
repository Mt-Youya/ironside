//! Headless `--stats`, Terminal TUI, MCP stdio, and CLI modes for `log-studio`.

use std::io;
use std::process::ExitCode;
use std::sync::mpsc;

use ironside_core::agent::Actor;
use ironside_kernel::{KernelHandle, parse_action_log_ndjson, replay_action_log_ndjson};
use ironside_protocol::cli::{CliReplaySummary, execute_cli};
use ironside_protocol::mcp::{McpServerAdapter, serve_stdio};
use ironside_ui::{KernelSurface, SemanticRenderMetrics, TerminalHost, ViewOverrideRegistry};

use crate::kernel_app::{LogStudioKernelApp, studio_default_kernel_config};
use crate::parser::{ParsedEntry, compute_stats};

pub fn run_stats(file_label: &str, entries: &[ParsedEntry]) -> ExitCode {
    let stats = compute_stats(entries);
    let payload = serde_json::json!({
        "file": file_label,
        "stats": stats,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string())
    );
    ExitCode::SUCCESS
}

pub fn run_mcp_stdio(handle: KernelHandle) -> ExitCode {
    let mut adapter = McpServerAdapter::new(handle, Actor::agent("mcp-log-studio"));
    match serve_stdio(&mut adapter) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("MCP stdio error: {err}");
            ExitCode::FAILURE
        }
    }
}

pub fn run_terminal(handle: KernelHandle) -> ExitCode {
    let (surface, sync) = KernelSurface::attach(
        handle,
        Actor::human("local-analyst").with_session("terminal"),
        SemanticRenderMetrics::terminal(),
        ViewOverrideRegistry::new(),
    );
    let (tx, rx) = mpsc::channel();
    let _sub = sync.bind_wakeup(move |_| {
        let _ = tx.send(());
    });
    match TerminalHost::run_with_wakeup(surface, rx, move || sync.sync_if_dirty()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Terminal host error: {err}");
            ExitCode::FAILURE
        }
    }
}

pub fn run_cli(
    cli_args: &[String],
    handle: &KernelHandle,
    file_label: String,
    entries: Vec<ParsedEntry>,
) -> ExitCode {
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let replay_fn = move |ndjson: &str| -> Result<CliReplaySummary, String> {
        let count = parse_action_log_ndjson(ndjson)?.len();
        let replayed = replay_action_log_ndjson(
            LogStudioKernelApp::new(file_label.clone(), entries.clone()),
            studio_default_kernel_config(),
            ndjson,
        )?;
        Ok(CliReplaySummary {
            revision: replayed.revision(),
            total_nodes: replayed.semantic_tree().len(),
            replayed_entries: count,
        })
    };
    let exit = execute_cli(cli_args, handle, Some(replay_fn), &mut stdout, &mut stderr);
    ExitCode::from(exit.code())
}
