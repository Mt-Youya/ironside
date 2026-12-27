//! Integration tests for Ticket 02: Multi-viewport headless `AppController` runner sharing
//! one `AgentKernel` and runtime `TargetPlatform` layout context (ADR-0042).

use ironside_core::agent::{ActionRequest, Actor};
use ironside_core::scene::DrawCall;
use ironside_core::viewport::{TargetPlatform, with_target_platform};
use ironside_engine::bitmap::DecodedBitmap;
use ironside_kernel::{AgentKernel, KernelHandle};
use ironside_ui::flagship::DaypulseApp;
use ironside_ui::todo_app::TodoKernelApp;
use ironside_ui::{
    AppController, MultiViewportPreviewRunner, RemoteViewportSpec, SemanticRenderMetrics,
};
use serde_json::json;

#[test]
fn multi_viewport_runner_shares_single_kernel_across_dark_iphone_and_light_ipad() {
    let kernel = AgentKernel::mount(TodoKernelApp::with_sample_items()).expect("mount todo kernel");
    let handle = KernelHandle::spawn(kernel);

    let mut runner = MultiViewportPreviewRunner::with_shared_kernel(
        handle.clone(),
        SemanticRenderMetrics::mobile(),
    );

    // Register a static bitmap and verify incremental upload delta plan.
    let img_id = runner.register_bitmap(
        DecodedBitmap::from_rgba(2, 2, vec![255u8; 16]).expect("valid 2x2 rgba"),
    );
    let uploads_first = runner.take_pending_bitmap_uploads();
    assert_eq!(uploads_first.len(), 1);
    assert_eq!(uploads_first[0].id, img_id);
    assert!(
        runner.take_pending_bitmap_uploads().is_empty(),
        "second incremental sync without changes must be empty"
    );

    // Session 1: iPhone in Dark Mode with large Dynamic Type (1.5x) and notch safe area.
    let iphone_vp = RemoteViewportSpec {
        logical_width: 393.0,
        logical_height: 852.0,
        scale_factor: 3.0,
        safe_area: [59.0, 0.0, 34.0, 0.0],
        target_platform: TargetPlatform::Ios,
        dark_mode: true,
        font_scale: 1.5,
        reduce_motion: true,
    };
    let f_iphone = runner
        .attach_session(1, iphone_vp)
        .expect("attach iphone session");

    // Session 2: iPad in Light Mode with 1.0x font scale and zero notch safe area.
    let ipad_vp = RemoteViewportSpec {
        logical_width: 820.0,
        logical_height: 1180.0,
        scale_factor: 2.0,
        safe_area: [24.0, 0.0, 20.0, 0.0],
        target_platform: TargetPlatform::Ios,
        dark_mode: false,
        font_scale: 1.0,
        reduce_motion: false,
    };
    let f_ipad = runner
        .attach_session(2, ipad_vp)
        .expect("attach ipad session");

    assert!(!f_iphone.scene.draw_calls.is_empty());
    assert!(!f_ipad.scene.draw_calls.is_empty());
    assert_eq!(f_iphone.kernel_revision, f_ipad.kernel_revision);

    // Verify font_scale=1.5 produces larger text draw calls on iPhone than iPad's 1.0x.
    let max_font = |calls: &[DrawCall]| -> f32 {
        calls
            .iter()
            .filter_map(|c| match c {
                DrawCall::Text { font_size, .. } => Some(*font_size),
                _ => None,
            })
            .fold(0.0_f32, f32::max)
    };
    assert!(
        max_font(&f_iphone.scene.draw_calls) > max_font(&f_ipad.scene.draw_calls),
        "iPhone 1.5x Dynamic Type must scale font size above iPad 1.0x"
    );

    // Dispatch an Action to the shared KernelHandle; both attached devices advance revision
    // and render updated scenes containing the newly added item.
    let _ = handle
        .dispatch(ActionRequest::new(
            Actor::human("preview-device-1"),
            "todo.add",
            json!({ "title": "Shared Kernel Sync Item" }),
        ))
        .wait()
        .expect("dispatch todo.add");

    let synced_frames = runner.render_dirty_sessions(true);
    assert_eq!(synced_frames.len(), 2);
    for frame in &synced_frames {
        assert!(frame.kernel_revision > f_iphone.kernel_revision);
        let has_item = frame.scene.draw_calls.iter().any(|c| match c {
            DrawCall::Text { text, .. } => text.contains("Shared Kernel Sync Item"),
            _ => false,
        });
        assert!(
            has_item,
            "session {} should reflect shared kernel revision update",
            frame.session_id
        );
    }
}

#[test]
fn daypulse_honors_runtime_target_platform_for_ios_native_tabbar_yield() {
    // Under macOS/Android runtime TargetPlatform, Daypulse renders its floating GPU bottom bar
    // (which includes the bottom tab labels / floating chrome). Under iOS runtime TargetPlatform,
    // Daypulse yields the bottom bar to the native UIKit TabBar, resulting in fewer draw calls.
    let mut ctrl_android = AppController::new();
    ctrl_android.start(DaypulseApp::new());
    ctrl_android
        .attach_remote_preview(393.0, 852.0, 3.0)
        .expect("attach android preview");
    ctrl_android.apply_remote_viewport(&RemoteViewportSpec {
        target_platform: TargetPlatform::Android,
        ..RemoteViewportSpec::default()
    });
    let scene_android = ctrl_android
        .render_remote_scene(true)
        .expect("android scene");

    let mut ctrl_ios = AppController::new();
    ctrl_ios.start(DaypulseApp::new());
    ctrl_ios
        .attach_remote_preview(393.0, 852.0, 3.0)
        .expect("attach ios preview");
    ctrl_ios.apply_remote_viewport(&RemoteViewportSpec {
        target_platform: TargetPlatform::Ios,
        ..RemoteViewportSpec::default()
    });
    let scene_ios = ctrl_ios.render_remote_scene(true).expect("ios scene");

    assert!(
        scene_android.draw_calls.len() > scene_ios.draw_calls.len(),
        "iOS runtime TargetPlatform should omit GPU floating bottom dock (android={} vs ios={})",
        scene_android.draw_calls.len(),
        scene_ios.draw_calls.len()
    );

    // Ensure thread-local TargetPlatform override restores cleanly.
    let before = ironside_core::viewport::current_target_platform();
    let inside = with_target_platform(TargetPlatform::HarmonyOS, || {
        ironside_core::viewport::current_target_platform()
    });
    assert_eq!(inside, TargetPlatform::HarmonyOS);
    assert_eq!(ironside_core::viewport::current_target_platform(), before);
}

#[test]
fn dev_reload_state_replays_action_log_and_falls_back_safely_on_schema_mismatch() {
    use ironside_ui::app_controller::{ActionReplayEntry, DevReloadState, ReplayOutcome};

    let tmp_dir = std::env::temp_dir().join(format!("ironside-reload-t04-{}", std::process::id()));
    let snap_path = tmp_dir.join("dev-reload.json");

    // 1. Persist Action Log tail + transient UI state atomically and restore on restart.
    let state = DevReloadState {
        schema_version: 1,
        kernel_revision: 2,
        active_route: "history".to_string(),
        scroll_offset_y: 148.5,
        draft_text: "in-progress draft".to_string(),
        action_log_tail: vec![ActionReplayEntry {
            action: "todo.add".to_string(),
            params: json!({ "title": "Persisted across rebuild" }),
            actor_id: Some("human-dev".to_string()),
        }],
    };
    state.save_atomic(&snap_path).expect("save reload state");

    let loaded = DevReloadState::load_or_default(&snap_path).expect("load reload state");
    assert_eq!(loaded.active_route, "history");
    assert_eq!(loaded.draft_text, "in-progress draft");
    assert!((loaded.scroll_offset_y - 148.5).abs() < 1e-3);

    let mut fresh_kernel =
        AgentKernel::mount(TodoKernelApp::with_sample_items()).expect("mount fresh kernel");
    let outcome = loaded.replay_into_kernel(&mut fresh_kernel);
    assert!(matches!(
        outcome,
        ReplayOutcome::Applied {
            replayed_count: 1,
            revision
        } if revision >= 1
    ));

    // 2. Schema-breaking action in snapshot safely falls back without panicking.
    let broken = DevReloadState {
        action_log_tail: vec![ActionReplayEntry {
            action: "todo.nonexistent_v2_action".to_string(),
            params: json!({ "renamed_field": 123 }),
            actor_id: None,
        }],
        ..DevReloadState::default()
    };
    let mut clean_kernel =
        AgentKernel::mount(TodoKernelApp::with_sample_items()).expect("mount clean kernel");
    let fallback = broken.replay_into_kernel(&mut clean_kernel);
    assert!(matches!(
        fallback,
        ReplayOutcome::SchemaMismatchFallback { ref failed_action, .. }
            if failed_action == "todo.nonexistent_v2_action"
    ));

    // 3. Cold reset clears persisted state cleanly.
    DevReloadState::clear(&snap_path).expect("clear reload state");
    assert!(!snap_path.exists());
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
