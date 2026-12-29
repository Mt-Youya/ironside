//! Public reproducible benchmark suite for Ironside (`docs/BENCHMARKS.md`).
//!
//! Run in release mode to reproduce published figures:
//! ```bash
//! cargo test --release -p ironside-testing --test public_benchmarks --locked -- --nocapture
//! ```

use std::cell::RefCell;
use std::hint::black_box;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, Actor, ActorKind, ActorSelector,
    CapabilityPolicy, CapabilityRule, DispatchOutcome,
};
use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::{Insets, Point, Rect, Size, Transform};
use ironside_core::rich_text::TextSpan;
use ironside_core::scene::{Clip, DrawCall, RenderScene, SceneTextStyle};
use ironside_core::semantic::{
    ActionBinding, SemanticKey, SemanticNodeDraft, SemanticRole, SemanticTree, SemanticTreeBuilder,
    SemanticTreeError,
};
use ironside_core::style::{
    Border, BorderStyle, BoxShadow, Color, CornerRadii, Overflow, Style, TextModifiers,
};
use ironside_core::widget::WidgetChanges;
use ironside_engine::dirty_diff::{DEFAULT_MAX_DIRTY_RECTS, DirtyRegions, diff_render_scenes};
use ironside_engine::layout::{Constraints, LayoutTree, SceneBuilder};
use ironside_engine::runtime::Runtime;
use ironside_kernel::{AgentKernel, KernelApp, KernelAppMetadata, KernelConfig};
use ironside_reactivity::{Signal, signal};
use ironside_render_gpu::{CosmicTextMeasurer, GpuRenderer, SharedFontRegistry};
use ironside_testing::EMBEDDED_TEST_FONT_TTF;
use ironside_widget::controls::data::VariableHeightIndex;
use ironside_widget::{col, text};
use serde_json::{Value, json};

const TEN_K_ROWS: usize = 10_000;
const LIST_VIEWPORT_W: f32 = 400.0;
const LIST_VIEWPORT_H: f32 = 640.0;

#[derive(Debug, Clone, Copy)]
struct LatencyStats {
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    mean_us: f64,
    samples: usize,
}

fn summarize_ns(mut samples_ns: Vec<u128>) -> LatencyStats {
    assert!(!samples_ns.is_empty());
    samples_ns.sort_unstable();
    let n = samples_ns.len();
    let pct = |p: usize| -> f64 {
        let idx = ((n - 1) * p) / 100;
        (samples_ns[idx] as f64) / 1_000.0
    };
    let sum: u128 = samples_ns.iter().copied().sum();
    LatencyStats {
        p50_us: pct(50),
        p95_us: pct(95),
        p99_us: pct(99),
        mean_us: (sum as f64) / (n as f64) / 1_000.0,
        samples: n,
    }
}

fn new_cosmic_measurer() -> CosmicTextMeasurer {
    let registry = SharedFontRegistry::new();
    registry.register_font_bytes(EMBEDDED_TEST_FONT_TTF.to_vec());
    CosmicTextMeasurer::with_registry(registry)
}

// ---------------------------------------------------------------------------
// 1. 10,000-row variable-height virtual list scroll
// ---------------------------------------------------------------------------

struct VarRow {
    index: usize,
    height: f32,
}

impl Component for VarRow {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let label = if self.height > 50.0 {
            format!("Row #{:05} [68px] expanded item", self.index)
        } else {
            format!("Row #{:05} [36px] item", self.index)
        };
        WidgetNode::container(vec![text(label).with_style(Style {
            font_family: Some("Tuffy".to_string()),
            ..Style::empty()
        })])
        .with_style(Style {
            width: Some(LIST_VIEWPORT_W),
            height: Some(self.height),
            padding: Some(Insets::new(4.0, 10.0, 4.0, 10.0)),
            ..Style::default()
        })
    }
}

struct TenKVirtualList {
    index: Rc<VariableHeightIndex>,
    scroll_y: Signal<f32>,
    viewport_h: f32,
    overscan: usize,
}

impl Component for TenKVirtualList {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let max_scroll = self.index.max_scroll_offset(self.viewport_h);
        let scroll_y = self.scroll_y.get().clamp(0.0, max_scroll);
        let range = self
            .index
            .visible_range(scroll_y, self.viewport_h, self.overscan);
        let top_h = self.index.offset_of(range.start);
        let end_y = self.index.offset_of(range.end);
        let bottom_h = (self.index.total_height() - end_y).max(0.0);

        let mut children = Vec::with_capacity(range.len() + 2);
        children.push(WidgetNode::container(vec![]).with_style(Style {
            width: Some(LIST_VIEWPORT_W),
            height: Some(top_h),
            ..Style::default()
        }));
        for idx in range {
            children.push(WidgetNode::keyed_component(
                format!("row-{idx}"),
                VarRow {
                    index: idx,
                    height: self.index.height_of(idx),
                },
            ));
        }
        children.push(WidgetNode::container(vec![]).with_style(Style {
            width: Some(LIST_VIEWPORT_W),
            height: Some(bottom_h),
            ..Style::default()
        }));

        WidgetNode::container(children).with_style(Style {
            width: Some(LIST_VIEWPORT_W),
            height: Some(self.viewport_h),
            overflow: Some(Overflow::Clip),
            ..Style::default()
        })
    }
}

#[test]
fn bench_1_ten_thousand_row_variable_height_virtual_list_scroll() {
    let mut raw_idx = VariableHeightIndex::new(TEN_K_ROWS, 36.0);
    for i in (0..TEN_K_ROWS).step_by(3) {
        raw_idx.set_measured_height(i, 68.0);
    }
    let var_idx = Rc::new(raw_idx);
    let max_scroll = var_idx.max_scroll_offset(LIST_VIEWPORT_H);

    let scroll = signal(0.0_f32);
    let mut rt = Runtime::new();
    let last_changes = Rc::new(RefCell::new(WidgetChanges::default()));
    let sink = Rc::clone(&last_changes);
    let _sub = rt.subscribe_changes(move |c| *sink.borrow_mut() = c.clone());
    rt.mount(TenKVirtualList {
        index: Rc::clone(&var_idx),
        scroll_y: scroll,
        viewport_h: LIST_VIEWPORT_H,
        overscan: 3,
    });

    let mut layout = LayoutTree::new();
    let measurer = new_cosmic_measurer();
    let constraints = Constraints::tight(Size::new(LIST_VIEWPORT_W, LIST_VIEWPORT_H));
    layout.sync_widget_tree(rt.widget_tree().expect("mounted tree"));
    layout.compute(constraints, &measurer);

    // 5 warmup steps
    for step in 1..=5 {
        scroll.set((step as f32) * 180.0);
        *last_changes.borrow_mut() = WidgetChanges::default();
        rt.update();
        let changes = std::mem::take(&mut *last_changes.borrow_mut());
        let tree = rt.widget_tree().expect("tree");
        layout.sync_changes(tree, &changes);
        layout.compute(constraints, &measurer);
        let _ = black_box(SceneBuilder::build(tree, &layout));
    }

    // 60 measured steps spanning head (0%), middle (50%), and tail (100%) of all 10,000 rows.
    let mut targets = Vec::with_capacity(60);
    for i in 0..20 {
        targets.push((i as f32) * 220.0);
    }
    let mid_base = (max_scroll * 0.5).max(0.0);
    for i in 0..20 {
        targets.push((mid_base + (i as f32) * 220.0).min(max_scroll));
    }
    let tail_base = (max_scroll - 19.0 * 220.0).max(0.0);
    for i in 0..20 {
        let y = if i == 19 {
            max_scroll
        } else {
            (tail_base + (i as f32) * 220.0).min(max_scroll)
        };
        targets.push(y);
    }

    let mut samples_ns = Vec::with_capacity(targets.len());
    let mut max_mounted_nodes = 0usize;
    let mut max_row_reached = 0usize;

    for target_y in targets {
        let expected = var_idx.visible_range(target_y, LIST_VIEWPORT_H, 3);
        max_row_reached = max_row_reached.max(expected.end);

        scroll.set(target_y);
        *last_changes.borrow_mut() = WidgetChanges::default();
        let t0 = Instant::now();
        rt.update();
        let changes = std::mem::take(&mut *last_changes.borrow_mut());
        let tree = rt.widget_tree().expect("tree");
        max_mounted_nodes = max_mounted_nodes.max(tree.len());
        layout.sync_changes(tree, &changes);
        layout.compute(constraints, &measurer);
        let scene = SceneBuilder::build(tree, &layout);
        black_box(&scene);
        samples_ns.push(t0.elapsed().as_nanos());
        assert!(!scene.draw_calls.is_empty());
    }

    assert_eq!(max_row_reached, TEN_K_ROWS);
    assert!(max_mounted_nodes < 90);
    let stats = summarize_ns(samples_ns);
    println!(
        "IRONSIDE_PUBLIC_BENCH id=virtual_list_10k_scroll rows={TEN_K_ROWS} samples={} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2} peak_mounted_nodes={max_mounted_nodes}",
        stats.samples, stats.p50_us, stats.p95_us, stats.p99_us, stats.mean_us
    );
}

// ---------------------------------------------------------------------------
// 2. 1,000-node tree single-Signal localized update (full pipeline)
// ---------------------------------------------------------------------------

struct ReactiveLeaf(Signal<u64>);

impl Component for ReactiveLeaf {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        text(format!("leaf-{}", self.0.get()))
    }
}

struct ThousandNodeTree {
    target: Signal<u64>,
}

impl Component for ThousandNodeTree {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let mut children = Vec::with_capacity(1_000);
        for i in 0..999 {
            children.push(text(format!("static-node-{i}")));
        }
        children.push(WidgetNode::component(ReactiveLeaf(self.target)));
        col(children)
    }
}

#[test]
fn bench_2_thousand_node_tree_single_signal_local_update() {
    let target = signal(0u64);
    let mut rt = Runtime::new();
    let last_changes = Rc::new(RefCell::new(WidgetChanges::default()));
    let sink = Rc::clone(&last_changes);
    let _sub = rt.subscribe_changes(move |c| *sink.borrow_mut() = c.clone());
    rt.mount(ThousandNodeTree { target });

    let mut layout = LayoutTree::new();
    let measurer = new_cosmic_measurer();
    let constraints = Constraints::tight(Size::new(600.0, 24_000.0));
    layout.sync_widget_tree(rt.widget_tree().expect("tree"));
    layout.compute(constraints, &measurer);

    // 5 warmup iterations + 100 measured iterations.
    let mut samples_ns = Vec::with_capacity(100);
    let mut max_dirty_nodes = 0usize;
    let mut draw_calls = 0usize;

    for i in 1..=105u64 {
        target.set(i);
        *last_changes.borrow_mut() = WidgetChanges::default();
        let t0 = Instant::now();
        rt.update();
        let changes = std::mem::take(&mut *last_changes.borrow_mut());
        let tree = rt.widget_tree().expect("tree");
        layout.sync_changes(tree, &changes);
        layout.compute(constraints, &measurer);
        let scene = SceneBuilder::build(tree, &layout);
        black_box(&scene);
        let elapsed_ns = t0.elapsed().as_nanos();

        let touched = changes.rebuilt.len() + changes.added.len() + changes.removed.len();
        assert!(
            touched > 0 && touched <= 3,
            "expected localized leaf rebuild, got {touched}"
        );
        assert!(scene.draw_calls.len() >= 1_000);
        if i > 5 {
            max_dirty_nodes = max_dirty_nodes.max(touched);
            draw_calls = scene.draw_calls.len();
            samples_ns.push(elapsed_ns);
        }
    }

    let stats = summarize_ns(samples_ns);
    println!(
        "IRONSIDE_PUBLIC_BENCH id=thousand_node_single_signal nodes=1000 samples={} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2} dirty_nodes={max_dirty_nodes} draw_calls={draw_calls}",
        stats.samples, stats.p50_us, stats.p95_us, stats.p99_us, stats.mean_us
    );
}

// ---------------------------------------------------------------------------
// 3. 1,000-node RenderScene O(1) DrawMeta construction + dirty_diff
// ---------------------------------------------------------------------------

fn build_thousand_card_scene(mutated_index: Option<usize>) -> RenderScene {
    let mut scene = RenderScene::new();
    for i in 0..1_000usize {
        let col_i = (i % 10) as f32;
        let row_i = (i / 10) as f32;
        let x = col_i * 120.0;
        let y = row_i * 44.0;
        let is_mutated = mutated_index == Some(i);
        let color = if is_mutated {
            Color::rgb(59, 130, 246)
        } else {
            Color::rgb(24, 34, 54)
        };
        let rect_idx = scene.add_draw_call(DrawCall::Rectangle {
            rect: Rect::new(x, y, 112.0, 36.0),
            color,
            corner_radius: 8.0,
            border: None,
        });
        scene.set_corner_radii(rect_idx, CornerRadii::uniform(8.0));
        if i % 4 == 0 || is_mutated {
            scene.set_opacity(rect_idx, if is_mutated { 0.92 } else { 0.98 });
        }
        if i % 8 == 0 {
            scene.set_draw_transform(rect_idx, Transform::translate(0.5, 0.0));
        }

        let text_idx = scene.add_styled_text(
            Point::new(x + 8.0, y + 10.0),
            if is_mutated {
                format!("Card #{i:04} [updated]")
            } else {
                format!("Card #{i:04}")
            },
            Color::white(),
            13.0,
            TextModifiers::default(),
        );
        scene.set_text_style(
            text_idx,
            SceneTextStyle {
                font_family: Some("Tuffy".to_string()),
                box_width: Some(96.0),
                ..SceneTextStyle::default()
            },
        );
    }
    scene
}

#[test]
fn bench_3_thousand_node_scene_draw_meta_and_dirty_diff() {
    let viewport = Size::new(1200.0, 4400.0);

    // 3a: Build 1,000-card scene (2,000 draw calls) + O(1) DrawMeta lookups.
    for _ in 0..10 {
        let s = build_thousand_card_scene(None);
        let mut hits = 0usize;
        for idx in 0..s.draw_calls.len() {
            if s.draw_meta_for(idx).is_some() {
                hits += 1;
            }
        }
        black_box(hits);
    }
    let mut build_ns = Vec::with_capacity(100);
    let mut meta_slots = 0usize;
    let mut total_draw_calls = 0usize;
    for _ in 0..100 {
        let t0 = Instant::now();
        let s = build_thousand_card_scene(None);
        let mut hits = 0usize;
        for idx in 0..s.draw_calls.len() {
            if s.draw_meta_for(idx).is_some() {
                hits += 1;
            }
        }
        black_box(hits);
        build_ns.push(t0.elapsed().as_nanos());
        meta_slots = s.draw_meta.len();
        total_draw_calls = s.draw_calls.len();
    }

    // 3b: Frame-to-frame dirty_diff on 1,000-card scene (1 card changed vs identical).
    let prev = build_thousand_card_scene(None);
    let next = build_thousand_card_scene(Some(500));

    for _ in 0..10 {
        black_box(diff_render_scenes(
            Some(&prev),
            &next,
            viewport,
            DEFAULT_MAX_DIRTY_RECTS,
        ));
    }

    let mut diff_changed_ns = Vec::with_capacity(100);
    let mut dirty_rect_count = 0usize;
    for _ in 0..100 {
        let t0 = Instant::now();
        let dirty = diff_render_scenes(Some(&prev), &next, viewport, DEFAULT_MAX_DIRTY_RECTS);
        diff_changed_ns.push(t0.elapsed().as_nanos());
        match dirty {
            DirtyRegions::Regions(rects) => {
                dirty_rect_count = rects.len();
                assert!(
                    (1..=DEFAULT_MAX_DIRTY_RECTS).contains(&dirty_rect_count),
                    "unexpected dirty rect count: {dirty_rect_count}"
                );
            }
            other => panic!("expected localized DirtyRegions::Regions, got {other:?}"),
        }
    }

    let mut diff_clean_ns = Vec::with_capacity(100);
    for _ in 0..100 {
        let t0 = Instant::now();
        let dirty = diff_render_scenes(Some(&prev), &prev, viewport, DEFAULT_MAX_DIRTY_RECTS);
        diff_clean_ns.push(t0.elapsed().as_nanos());
        assert!(dirty.is_clean());
    }

    let build_stats = summarize_ns(build_ns);
    let changed_stats = summarize_ns(diff_changed_ns);
    let clean_stats = summarize_ns(diff_clean_ns);

    println!(
        "IRONSIDE_PUBLIC_BENCH id=scene_draw_meta_build_1000 draw_calls={total_draw_calls} meta_slots={meta_slots} samples={} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2}",
        build_stats.samples,
        build_stats.p50_us,
        build_stats.p95_us,
        build_stats.p99_us,
        build_stats.mean_us
    );
    println!(
        "IRONSIDE_PUBLIC_BENCH id=dirty_diff_1000_single_change draw_calls={total_draw_calls} dirty_rects={dirty_rect_count} samples={} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2}",
        changed_stats.samples,
        changed_stats.p50_us,
        changed_stats.p95_us,
        changed_stats.p99_us,
        changed_stats.mean_us
    );
    println!(
        "IRONSIDE_PUBLIC_BENCH id=dirty_diff_1000_clean draw_calls={total_draw_calls} samples={} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2}",
        clean_stats.samples,
        clean_stats.p50_us,
        clean_stats.p95_us,
        clean_stats.p99_us,
        clean_stats.mean_us
    );
}

// ---------------------------------------------------------------------------
// 4. Native DrawCall::RichText multi-style paragraph + headless GPU steady submit
// ---------------------------------------------------------------------------

fn build_rich_text_gpu_scene() -> (RenderScene, usize) {
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 600.0, 900.0),
        color: Color::rgb(13, 18, 30),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(16.0, 16.0, 568.0, 868.0),
        corner_radius: 12.0,
    }));

    let mut rich_paragraphs = 0usize;
    for i in 0..24usize {
        let y = 24.0 + (i as f32) * 35.0;
        let card_rect = Rect::new(24.0, y, 552.0, 30.0);
        if i % 6 == 0 {
            scene.add_draw_call(DrawCall::BoxShadow {
                rect: card_rect,
                shadow: BoxShadow {
                    offset_x: 0.0,
                    offset_y: 2.0,
                    blur_radius: 8.0,
                    spread_radius: 0.0,
                    color: Color::rgba(0, 0, 0, 90),
                },
                corner_radius: 8.0,
            });
        }
        scene.add_draw_call(DrawCall::Rectangle {
            rect: card_rect,
            color: if i % 2 == 0 {
                Color::rgb(22, 31, 49)
            } else {
                Color::rgb(18, 26, 42)
            },
            corner_radius: 8.0,
            border: Some(Border {
                width: 1.0,
                color: Color::rgb(45, 58, 82),
                style: BorderStyle::Solid,
            }),
        });

        let spans = vec![
            TextSpan::plain(format!("[#{:02}] ", i + 1))
                .bold()
                .color(Color::rgb(96, 165, 250)),
            TextSpan::plain("Native ")
                .italic()
                .color(Color::rgb(226, 232, 240)),
            TextSpan::plain("DrawCall::RichText")
                .monospace()
                .color(Color::rgb(52, 211, 153))
                .background(Color::rgba(16, 185, 129, 36)),
            TextSpan::plain(" — multi-style ")
                .underline()
                .color(Color::rgb(248, 250, 252)),
            TextSpan::plain("legacy-free")
                .strikethrough()
                .color(Color::rgb(148, 163, 184)),
            TextSpan::plain(" GPU layout & glyph atlas"),
        ];
        scene.add_styled_rich_text(
            Point::new(34.0, y + 7.0),
            spans,
            Color::rgb(226, 232, 240),
            13.0,
            TextModifiers::default(),
            SceneTextStyle {
                font_family: Some("Tuffy".to_string()),
                box_width: Some(532.0),
                ..SceneTextStyle::default()
            },
        );
        rich_paragraphs += 1;
    }

    scene.add_draw_call(DrawCall::PopClip);
    (scene, rich_paragraphs)
}

#[test]
fn bench_4_native_rich_text_layout_and_headless_gpu_steady_submit() {
    SharedFontRegistry::global().register_font_bytes(EMBEDDED_TEST_FONT_TTF.to_vec());
    let viewport = Size::new(600.0, 900.0);
    let (scene, rich_paragraphs) = build_rich_text_gpu_scene();
    let draw_calls = scene.draw_calls.len();

    let t_cold = Instant::now();
    let mut gpu = GpuRenderer::new_headless().expect("headless wgpu adapter available");
    let first = gpu
        .render_to_rgba(&scene, viewport, 1.0)
        .expect("initial rich-text GPU frame");
    let cold_start_ms = (t_cold.elapsed().as_micros() as f64) / 1_000.0;
    assert!(first.pixels.iter().any(|&b| b != 0));

    // Warmup 5 frames.
    for _ in 0..5 {
        gpu.submit_headless_frame(&scene, viewport, 1.0)
            .expect("warmup submit");
        gpu.poll_gpu_callbacks().expect("drain warmup");
    }

    // 30 steady-state pure submit samples (rich-text shaping + command encode + queue submit).
    let mut submit_ns = Vec::with_capacity(30);
    for _ in 0..30 {
        let t0 = Instant::now();
        gpu.submit_headless_frame(&scene, viewport, 1.0)
            .expect("steady rich-text submit");
        submit_ns.push(t0.elapsed().as_nanos());
        gpu.poll_gpu_callbacks().expect("drain submit");
    }

    // 15 steady-state full RGBA readback samples.
    let mut readback_ns = Vec::with_capacity(15);
    for _ in 0..15 {
        let t0 = Instant::now();
        let frame = gpu
            .render_to_rgba(&scene, viewport, 1.0)
            .expect("steady rich-text readback");
        readback_ns.push(t0.elapsed().as_nanos());
        assert_eq!(frame.width, 600);
        assert_eq!(frame.height, 900);
    }

    let submit_stats = summarize_ns(submit_ns);
    let readback_stats = summarize_ns(readback_ns);
    println!(
        "IRONSIDE_PUBLIC_BENCH id=rich_text_gpu_steady_submit rich_paragraphs={rich_paragraphs} draw_calls={draw_calls} cold_start_ms={cold_start_ms:.2} samples={} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2}",
        submit_stats.samples,
        submit_stats.p50_us,
        submit_stats.p95_us,
        submit_stats.p99_us,
        submit_stats.mean_us
    );
    println!(
        "IRONSIDE_PUBLIC_BENCH id=rich_text_gpu_steady_readback rich_paragraphs={rich_paragraphs} draw_calls={draw_calls} samples={} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2}",
        readback_stats.samples,
        readback_stats.p50_us,
        readback_stats.p95_us,
        readback_stats.p99_us,
        readback_stats.mean_us
    );
}

// ---------------------------------------------------------------------------
// 5. AgentKernel deterministic Action dispatch + Semantic Tree projection
// ---------------------------------------------------------------------------

struct BenchKernelApp {
    counters: Vec<u64>,
}

impl BenchKernelApp {
    fn new(items: usize) -> Self {
        Self {
            counters: vec![0; items],
        }
    }
}

impl KernelApp for BenchKernelApp {
    fn metadata(&self) -> KernelAppMetadata {
        KernelAppMetadata::new("bench.kernel", "Benchmark Kernel App", "0.6.0")
    }

    fn actions(&self) -> Vec<ActionDescriptor> {
        vec![ActionDescriptor::new(
            "bench.bump",
            "Bump Counter",
            "Increment a numbered counter slot",
            ActionRisk::Write,
            json!({
                "type": "object",
                "properties": { "slot": { "type": "integer" } }
            }),
        )]
    }

    fn validate_params(&self, request: &ActionRequest) -> Result<(), ActionError> {
        let slot = request
            .params
            .get("slot")
            .and_then(Value::as_u64)
            .ok_or_else(|| ActionError::InvalidParams {
                reason: "missing integer `slot`".to_string(),
            })?;
        if (slot as usize) >= self.counters.len() {
            return Err(ActionError::InvalidParams {
                reason: "slot out of bounds".to_string(),
            });
        }
        Ok(())
    }

    fn execute(&mut self, request: &ActionRequest) -> Result<Value, ActionError> {
        match request.action.as_str() {
            "bench.bump" => {
                let slot = request.params["slot"].as_u64().unwrap_or(0) as usize;
                self.counters[slot] += 1;
                Ok(json!({ "slot": slot, "value": self.counters[slot] }))
            }
            other => Err(ActionError::UnknownAction {
                action: other.to_string(),
            }),
        }
    }

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
        let mut b = SemanticTreeBuilder::new();
        let root = b.set_root(
            SemanticNodeDraft::new(SemanticKey::new("bench")?, SemanticRole::Document)
                .with_label("Benchmark Root"),
        )?;
        for (idx, &val) in self.counters.iter().enumerate() {
            b.add_child(
                root,
                SemanticNodeDraft::new(
                    SemanticKey::new(format!("bench/slot-{idx}"))?,
                    SemanticRole::Status,
                )
                .with_label(format!("Slot {idx}"))
                .with_value(val.to_string())
                .with_action(ActionBinding::new("bench.bump")),
            )?;
        }
        b.build()
    }
}

#[test]
fn bench_5_agent_kernel_deterministic_action_and_semantic_projection() {
    let mut policy = CapabilityPolicy::default_deny();
    policy.add_rule(
        CapabilityRule::allow(ActorSelector::Kind {
            kind: ActorKind::Agent,
        })
        .with_action_pattern("bench.bump"),
    );
    let config = KernelConfig {
        policy,
        ..KernelConfig::default()
    };
    let mut kernel =
        AgentKernel::mount_with_config(BenchKernelApp::new(50), config).expect("mount kernel");
    let agent = Actor::agent("bench-agent");

    // 50 warmup dispatches.
    for i in 0..50usize {
        let res = kernel
            .dispatch(ActionRequest::new(
                agent.clone(),
                "bench.bump",
                json!({ "slot": i % 50 }),
            ))
            .expect("warmup dispatch");
        assert!(matches!(res, DispatchOutcome::Applied(_)));
    }

    // 1,000 measured deterministic dispatches (capability check + validation + execute +
    // action log append + full 51-node SemanticTree projection).
    const N: usize = 1_000;
    let mut samples_ns = Vec::with_capacity(N);
    let wall_start = Instant::now();
    for i in 0..N {
        let req = ActionRequest::new(agent.clone(), "bench.bump", json!({ "slot": i % 50 }));
        let t0 = Instant::now();
        let outcome = kernel.dispatch(req).expect("bench dispatch");
        samples_ns.push(t0.elapsed().as_nanos());
        black_box(outcome);
    }
    let wall_secs = wall_start.elapsed().as_secs_f64();
    let ops_per_sec = (N as f64) / wall_secs;
    let stats = summarize_ns(samples_ns);
    let semantic_nodes = kernel.semantic_tree().len();
    let revision = kernel.revision().value();

    assert_eq!(semantic_nodes, 51);
    assert!(revision >= N as u64);
    println!(
        "IRONSIDE_PUBLIC_BENCH id=agent_kernel_dispatch_and_project semantic_nodes={semantic_nodes} samples={N} ops_per_sec={ops_per_sec:.0} p50_us={:.2} p95_us={:.2} p99_us={:.2} mean_us={:.2} revision={revision}",
        stats.p50_us, stats.p95_us, stats.p99_us, stats.mean_us
    );
}

// ---------------------------------------------------------------------------
// 6. Static idle 5 seconds => strictly 0 frames
// ---------------------------------------------------------------------------

#[test]
fn bench_6_static_idle_five_seconds_zero_frames() {
    let mut rt = Runtime::new();
    rt.mount(ThousandNodeTree { target: signal(0) });
    assert_eq!(rt.next_deadline_ns(), None);

    let mut fired_frames = 0usize;
    for tick in 1..=50u64 {
        fired_frames += rt.advance_time(Duration::from_millis(tick * 100));
        assert_eq!(rt.next_deadline_ns(), None);
    }

    assert_eq!(
        fired_frames, 0,
        "idle static UI must submit 0 frames over 5s"
    );
    println!(
        "IRONSIDE_PUBLIC_BENCH id=idle_5s_zero_frames duration_secs=5 ticks=50 fired_frames={fired_frames}"
    );
}
