//! Systematic regression property tests & invariant differential oracles covering historical
//! Ironside bugs and core subsystem invariants:
//!
//! 1. `dirty_diff` flat fast-path vs full stack-aware oracle equivalence
//! 2. `overflow-x` / `overflow-y` independent clipping & balanced `PushClip`/`PopClip` stack
//! 3. `TextEditorModel` preedit-cancel zero residue, mid-selection replacement & UTF-8 invariants
//! 4. `ironside-reactivity` diamond DAG glitch-free batching & generational `Copy` handle ABA safety
//! 5. `VariableHeightIndex` Fenwick tree prefix sums vs naive O(N) oracle
//! 6. `AgentKernel` Default-Deny non-bypassability & strict revision monotonicity

use std::cell::RefCell;
use std::rc::Rc;

use ironside_core::a11y::{
    A11yProjectionInput, A11ySnapshotDto, AccessibilityTree, IncrementalA11yTracker,
    apply_a11y_update,
};
use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, Actor, ActorKind, ActorSelector,
    CapabilityPolicy, CapabilityRule, DispatchOutcome, Revision,
};
use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::{Rect, Size};
use ironside_core::native_control::{ControlGuardDecision, InputSequenceGuard};
use ironside_core::scene::{Clip, DrawCall, RenderScene};
use ironside_core::semantic::{
    ActionBinding, SemanticKey, SemanticNodeDraft, SemanticRole, SemanticTree, SemanticTreeBuilder,
    SemanticTreeError,
};
use ironside_core::style::{Color, Overflow, Style};
use ironside_core::text::TextEditorModel;
use ironside_core::types::WidgetId;
use ironside_engine::dirty_diff::{DEFAULT_MAX_DIRTY_RECTS, diff_render_scenes};
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer, SceneBuilder};
use ironside_engine::runtime::Runtime;
use ironside_kernel::{AgentKernel, KernelApp, KernelAppMetadata, KernelConfig};
use ironside_reactivity::{Effect, Memo, Scope, batch, signal};
use ironside_widget::controls::data::VariableHeightIndex;
use proptest::prelude::*;
use serde_json::{Value, json};

// ---------------------------------------------------------------------------
// 1. dirty_diff flat fast-path vs full stack-aware oracle equivalence
// ---------------------------------------------------------------------------

fn build_flat_scene(rects: &[(f32, f32, f32, f32, u8)]) -> RenderScene {
    let mut scene = RenderScene::new();
    for &(x, y, w, h, c) in rects {
        scene.draw_calls.push(DrawCall::Rectangle {
            rect: Rect::new(x, y, w, h),
            color: Color::rgba(c, c.wrapping_mul(3), c.wrapping_mul(7), 255),
            corner_radius: 4.0,
            border: None,
        });
    }
    scene
}

fn wrap_with_viewport_clip(scene: &RenderScene, vp: Size<f32>) -> RenderScene {
    let mut wrapped = RenderScene::new();
    wrapped.draw_calls.push(DrawCall::PushClip(Clip {
        rect: Rect::new(0.0, 0.0, vp.width, vp.height),
        corner_radius: 0.0,
    }));
    wrapped.draw_calls.extend(scene.draw_calls.iter().cloned());
    wrapped.draw_calls.push(DrawCall::PopClip);
    wrapped
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_dirty_diff_flat_fast_path_matches_full_oracle(
        items in proptest::collection::vec(
            (0.0f32..400.0, 0.0f32..400.0, 4.0f32..80.0, 4.0f32..80.0, any::<u8>()),
            1..30,
        ),
        mut_idx in 0usize..30,
        mode in 0u8..4,
        dx in -20.0f32..20.0,
    ) {
        let vp = Size::new(500.0, 500.0);
        let prev = build_flat_scene(&items);
        let mut next_items = items.clone();
        let idx = mut_idx % next_items.len();
        match mode {
            0 => {}
            1 => {
                next_items[idx].0 = (next_items[idx].0 + dx).clamp(0.0, 420.0);
                next_items[idx].4 = next_items[idx].4.wrapping_add(1);
            }
            2 => {
                next_items.insert(idx, (12.0, 18.0, 30.0, 24.0, 99));
            }
            _ => {
                if next_items.len() > 1 {
                    next_items.remove(idx);
                }
            }
        }
        let next = build_flat_scene(&next_items);

        let fast = diff_render_scenes(Some(&prev), &next, vp, DEFAULT_MAX_DIRTY_RECTS);
        let prev_wrapped = wrap_with_viewport_clip(&prev, vp);
        let next_wrapped = wrap_with_viewport_clip(&next, vp);
        let oracle = diff_render_scenes(
            Some(&prev_wrapped),
            &next_wrapped,
            vp,
            DEFAULT_MAX_DIRTY_RECTS,
        );
        prop_assert_eq!(fast, oracle);
    }

    // -----------------------------------------------------------------------
    // 2. overflow-x / overflow-y independent clipping & balanced clip stack
    // -----------------------------------------------------------------------
    #[test]
    fn prop_overflow_axes_emit_balanced_clips(
        ox in prop_oneof![Just(Overflow::Visible), Just(Overflow::Clip), Just(Overflow::Auto)],
        oy in prop_oneof![Just(Overflow::Visible), Just(Overflow::Clip), Just(Overflow::Auto)],
        child_count in 1usize..12,
    ) {
        struct ClipBox {
            ox: Overflow,
            oy: Overflow,
            child_count: usize,
        }
        impl Component for ClipBox {
            fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
                let kids = (0..self.child_count)
                    .map(|i| {
                        WidgetNode::text(format!("row-{i}"))
                            .with_style(Style::empty().width(180.0).height(40.0))
                    })
                    .collect();
                WidgetNode::container(kids).with_style(Style {
                    width: Some(120.0),
                    height: Some(100.0),
                    overflow_x: Some(self.ox),
                    overflow_y: Some(self.oy),
                    ..Style::default()
                })
            }
        }

        let mut rt = Runtime::new();
        rt.mount(ClipBox { ox, oy, child_count });
        let mut layout = LayoutTree::new();
        let measurer = MonospaceTextMeasurer::default();
        layout.sync_widget_tree(rt.widget_tree().expect("mounted"));
        layout.compute(Constraints::bounded(200.0, 200.0), &measurer);
        let scene = SceneBuilder::build(rt.widget_tree().expect("tree"), &layout);

        let mut depth: i32 = 0;
        let mut push_count = 0usize;
        for call in &scene.draw_calls {
            match call {
                DrawCall::PushClip(_) => {
                    depth += 1;
                    push_count += 1;
                }
                DrawCall::PopClip => {
                    depth -= 1;
                    prop_assert!(depth >= 0, "PopClip underflowed clip stack");
                }
                _ => {}
            }
        }
        prop_assert_eq!(depth, 0, "unbalanced PushClip/PopClip stack");
        let expects_clip = !matches!(ox, Overflow::Visible) || !matches!(oy, Overflow::Visible);
        prop_assert_eq!(push_count > 0, expects_clip);
    }

    // -----------------------------------------------------------------------
    // 3. TextEditorModel: preedit cancel leaves zero residue & mid-selection replace
    // -----------------------------------------------------------------------
    #[test]
    fn prop_text_editor_preedit_cancel_and_mid_replace_invariants(
        prefix_idx in 0usize..6,
        mid_idx in 0usize..6,
        suffix_idx in 0usize..6,
        repl_idx in 0usize..6,
    ) {
        let chunks = ["abc", "阅读", "📚", "👨‍👩‍👧‍👦", "e\u{0301}", "🇺🇸"];
        let prefix = chunks[prefix_idx];
        let mid = chunks[mid_idx];
        let suffix = chunks[suffix_idx];
        let repl = chunks[repl_idx];

        let mut model = TextEditorModel::new();
        let initial = format!("{prefix}{mid}{suffix}");
        model.insert_at_ms(&initial, 100);
        let before_text = model.text().to_string();
        let before_cursor = model.cursor_byte();

        // Preedit followed by cancel must restore exact text and cursor.
        model.set_preedit("yue", Some((0, 3)));
        model.cancel_preedit();
        prop_assert_eq!(model.text(), before_text.as_str());
        prop_assert_eq!(model.cursor_byte(), before_cursor);

        // Selecting middle chunk and replacing must preserve prefix and suffix byte-for-byte.
        let start = prefix.len();
        let end = start + mid.len();
        model.editor_mut().set_cursor_at_byte(start, false);
        model.editor_mut().set_cursor_at_byte(end, true);
        model.insert_at_ms(repl, 800);
        let expected = format!("{prefix}{repl}{suffix}");
        prop_assert_eq!(model.text(), expected.as_str());
        prop_assert!(model.text().is_char_boundary(model.cursor_byte()));
    }

    // -----------------------------------------------------------------------
    // 4. Reactivity: glitch-free diamond DAG & generational Copy handle ABA safety
    // -----------------------------------------------------------------------
    #[test]
    fn prop_reactivity_diamond_is_glitch_free_and_scope_prevents_aba(
        values in proptest::collection::vec(-1000i32..1000, 1..25),
        k1 in 1i32..5,
        k2 in 1i32..5,
    ) {
        let scope = Scope::new();
        scope.run(|| {
            let src = signal(0i32);
            let left = Memo::new(move || src.get() * k1 + 1);
            let right = Memo::new(move || src.get() * k2 + 2);
            let sum = Memo::new(move || left.get() + right.get());

            let observed = Rc::new(RefCell::new(Vec::<(i32, i32)>::new()));
            let obs_ref = Rc::clone(&observed);
            let _fx = Effect::new(move || {
                obs_ref.borrow_mut().push((src.get(), sum.get()));
            });
            observed.borrow_mut().clear();

            for v in &values {
                let prev = src.get();
                batch(|| src.set(*v));
                let expected = (*v * k1 + 1) + (*v * k2 + 2);
                assert_eq!(sum.get(), expected);
                if *v != prev {
                    let log = observed.borrow();
                    assert_eq!(log.len(), 1, "diamond effect must fire at most once per batch");
                    assert_eq!(log[0], (*v, expected));
                }
                observed.borrow_mut().clear();
            }
        });
        drop(scope);

        // Generational arena ABA guard: dropping a scope invalidates old Copy handles even
        // after allocating fresh signals that reuse the same arena slot.
        let mut stale = None;
        {
            let inner = Scope::new();
            inner.run(|| {
                stale = Some(signal(42i32));
            });
            let stale_sig = stale.expect("signal created in scope");
            prop_assert_eq!(stale_sig.try_get(), Some(42));
        }
        let stale_sig = stale.expect("signal handle");
        let fresh = signal(999i32);
        prop_assert_eq!(fresh.get(), 999);
        prop_assert_eq!(stale_sig.try_get(), None, "disposed handle must never alias new slot");
    }

    // -----------------------------------------------------------------------
    // 5. VariableHeightIndex Fenwick Tree vs naive O(N) prefix-sum oracle
    // -----------------------------------------------------------------------
    #[test]
    fn prop_variable_height_index_matches_naive_oracle(
        initial_heights in proptest::collection::vec(16.0f32..160.0, 1..64),
        updates in proptest::collection::vec((0usize..64, 16.0f32..160.0), 0..32),
        scroll_ratio in 0.0f32..1.0,
        viewport_h in 80.0f32..600.0,
        overscan in 0usize..5,
    ) {
        let len = initial_heights.len();
        let mut oracle = initial_heights.clone();
        let mut idx = VariableHeightIndex::new(len, 40.0);
        for (i, &h) in initial_heights.iter().enumerate() {
            idx.set_measured_height(i, h);
        }
        for (raw_i, h) in updates {
            let i = raw_i % len;
            oracle[i] = h;
            idx.set_measured_height(i, h);
        }

        let mut running = 0.0f32;
        for (i, &h) in oracle.iter().enumerate() {
            prop_assert!((idx.offset_of(i) - running).abs() < 1e-1);
            prop_assert!((idx.height_of(i) - h).abs() < 1e-3);
            running += h;
        }
        prop_assert!((idx.total_height() - running).abs() < 1e-1);

        let scroll_y = scroll_ratio * idx.max_scroll_offset(viewport_h);
        let range = idx.visible_range(scroll_y, viewport_h, overscan);
        prop_assert!(range.start <= range.end && range.end <= len);
        if running > 0.0 {
            prop_assert!(!range.is_empty());
        }
    }

    // -----------------------------------------------------------------------
    // 6. AgentKernel Default-Deny & Revision monotonicity across random ops
    // -----------------------------------------------------------------------
    #[test]
    fn prop_agent_kernel_default_deny_and_revision_monotonicity(
        ops in proptest::collection::vec((0u8..4, -50i64..50), 1..40),
    ) {
        struct CounterApp {
            count: i64,
        }
        impl KernelApp for CounterApp {
            fn metadata(&self) -> KernelAppMetadata {
                KernelAppMetadata::new("prop.counter", "Prop Counter", "0.1.0")
            }
            fn actions(&self) -> Vec<ActionDescriptor> {
                vec![
                    ActionDescriptor::new("add", "Add", "Add delta", ActionRisk::Write, json!({})),
                    ActionDescriptor::new("peek", "Peek", "Read count", ActionRisk::Read, json!({}))
                        .with_audit(false),
                ]
            }
            fn validate_params(&self, _: &ActionRequest) -> Result<(), ActionError> {
                Ok(())
            }
            fn execute(&mut self, req: &ActionRequest) -> Result<Value, ActionError> {
                match req.action.as_str() {
                    "add" => {
                        let d = req.params.get("d").and_then(Value::as_i64).unwrap_or(1);
                        self.count += d;
                        Ok(json!({ "count": self.count }))
                    }
                    "peek" => Ok(json!({ "count": self.count })),
                    other => Err(ActionError::UnknownAction {
                        action: other.to_string(),
                    }),
                }
            }
            fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
                let mut b = SemanticTreeBuilder::new();
                let root = b.set_root(
                    SemanticNodeDraft::new(
                        SemanticKey::new("counter/root")?,
                        SemanticRole::Document,
                    )
                    .with_value(self.count.to_string())
                    .with_action(ActionBinding::new("add")),
                )?;
                let _ = root;
                b.build()
            }
        }

        let mut policy = CapabilityPolicy::default_deny();
        policy.add_rule(
            CapabilityRule::allow(ActorSelector::Exact {
                kind: ActorKind::Agent,
                id: "trusted-agent".to_string(),
            })
            .with_action_pattern("add"),
        );
        policy.add_rule(
            CapabilityRule::allow(ActorSelector::Exact {
                kind: ActorKind::Agent,
                id: "trusted-agent".to_string(),
            })
            .with_action_pattern("peek"),
        );
        let mut kernel = AgentKernel::mount_with_config(
            CounterApp { count: 0 },
            KernelConfig {
                policy,
                ..KernelConfig::default()
            },
        )
        .expect("mount");

        let trusted = Actor::agent("trusted-agent");
        let untrusted = Actor::agent("rogue-agent");
        let mut last_rev = kernel.revision().value();

        for (kind, delta) in ops {
            match kind {
                0 => {
                    let res = kernel.dispatch(ActionRequest::new(
                        untrusted.clone(),
                        "add",
                        json!({ "d": delta }),
                    ));
                    let denied = matches!(res, Err(ActionError::PermissionDenied { .. }));
                    prop_assert!(denied);
                    prop_assert_eq!(kernel.revision().value(), last_rev);
                }
                1 => {
                    let res = kernel.dispatch(ActionRequest::new(
                        trusted.clone(),
                        "add",
                        json!({ "d": delta }),
                    ));
                    let applied = matches!(res, Ok(DispatchOutcome::Applied(_)));
                    prop_assert!(applied);
                    prop_assert!(kernel.revision().value() > last_rev);
                    last_rev = kernel.revision().value();
                }
                2 => {
                    let res =
                        kernel.dispatch(ActionRequest::new(trusted.clone(), "peek", json!({})));
                    let applied = matches!(res, Ok(DispatchOutcome::Applied(_)));
                    prop_assert!(applied);
                    prop_assert!(kernel.revision().value() >= last_rev);
                    last_rev = kernel.revision().value();
                }
                _ => {
                    let stale_rev = kernel.revision().value().saturating_add(99);
                    let res = kernel.dispatch(
                        ActionRequest::new(trusted.clone(), "add", json!({ "d": delta }))
                            .with_expected_revision(Revision::new(stale_rev)),
                    );
                    let conflict = matches!(res, Err(ActionError::RevisionConflict { .. }));
                    prop_assert!(conflict);
                    prop_assert_eq!(kernel.revision().value(), last_rev);
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // 7. InputSequenceGuard: stale mount instance & out-of-order replay rejection
    // -----------------------------------------------------------------------
    #[test]
    fn prop_input_sequence_guard_rejects_stale_mounts_and_out_of_order_replays(
        ops in proptest::collection::vec((0u8..5, 1u64..4, 1u64..32), 1..40),
    ) {
        let mut guard = InputSequenceGuard::new();
        let mut focused: Option<WidgetId> = Some(WidgetId::new(1));
        let mut active_mount = guard.sync_focus(focused);
        let mut stale_mounts: Vec<u64> = Vec::new();
        let mut accepted_max_seq = 0u64;

        for (kind, widget_raw, seq) in ops {
            match kind {
                0 => {
                    // Focus switch allocates a strictly newer mount instance and resets sequence.
                    let next = Some(WidgetId::new(widget_raw));
                    if next != focused {
                        if active_mount > 0 {
                            stale_mounts.push(active_mount);
                        }
                        focused = next;
                        active_mount = guard.sync_focus(focused);
                        accepted_max_seq = 0;
                    }
                }
                1 => {
                    // Backgrounding invalidates active session; subsequent stale events must fail.
                    if active_mount > 0 {
                        stale_mounts.push(active_mount);
                    }
                    guard.invalidate_session();
                    focused = None;
                    active_mount = 0;
                    accepted_max_seq = 0;
                }
                2 => {
                    // Replaying any previously invalidated mount_instance_id must NEVER be accepted.
                    if let Some(&old_mount) = stale_mounts.last() {
                        let decision = guard.validate_inbound(focused, old_mount, seq);
                        prop_assert_ne!(decision, ControlGuardDecision::Accept);
                    }
                }
                _ => {
                    if focused.is_some() && active_mount > 0 {
                        let decision = guard.validate_inbound(focused, active_mount, seq);
                        if seq <= accepted_max_seq {
                            prop_assert_ne!(decision, ControlGuardDecision::Accept);
                        } else {
                            prop_assert_eq!(decision, ControlGuardDecision::Accept);
                            accepted_max_seq = seq;
                        }
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // 8. IncrementalA11yTracker + apply_a11y_update == full A11ySnapshotDto oracle
    // -----------------------------------------------------------------------
    #[test]
    fn prop_a11y_incremental_patch_equals_full_snapshot_oracle(
        frames in proptest::collection::vec(
            (
                any::<bool>(),
                proptest::collection::vec((0u8..8, 0u16..500), 1..8),
            ),
            1..12,
        ),
    ) {
        let mut tracker = IncrementalA11yTracker::new(true);
        let mut reconstructed: Option<A11ySnapshotDto> = None;

        for (step, (sr_active, items)) in frames.into_iter().enumerate() {
            tracker.set_screen_reader_active(sr_active);

            let mut b = SemanticTreeBuilder::new();
            let root = b
                .set_root(
                    SemanticNodeDraft::new(SemanticKey::new("app").expect("key"), SemanticRole::Document)
                        .with_label("App"),
                )
                .expect("root");
            let mut seen = std::collections::BTreeSet::new();
            for (slot, val) in items {
                if !seen.insert(slot) {
                    continue;
                }
                let key = SemanticKey::new(format!("app/item_{slot}")).expect("item key");
                b.add_child(
                    root,
                    SemanticNodeDraft::new(key, SemanticRole::Button)
                        .with_label(format!("Item {slot}"))
                        .with_value(val.to_string()),
                )
                .expect("child");
            }
            let sem = b.build().expect("valid semantic tree");
            let tree = AccessibilityTree::project(
                A11yProjectionInput::new(&sem).with_revision(Revision::new((step + 1) as u64)),
            );

            if !sr_active {
                prop_assert!(tracker.next_update(&tree).is_none());
                reconstructed = None;
                continue;
            }

            if let Some(patch) = tracker.next_update(&tree) {
                reconstructed = Some(apply_a11y_update(reconstructed.as_ref(), &patch));
            }
            let full = A11ySnapshotDto::from(&tree);
            let cur = reconstructed.as_ref().expect("bootstrap snapshot present");
            prop_assert_eq!(cur.root_id, full.root_id);
            prop_assert_eq!(cur.focus_id, full.focus_id);
            prop_assert_eq!(cur.nodes.len(), full.nodes.len());
            let cur_map: std::collections::BTreeMap<_, _> =
                cur.nodes.iter().map(|n| (n.id, n)).collect();
            let full_map: std::collections::BTreeMap<_, _> =
                full.nodes.iter().map(|n| (n.id, n)).collect();
            prop_assert_eq!(cur_map.len(), full_map.len());
            for (id, a) in cur_map {
                let b_node = full_map.get(&id).expect("node id present in full snapshot");
                prop_assert_eq!(&a.label, &b_node.label);
                prop_assert_eq!(&a.value, &b_node.value);
                prop_assert_eq!(a.native_identifier(), b_node.native_identifier());
            }
        }
    }
}
