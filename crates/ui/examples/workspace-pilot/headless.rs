//! Terminal TUI, Headless CLI, MCP stdio, and optional HTTP/SSE gateway entry points sharing the
//! same `WorkspacePilotKernelApp`.

use std::io;
use std::process::ExitCode;
use std::sync::mpsc;

use ironside_core::agent::Actor;
use ironside_kernel::{KernelHandle, parse_action_log_ndjson, replay_action_log_ndjson};
use ironside_protocol::cli::{CliReplaySummary, execute_cli};
use ironside_protocol::mcp::{McpServerAdapter, serve_stdio};
use ironside_ui::{KernelSurface, SemanticRenderMetrics, TerminalHost, ViewOverrideRegistry};

use crate::kernel_app::{WorkspacePilotKernelApp, pilot_default_kernel_config};
use crate::scanner::ScanSnapshot;

pub fn run_mcp_stdio(handle: KernelHandle) -> ExitCode {
    let mut adapter = McpServerAdapter::new(handle, Actor::agent("mcp-workspace-pilot"));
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
        Actor::human("local-user").with_session("terminal"),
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
    snapshot: ScanSnapshot,
    max_lines: usize,
) -> ExitCode {
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let replay_fn = move |ndjson: &str| -> Result<CliReplaySummary, String> {
        let count = parse_action_log_ndjson(ndjson)?.len();
        let replayed = replay_action_log_ndjson(
            WorkspacePilotKernelApp::new(snapshot.clone(), max_lines),
            pilot_default_kernel_config(),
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

#[cfg(feature = "http")]
pub fn start_http_gateway(
    raw_addr: &str,
    handle: KernelHandle,
) -> Result<ironside_protocol::http::HttpServerHandle, String> {
    use std::net::SocketAddr;

    use ironside_protocol::http::{HttpGatewayConfig, HttpServerHandle, StaticTokenAuthenticator};

    let addr: SocketAddr = raw_addr
        .parse()
        .map_err(|err| format!("invalid --http listen address `{raw_addr}`: {err}"))?;
    if !addr.ip().is_loopback() {
        return Err(format!("refusing to bind non-loopback address `{addr}`"));
    }
    let pid = std::process::id();
    let agent_tok = format!("pilot-agent-{pid}");
    let human_tok = format!("pilot-human-{pid}");
    eprintln!("Workspace Pilot HTTP/SSE gateway tokens (loopback only):");
    eprintln!("  Agent: Authorization: Bearer {agent_tok}");
    eprintln!("  Human: Authorization: Bearer {human_tok}");

    let auth = StaticTokenAuthenticator::new()
        .with_token(
            agent_tok,
            Actor::agent("http-pilot-agent").with_session("http"),
        )
        .with_token(
            human_tok,
            Actor::human("http-pilot-human").with_session("http"),
        );
    let srv = HttpServerHandle::spawn_background(
        addr,
        handle,
        HttpGatewayConfig::new().with_authenticator(auth),
    )
    .map_err(|err| err.to_string())?;
    eprintln!(
        "Workspace Pilot HTTP/SSE listening on http://{} (OpenAPI: /openapi.json)",
        srv.local_addr()
    );
    Ok(srv)
}
