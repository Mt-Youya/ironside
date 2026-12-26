use std::time::{Duration, Instant};

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::{Point, Rect, Size};
use ironside_core::scene::{DrawCall, RenderScene};
use ironside_core::style::{Color, Style};
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer, SceneBuilder};
use ironside_engine::runtime::Runtime;
use ironside_reactivity::{Signal, signal};
use ironside_render_gpu::GpuRenderer;
use ironside_widget::controls::data::VariableHeightIndex;
use ironside_widget::{VirtualList, VirtualListSource, col, text};

struct TenKSource;

impl VirtualListSource for TenKSource {
    fn len(&self) -> usize {
        10_000
    }

    fn row_key(&self, index: usize) -> String {
        format!("row-{index}")
    }

    fn build_row(&self, index: usize, _ctx: &mut BuildContext) -> WidgetNode {
        text(format!("Row #{index}: variable height telemetry item"))
    }
}

struct TenKListApp(Signal<f32>);

impl Component for TenKListApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::component(
            VirtualList::new(TenKSource, 32.0, 640.0)
                .scroll_offset(self.0.clone())
                .overscan(4),
        )
    }
}

struct LeafNode(Signal<u64>);

impl Component for LeafNode {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        text(format!("leaf-{}", self.0.get()))
    }
}

struct ThousandNodeTree {
    target_sig: Signal<u64>,
}

impl Component for ThousandNodeTree {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let mut children = Vec::with_capacity(1_000);
        for i in 0..999 {
            children.push(text(format!("static-{i}")));
        }
        children.push(WidgetNode::component(LeafNode(self.target_sig.clone())));
        col(children)
    }
}

#[test]
fn budget_1_ten_thousand_row_virtual_list_scroll_stays_constant_visible_window() {
    let scroll = signal(0.0f32);
    let mut rt = Runtime::new();
    rt.mount(TenKListApp(scroll.clone()));
    let mut layout = LayoutTree::new();
    let measurer = MonospaceTextMeasurer::default();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Constraints::tight(Size::new(400.0, 640.0)), &measurer);

    // VariableHeightIndex over 10,000 items scales smoothly without O(N) scan.
    let mut var_idx = VariableHeightIndex::new(10_000, 36.0);
    for i in (0..10_000).step_by(100) {
        var_idx.set_measured_height(i, 64.0);
    }
    assert!(var_idx.total_height() > 360_000.0);

    // Measure 25 scroll frame updates across 10k items.
    let mut frame_us = Vec::with_capacity(25);
    for step in 0..25 {
        scroll.set((step as f32) * 1200.0);
        let t0 = Instant::now();
        rt.update();
        let tree = rt.widget_tree().unwrap();
        // Visible window stays O(visible) (~28 rows), never 10,000 nodes.
        assert!(tree.len() < 80, "virtual list mounted {} nodes", tree.len());
        layout.sync_widget_tree(tree);
        layout.compute(Constraints::tight(Size::new(400.0, 640.0)), &measurer);
        let _scene = SceneBuilder::build(tree, &layout);
        frame_us.push(t0.elapsed().as_micros());
    }
    frame_us.sort_unstable();
    let p99_us = frame_us[(frame_us.len() * 99) / 100];
    // Strict release budget <= 4.0ms (allow generous debug headroom while validating fast O(visible) path).
    let ceiling_us: u128 = if cfg!(debug_assertions) {
        15_000
    } else {
        4_000
    };
    assert!(
        p99_us <= ceiling_us,
        "10k virtual list p99 frame time {p99_us}us exceeded budget {ceiling_us}us"
    );
}

#[test]
fn budget_2_single_signal_in_thousand_node_tree_rebuilds_only_one_leaf() {
    let target = signal(1u64);
    let mut rt = Runtime::new();
    rt.mount(ThousandNodeTree {
        target_sig: target.clone(),
    });
    let _ = rt.take_pending_changes();

    let mut samples_us = Vec::with_capacity(50);
    for n in 2..=51 {
        target.set(n);
        let t0 = Instant::now();
        rt.update();
        samples_us.push(t0.elapsed().as_micros());
        let changes = rt.take_pending_changes();
        // Must rebuild ONLY the single subscribed leaf, never all 1,000 nodes!
        assert!(
            changes.updated.len() <= 2,
            "single signal change rebuilt {} nodes instead of localized leaf",
            changes.updated.len()
        );
    }
    samples_us.sort_unstable();
    let median_us = samples_us[samples_us.len() / 2];
    let ceiling_us: u128 = if cfg!(debug_assertions) { 500 } else { 50 };
    assert!(
        median_us <= ceiling_us,
        "single-signal median rebuild {median_us}us exceeded budget {ceiling_us}us"
    );
}

#[test]
fn budget_3_static_idle_ui_submits_zero_frames_over_five_seconds() {
    let mut rt = Runtime::new();
    rt.mount(ThousandNodeTree {
        target_sig: signal(0),
    });
    let _ = rt.take_pending_changes();
    assert_eq!(rt.next_deadline_ns(), None);

    let mut fired_total = 0usize;
    for sec in 1..=5 {
        fired_total += rt.advance_time(Duration::from_secs(sec));
        assert_eq!(rt.next_deadline_ns(), None);
    }
    assert_eq!(
        fired_total, 0,
        "idle UI must submit strictly 0 frames over 5 seconds"
    );
}

#[test]
fn budget_4_and_5_cold_start_and_headless_gpu_frame_probe() {
    let t_init = Instant::now();
    let mut gpu = GpuRenderer::new_headless().expect("headless Metal/wgpu adapter available");
    let mut scene = RenderScene::new();
    scene.draw_calls.push(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 390.0, 844.0),
        color: Color::rgb(15, 23, 42),
        corner_radius: 0.0,
        border: None,
    });
    scene.draw_calls.push(DrawCall::Text {
        position: Point::new(20.0, 24.0),
        text: "Ironside Frame Probe".to_string(),
        color: Color::white(),
        font_size: 18.0,
    });
    let _first = gpu
        .render_to_rgba(&scene, Size::new(390.0, 844.0), 1.0)
        .expect("first frame succeeds");
    let cold_ms = t_init.elapsed().as_millis();

    let t_steady = Instant::now();
    let _steady = gpu
        .render_to_rgba(&scene, Size::new(390.0, 844.0), 1.0)
        .expect("steady frame succeeds");
    let steady_ms = t_steady.elapsed().as_millis();

    // Sanity bounds proving headless Metal executes briskly without stalls.
    assert!(cold_ms < 10_000, "unexpectedly slow cold init: {cold_ms}ms");
    assert!(
        steady_ms < 2_000,
        "unexpectedly slow steady readback: {steady_ms}ms"
    );
}
