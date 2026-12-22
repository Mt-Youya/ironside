//! Terminal TUI, Headless CLI, MCP stdio, and optional HTTP/SSE gateway entry points sharing the
//! same `WorkspacePilotKernelApp`.

use std::io;
use std::process::ExitCode;
use std::sync::mpsc;

use ironside_core::agent::Actor;
use ironside_core::component::WidgetNode;
use ironside_core::geometry::Insets;
use ironside_core::rich_text::TextSpan;
use ironside_core::semantic::SemanticKey;
use ironside_core::style::{
    Border, BorderSides, BorderStyle, Color, FlexAlign, FlexDirection, FlexLayout, FontWeight,
    LayoutMode, Style,
};
use ironside_kernel::{KernelHandle, parse_action_log_ndjson, replay_action_log_ndjson};
use ironside_protocol::cli::{CliReplaySummary, execute_cli};
use ironside_protocol::mcp::{McpServerAdapter, serve_stdio};
use ironside_ui::{
    KernelSurface, SemanticRenderMetrics, TerminalHost, TerminalHostConfig, ViewOverrideRegistry,
};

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

fn terminal_view_overrides() -> ViewOverrideRegistry {
    let mut reg = ViewOverrideRegistry::new();
    reg.register(
        SemanticKey::new("pilot/summary").expect("valid key"),
        |node, ctx| {
            let snap = ctx.snapshot();
            let mut badges = vec![
                TextSpan::plain("◆ WORKSPACE PILOT ")
                    .bold()
                    .color(Color::rgb(96, 210, 255)),
            ];
            for child_id in &node.children {
                if let Some(child) = snap.semantic_tree.get(*child_id) {
                    let val = child.value.as_deref().unwrap_or("");
                    if !val.is_empty() {
                        badges.push(
                            TextSpan::plain(" · ")
                                .dim()
                                .color(Color::rgb(120, 134, 158)),
                        );
                        badges.push(TextSpan::plain(val).color(Color::rgb(228, 236, 248)));
                    }
                }
            }
            WidgetNode::container(vec![WidgetNode::rich_text(badges).with_style(Style {
                color: Some(Color::rgb(228, 236, 248)),
                height: Some(1.0),
                ..Style::empty()
            })])
            .with_style(Style {
                padding: Some(Insets::new(0.0, 1.0, 0.0, 1.0)),
                background_color: Some(Color::rgb(22, 30, 46)),
                border_sides: Some(BorderSides {
                    left: Some(Border {
                        width: 0.5,
                        color: Color::rgb(96, 210, 255),
                        style: BorderStyle::Solid,
                    }),
                    ..BorderSides::default()
                }),
                height: Some(1.0),
                ..Style::empty()
            })
        },
    );
    reg.register(
        SemanticKey::new("pilot/filters").expect("valid key"),
        |node, ctx| {
            let snap = ctx.snapshot();
            let mut items: Vec<WidgetNode> = node
                .children
                .iter()
                .filter_map(|id| snap.semantic_tree.get(*id))
                .map(|child| ctx.render_node(child))
                .collect();
            items.push(
                WidgetNode::text("Tab 切焦点 · Enter/Space 执行 · Ctrl+C 退出").with_style(Style {
                    color: Some(Color::rgb(140, 152, 174)),
                    font_weight: Some(FontWeight::Light),
                    ..Style::empty()
                }),
            );
            WidgetNode::container(items).with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    main_align: FlexAlign::SpaceBetween,
                    cross_align: FlexAlign::Center,
                    gap: 1.0,
                })),
                height: Some(1.0),
                ..Style::empty()
            })
        },
    );
    reg
}

pub fn run_terminal(handle: KernelHandle) -> ExitCode {
    let (surface, sync) = KernelSurface::attach(
        handle,
        Actor::human("local-user").with_session("terminal"),
        SemanticRenderMetrics::terminal(),
        terminal_view_overrides(),
    );
    let (tx, rx) = mpsc::channel();
    let _sub = sync.bind_wakeup(move |_| {
        let _ = tx.send(());
    });
    match TerminalHost::run_with_wakeup_and_config(
        surface,
        rx,
        move || sync.sync_if_dirty(),
        TerminalHostConfig::default(),
    ) {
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
