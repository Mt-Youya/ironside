#![cfg(feature = "hot-reload")]

use std::fs;
use std::time::{Duration, Instant};

use ironside_core::agent::{
    ActionRequest, Actor, ActorKind, ActorSelector, CapabilityPolicy, CapabilityRule,
};
use ironside_core::component::{BuildContext, WidgetNode};
use ironside_core::style::Color;
use ironside_engine::runtime::Runtime;
use ironside_kernel::{AgentKernel, KernelConfig};
use ironside_reactivity::{Signal, signal};
use ironside_ui::hot_reload::{
    AssetHotReloader, HotPatchOutcome, HotPatchTable, HotPatchableComponent, PatchMismatchReason,
    TypeLayoutFingerprint,
};
use ironside_ui::todo_app::TodoKernelApp;
use ironside_widget::text;
use serde_json::json;

#[test]
fn level1_hot_reload_applies_tokens_within_50ms_and_isolates_malformed_files() {
    let dir = std::env::temp_dir().join(format!("ironside_l1_hr_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let token_path = dir.join("theme.tokens.json");
    fs::write(
        &token_path,
        r##"{"base":"dark","accent_primary":"#22C55E"}"##,
    )
    .unwrap();

    let mut reloader = AssetHotReloader::new();
    reloader.watch_theme_file(&token_path).unwrap();
    let theme_sig = reloader.theme_signal();
    assert_eq!(theme_sig.get().accent_primary, Color::rgb(0x22, 0xC5, 0x5E));

    std::thread::sleep(Duration::from_millis(10));
    fs::write(
        &token_path,
        r##"{"base":"dark","accent_primary":"#F97316"}"##,
    )
    .unwrap();
    let t0 = Instant::now();
    let summary = reloader.poll_once();
    assert!(t0.elapsed() <= Duration::from_millis(50));
    assert!(summary.theme_updated);
    assert_eq!(theme_sig.get().accent_primary, Color::rgb(0xF9, 0x73, 0x16));

    // Malformed JSON reports an error without crashing and preserves last-known-good state.
    std::thread::sleep(Duration::from_millis(10));
    fs::write(&token_path, "{ broken json !!!").unwrap();
    let bad = reloader.poll_once();
    assert!(!bad.errors.is_empty());
    assert_eq!(
        theme_sig.get().accent_primary,
        Color::rgb(0xF9, 0x73, 0x16),
        "malformed reload must preserve last-known-good reactive theme token"
    );

    let _ = fs::remove_dir_all(&dir);
}

struct HotCounterState {
    count: Signal<usize>,
}

fn build_v1(state: &HotCounterState, _ctx: &mut BuildContext) -> WidgetNode {
    text(format!("v1: {}", state.count.get()))
}

fn build_v2(state: &HotCounterState, _ctx: &mut BuildContext) -> WidgetNode {
    text(format!("v2-patched: {}", state.count.get()))
}

#[test]
fn level2_hot_patch_swaps_view_preserving_local_and_kernel_state_and_falls_back_on_abi_mismatch() {
    let mut policy = CapabilityPolicy::default_deny();
    policy.add_rule(
        CapabilityRule::allow(ActorSelector::Kind {
            kind: ActorKind::Human,
        })
        .with_action_pattern("todo.*"),
    );
    let mut kernel = AgentKernel::mount_with_config(
        TodoKernelApp::new(),
        KernelConfig {
            policy,
            ..KernelConfig::default()
        },
    )
    .unwrap();
    kernel
        .dispatch(ActionRequest::new(
            Actor::human("dev"),
            "todo.add",
            json!({ "title": "Preserve across hotpatch" }),
        ))
        .unwrap();
    let rev_before = kernel.revision();

    let count = signal(42usize);
    let fp = TypeLayoutFingerprint::of::<HotCounterState>(1, "build_v1");
    let table = HotPatchTable::new();
    table.register("counter_view", build_v1, fp).unwrap();

    let mut rt = Runtime::new();
    let comp = HotPatchableComponent::new(
        "counter_view",
        HotCounterState {
            count: count.clone(),
        },
        table.clone(),
        build_v1,
    );
    rt.mount(comp);
    let text_v1 = format!("{:?}", rt.widget_tree().unwrap());
    assert!(text_v1.contains("v1: 42"));

    // Swap jump-table slot in place (< 500ms) while preserving both local Signal & AgentKernel state.
    let outcome = table.apply_patch("counter_view", build_v2, fp).unwrap();
    match outcome {
        HotPatchOutcome::PatchedInPlace {
            elapsed,
            generation,
            ..
        } => {
            assert!(elapsed < Duration::from_millis(500));
            assert!(generation >= 1);
        }
        other => panic!("expected PatchedInPlace, got {other:?}"),
    }

    rt.update();
    let text_v2 = format!("{:?}", rt.widget_tree().unwrap());
    assert!(text_v2.contains("v2-patched: 42"));
    assert_eq!(kernel.revision(), rev_before);

    // Incompatible struct layout / ABI fingerprint must refuse unsafe swap and signal Level 1 fallback.
    let incompatible = TypeLayoutFingerprint {
        size_bytes: fp.size_bytes + 8,
        ..fp
    };
    let fallback = table
        .apply_patch("counter_view", build_v1, incompatible)
        .unwrap();
    assert!(matches!(
        fallback,
        HotPatchOutcome::FallbackStatePreservingRestart {
            reason: PatchMismatchReason::SizeChanged { .. },
            ..
        }
    ));
}
