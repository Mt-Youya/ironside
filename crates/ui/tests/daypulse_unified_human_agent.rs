//! Unified Human + AI Agent integration tests for the flagship **Daypulse** app:
//! 1. Single `AgentKernel` source of truth shared across Human UI clicks, `KernelHandle`, and
//!    MCP `2026-07-28` JSON-RPC `tools/call` with strictly monotonic `Revision` consistency.
//! 2. Real 10,000+ variable-height virtualized `History` archive with `Event::Wheel` scrolling,
//!    exact `top_spacer` / `bottom_spacer` geometry, constant O(visible) mounted rows, and live search.
//! 3. `WeeklyRecap` consuming live `AnimatedReorderState` FLIP spring offsets in `RenderScene.draw_transforms`.
//! 4. Destructive `daypulse.export_archive` approval gate for `ActorKind::Agent` -> Human approval.
//! 5. Cross-thread `DaypulseApp::from_kernel(KernelHandle::spawn(...), ...)` synchronization.

use ironside_core::agent::{
    ActionRequest, Actor, ActorKind, ApprovalDecision, ApprovalStatus, DispatchOutcome,
};
use ironside_core::component::{
    Event, Modifiers, PointerButton, PointerEvent, ScrollDelta, WheelEvent,
};
use ironside_core::geometry::Size;
use ironside_core::rich_text::TextSpan;
use ironside_core::scene::DrawCall;
use ironside_core::types::WidgetId;
use ironside_core::widget::WidgetTree;
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer, SceneBuilder};
use ironside_engine::runtime::Runtime;
use ironside_kernel::{AgentKernel, KernelHandle};
use ironside_protocol::jsonrpc::{JSONRPC_VERSION, JsonRpcRequest};
use ironside_protocol::mcp::McpServerAdapter;
use ironside_ui::flagship::{
    DaypulseApp, DaypulseKernelApp, DaypulseTab, HISTORY_SHORT_ROW_HEIGHT, HISTORY_TALL_ROW_HEIGHT,
    HISTORY_VIEWPORT_HEIGHT, daypulse_default_kernel_config,
};
use serde_json::json;

const VIEWPORT: Size<f32> = Size {
    width: 420.0,
    height: 860.0,
};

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

fn find_all_with_key_prefix(tree: &WidgetTree, prefix: &str) -> Vec<WidgetId> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_id()];
    while let Some(id) = stack.pop() {
        let Some(w) = tree.get(id) else {
            continue;
        };
        let matched = w
            .semantics()
            .is_some_and(|s| s.key.as_str().starts_with(prefix))
            || w.semantic_key()
                .is_some_and(|k| k.as_str().starts_with(prefix));
        if matched {
            out.push(id);
        }
        stack.extend_from_slice(w.children());
    }
    out
}

fn click_semantic_key(rt: &mut Runtime, layout: &mut LayoutTree, key: &str) {
    sync_layout(rt, layout);
    let tree = rt.widget_tree().expect("widget tree");
    let id = find_by_semantic_key(tree, key)
        .unwrap_or_else(|| panic!("semantic key `{key}` not found in mounted tree"));
    let rect = layout
        .geometry(id)
        .unwrap_or_else(|| panic!("no geometry for `{key}`"))
        .rect;
    let center = (rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
    let _ = rt.dispatch_event(Event::Pointer(PointerEvent::down(
        id,
        center,
        PointerButton::Left,
    )));
    sync_layout(rt, layout);
}

fn scene_texts(rt: &Runtime, layout: &LayoutTree) -> Vec<String> {
    let scene = SceneBuilder::build_for_runtime(rt, layout).expect("build scene");
    scene
        .draw_calls
        .into_iter()
        .filter_map(|c| match c {
            DrawCall::Text { text, .. } => Some(text),
            DrawCall::RichText { spans, .. } => {
                Some(ironside_core::rich_text::rich_text_plain(&spans))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn human_ui_and_ai_agent_mcp_share_single_live_state_and_monotonic_revision() {
    let app = DaypulseApp::new();
    let handle = app.kernel_handle();
    let shared = app.shared_state();

    let mut rt = Runtime::new();
    let mut layout = LayoutTree::new();
    rt.mount(app.clone());
    sync_layout(&mut rt, &mut layout);

    let r0 = handle.snapshot().wait().revision.value();

    // 1. Human clicks floating `+` button -> opens sheet through AgentKernel.
    click_semantic_key(&mut rt, &mut layout, "daypulse/nav/sheet");
    let r1 = handle.snapshot().wait().revision.value();
    assert!(r1 > r0, "human opening sheet must advance kernel revision");
    assert!(shared.read().unwrap().log_sheet.is_open());

    // Settle sheet transition so submit pill is laid out cleanly, then human clicks submit.
    {
        let mut st = shared.write().unwrap();
        for _ in 0..8 {
            st.step_animations(100);
        }
        st.draft_title = "Human Essay".to_string();
        st.draft_duration_min = 40;
    }
    app.sync_from_kernel();
    click_semantic_key(&mut rt, &mut layout, "daypulse/sheet/submit");
    let r2 = handle.snapshot().wait().revision.value();
    assert!(
        r2 > r1,
        "human logging session must advance kernel revision"
    );
    assert_eq!(shared.read().unwrap().sessions[0].title, "Human Essay");

    // 2. Human clicks `My shelf` nav pill -> dispatches daypulse.switch_tab through AgentKernel.
    {
        let mut st = shared.write().unwrap();
        for _ in 0..8 {
            st.step_animations(100);
        }
    }
    app.state_signal().update(|s| {
        s.step_animations(500);
    });
    click_semantic_key(&mut rt, &mut layout, "daypulse/nav/my_shelf");
    let r3 = handle.snapshot().wait().revision.value();
    assert!(r3 > r2, "human switching tab must advance kernel revision");
    assert_eq!(shared.read().unwrap().active_tab, DaypulseTab::MyShelf);

    let snap_after_human = handle.snapshot().wait();
    let shelf_nav = snap_after_human
        .semantic_tree
        .nodes()
        .values()
        .find(|n| n.key.as_str() == "daypulse/nav/my_shelf")
        .expect("shelf nav semantic node");
    assert!(shelf_nav.state.selected);

    // 3. AI Agent dispatches directly via shared KernelHandle.
    let agent_res = handle
        .dispatch(ActionRequest::new(
            Actor::agent("planner-agent"),
            "daypulse.log_session",
            json!({
                "category": "movies",
                "title": "Quantum Dune",
                "notes": "Agent curated screening",
                "duration_min": 110
            }),
        ))
        .wait()
        .expect("agent log_session");
    assert!(matches!(agent_res, DispatchOutcome::Applied(_)));
    let r4 = handle.snapshot().wait().revision.value();
    assert!(r4 > r3, "agent log_session must advance monotonic revision");

    // 4. Real MCP 2026-07-28 server adapter executes `tools/call` on the EXACT same KernelHandle.
    let mut mcp = McpServerAdapter::new(handle.clone(), Actor::agent("mcp-copilot"));
    let log_resp = mcp
        .handle_request(JsonRpcRequest {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: Some(json!(1)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "daypulse.log_session",
                "arguments": {
                    "category": "music",
                    "title": "MCP Symphonic",
                    "notes": "Logged via MCP 2026-07-28",
                    "duration_min": 75
                }
            })),
        })
        .expect("mcp log_session response");
    assert!(
        log_resp.error.is_none(),
        "MCP log_session error: {:?}",
        log_resp.error
    );
    let r5 = handle.snapshot().wait().revision.value();
    assert!(r5 > r4);

    let tab_resp = mcp
        .handle_request(JsonRpcRequest {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "daypulse.switch_tab",
                "arguments": { "tab": "today" }
            })),
        })
        .expect("mcp switch_tab response");
    assert!(
        tab_resp.error.is_none(),
        "MCP switch_tab error: {:?}",
        tab_resp.error
    );
    let r6 = app.sync_from_kernel();
    assert!(r6 > r5);
    assert_eq!(app.revision_signal().get(), r6);

    // 5. Mounted UI RenderScene and SemanticTree both reflect Human + Agent + MCP edits live.
    sync_layout(&mut rt, &mut layout);
    let texts = scene_texts(&rt, &layout);
    assert!(
        texts.iter().any(|t| t.contains("Human Essay")),
        "RenderScene should show human session: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Quantum Dune")),
        "RenderScene should show direct agent session: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("MCP Symphonic")),
        "RenderScene should show MCP agent session: {texts:?}"
    );

    let final_snap = handle.snapshot().wait();
    assert_eq!(final_snap.revision.value(), r6);
    assert!(final_snap.semantic_tree.nodes().values().any(|n| {
        n.label
            .as_deref()
            .is_some_and(|l| l.contains("MCP Symphonic"))
    }));
    assert!(final_snap.semantic_tree.nodes().values().any(|n| {
        n.label
            .as_deref()
            .is_some_and(|l| l.contains("Quantum Dune"))
    }));
    assert!(
        final_snap
            .semantic_tree
            .nodes()
            .values()
            .any(|n| n.key.as_str() == "daypulse/nav/today" && n.state.selected)
    );

    let log = handle.action_log().wait().expect("action log");
    assert!(log.iter().any(|e| e.actor.kind == ActorKind::Human));
    assert!(log.iter().any(|e| e.actor.kind == ActorKind::Agent));
}

#[test]
fn history_tab_virtualizes_10k_variable_height_rows_with_wheel_scroll_and_live_search() {
    let app = DaypulseApp::new();
    let handle = app.kernel_handle();
    let shared = app.shared_state();

    let mut rt = Runtime::new();
    let mut layout = LayoutTree::new();
    rt.mount(app.clone());
    sync_layout(&mut rt, &mut layout);

    // Switch to History tab via real human click on the floating `10k` button.
    click_semantic_key(&mut rt, &mut layout, "daypulse/nav/history");
    assert_eq!(shared.read().unwrap().active_tab, DaypulseTab::History);
    assert!(shared.read().unwrap().history_total_count >= 10_000);

    // Verify O(visible) virtualization + real variable heights (84px and 58px).
    let initial_rows = find_all_with_key_prefix(rt.widget_tree().unwrap(), "daypulse/history/row/");
    assert!(
        !initial_rows.is_empty() && initial_rows.len() < 35,
        "expected constant O(visible) mounted rows (<35), got {}",
        initial_rows.len()
    );
    let heights: Vec<f32> = initial_rows
        .iter()
        .filter_map(|&id| layout.geometry(id).map(|g| g.rect.height))
        .collect();
    assert!(
        heights
            .iter()
            .any(|&h| (h - HISTORY_TALL_ROW_HEIGHT).abs() < 1.0),
        "expected 84px tall rows in virtualized window, got {heights:?}"
    );
    assert!(
        heights
            .iter()
            .any(|&h| (h - HISTORY_SHORT_ROW_HEIGHT).abs() < 1.0),
        "expected 58px short rows in virtualized window, got {heights:?}"
    );

    let initial_texts = scene_texts(&rt, &layout);
    assert!(
        initial_texts.iter().any(|t| t == "Piranesi"),
        "top of 10k archive should start with live sessions"
    );

    // Dispatch real Event::Wheel downward on the virtualized viewport.
    let viewport_id = find_by_semantic_key(rt.widget_tree().unwrap(), "daypulse/history/viewport")
        .expect("history viewport");
    let vp_rect = layout.geometry(viewport_id).expect("viewport geom").rect;
    let _ = rt.dispatch_event(Event::Wheel(WheelEvent {
        widget_id: viewport_id,
        delta: ScrollDelta::Pixels(0.0, 2_400.0),
        position: (
            vp_rect.x + vp_rect.width * 0.5,
            vp_rect.y + vp_rect.height * 0.5,
        ),
        modifiers: Modifiers::default(),
    }));
    sync_layout(&mut rt, &mut layout);

    let win_after_wheel = shared
        .read()
        .unwrap()
        .history_window_semantics(HISTORY_VIEWPORT_HEIGHT);
    assert!(
        win_after_wheel.visible_start >= 25,
        "wheel scroll should advance visible_start significantly, got {}",
        win_after_wheel.visible_start
    );

    let scrolled_rows =
        find_all_with_key_prefix(rt.widget_tree().unwrap(), "daypulse/history/row/");
    assert!(
        !scrolled_rows.is_empty() && scrolled_rows.len() < 35,
        "scrolled mounted row count must stay O(visible) (<35), got {}",
        scrolled_rows.len()
    );

    let top_spacer_id =
        find_by_semantic_key(rt.widget_tree().unwrap(), "daypulse/history/top_spacer")
            .expect("top spacer");
    let top_spacer_h = layout
        .geometry(top_spacer_id)
        .expect("top spacer geometry")
        .rect
        .height;
    assert!(
        top_spacer_h > 1_500.0,
        "expected non-zero variable-height top_spacer > 1500px after wheel scroll, got {top_spacer_h}"
    );

    let scrolled_texts = scene_texts(&rt, &layout);
    assert!(
        !scrolled_texts.iter().any(|t| t == "Piranesi"),
        "scrolled window should no longer mount top item Piranesi"
    );
    let expected_mid_prefix = format!("#{} ·", win_after_wheel.visible_start + 3);
    assert!(
        scrolled_texts
            .iter()
            .any(|t| t.starts_with(&expected_mid_prefix)),
        "expected rendered archive row starting with `{expected_mid_prefix}`, got {scrolled_texts:?}"
    );

    // Click Movies filter pill -> triggers daypulse.search_history("Movies") through AgentKernel.
    click_semantic_key(&mut rt, &mut layout, "daypulse/history/filter/movies");
    let filtered_win = shared
        .read()
        .unwrap()
        .history_window_semantics(HISTORY_VIEWPORT_HEIGHT);
    assert!(
        filtered_win.total_count > 1_500 && filtered_win.total_count < 3_000,
        "Movies filter should match ~2,000 archive rows, got {}",
        filtered_win.total_count
    );
    let movie_texts = scene_texts(&rt, &layout);
    assert!(
        movie_texts.iter().any(|t| t == "Past Lives"),
        "Movies filter should display live movie session `Past Lives`: {movie_texts:?}"
    );
    assert!(
        !movie_texts.iter().any(|t| t == "Piranesi"),
        "Movies filter must exclude Reading session `Piranesi`"
    );

    // Log a unique session and filter directly by its title via AgentKernel search_history.
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::agent("indexer"),
            "daypulse.log_session",
            json!({
                "category": "photos",
                "title": "Nebula Darkroom Print",
                "notes": "Silver gelatin test strip",
                "duration_min": 50
            }),
        ))
        .wait()
        .expect("log unique session");
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::human("daypulse-ui"),
            "daypulse.search_history",
            json!({ "query": "Nebula Darkroom" }),
        ))
        .wait()
        .expect("search unique title");
    app.sync_from_kernel();
    sync_layout(&mut rt, &mut layout);

    let unique_rows = find_all_with_key_prefix(rt.widget_tree().unwrap(), "daypulse/history/row/");
    assert_eq!(unique_rows.len(), 1, "unique search should match 1 row");
    let unique_texts = scene_texts(&rt, &layout);
    assert!(unique_texts.iter().any(|t| t == "Nebula Darkroom Print"));
}

#[test]
fn weekly_recap_consumes_animated_reorder_state_flip_transforms_until_settled() {
    let app = DaypulseApp::new();
    let handle = app.kernel_handle();
    let shared = app.shared_state();

    let mut rt = Runtime::new();
    let mut layout = LayoutTree::new();
    rt.mount(app.clone());
    sync_layout(&mut rt, &mut layout);

    // Navigate to Weekly Recap via human click on `Recap ↗`.
    click_semantic_key(&mut rt, &mut layout, "daypulse/today/recap");
    assert_eq!(shared.read().unwrap().active_tab, DaypulseTab::WeeklyRecap);

    // Initial settled recap has zero FLIP vertical translation transforms.
    let initial_scene = SceneBuilder::build_for_runtime(&rt, &layout).expect("initial scene");
    assert!(
        initial_scene
            .iter_draw_transforms()
            .all(|(_, t)| t.f.abs() < 1e-3),
        "settled recap should have zero vertical FLIP offset, got {:?}",
        initial_scene.iter_draw_transforms().collect::<Vec<_>>()
    );

    // Inject a 300m Music session so Music jumps from rank #5 (60m) to rank #1 (360m),
    // triggering `sync_recap_reorder`.
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::agent("coach"),
            "daypulse.log_session",
            json!({
                "category": "music",
                "title": "All-Day Modular Synth Patch",
                "notes": "FLIP rank jump",
                "duration_min": 300
            }),
        ))
        .wait()
        .expect("log 300m music session");
    app.sync_from_kernel();

    // Advance spring slightly (32ms -> mid-flight, NOT yet settled).
    app.state_signal().update(|s| {
        s.step_animations(32);
    });
    assert!(
        shared.read().unwrap().recap_reorder.is_animating(),
        "recap FLIP springs must still be animating at 32ms"
    );
    sync_layout(&mut rt, &mut layout);

    let mid_scene = SceneBuilder::build_for_runtime(&rt, &layout).expect("mid-flight scene");
    let max_abs_dy = mid_scene
        .iter_draw_transforms()
        .map(|(_, t)| t.f.abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_abs_dy > 10.0,
        "expected non-zero vertical FLIP Transform::translate(0, dy) in RenderScene draw_transforms while reordering, max_abs_dy={max_abs_dy}"
    );

    // Advance until all springs settle -> FLIP offsets smoothly converge back to 0.0.
    app.state_signal().update(|s| {
        for _ in 0..120 {
            s.step_animations(16);
            if !s.recap_reorder.is_animating() {
                break;
            }
        }
    });
    assert!(
        !shared.read().unwrap().recap_reorder.is_animating(),
        "recap FLIP springs should settle within 2s"
    );
    sync_layout(&mut rt, &mut layout);

    let settled_scene = SceneBuilder::build_for_runtime(&rt, &layout).expect("settled scene");
    assert!(
        settled_scene
            .iter_draw_transforms()
            .all(|(_, t)| t.f.abs() < 1e-3),
        "settled recap FLIP transforms must converge to 0.0, got {:?}",
        settled_scene.iter_draw_transforms().collect::<Vec<_>>()
    );
}

#[test]
fn destructive_export_archive_requires_human_approval_for_agents_and_executes_after_approve() {
    let app = DaypulseApp::new();
    let handle = app.kernel_handle();
    let shared = app.shared_state();
    assert_eq!(shared.read().unwrap().export_count, 0);

    // 1. Direct Agent call to destructive `daypulse.export_archive` is held in PendingApproval.
    let outcome = handle
        .dispatch(ActionRequest::new(
            Actor::agent("export-bot"),
            "daypulse.export_archive",
            json!({}),
        ))
        .wait()
        .expect("dispatch export_archive");
    let approval = match outcome {
        DispatchOutcome::PendingApproval(record) => record,
        other => panic!("expected PendingApproval for agent export_archive, got {other:?}"),
    };
    assert_eq!(
        shared.read().unwrap().export_count,
        0,
        "archive must NOT be exported before human approval"
    );

    // 2. Human approves the pending request -> destructive action executes and returns stats.
    let resolution = handle
        .decide_approval(
            approval.id,
            Actor::human("owner"),
            ApprovalDecision::Approve { reason: None },
        )
        .wait()
        .expect("approve export");
    assert_eq!(resolution.approval.status, ApprovalStatus::Approved);
    let outcome = resolution
        .outcome
        .expect("approved destructive action must produce an outcome");
    assert_eq!(outcome.output["export_count"], json!(1));
    assert_eq!(outcome.output["archive_total"], json!(10_000));
    assert!(outcome.output["exported_sessions"].as_u64().unwrap_or(0) >= 7);

    let rev = app.sync_from_kernel();
    assert!(rev >= 1);
    assert_eq!(shared.read().unwrap().export_count, 1);
}

fn scene_rich_text_spans(rt: &Runtime, layout: &LayoutTree) -> Vec<Vec<TextSpan>> {
    let scene = SceneBuilder::build_for_runtime(rt, layout).expect("build scene");
    scene
        .draw_calls
        .into_iter()
        .filter_map(|c| match c {
            DrawCall::RichText { spans, .. } => Some(spans),
            _ => None,
        })
        .collect()
}

#[test]
fn daypulse_render_scene_emits_native_rich_text_multi_style_spans_in_today_and_recap() {
    let app = DaypulseApp::new();
    let handle = app.kernel_handle();

    let mut rt = Runtime::new();
    let mut layout = LayoutTree::new();
    rt.mount(app.clone());
    sync_layout(&mut rt, &mut layout);

    // Populate both Human and Agent entries in the live Action Log.
    click_semantic_key(&mut rt, &mut layout, "daypulse/day/6");
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::agent("insight-agent"),
            "daypulse.log_session",
            json!({
                "category": "reading",
                "title": "RichText Native Proof",
                "notes": "Multi-style inline spans",
                "duration_min": 60
            }),
        ))
        .wait()
        .expect("agent log_session");
    app.sync_from_kernel();
    sync_layout(&mut rt, &mut layout);

    let today_rich = scene_rich_text_spans(&rt, &layout);
    assert!(
        today_rich.len() >= 3,
        "expected >= 3 native DrawCall::RichText calls in Today view, got {}",
        today_rich.len()
    );
    let today_spans: Vec<&TextSpan> = today_rich.iter().flat_map(|v| v.iter()).collect();
    assert!(
        today_spans.iter().any(|s| s.style.bold
            && s.style.background_color.is_some()
            && s.text.contains("AI CO-PILOT")),
        "Today RichText must include colored bold AI CO-PILOT badge span: {today_spans:?}"
    );
    assert!(
        today_spans
            .iter()
            .any(|s| s.style.bold && s.text.contains('%')),
        "Today RichText must include bold goal percentage metric span: {today_spans:?}"
    );
    assert!(
        today_spans
            .iter()
            .any(|s| s.style.monospace && s.text.contains("rev #")),
        "Today RichText must include monospace Revision span: {today_spans:?}"
    );
    assert!(
        today_spans
            .iter()
            .any(|s| s.style.strikethrough && s.text.contains("6h")),
        "Today RichText must include strikethrough old weekly goal comparison span: {today_spans:?}"
    );
    assert!(
        today_spans.iter().any(|s| s.text.contains("[AGENT]")),
        "Today Action Log feed must render styled [AGENT] span: {today_spans:?}"
    );
    assert!(
        today_spans.iter().any(|s| s.text.contains("[HUMAN]")),
        "Today Action Log feed must render styled [HUMAN] span: {today_spans:?}"
    );

    // Switch to WeeklyRecap and verify native DrawCall::RichText insight card there too.
    click_semantic_key(&mut rt, &mut layout, "daypulse/today/recap");
    let recap_rich = scene_rich_text_spans(&rt, &layout);
    assert!(
        recap_rich.len() >= 2,
        "expected >= 2 native DrawCall::RichText calls in WeeklyRecap view, got {}",
        recap_rich.len()
    );
    let recap_spans: Vec<&TextSpan> = recap_rich.iter().flat_map(|v| v.iter()).collect();
    assert!(
        recap_spans.iter().any(|s| s.style.bold
            && s.style.background_color.is_some()
            && s.text.contains("WEEKLY INSIGHT")),
        "WeeklyRecap RichText must include colored WEEKLY INSIGHT badge: {recap_spans:?}"
    );
    assert!(
        recap_spans
            .iter()
            .any(|s| s.style.strikethrough && s.text.contains("6h")),
        "WeeklyRecap RichText must include strikethrough old goal comparison: {recap_spans:?}"
    );
    assert!(
        recap_spans
            .iter()
            .any(|s| s.style.monospace && s.text.contains("rev #")),
        "WeeklyRecap RichText must include monospace Revision span: {recap_spans:?}"
    );
}

#[test]
fn human_mcp_proposal_and_approval_action_log_replays_deterministically_field_for_field() {
    let app = DaypulseApp::new();
    let handle = app.kernel_handle();
    let shared = app.shared_state();

    let mut rt = Runtime::new();
    let mut layout = LayoutTree::new();
    rt.mount(app.clone());
    sync_layout(&mut rt, &mut layout);

    // 1. Human UI actions executed through the unified AgentKernel.
    click_semantic_key(&mut rt, &mut layout, "daypulse/day/5");
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::human("daypulse-ui"),
            "daypulse.set_draft",
            json!({
                "category": "reading",
                "title": "Human Deterministic Essay",
                "duration_min": 50
            }),
        ))
        .wait()
        .expect("human set_draft");
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::human("daypulse-ui"),
            "daypulse.log_session",
            json!({
                "category": "reading",
                "title": "Human Deterministic Essay",
                "notes": "Logged via human workflow",
                "duration_min": 50
            }),
        ))
        .wait()
        .expect("human log_session");
    app.sync_from_kernel();

    // 2. AI Agent MCP 2026-07-28 writes a session, then proposes destructive export_archive.
    let mut mcp = McpServerAdapter::new(handle.clone(), Actor::agent("mcp-daypulse-copilot"));
    let write_resp = mcp
        .handle_request(JsonRpcRequest {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: Some(json!(10)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "daypulse.log_session",
                "arguments": {
                    "category": "photos",
                    "title": "MCP Golden Hour Study",
                    "notes": "Proposed via MCP 2026-07-28",
                    "duration_min": 65
                }
            })),
        })
        .expect("mcp log_session");
    assert!(write_resp.error.is_none());

    // Capture exact intermediate state for point-in-time Revision replay check.
    let mid_snap = handle.snapshot().wait();

    let export_resp = mcp
        .handle_request(JsonRpcRequest {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: Some(json!(11)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "daypulse.export_archive",
                "arguments": {}
            })),
        })
        .expect("mcp export_archive");
    assert!(export_resp.error.is_none());
    let export_result = export_resp.result.expect("export result");
    assert_eq!(export_result["_meta"]["pendingApproval"], json!(true));
    assert_eq!(
        export_result["structuredContent"]["state"],
        json!("pending_approval")
    );
    let approval_id = export_result["structuredContent"]["id"]
        .as_u64()
        .expect("pending approval id");

    // 3. Human sees the inline approval card in Today view and clicks `✓ Approve`.
    app.sync_from_kernel();
    sync_layout(&mut rt, &mut layout);
    let pending_texts = scene_texts(&rt, &layout);
    assert!(
        pending_texts
            .iter()
            .any(|t| t.contains("APPROVAL REQUIRED") && t.contains("daypulse.export_archive")),
        "Today UI should surface inline pending approval banner: {pending_texts:?}"
    );
    click_semantic_key(
        &mut rt,
        &mut layout,
        &format!("daypulse/approval/approve/{approval_id}"),
    );
    assert_eq!(shared.read().unwrap().export_count, 1);

    // 4. Verify structured ActionLogSummary captures Human vs Agent actors & approval outcome.
    let summary = DaypulseKernelApp::action_log_summary_from_handle(&handle, 16)
        .expect("action_log_summary_from_handle");
    assert_eq!(summary, app.action_log_summary(16));
    assert!(summary.human_actions >= 3);
    assert!(summary.agent_actions >= 2);
    assert_eq!(summary.pending_approvals, 0);
    assert_eq!(summary.approved_count, 1);
    assert!(summary.recent.iter().any(|item| {
        item.actor_kind == ActorKind::Agent
            && item.action == "daypulse.export_archive"
            && item.status == "approved"
            && item.decided_by.as_deref() == Some("daypulse-ui")
            && item.revision_after == item.revision_before + 1
    }));

    // 5. Export NDJSON via both KernelHandle and MCP resource, verify deterministic replay
    // matches live Revision and SemanticTree field-for-field.
    let ndjson = handle
        .export_action_log_ndjson()
        .wait()
        .expect("export ndjson");
    let mcp_log_resp = mcp
        .handle_request(JsonRpcRequest {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: Some(json!(12)),
            method: "resources/read".to_string(),
            params: Some(json!({ "uri": "ironside://action-log/ndjson" })),
        })
        .expect("mcp action log resource");
    let mcp_ndjson = mcp_log_resp
        .result
        .as_ref()
        .and_then(|r| r["contents"][0]["text"].as_str())
        .unwrap_or_default();
    assert_eq!(mcp_ndjson, ndjson);

    let verified = DaypulseKernelApp::verify_ndjson_replay(&handle, &ndjson)
        .expect("verify_ndjson_replay must match live kernel");
    let live_snap = handle.snapshot().wait();
    assert_eq!(verified.final_revision, live_snap.revision);
    assert_eq!(verified.semantic_tree, live_snap.semantic_tree);
    assert_eq!(verified.summary.approved_count, 1);

    let replayed = DaypulseKernelApp::replay_ndjson(&ndjson).expect("full ndjson replay");
    assert_eq!(replayed.revision(), live_snap.revision);
    assert_eq!(replayed.semantic_tree(), &live_snap.semantic_tree);
    assert_eq!(replayed.app().state().export_count, 1);
    assert_eq!(
        replayed.app().state().sessions,
        shared.read().unwrap().sessions
    );

    // 6. Time-travel replay to exact intermediate Revision before destructive approval.
    let mid_replay = DaypulseKernelApp::replay_ndjson_to_revision(&ndjson, mid_snap.revision)
        .expect("replay to mid_snap revision");
    assert_eq!(mid_replay.final_revision, mid_snap.revision);
    assert_eq!(mid_replay.semantic_tree, mid_snap.semantic_tree);
    let mid_export_node = mid_replay
        .semantic_tree
        .nodes()
        .values()
        .find(|n| n.key.as_str() == "daypulse/export")
        .expect("daypulse/export node");
    assert_eq!(mid_export_node.value.as_deref(), Some("0"));
    let final_export_node = live_snap
        .semantic_tree
        .nodes()
        .values()
        .find(|n| n.key.as_str() == "daypulse/export")
        .expect("daypulse/export node");
    assert_eq!(final_export_node.value.as_deref(), Some("1"));
}

#[test]
fn from_kernel_with_spawned_worker_syncs_revision_and_state_to_ui() {
    let kernel_app = DaypulseKernelApp::with_sample_data();
    let shared = kernel_app.shared_state();
    let kernel = AgentKernel::mount_with_config(kernel_app, daypulse_default_kernel_config())
        .expect("mount kernel");
    let handle = KernelHandle::spawn(kernel);

    let app = DaypulseApp::from_kernel(handle.clone(), shared);
    let mut rt = Runtime::new();
    let mut layout = LayoutTree::new();
    rt.mount(app.clone());
    sync_layout(&mut rt, &mut layout);

    let before_rev = app.revision_signal().get();
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::agent("bg-worker"),
            "daypulse.log_session",
            json!({
                "category": "reading",
                "title": "Cross-Thread Sync Book",
                "notes": "Dispatched on KernelHandle::spawn worker",
                "duration_min": 55
            }),
        ))
        .wait()
        .expect("spawned worker log_session");

    let synced_rev = app.sync_from_kernel();
    assert!(synced_rev > before_rev);
    assert_eq!(app.revision_signal().get(), synced_rev);

    sync_layout(&mut rt, &mut layout);
    let texts = scene_texts(&rt, &layout);
    assert!(
        texts.iter().any(|t| t == "Cross-Thread Sync Book"),
        "UI must reflect cross-thread spawned worker kernel mutation after sync_from_kernel"
    );
}
