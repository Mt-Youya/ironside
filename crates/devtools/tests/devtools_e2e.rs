use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, Actor, ActorSelector,
    CapabilityPolicy, CapabilityRule, Revision,
};
use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::Size;
use ironside_core::semantic::{
    SemanticKey, SemanticNodeDraft, SemanticRole, SemanticTree, SemanticTreeBuilder,
    SemanticTreeError,
};
use ironside_core::style::{FlexDirection, FlexLayout, LayoutMode, Style};
use ironside_debug::{DebugEvent, DebugEventKind, DebugLayer, DebugSeverity, DebugSink};
use ironside_devtools::cli_commands::{cmd_doctor, run_mcp_stdio_io};
#[cfg(unix)]
use ironside_devtools::{
    DebugModeConfig, DebugModeGuard, flush_frame, highlighted_widget, publish_ui_snapshot,
    query_live_endpoint_with_params, send_raw_jsonrpc_to_endpoint, set_highlighted_widget,
};
use ironside_devtools::{
    DiscoveryEntry, DiscoveryRegistry, DoctorSeverity, FrameAnalyzer, InspectorRpcState,
    InspectorViewData, TerminalPrettySink, TimeTravelReplayer, TraceRecord, TraceRecorder,
    TreeDoctor, URI_DEBUG_DOCTOR, URI_DEBUG_EVENTS, URI_DEBUG_FRAMES, URI_DEBUG_SUMMARY,
    URI_DEBUG_TREE, UiDebugSnapshot, UiNodeSnapshot, capture_ui_snapshot, explain_frame,
    export_chrome_trace_json, handle_inspector_jsonrpc, read_trace_ndjson,
    render_inspector_headless, summarize_trace, write_trace_ndjson,
};
use ironside_engine::layout::{LayoutTree, MonospaceTextMeasurer};
use ironside_engine::runtime::Runtime;
use ironside_kernel::{AgentKernel, KernelApp, KernelAppMetadata, KernelConfig};
use ironside_widget::Button;
use serde_json::{Value, json};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("id-{prefix}-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Minimal deterministic headless `KernelApp` used to test Revision time-travel replay.
#[derive(Default)]
struct CounterApp {
    count: i64,
    last_label: String,
}

impl KernelApp for CounterApp {
    fn metadata(&self) -> KernelAppMetadata {
        KernelAppMetadata::new("counter-demo", "Counter Demo", "0.1.0")
    }

    fn actions(&self) -> Vec<ActionDescriptor> {
        vec![ActionDescriptor::new(
            "counter.add",
            "Add",
            "Adds delta to counter and updates label",
            ActionRisk::Write,
            json!({
                "type": "object",
                "properties": {
                    "delta": { "type": "integer" },
                    "label": { "type": "string" }
                },
                "required": ["delta"]
            }),
        )]
    }

    fn execute(&mut self, request: &ActionRequest) -> Result<Value, ActionError> {
        if request.action != "counter.add" {
            return Err(ActionError::UnknownAction {
                action: request.action.clone(),
            });
        }
        let delta = request
            .params
            .get("delta")
            .and_then(Value::as_i64)
            .ok_or_else(|| ActionError::InvalidParams {
                reason: "missing integer `delta`".into(),
            })?;
        self.count += delta;
        if let Some(label) = request.params.get("label").and_then(Value::as_str) {
            self.last_label = label.to_string();
        }
        Ok(json!({ "count": self.count }))
    }

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
        let mut builder = SemanticTreeBuilder::new();
        let root = builder.set_root(
            SemanticNodeDraft::new(SemanticKey::new("counter/root")?, SemanticRole::Region)
                .with_label(format!("count={}", self.count)),
        )?;
        builder.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("counter/value")?, SemanticRole::Status)
                .with_label(self.last_label.clone())
                .with_value(self.count.to_string()),
        )?;
        builder.build()
    }
}

fn permissive_config() -> KernelConfig {
    let policy = CapabilityPolicy::default().with_rule(CapabilityRule::allow(ActorSelector::Any));
    KernelConfig {
        policy,
        ..KernelConfig::default()
    }
}

struct SampleUiApp;

impl Component for SampleUiApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(vec![
            WidgetNode::text("Inspector Demo"),
            WidgetNode::component(Button::new("Save")),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 6.0,
                ..FlexLayout::default()
            })),
            ..Style::empty()
        })
    }
}

fn sample_buggy_snapshot() -> UiDebugSnapshot {
    UiDebugSnapshot {
        viewport: [800.0, 600.0],
        widget_count: 6,
        focused_widget: Some(999), // STALE_FOCUS_TARGET
        hovered_widgets: vec![2],
        overlay_count: 0,
        nodes: vec![
            UiNodeSnapshot {
                id: 1,
                parent_id: None,
                kind: "Container".into(),
                bounds: Some([0.0, 0.0, 800.0, 600.0]),
                focusable: false,
                semantic_key: Some("app/root".into()),
                semantic_role: Some("Region".into()),
                semantic_label: Some("Root".into()),
                text: None,
                has_event_handlers: false,
                visible: true,
            },
            UiNodeSnapshot {
                id: 2,
                parent_id: Some(1),
                kind: "Container".into(),
                bounds: Some([10.0, 10.0, 0.0, 32.0]), // ZERO_SIZE_VISIBLE
                focusable: false,
                semantic_key: Some("dup/key".into()), // DUPLICATE_SEMANTIC_KEY
                semantic_role: None,
                semantic_label: None,
                text: None,
                has_event_handlers: false,
                visible: true,
            },
            UiNodeSnapshot {
                id: 3,
                parent_id: Some(1),
                kind: "Text".into(),
                bounds: Some([900.0, 10.0, 120.0, 20.0]), // CLIPPED_OUT_OF_VIEWPORT
                focusable: false,
                semantic_key: Some("dup/key".into()), // DUPLICATE_SEMANTIC_KEY
                semantic_role: None,
                semantic_label: None,
                text: Some("Offscreen".into()),
                has_event_handlers: false,
                visible: true,
            },
            UiNodeSnapshot {
                id: 4,
                parent_id: Some(1),
                kind: "Container".into(),
                bounds: Some([20.0, 40.0, 100.0, 36.0]),
                focusable: false, // INTERACTIVE_NOT_FOCUSABLE
                semantic_key: Some("btn/unlabeled".into()),
                semantic_role: Some("Button".into()),
                semantic_label: None, // MISSING_A11Y_LABEL
                text: None,
                has_event_handlers: true,
                visible: true,
            },
            UiNodeSnapshot {
                id: 5,
                parent_id: Some(1),
                kind: "Component".into(),
                bounds: Some([0.0, 0.0, 0.0, 0.0]), // Component wrapper excluded from ZERO_SIZE_VISIBLE
                focusable: false,
                semantic_key: None,
                semantic_role: None,
                semantic_label: None,
                text: None,
                has_event_handlers: false,
                visible: true,
            },
            UiNodeSnapshot {
                id: 6,
                parent_id: Some(1),
                kind: "Empty".into(),
                bounds: Some([0.0, 0.0, 0.0, 0.0]), // Empty excluded from ZERO_SIZE_VISIBLE
                focusable: false,
                semantic_key: None,
                semantic_role: None,
                semantic_label: None,
                text: None,
                has_event_handlers: false,
                visible: false,
            },
        ],
    }
}

#[test]
fn terminal_pretty_sink_formats_colored_and_plain_lines() {
    let events = vec![
        DebugEvent::new(
            1,
            1_250,
            DebugLayer::Layout,
            DebugEventKind::LayoutPass,
            "root-flex",
            "computed 12 nodes",
            Some(48),
        )
        .with_frame_id(7)
        .with_severity(DebugSeverity::Warn)
        .with_field("nodes", 12i64),
        DebugEvent::new(
            2,
            2_500,
            DebugLayer::Reactivity,
            DebugEventKind::SignalWrite,
            "counter",
            "0 -> 1",
            None,
        )
        .with_frame_id(7),
    ];

    let mut colored = TerminalPrettySink::new(Vec::<u8>::new())
        .with_ansi_color(true)
        .with_indent(2);
    colored.on_events(&events);
    let colored_out = String::from_utf8(colored.into_inner()).expect("utf8");
    assert!(colored_out.contains("\x1b[33m")); // Layout yellow ANSI
    assert!(colored_out.contains("[frame#7]"));
    assert!(colored_out.contains("[WARN ]"));
    assert!(colored_out.contains("[LAYOUT    ]"));
    assert!(colored_out.contains("root-flex"));
    assert!(colored_out.contains("(48us)"));
    assert!(colored_out.contains("{nodes=12}"));
    assert!(colored_out.starts_with("  "));

    let mut plain = TerminalPrettySink::new(Vec::<u8>::new()).with_ansi_color(false);
    plain.on_events(&events);
    let plain_out = String::from_utf8(plain.into_inner()).expect("utf8");
    assert!(!plain_out.contains("\x1b["));
    assert!(plain_out.contains("#1"));
    assert!(plain_out.contains("+1.250ms"));
    assert!(plain_out.contains("[frame#7]"));
    assert!(plain_out.contains("signal_write"));
    assert!(plain_out.contains("0 -> 1"));
}

#[test]
fn trace_ndjson_roundtrip_summary_and_perfetto_chrome_trace_export() {
    let events = vec![
        DebugEvent::new(
            1,
            1_000,
            DebugLayer::Layout,
            DebugEventKind::HitTest,
            "btn-save",
            "hit (10,20)",
            None,
        )
        .with_frame_id(1)
        .with_trace_id("4bf92f3577b34da6a3ce929d0e0e4736"),
        DebugEvent::new(
            2,
            1_050,
            DebugLayer::Reactivity,
            DebugEventKind::SignalWrite,
            "counter",
            "0 -> 1",
            None,
        )
        .with_frame_id(1),
        DebugEvent::new(
            3,
            1_100,
            DebugLayer::Engine,
            DebugEventKind::WidgetRebuild,
            "ui.runtime.update",
            "reconciled",
            Some(90),
        )
        .with_frame_id(1)
        .with_span_ids(Some(10), None)
        .with_field("widgets.rebuilt", 3i64),
        DebugEvent::new(
            4,
            1_200,
            DebugLayer::Layout,
            DebugEventKind::LayoutPass,
            "root",
            "flex pass",
            Some(120),
        )
        .with_frame_id(1)
        .with_span_ids(Some(11), Some(10))
        .with_severity(DebugSeverity::Info)
        .with_field("nodes", 24i64),
        DebugEvent::new(
            5,
            1_350,
            DebugLayer::Scene,
            DebugEventKind::Counter,
            "scene.draw_calls",
            "18",
            None,
        )
        .with_frame_id(1)
        .with_field("value", 18.0f64),
        DebugEvent::new(
            6,
            1_400,
            DebugLayer::Render,
            DebugEventKind::FrameTiming,
            "gpu-frame",
            "present",
            Some(450),
        )
        .with_frame_id(1)
        .with_span_ids(Some(12), None),
    ];

    let mut recorder = TraceRecorder::new(Vec::<u8>::new());
    recorder.on_events(&events);
    assert_eq!(recorder.written_count(), 6);
    let ndjson = String::from_utf8(recorder.into_inner()).expect("utf8");

    let parsed = read_trace_ndjson(&ndjson).expect("parse ndjson");
    assert_eq!(parsed.len(), 6);
    assert_eq!(parsed[3].layer, "layout");
    assert_eq!(parsed[3].severity, "info");
    assert_eq!(parsed[3].frame_id, 1);
    assert_eq!(parsed[3].span_id, Some(11));
    assert_eq!(parsed[3].parent_span_id, Some(10));
    assert_eq!(
        parsed[0].trace_id.as_deref(),
        Some("4bf92f3577b34da6a3ce929d0e0e4736")
    );

    // Legacy NDJSON without new optional fields still deserializes cleanly.
    let legacy = r#"{"seq":9,"timestamp_us":50,"layer":"layout","kind":"layout_pass","target":"old","detail":"v1"}"#;
    let legacy_parsed = read_trace_ndjson(legacy).expect("legacy parse");
    assert_eq!(legacy_parsed[0].severity, "debug");
    assert_eq!(legacy_parsed[0].frame_id, 0);
    assert!(legacy_parsed[0].fields.is_empty());

    let rewritten = write_trace_ndjson(&parsed).expect("serialize ndjson");
    assert_eq!(read_trace_ndjson(&rewritten).expect("reparse"), parsed);

    let summary = summarize_trace(&parsed);
    let layout_sum = summary.iter().find(|s| s.layer == "layout").unwrap();
    assert_eq!(layout_sum.event_count, 2);
    assert_eq!(layout_sum.timed_count, 1);
    assert_eq!(layout_sum.total_duration_us, 120);

    // Perfetto / Chrome Trace Event Format assertions.
    let chrome_json = export_chrome_trace_json(&parsed);
    let doc: Value = serde_json::from_str(&chrome_json).expect("valid JSON");
    let trace_events = doc["traceEvents"].as_array().expect("traceEvents array");

    // 1. Thread metadata events (`ph: "M"`, `name: "thread_name"`).
    let thread_meta: Vec<&Value> = trace_events
        .iter()
        .filter(|e| e["ph"] == "M" && e["name"] == "thread_name")
        .collect();
    assert!(
        thread_meta.len() >= 11,
        "expected thread_name lanes for all 11 layers"
    );
    assert!(
        thread_meta
            .iter()
            .any(|e| e["args"]["name"] == "ironside.layout")
    );

    // 2. Complete spans (`ph: "X"`) with structured fields, span_id, parent_span_id, severity.
    let layout_span = trace_events
        .iter()
        .find(|e| e["ph"] == "X" && e["name"] == "layout_pass:root")
        .expect("layout_pass complete span");
    assert_eq!(layout_span["ts"], 1_200);
    assert_eq!(layout_span["dur"], 120);
    assert_eq!(layout_span["args"]["severity"], "info");
    assert_eq!(layout_span["args"]["frame_id"], 1);
    assert_eq!(layout_span["args"]["span_id"], 11);
    assert_eq!(layout_span["args"]["parent_span_id"], 10);
    assert_eq!(layout_span["args"]["nodes"], 24);

    // 3. Counter track (`ph: "C"`) for `scene.draw_calls`.
    let counter_ev = trace_events
        .iter()
        .find(|e| e["ph"] == "C" && e["name"] == "scene.draw_calls")
        .expect("counter track event");
    assert_eq!(counter_ev["args"]["scene.draw_calls"], 18.0);

    // 4. Instant event (`ph: "i"`, `s: "t"`).
    let instant_ev = trace_events
        .iter()
        .find(|e| e["ph"] == "i" && e["name"] == "hit_test:btn-save")
        .expect("instant hit_test event");
    assert_eq!(instant_ev["s"], "t");
    assert_eq!(
        instant_ev["args"]["trace_id"],
        "4bf92f3577b34da6a3ce929d0e0e4736"
    );

    // 5. Causal Flow arrows (`ph: "s"` -> `"f"`, `cat: "frame.flow"`, `id: 1`).
    let flow_starts: Vec<&Value> = trace_events
        .iter()
        .filter(|e| e["ph"] == "s" && e["cat"] == "frame.flow" && e["id"] == 1)
        .collect();
    let flow_finishes: Vec<&Value> = trace_events
        .iter()
        .filter(|e| e["ph"] == "f" && e["cat"] == "frame.flow" && e["id"] == 1)
        .collect();
    assert_eq!(flow_starts.len(), 4, "5 non-counter events -> 4 flow hops");
    assert_eq!(flow_finishes.len(), 4);
}

#[test]
fn tree_doctor_detects_all_six_ui_bug_classes_and_captures_live_runtime() {
    let snap = sample_buggy_snapshot();
    let findings = TreeDoctor::diagnose(&snap);
    let codes: HashSet<&str> = findings.iter().map(|f| f.code.as_str()).collect();

    assert!(codes.contains("ZERO_SIZE_VISIBLE"), "{findings:?}");
    assert!(codes.contains("CLIPPED_OUT_OF_VIEWPORT"), "{findings:?}");
    assert!(codes.contains("INTERACTIVE_NOT_FOCUSABLE"), "{findings:?}");
    assert!(codes.contains("MISSING_A11Y_LABEL"), "{findings:?}");
    assert!(codes.contains("DUPLICATE_SEMANTIC_KEY"), "{findings:?}");
    assert!(codes.contains("STALE_FOCUS_TARGET"), "{findings:?}");

    // Component and Empty zero-size nodes must NOT trigger ZERO_SIZE_VISIBLE.
    assert!(
        !findings
            .iter()
            .any(|f| f.code == "ZERO_SIZE_VISIBLE" && matches!(f.widget_id, Some(5 | 6)))
    );

    let stale = findings
        .iter()
        .find(|f| f.code == "STALE_FOCUS_TARGET")
        .unwrap();
    assert_eq!(stale.severity, DoctorSeverity::Error);
    assert_eq!(stale.widget_id, Some(999));

    // Also test real Runtime + LayoutTree snapshot capture.
    let mut runtime = Runtime::new();
    runtime.mount(SampleUiApp);
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(runtime.widget_tree().expect("mounted tree"));
    let viewport = Size::new(400.0, 240.0);
    layout.compute(viewport, &MonospaceTextMeasurer::default());

    let captured = capture_ui_snapshot(&runtime, &layout, viewport);
    assert_eq!(captured.viewport, [400.0, 240.0]);
    assert!(captured.widget_count >= 3);
    assert!(captured.nodes.iter().any(|n| n.bounds.is_some()));
}

#[test]
fn frame_analyzer_flags_jank_and_signal_storm_and_explains_causal_chain() {
    let mut records = vec![
        // Frame 1: smooth 120fps frame
        TraceRecord::from(
            DebugEvent::new(
                1,
                100,
                DebugLayer::Layout,
                DebugEventKind::LayoutPass,
                "root",
                "ok",
                Some(1_200),
            )
            .with_frame_id(1),
        ),
        TraceRecord::from(
            DebugEvent::new(
                2,
                1_400,
                DebugLayer::Scene,
                DebugEventKind::Counter,
                "scene.draw_calls",
                "12",
                None,
            )
            .with_frame_id(1)
            .with_field("value", 12.0f64),
        ),
        // Frame 2: jank_60fps (> 16_667us) + signal_storm (> 32 writes) + nested spans + Warn anomaly
        TraceRecord::from(
            DebugEvent::new(
                3,
                20_000,
                DebugLayer::Engine,
                DebugEventKind::WidgetRebuild,
                "ui.runtime.update",
                "heavy rebuild",
                Some(5_000),
            )
            .with_frame_id(2)
            .with_span_ids(Some(100), None),
        ),
        TraceRecord::from(
            DebugEvent::new(
                4,
                25_100,
                DebugLayer::Layout,
                DebugEventKind::LayoutPass,
                "taffy.compute",
                "deep tree",
                Some(8_000),
            )
            .with_frame_id(2)
            .with_span_ids(Some(101), Some(100)),
        ),
        TraceRecord::from(
            DebugEvent::new(
                5,
                33_200,
                DebugLayer::Render,
                DebugEventKind::FrameTiming,
                "gpu.present",
                "slow upload",
                Some(6_000),
            )
            .with_frame_id(2)
            .with_severity(DebugSeverity::Warn)
            .with_span_ids(Some(102), None),
        ),
    ];

    for i in 0..35u64 {
        records.push(TraceRecord::from(
            DebugEvent::new(
                100 + i,
                20_010 + i,
                DebugLayer::Reactivity,
                DebugEventKind::SignalWrite,
                "scroll_y",
                format!("{i}"),
                None,
            )
            .with_frame_id(2),
        ));
    }

    let reports = FrameAnalyzer::analyze(&records);
    assert_eq!(reports.len(), 2);

    assert_eq!(reports[0].frame_id, 1);
    assert!(!reports[0].jank_60fps);
    assert!(!reports[0].jank_120fps);
    assert!(!reports[0].signal_storm);
    assert_eq!(reports[0].draw_calls, 12);

    assert_eq!(reports[1].frame_id, 2);
    assert_eq!(reports[1].total_us, 19_000);
    assert!(reports[1].jank_60fps);
    assert!(reports[1].jank_120fps);
    assert!(reports[1].signal_storm);
    assert_eq!(reports[1].signal_writes, 35);
    assert_eq!(reports[1].rebuilds, 1);

    let chain = explain_frame(&records, 2);
    assert_eq!(chain.frame_id, 2);
    assert!(chain.summary.contains("jank_60fps"));
    assert!(chain.summary.contains("signal_storm"));
    assert!(
        chain
            .steps
            .iter()
            .any(|s| s.target == "taffy.compute" && s.depth == 1),
        "child span should be indented at depth 1: {:?}",
        chain.steps
    );
    assert!(
        chain.anomalies.len() >= 3,
        "anomalies: {:?}",
        chain.anomalies
    );
    assert!(chain.narrative.contains("taffy.compute"));

    // Offline `cmd_doctor` works on both UiDebugSnapshot JSON and .ironside-trace NDJSON files.
    let dir = unique_temp_dir("doctor-cli");
    let snap_file = dir.join("snapshot.json");
    let trace_file = dir.join("session.ironside-trace");
    fs::write(
        &snap_file,
        serde_json::to_string(&sample_buggy_snapshot()).unwrap(),
    )
    .unwrap();
    fs::write(&trace_file, write_trace_ndjson(&records).unwrap()).unwrap();
    cmd_doctor(&snap_file, true).expect("doctor on snapshot");
    cmd_doctor(&trace_file, true).expect("doctor on trace");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_inspector_in_process_protocol_and_stdio_loop() {
    let records = vec![
        TraceRecord::from(
            DebugEvent::new(
                1,
                500,
                DebugLayer::Layout,
                DebugEventKind::LayoutPass,
                "root",
                "flex",
                Some(2_000),
            )
            .with_frame_id(3),
        ),
        TraceRecord::from(
            DebugEvent::new(
                2,
                2_600,
                DebugLayer::Scene,
                DebugEventKind::Counter,
                "scene.draw_calls",
                "9",
                None,
            )
            .with_frame_id(3)
            .with_field("value", 9.0f64),
        ),
    ];
    let state = InspectorRpcState::new(records, Some(sample_buggy_snapshot()));

    // 1. server/discover (MCP 2026-07-28) + legacy initialize + -32022 version rejection
    let discover = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":100,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
    );
    assert_eq!(discover["result"]["resultType"], "complete");
    assert!(
        discover["result"]["supportedVersions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "2026-07-28")
    );
    assert_eq!(
        discover["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "ironside-inspector"
    );
    let bad_ver = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":101,"method":"resources/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"1999-01-01"}}}"#,
    );
    assert_eq!(bad_ver["error"]["code"], -32022);
    assert_eq!(bad_ver["error"]["data"]["requested"], "1999-01-01");

    let init = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    );
    assert_eq!(init["result"]["protocolVersion"], "2026-07-28");
    assert_eq!(init["result"]["resultType"], "complete");
    assert_eq!(init["result"]["serverInfo"]["name"], "ironside-inspector");

    // 2. resources/list
    let res_list = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#,
    );
    let uris: HashSet<&str> = res_list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["uri"].as_str())
        .collect();
    for expected_uri in [
        URI_DEBUG_SUMMARY,
        URI_DEBUG_TREE,
        URI_DEBUG_DOCTOR,
        URI_DEBUG_FRAMES,
        URI_DEBUG_EVENTS,
    ] {
        assert!(
            uris.contains(expected_uri),
            "missing resource {expected_uri}"
        );
        let read_req = json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "resources/read",
            "params": { "uri": expected_uri }
        });
        let read_resp = handle_inspector_jsonrpc(&state, &read_req.to_string());
        let text = read_resp["result"]["contents"][0]["text"]
            .as_str()
            .expect("resource text");
        let parsed: Value = serde_json::from_str(text).expect("valid resource JSON");
        assert!(parsed.is_object());
    }

    // 3. tools/list
    let tools_list =
        handle_inspector_jsonrpc(&state, r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#);
    let tool_names: HashSet<&str> = tools_list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected_tool in [
        "debug.diagnose_tree",
        "debug.query_events",
        "debug.explain_frame",
        "debug.export_perfetto",
        "debug.highlight_widget",
    ] {
        assert!(
            tool_names.contains(expected_tool),
            "missing tool {expected_tool}"
        );
    }

    // 4. tools/call -> debug.diagnose_tree
    let diag_resp = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"debug.diagnose_tree","arguments":{}}}"#,
    );
    let diag_json: Value =
        serde_json::from_str(diag_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(diag_json["finding_count"].as_u64().unwrap() >= 6);

    // 5. tools/call -> debug.explain_frame
    let explain_resp = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"debug.explain_frame","arguments":{"frame_id":3}}}"#,
    );
    let explain_json: Value = serde_json::from_str(
        explain_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(explain_json["frame_id"], 3);
    assert_eq!(explain_json["steps"].as_array().unwrap().len(), 2);

    // 6. tools/call -> debug.highlight_widget
    let hl_resp = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"debug.highlight_widget","arguments":{"widget_id":42}}}"#,
    );
    assert_eq!(state.highlighted_widget(), Some(42));
    assert!(
        hl_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("42")
    );

    // 7. tools/call -> debug.export_perfetto
    let perf_resp = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"debug.export_perfetto","arguments":{}}}"#,
    );
    let perf_doc: Value =
        serde_json::from_str(perf_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(
        perf_doc["traceEvents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["ph"] == "C" && e["name"] == "scene.draw_calls")
    );

    // 8. mcp-stdio framing loop skips notifications without `id` and responds to requests.
    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\"}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"debug/frames\"}\n"
    );
    let mut output = Vec::new();
    run_mcp_stdio_io(Cursor::new(input), &mut output, None, &state).expect("stdio loop");
    let lines: Vec<&str> = std::str::from_utf8(&output).unwrap().lines().collect();
    assert_eq!(lines.len(), 2, "notification must not emit a response");
    let resp1: Value = serde_json::from_str(lines[0]).unwrap();
    let resp2: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(resp1["result"]["protocolVersion"], "2026-07-28");
    assert_eq!(resp2["result"]["frames"][0]["frame_id"], 3);
}

#[cfg(unix)]
#[test]
fn live_debug_mode_guard_serves_full_mcp_and_updates_highlighted_widget() {
    let dir = unique_temp_dir("live-mcp");
    ironside_debug::clear_sinks();
    let _ = ironside_debug::drain_events();
    set_highlighted_widget(None);

    let mut cfg = DebugModeConfig::new("live-mcp-app");
    cfg.pretty_stderr = false;
    cfg.discovery_dir = Some(dir.clone());
    let guard = DebugModeGuard::start(cfg).expect("start debug guard");

    publish_ui_snapshot(sample_buggy_snapshot());
    let frame = ironside_debug::begin_frame();
    ironside_debug::push_event(
        DebugLayer::Layout,
        DebugEventKind::LayoutPass,
        "root",
        "live pass",
        Some(350),
    );
    ironside_debug::push_counter(DebugLayer::Scene, "scene.draw_calls", 14.0);
    let _ = flush_frame();

    // MCP server/discover & initialize over Unix socket.
    let init = send_raw_jsonrpc_to_endpoint(
        guard.endpoint(),
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
    )
    .expect("live initialize");
    assert_eq!(init["result"]["protocolVersion"], "2026-07-28");
    assert_eq!(init["result"]["resultType"], "complete");

    // MCP resources/read -> ironside://debug/doctor
    let doctor = send_raw_jsonrpc_to_endpoint(
        guard.endpoint(),
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "resources/read",
            "params": { "uri": URI_DEBUG_DOCTOR }
        })
        .to_string(),
    )
    .expect("live doctor resource");
    let doctor_doc: Value =
        serde_json::from_str(doctor["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert!(doctor_doc["finding_count"].as_u64().unwrap() >= 6);

    // MCP tools/call -> debug.highlight_widget updates process-wide highlighted_widget().
    let _ = send_raw_jsonrpc_to_endpoint(
        guard.endpoint(),
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"debug.highlight_widget","arguments":{"widget_id":77}}}"#,
    )
    .expect("live highlight");
    assert_eq!(highlighted_widget(), Some(77));

    // Direct JSON-RPC shorthand with params -> debug/explain_frame.
    let explained = query_live_endpoint_with_params(
        guard.endpoint(),
        "debug/explain_frame",
        json!({ "frame_id": frame }),
    )
    .expect("live explain_frame");
    assert_eq!(explained["frame_id"], frame);
    assert!(explained["steps"].as_array().unwrap().len() >= 2);

    // Clear highlight via direct shorthand.
    let _ = query_live_endpoint_with_params(
        guard.endpoint(),
        "debug/highlight",
        json!({ "widget_id": null }),
    )
    .expect("clear highlight");
    assert_eq!(highlighted_widget(), None);

    drop(guard);
    ironside_debug::clear_sinks();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn discovery_registry_register_list_and_stale_cleanup() {
    let dir = unique_temp_dir("discovery");
    let registry = DiscoveryRegistry::new(&dir);

    let live_pid = std::process::id();
    let live_entry = DiscoveryEntry::for_current_process("todo-desktop", &dir);
    let stale_pid = 999_999_991u32;
    let stale_entry = DiscoveryEntry::new(
        stale_pid,
        "crashed-app",
        DiscoveryEntry::default_endpoint(&dir, stale_pid),
    );

    registry.register(&live_entry).expect("register live");
    registry.register(&stale_entry).expect("register stale");

    let listed = registry.list().expect("list entries");
    assert_eq!(listed.len(), 2);
    assert_eq!(
        registry.read(live_pid).expect("read live").as_ref(),
        Some(&live_entry)
    );

    let pruned = registry
        .prune_stale_with(|pid| pid == live_pid)
        .expect("prune stale");
    assert_eq!(pruned, vec![stale_pid]);

    let remaining = registry.list().expect("list remaining");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].pid, live_pid);
    assert_eq!(remaining[0].app_name, "todo-desktop");

    assert!(registry.unregister(live_pid).expect("unregister"));
    assert!(registry.list().expect("list empty").is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn time_travel_replayer_steps_through_revisions_zero_to_three() {
    let mut live_kernel =
        AgentKernel::mount_with_config(CounterApp::default(), permissive_config())
            .expect("mount live kernel");
    let human = Actor::human("alice");

    for (delta, label) in [(10, "step-1"), (5, "step-2"), (-3, "step-3")] {
        live_kernel
            .dispatch(ActionRequest::new(
                human.clone(),
                "counter.add",
                json!({ "delta": delta, "label": label }),
            ))
            .expect("dispatch action");
    }
    assert_eq!(live_kernel.revision(), Revision::new(3));
    assert_eq!(live_kernel.app().count, 12);

    let entries = live_kernel.action_log().expect("read action log");
    assert_eq!(entries.len(), 3);

    let replayer = TimeTravelReplayer::from_slice(&entries);
    assert_eq!(replayer.max_revision(), Revision::new(3));
    assert_eq!(
        replayer.available_revisions(),
        vec![
            Revision::new(0),
            Revision::new(1),
            Revision::new(2),
            Revision::new(3),
        ]
    );

    let expected = [
        (0u64, "0", ""),
        (1u64, "10", "step-1"),
        (2u64, "15", "step-2"),
        (3u64, "12", "step-3"),
    ];
    for (rev, expected_val, expected_label) in expected {
        let replayed = replayer
            .replay_to(
                CounterApp::default(),
                permissive_config(),
                Revision::new(rev),
            )
            .expect("replay to revision");
        assert_eq!(replayed.revision(), Revision::new(rev));
        let val_node = replayed
            .semantic_tree()
            .get_by_key(&SemanticKey::new("counter/value").unwrap())
            .expect("counter/value node");
        assert_eq!(val_node.value.as_deref(), Some(expected_val));
        assert_eq!(val_node.label.as_deref(), Some(expected_label));
    }

    assert_eq!(live_kernel.revision(), Revision::new(3));
    assert_eq!(live_kernel.app().count, 12);

    assert!(
        replayer
            .replay_to(CounterApp::default(), permissive_config(), Revision::new(4))
            .is_err()
    );
}

#[test]
fn inspector_tui_headless_render_displays_tabs_and_data_table() {
    let data = InspectorViewData {
        apps: vec![DiscoveryEntry::new(
            4242,
            "workspace-pilot",
            "/tmp/ironside-4242.sock",
        )],
        trace_records: vec![TraceRecord::from(DebugEvent::new(
            1,
            500,
            DebugLayer::Layout,
            DebugEventKind::LayoutPass,
            "root",
            "flex",
            Some(42),
        ))],
        action_entries: Vec::new(),
    };

    let frame = render_inspector_headless(data, "elements", 180, 70);
    assert!(
        frame.contains("Ironside Inspector"),
        "missing title: {frame}"
    );
    assert!(frame.contains("Elements"), "missing Elements tab: {frame}");
    assert!(frame.contains("Console"), "missing Console tab: {frame}");
    assert!(
        frame.contains("Performance"),
        "missing Performance tab: {frame}"
    );
    assert!(frame.contains("Actions"), "missing Actions tab: {frame}");
    assert!(
        frame.contains("workspace-pilot"),
        "missing discovered app row: {frame}"
    );
}

#[test]
fn mcp_capture_frame_is_read_only_and_returns_base64_rgba() {
    use ironside_devtools::{clear_captured_frame, publish_captured_frame};

    clear_captured_frame();
    let state = InspectorRpcState::new(Vec::new(), None);

    let tools =
        handle_inspector_jsonrpc(&state, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    let capture_tool = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "debug.capture_frame")
        .expect("debug.capture_frame must be listed");
    assert_eq!(capture_tool["annotations"]["readOnlyHint"], true);
    assert_eq!(capture_tool["annotations"]["destructiveHint"], false);

    let rgba: [u8; 8] = [255, 0, 128, 255, 10, 20, 30, 255];
    publish_captured_frame(2, 1, &rgba);

    let resp = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"debug.capture_frame","arguments":{}}}"#,
    );
    let structured = &resp["result"]["structuredContent"];
    assert_eq!(structured["available"], true);
    assert_eq!(structured["width"], 2);
    assert_eq!(structured["height"], 1);
    assert_eq!(structured["format"], "rgba8");
    assert_eq!(structured["byte_len"], 8);
    assert_eq!(structured["read_only"], true);
    assert_eq!(structured["data_base64"], "/wCA/woUHv8=");

    let direct = handle_inspector_jsonrpc(
        &state,
        r#"{"jsonrpc":"2.0","id":3,"method":"debug/capture_frame"}"#,
    );
    assert_eq!(direct["result"]["data_base64"], "/wCA/woUHv8=");
    clear_captured_frame();
}

#[cfg(unix)]
#[test]
fn persistent_local_attach_session_serves_multiple_requests_and_tracks_active_inspector() {
    use ironside_devtools::{LocalAttachSession, has_active_inspector};

    let dir = unique_temp_dir("persistent-attach");
    let mut cfg = DebugModeConfig::new("persistent-demo");
    cfg.pretty_stderr = false;
    cfg.discovery_dir = Some(dir.clone());
    let guard = DebugModeGuard::start(cfg).expect("start debug mode");

    assert!(!has_active_inspector());
    let mut session = LocalAttachSession::connect(guard.endpoint()).expect("connect persistent");

    let r1 = session.query("ping", json!({})).expect("first ping");
    assert_eq!(r1["ok"], true);
    assert!(has_active_inspector());

    let r2 = session
        .query("server/discover", json!({}))
        .expect("second discover on same socket");
    assert_eq!(r2["resultType"], "complete");

    let r3 = session
        .query("debug/summary", json!({}))
        .expect("third summary on same socket");
    assert!(r3.is_object());

    drop(session);
    // Give the server thread a brief moment to observe EOF and decrement the counter.
    for _ in 0..40 {
        if !has_active_inspector() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!has_active_inspector());

    drop(guard);
    let _ = fs::remove_dir_all(&dir);
}
