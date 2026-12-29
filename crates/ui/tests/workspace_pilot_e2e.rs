//! End-to-end Agent-First integration tests for the **Workspace Pilot** governance workbench:
//! 1. MCP `2026-07-28` (`McpServerAdapter`): `initialize` -> `tools/list` (Draft 2020-12 schema
//!    validation) -> `semantic.observe` (`resources/read` + `resources/subscribe`).
//! 2. Human `EditLease` conflict protection (`ERR_LEASE_CONFLICT`) and release.
//! 3. Agent `tools/call` triggering a high-risk destructive write (`pilot.execute_cleanup`) ->
//!    intercepted as `PendingApproval` with live MCP notification.
//! 4. Same `KernelHandle` driving BOTH a native `DockWorkspace` + `StreamingMarkdownView` UI
//!    (emitting real native `DrawCall::RichText` spans & inline approval card) AND a synchronized
//!    `TerminalApp` TUI surface.
//! 5. Human click on the inline approval button inside `StreamingMarkdownView` -> immediate
//!    `RenderScene` & Terminal TUI update -> NDJSON Action Log export & 100% deterministic replay.

use std::collections::BTreeSet;
use std::io::{self, Cursor, Write};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionLogEntry, ActionLogOutcome, ActionRequest, ActionRisk,
    Actor, ActorKind, ActorSelector, ApprovalDecision, ApprovalId, ApprovalRecord, ApprovalStatus,
    CapabilityPolicy, CapabilityRule, EditLease, Revision,
};
use ironside_core::component::{
    BuildContext, Component, Event, PointerButton, PointerEvent, PointerEventKind, WidgetNode,
};
use ironside_core::geometry::Size;
use ironside_core::rich_text::{TextSpan, rich_text_plain};
use ironside_core::scene::DrawCall;
use ironside_core::semantic::{
    ActionBinding, SemanticKey, SemanticNodeDraft, SemanticRole, SemanticTree, SemanticTreeBuilder,
    SemanticTreeError,
};
use ironside_core::style::Color;
use ironside_core::types::WidgetId;
use ironside_core::widget::WidgetTree;
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer, SceneBuilder};
use ironside_engine::runtime::Runtime;
use ironside_kernel::{
    AgentKernel, KernelApp, KernelAppMetadata, KernelConfig, KernelHandle, parse_action_log_ndjson,
    replay_action_log_ndjson,
};
use ironside_protocol::jsonrpc::{
    ERR_LEASE_CONFLICT, ERR_PERMISSION_DENIED, JSONRPC_VERSION, JsonRpcRequest,
};
use ironside_protocol::mcp::{MCP_PROTOCOL_VERSION, McpServerAdapter, serve_stream};
use ironside_protocol::schema::{
    CoreSchemaName, export_core_schema, validate_instance, validate_meta_schema,
};
use ironside_reactivity::Signal;
use ironside_ui::{
    KernelSurface, SemanticRenderMetrics, TerminalApp, TerminalColorMode, ViewOverrideRegistry,
};
use ironside_widget::{
    Button, DockLayoutState, DockNode, DockPanelSpec, DockSplitAxis, DockWorkspace,
    StreamingMarkdownState, StreamingMarkdownView, StyledNode, col, current_theme_tokens, row,
    text,
};
use serde_json::{Value, json};

const SCHEMA_DRAFT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";
const VIEWPORT: Size<f32> = Size {
    width: 1280.0,
    height: 800.0,
};

#[derive(Debug, Clone)]
struct PilotE2eKernelApp {
    files: Vec<(String, usize)>,
    max_lines: usize,
    cleanup_queue: BTreeSet<String>,
    executed_cleanups: Vec<String>,
}

impl PilotE2eKernelApp {
    fn sample() -> Self {
        Self {
            files: vec![
                ("src/main.rs".to_string(), 42),
                ("src/oversized.rs".to_string(), 620),
                ("README.md".to_string(), 24),
            ],
            max_lines: 500,
            cleanup_queue: BTreeSet::new(),
            executed_cleanups: Vec::new(),
        }
    }

    fn oversized_count(&self) -> usize {
        self.files
            .iter()
            .filter(|(_, n)| *n > self.max_lines)
            .count()
    }
}

fn pilot_e2e_config() -> KernelConfig {
    let agent = ActorSelector::Kind {
        kind: ActorKind::Agent,
    };
    let policy = CapabilityPolicy::human_and_system_default()
        .with_rule(
            CapabilityRule::allow(agent.clone())
                .with_action_pattern("pilot.*")
                .with_max_risk(ActionRisk::Write),
        )
        .with_rule(
            CapabilityRule::require_approval(agent)
                .with_action_pattern("pilot.execute_cleanup")
                .with_min_risk(ActionRisk::Destructive),
        );
    KernelConfig::default()
        .with_policy(policy)
        .with_human_attached(true)
}

fn object_schema(properties: Value, required: &[&str]) -> Value {
    let mut obj = json!({
        "$schema": SCHEMA_DRAFT_2020_12,
        "type": "object",
        "additionalProperties": false,
    });
    if let Some(map) = obj.as_object_mut() {
        if !properties.as_object().is_none_or(serde_json::Map::is_empty) {
            map.insert("properties".into(), properties);
        }
        if !required.is_empty() {
            map.insert("required".into(), json!(required));
        }
    }
    obj
}

fn draft(key: &str, role: SemanticRole) -> Result<SemanticNodeDraft, SemanticTreeError> {
    Ok(SemanticNodeDraft::new(
        SemanticKey::new(key).map_err(SemanticTreeError::InvalidKey)?,
        role,
    ))
}

impl KernelApp for PilotE2eKernelApp {
    fn metadata(&self) -> KernelAppMetadata {
        KernelAppMetadata::new(
            "ironside.workspace-pilot",
            "Ironside Workspace Pilot",
            "0.6.0",
        )
    }

    fn actions(&self) -> Vec<ActionDescriptor> {
        vec![
            ActionDescriptor::new(
                "pilot.set_filter",
                "Set File Filter",
                "Update line-count audit threshold",
                ActionRisk::Write,
                object_schema(
                    json!({ "max_lines": { "type": "integer", "minimum": 50, "maximum": 5000 } }),
                    &[],
                ),
            ),
            ActionDescriptor::new(
                "pilot.queue_cleanup",
                "Queue Cleanup Target",
                "Stage a build cache directory for cleanup approval",
                ActionRisk::Write,
                object_schema(
                    json!({ "path": { "type": "string", "minLength": 1 } }),
                    &["path"],
                ),
            ),
            ActionDescriptor::new(
                "pilot.execute_cleanup",
                "Execute Cleanup Plan",
                "Finalize staged cleanup targets (requires human approval for AI agents)",
                ActionRisk::Destructive,
                object_schema(json!({ "reason": { "type": "string" } }), &[]),
            ),
            ActionDescriptor::new(
                "pilot.export_report",
                "Export Audit Report",
                "Return current workspace audit metrics",
                ActionRisk::Read,
                object_schema(json!({}), &[]),
            ),
        ]
    }

    fn execute(&mut self, request: &ActionRequest) -> Result<Value, ActionError> {
        match request.action.as_str() {
            "pilot.set_filter" => {
                if let Some(max) = request.params.get("max_lines").and_then(Value::as_u64) {
                    self.max_lines = (max as usize).clamp(50, 5000);
                }
                Ok(json!({
                    "max_lines": self.max_lines,
                    "oversized": self.oversized_count(),
                }))
            }
            "pilot.queue_cleanup" => {
                let path = request
                    .params
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| ActionError::InvalidParams {
                        reason: "`path` must be non-empty".into(),
                    })?
                    .to_string();
                self.cleanup_queue.insert(path.clone());
                Ok(json!({ "queued": path, "queue_len": self.cleanup_queue.len() }))
            }
            "pilot.execute_cleanup" => {
                if self.cleanup_queue.is_empty() {
                    return Err(ActionError::ExecutionFailed {
                        reason: "cleanup queue is empty".into(),
                    });
                }
                let reason = request
                    .params
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("approved cleanup")
                    .to_string();
                let batch: Vec<String> = self.cleanup_queue.iter().cloned().collect();
                self.cleanup_queue.clear();
                self.executed_cleanups.extend(batch.clone());
                Ok(json!({
                    "status": "executed",
                    "reason": reason,
                    "processed_count": batch.len(),
                    "paths": batch,
                }))
            }
            "pilot.export_report" => Ok(json!({
                "files": self.files.len(),
                "oversized": self.oversized_count(),
                "queued": self.cleanup_queue.len(),
                "executed": self.executed_cleanups.len(),
            })),
            other => Err(ActionError::UnknownAction {
                action: other.to_string(),
            }),
        }
    }

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
        let mut b = SemanticTreeBuilder::new();
        let root = b.set_root(
            draft("pilot", SemanticRole::Document)?.with_label("Ironside Workspace Pilot"),
        )?;
        let summary = b.add_child(root, draft("pilot/summary", SemanticRole::Header)?)?;
        b.add_child(
            summary,
            draft("pilot/summary/totals", SemanticRole::Status)?
                .with_label("扫描统计")
                .with_value(format!(
                    "{} 文件 · {} 超标(>{}行)",
                    self.files.len(),
                    self.oversized_count(),
                    self.max_lines
                )),
        )?;
        b.add_child(
            summary,
            draft("pilot/summary/governance", SemanticRole::Status)?
                .with_label("治理状态")
                .with_value(format!(
                    "queued:{} · executed:{} · max_lines:{}",
                    self.cleanup_queue.len(),
                    self.executed_cleanups.len(),
                    self.max_lines
                )),
        )?;

        let cleanup = b.add_child(
            root,
            draft("pilot/cleanup", SemanticRole::Section)?
                .with_label(format!("待审批清理队列 ({})", self.cleanup_queue.len())),
        )?;
        if !self.cleanup_queue.is_empty() {
            b.add_child(
                cleanup,
                draft("pilot/cleanup/execute", SemanticRole::Button)?
                    .with_label("执行清理计划")
                    .with_action(
                        ActionBinding::new("pilot.execute_cleanup")
                            .with_trigger("press")
                            .with_default_params(json!({ "reason": "workspace cleanup batch" })),
                    ),
            )?;
        }
        for (idx, path) in self.cleanup_queue.iter().enumerate() {
            b.add_child(
                cleanup,
                draft(&format!("pilot/cleanup/item-{idx}"), SemanticRole::ListItem)?
                    .with_label(path.clone()),
            )?;
        }
        b.build()
    }
}

#[derive(Clone)]
struct WorkbenchUiSignals {
    handle: KernelHandle,
    revision: Signal<u64>,
    approvals: Signal<Vec<ApprovalRecord>>,
    leases: Signal<Vec<EditLease>>,
    action_log: Signal<Vec<ActionLogEntry>>,
    dock: Signal<DockLayoutState>,
    markdown: Signal<StreamingMarkdownState>,
}

impl WorkbenchUiSignals {
    fn new(handle: KernelHandle) -> Self {
        let dock = DockLayoutState::new(DockNode::split(
            "pilot_root_split",
            DockSplitAxis::Horizontal,
            0.55,
            DockNode::tabs(
                "workbench_group",
                vec![DockPanelSpec::new("workbench", "工程工作台").closable(false)],
            ),
            DockNode::tabs(
                "copilot_group",
                vec![
                    DockPanelSpec::new("agent_plan", "AI 协同计划书").closable(false),
                    DockPanelSpec::new("inspector", "源码检查器").closable(false),
                ],
            ),
        ));
        let ui = Self {
            handle,
            revision: Signal::new(0),
            approvals: Signal::new(Vec::new()),
            leases: Signal::new(Vec::new()),
            action_log: Signal::new(Vec::new()),
            dock: Signal::new(dock),
            markdown: Signal::new(StreamingMarkdownState::new()),
        };
        ui.sync_from_kernel();
        ui
    }

    fn sync_from_kernel(&self) {
        let snap = self.handle.snapshot().wait();
        let rev = snap.revision.value();
        let approvals = self.handle.approvals().wait();
        let log = self.handle.action_log().wait().unwrap_or_default();
        let leases = snap.active_leases;

        let pending = approvals
            .iter()
            .filter(|a| a.status == ApprovalStatus::Pending)
            .count();
        let lease_str = if leases.is_empty() {
            "*unlocked*".to_string()
        } else {
            format!("`{}` (*{}*)", leases[0].target, leases[0].holder.id)
        };

        let mut md = StreamingMarkdownState::new();
        md.push_chunk(&format!("### Agent 协同治理计划 (`rev #{rev}`)\n\n"));
        md.push_chunk(&format!(
            "已启用 **Default-Deny**，旧规则 ~~直接执行清理~~ 已替换为 *人类内联审批*（待审批 `{pending}` · 租约 {lease_str}）。\n\n"
        ));
        md.push_chunk("[[slot:inline_approval]]\n\n");
        md.push_chunk(
            "```rust\npilot.execute_cleanup({ \"reason\": \"clean target cache\" })\n```\n",
        );
        md.finish();

        self.revision.set(rev);
        self.approvals.set(approvals);
        self.leases.set(leases);
        self.action_log.set(log);
        self.markdown.set(md);
    }

    fn approve(&self, id: ApprovalId) {
        let _ = self
            .handle
            .decide_approval(
                id,
                Actor::human("desktop-reviewer"),
                ApprovalDecision::Approve {
                    reason: Some("Human approved inside StreamingMarkdownView".into()),
                },
            )
            .wait();
        self.sync_from_kernel();
    }
}

struct PilotWorkbenchView {
    ui: WorkbenchUiSignals,
}

impl Component for PilotWorkbenchView {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let t = current_theme_tokens();
        let ui_for_dock = self.ui.clone();
        let rev = self.ui.revision.get();
        let leases = self.ui.leases.get();
        let log = self.ui.action_log.get();

        let dock = DockWorkspace::new(self.ui.dock, move |panel_id, _| match panel_id {
            "workbench" => {
                let snap = ui_for_dock.handle.snapshot().wait();
                let gov = snap
                    .semantic_tree
                    .get_by_key(&SemanticKey::new("pilot/summary/governance").unwrap())
                    .and_then(|n| n.value.clone())
                    .unwrap_or_default();
                col([
                    text("Workspace Pilot Workbench").title_md(),
                    text(format!("Governance: {gov}")).body(),
                    text("src/oversized.rs (620 lines > 500)").muted(),
                ])
                .gap(8.0)
            }
            "agent_plan" => {
                let ui_slot = ui_for_dock.clone();
                WidgetNode::component(
                    StreamingMarkdownView::new(ui_for_dock.markdown).slot_renderer(
                        move |slot_id, _| {
                            if slot_id != "inline_approval" {
                                return text(slot_id).muted();
                            }
                            let approvals = ui_slot.approvals.get();
                            if let Some(pending) = approvals
                                .iter()
                                .rev()
                                .find(|a| a.status == ApprovalStatus::Pending)
                            {
                                let id = pending.id;
                                let ui_btn = ui_slot.clone();
                                let header = WidgetNode::rich_text(vec![
                                    TextSpan::plain(" 内联审批拦截 ")
                                        .bold()
                                        .color(Color::rgb(17, 17, 17))
                                        .background(t.status_warning),
                                    TextSpan::plain(format!(" {} ", pending.request.action))
                                        .monospace()
                                        .bold()
                                        .color(t.text_title),
                                ]);
                                let approve_btn = WidgetNode::component(
                                    Button::new("批准执行")
                                        .semantic_key(
                                            SemanticKey::new(format!(
                                                "pilot/inline-approval/approve-{}",
                                                id.value()
                                            ))
                                            .unwrap(),
                                        )
                                        .on_click(move || ui_btn.approve(id)),
                                );
                                return col([header, approve_btn]).gap(6.0).p(8.0);
                            }
                            if approvals
                                .iter()
                                .any(|a| a.status == ApprovalStatus::Approved)
                            {
                                return WidgetNode::rich_text(vec![
                                    TextSpan::plain(" ✓ 已批准执行 ")
                                        .bold()
                                        .color(Color::rgb(17, 17, 17))
                                        .background(t.status_success),
                                    TextSpan::plain(format!(" rev #{} ", ui_slot.revision.get()))
                                        .monospace()
                                        .bold()
                                        .color(t.accent_primary),
                                ]);
                            }
                            text("等待 AI Agent 高危提案").muted()
                        },
                    ),
                )
            }
            _ => text("Source Inspector").body(),
        })
        .viewport_size(1240.0, 680.0);

        let lease_badge = if let Some(first) = leases.first() {
            format!("EditLease: {} ({})", first.target, first.holder.id)
        } else {
            "EditLease: unlocked".to_string()
        };
        let status_bar = WidgetNode::rich_text(vec![
            TextSpan::plain(" ◆ AGENT KERNEL ")
                .bold()
                .color(t.text_on_accent)
                .background(t.accent_primary),
            TextSpan::plain(format!("  rev #{rev}  "))
                .monospace()
                .bold()
                .color(t.accent_primary),
            TextSpan::plain(lease_badge).bold().color(t.status_warning),
            TextSpan::plain(format!("  ·  ActionLog {}", log.len())).color(t.text_muted),
        ]);

        col([
            row([text("Workspace Pilot").title_md()]).items_center(),
            col([WidgetNode::component(dock)])
                .items_stretch()
                .grow(1.0)
                .w_full(),
            status_bar,
        ])
        .items_stretch()
        .gap(8.0)
        .p(12.0)
        .full()
    }
}

fn run_mcp_batch(adapter: &mut McpServerAdapter, lines: &[&str]) -> Vec<Value> {
    struct SharedSink(Arc<Mutex<Vec<u8>>>);
    impl Write for SharedSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let input = format!("{}\n", lines.join("\n"));
    let sink = Arc::new(Mutex::new(Vec::new()));
    serve_stream(
        adapter,
        Cursor::new(input.into_bytes()),
        SharedSink(Arc::clone(&sink)),
    )
    .expect("in-memory MCP stream succeeds");
    let raw = String::from_utf8(sink.lock().unwrap().clone()).unwrap();
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).expect("valid JSON-RPC frame"))
        .collect()
}

fn sync_layout(rt: &mut Runtime, layout: &mut LayoutTree) {
    rt.update();
    let tree = rt.widget_tree().expect("mounted widget tree");
    layout.sync_widget_tree(tree);
    layout.compute(
        Constraints::tight(VIEWPORT),
        &MonospaceTextMeasurer::default(),
    );
}

fn find_by_semantic_key(tree: &WidgetTree, key: &str) -> Option<WidgetId> {
    let mut stack = vec![tree.root_id()];
    while let Some(id) = stack.pop() {
        let Some(w) = tree.get(id) else {
            continue;
        };
        if w.semantics().is_some_and(|s| s.key.as_str() == key)
            || w.semantic_key().is_some_and(|k| k.as_str() == key)
        {
            return Some(id);
        }
        stack.extend_from_slice(w.children());
    }
    None
}

fn click_semantic_key(rt: &mut Runtime, layout: &mut LayoutTree, key: &str) {
    sync_layout(rt, layout);
    let tree = rt.widget_tree().expect("widget tree");
    let id = find_by_semantic_key(tree, key)
        .unwrap_or_else(|| panic!("semantic key `{key}` not found in mounted tree"));
    let rect = layout.geometry(id).expect("geometry").rect;
    let center = (rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
    let down = PointerEvent::down(id, center, PointerButton::Left);
    let mut up = down.clone();
    up.kind = PointerEventKind::Up;
    let _ = rt.dispatch_event(Event::Pointer(down));
    let _ = rt.dispatch_event(Event::Pointer(up));
    sync_layout(rt, layout);
}

#[test]
fn mcp_agent_approval_updates_shared_rich_text_render_scene_terminal_and_replays_ndjson() {
    let kernel = AgentKernel::mount_with_config(PilotE2eKernelApp::sample(), pilot_e2e_config())
        .expect("mount PilotE2eKernelApp");
    let handle = KernelHandle::spawn(kernel);

    // Attach Surface A: native DockWorkspace + StreamingMarkdownView desktop workbench.
    let ui = WorkbenchUiSignals::new(handle.clone());
    let mut rt = Runtime::new();
    let mut layout = LayoutTree::new();
    rt.mount(PilotWorkbenchView { ui: ui.clone() });
    sync_layout(&mut rt, &mut layout);

    // Attach Surface B: Terminal TUI sharing the EXACT same KernelHandle.
    let (term_surface, term_sync) = KernelSurface::attach(
        handle.clone(),
        Actor::human("alice").with_session("terminal-tui"),
        SemanticRenderMetrics::terminal(),
        ViewOverrideRegistry::new(),
    );
    let term_wakes = Arc::new(AtomicUsize::new(0));
    let tw = Arc::clone(&term_wakes);
    let _term_sub = term_sync.bind_wakeup(move |_| {
        tw.fetch_add(1, Ordering::SeqCst);
    });
    let mut term = TerminalApp::new(term_surface, 92, 24, TerminalColorMode::TrueColor);

    // 1. MCP 2026-07-28 initialize -> tools/list -> semantic.observe (resources/read & subscribe).
    let mut mcp = McpServerAdapter::new(
        handle.clone(),
        Actor::agent("workspace-janitor-mcp").with_session("mcp-2026"),
    );
    let boot = run_mcp_batch(
        &mut mcp,
        &[
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"resources/subscribe","params":{"uri":"ironside://semantic/summary"}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"ironside://semantic/summary"}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"ironside://semantic/tree"}}"#,
        ],
    );
    assert_eq!(
        boot[0]["result"]["protocolVersion"].as_str(),
        Some(MCP_PROTOCOL_VERSION)
    );
    let tools = boot[1]["result"]["tools"].as_array().expect("tools list");
    assert_eq!(tools.len(), 4);
    for tool in tools {
        validate_meta_schema(&tool["inputSchema"]).expect("valid Draft 2020-12 inputSchema");
    }
    let cleanup_tool = tools
        .iter()
        .find(|t| t["name"] == "pilot.execute_cleanup")
        .expect("pilot.execute_cleanup tool");
    assert_eq!(cleanup_tool["annotations"]["destructiveHint"], json!(true));

    let summary_json: Value =
        serde_json::from_str(boot[3]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(summary_json["revision"], json!(0));
    assert_eq!(summary_json["root"]["key"], json!("pilot"));

    let tree_json: Value =
        serde_json::from_str(boot[4]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    validate_instance(
        &export_core_schema(CoreSchemaName::SemanticTree),
        &tree_json,
    )
    .expect("observed SemanticTree matches Draft 2020-12");

    // 2. Human EditLease on `pilot/cleanup` blocks conflicting MCP Agent writes.
    let cleanup_key = SemanticKey::new("pilot/cleanup").unwrap();
    let human = Actor::human("desktop-reviewer");
    let _lease = handle
        .acquire_edit_lease(cleanup_key.clone(), human.clone(), 60)
        .wait()
        .expect("acquire edit lease");
    ui.sync_from_kernel();
    sync_layout(&mut rt, &mut layout);
    let lease_scene = SceneBuilder::build_for_runtime(&rt, &layout).expect("scene with lease");
    let lease_texts: Vec<String> = lease_scene
        .draw_calls
        .iter()
        .filter_map(|c| match c {
            DrawCall::RichText { spans, .. } => Some(rich_text_plain(spans)),
            _ => None,
        })
        .collect();
    assert!(
        lease_texts
            .iter()
            .any(|t| t.contains("EditLease: pilot/cleanup")),
        "status bar RichText must display active EditLease: {lease_texts:?}"
    );

    let blocked = run_mcp_batch(
        &mut mcp,
        &[
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"pilot.queue_cleanup","arguments":{"path":"target"},"_meta":{"target":"pilot/cleanup"}}}"#,
        ],
    );
    assert_eq!(
        blocked[0]["error"]["code"].as_i64(),
        Some(ERR_LEASE_CONFLICT)
    );
    assert_eq!(handle.snapshot().wait().revision, Revision::initial());
    assert!(handle.release_edit_lease(cleanup_key, human).wait());

    // 3. Agent queues `target` (Write -> Applied) and triggers high-risk `pilot.execute_cleanup`
    // (Destructive -> PendingApproval).
    let proposal = run_mcp_batch(
        &mut mcp,
        &[
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"pilot.queue_cleanup","arguments":{"path":"target"}}}"#,
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"pilot.execute_cleanup","arguments":{"reason":"clean target cache"}}}"#,
        ],
    );
    let queue_resp = proposal
        .iter()
        .find(|f| f.get("id").and_then(Value::as_i64) == Some(7))
        .expect("queue response");
    assert!(queue_resp.get("error").is_none());
    assert_eq!(
        queue_resp["result"]["structuredContent"]["state"],
        json!("applied")
    );

    let exec_resp = proposal
        .iter()
        .find(|f| f.get("id").and_then(Value::as_i64) == Some(8))
        .expect("execute_cleanup response");
    assert!(exec_resp.get("error").is_none());
    assert_eq!(exec_resp["result"]["_meta"]["pendingApproval"], json!(true));
    let structured = &exec_resp["result"]["structuredContent"];
    validate_instance(
        &export_core_schema(CoreSchemaName::DispatchOutcome),
        structured,
    )
    .expect("PendingApproval matches CoreSchemaName::DispatchOutcome");
    assert_eq!(structured["state"], json!("pending_approval"));
    let approval_id = structured["id"].as_u64().expect("pending approval id");
    assert!(
        proposal.iter().any(|f| {
            f.get("method").and_then(Value::as_str) == Some("notifications/resources/updated")
        }),
        "MCP subscriber must receive resource update notification"
    );

    // 4. Same KernelHandle immediately updates BOTH Desktop RenderScene (with native
    // DrawCall::RichText + inline approval slot) AND Terminal TUI.
    ui.sync_from_kernel();
    sync_layout(&mut rt, &mut layout);
    let pending_scene = SceneBuilder::build_for_runtime(&rt, &layout).expect("pending scene");
    let rich_calls: Vec<&Vec<TextSpan>> = pending_scene
        .draw_calls
        .iter()
        .filter_map(|c| match c {
            DrawCall::RichText { spans, .. } => Some(spans),
            _ => None,
        })
        .collect();
    assert!(
        rich_calls.len() >= 4,
        "expected >= 4 native DrawCall::RichText calls from StreamingMarkdownView + status bar, got {}",
        rich_calls.len()
    );
    let all_spans: Vec<&TextSpan> = rich_calls.iter().flat_map(|v| v.iter()).collect();
    assert!(all_spans.iter().any(|s| s.style.bold));
    assert!(all_spans.iter().any(|s| s.style.italic));
    assert!(all_spans.iter().any(|s| s.style.strikethrough));
    assert!(all_spans.iter().any(|s| s.style.monospace));
    assert!(all_spans.iter().any(|s| {
        s.style.bold && s.style.background_color.is_some() && s.text.contains("内联审批拦截")
    }));

    assert!(term_wakes.load(Ordering::SeqCst) >= 1);
    assert!(term_sync.sync_if_dirty());
    assert!(term.flush_frame());
    assert!(
        term.renderer()
            .buffer()
            .to_plain_text()
            .contains("待人工审批")
    );

    // 5. Human clicks the inline `批准执行` button inside StreamingMarkdownView -> immediate
    // execution, Revision 1 -> 2, and live RenderScene + Terminal TUI update.
    click_semantic_key(
        &mut rt,
        &mut layout,
        &format!("pilot/inline-approval/approve-{approval_id}"),
    );
    assert_eq!(handle.snapshot().wait().revision, Revision::new(2));
    assert!(handle.snapshot().wait().pending_approvals.is_empty());

    let approved_scene = SceneBuilder::build_for_runtime(&rt, &layout).expect("approved scene");
    let approved_rich_texts: Vec<String> = approved_scene
        .draw_calls
        .iter()
        .filter_map(|c| match c {
            DrawCall::RichText { spans, .. } => Some(rich_text_plain(spans)),
            _ => None,
        })
        .collect();
    assert!(
        approved_rich_texts
            .iter()
            .any(|t| t.contains("已批准执行") && t.contains("rev #2")),
        "approved RenderScene must emit updated DrawCall::RichText at rev #2: {approved_rich_texts:?}"
    );
    assert!(
        !approved_rich_texts
            .iter()
            .any(|t| t.contains("内联审批拦截")),
        "inline pending banner must clear after human approval"
    );

    assert!(term_sync.sync_if_dirty());
    assert!(term.flush_frame());
    let final_term = term.renderer().buffer().to_plain_text();
    assert!(!final_term.contains("待人工审批"));
    assert!(final_term.contains("executed:1"));

    // 6. Export NDJSON Action Log via both KernelHandle & MCP resource and verify deterministic
    // replay reproduces exact Revision & SemanticTree field-for-field.
    let ndjson = handle
        .export_action_log_ndjson()
        .wait()
        .expect("export ndjson");
    let mcp_log = run_mcp_batch(
        &mut mcp,
        &[
            r#"{"jsonrpc":"2.0","id":9,"method":"resources/read","params":{"uri":"ironside://action-log/ndjson"}}"#,
        ],
    );
    assert_eq!(
        mcp_log[0]["result"]["contents"][0]["text"].as_str(),
        Some(ndjson.as_str())
    );

    let entries = parse_action_log_ndjson(&ndjson).expect("parse ndjson");
    assert!(
        entries
            .iter()
            .any(|e| matches!(e.outcome, ActionLogOutcome::PendingApproval { .. }))
    );
    assert!(entries.iter().any(|e| matches!(
        e.outcome,
        ActionLogOutcome::ApprovalDecided {
            status: ApprovalStatus::Approved,
            ..
        }
    )));

    let replayed =
        replay_action_log_ndjson(PilotE2eKernelApp::sample(), pilot_e2e_config(), &ndjson)
            .expect("deterministic replay succeeds");
    let live_snap = handle.snapshot().wait();
    assert_eq!(replayed.revision(), live_snap.revision);
    assert_eq!(replayed.semantic_tree(), &live_snap.semantic_tree);
    assert_eq!(replayed.app().executed_cleanups, vec!["target".to_string()]);
}

#[test]
fn default_deny_policy_rejects_unauthorized_actor_over_mcp() {
    let kernel = AgentKernel::mount_with_config(PilotE2eKernelApp::sample(), pilot_e2e_config())
        .expect("mount");
    let handle = KernelHandle::local(kernel);
    let mut mcp = McpServerAdapter::new(handle.clone(), Actor::plugin("untrusted-plugin"));

    let resp = mcp
        .handle_request(JsonRpcRequest {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: Some(json!(1)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "pilot.queue_cleanup",
                "arguments": { "path": "target" }
            })),
        })
        .expect("plugin call response");
    assert_eq!(
        resp.error.as_ref().map(|e| e.code),
        Some(ERR_PERMISSION_DENIED)
    );
    assert_eq!(handle.snapshot().wait().revision, Revision::initial());
}
