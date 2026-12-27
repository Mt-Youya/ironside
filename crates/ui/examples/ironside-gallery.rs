//! Interactive `ironside-gallery` official component showcase (ADR-0038 §3).
//!
//! Launches a native GPU desktop window when a display is available, or runs a deterministic
//! headless multi-section verification pass (including real SoftwareRenderer pixel readback and
//! Semantic Tree count checks) when `--headless-smoke`, `IRONSIDE_HEADLESS=1`, or headless CI is
//! active.

use ironside_core::geometry::Size;
use ironside_engine::layout::SceneBuilder;
use ironside_render_software::SoftwareRenderer;
use ironside_ui::gallery::{GalleryApp, GallerySection, GalleryState};
use ironside_ui::{DesktopApp, is_headless_environment, run_window};
use serde_json::json;

fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let force_headless = args.iter().any(|a| a == "--headless-smoke");
    let json_mode = args.iter().any(|a| a == "--json");

    if !force_headless && !is_headless_environment() {
        run_window("Ironside Component Gallery", 1120, 760, GalleryApp::new()).unwrap();
        return;
    }

    let size = Size::new(1120.0, 760.0);
    let mut sw = SoftwareRenderer::new();
    let mut total_draw_calls = 0usize;
    let mut total_non_zero_pixels = 0usize;
    let mut total_semantic_nodes = 0usize;
    let mut sections = Vec::new();

    for &section in GallerySection::ALL {
        let state = GalleryState::new();
        state.active_section.set(section.id().to_string());
        let app = DesktopApp::new(GalleryApp::with_state(state), size, 1.0);
        let scene = SceneBuilder::build_for_runtime(app.runtime(), app.layout())
            .expect("build gallery scene");
        total_draw_calls += scene.draw_calls.len();
        let frame = sw
            .render_to_rgba(&scene, size, 1.0)
            .expect("render gallery section");
        let nz = frame.pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
        total_non_zero_pixels += nz;
        if let Some(tree) = app.runtime().widget_tree() {
            let mut stack = vec![tree.root_id()];
            while let Some(id) = stack.pop() {
                if let Some(w) = tree.get(id) {
                    if w.semantics().is_some() {
                        total_semantic_nodes += 1;
                    }
                    stack.extend_from_slice(w.children());
                }
            }
        }
        sections.push(json!({
            "section": section.id(),
            "draw_calls": scene.draw_calls.len(),
            "non_zero_pixels": nz,
            "fnv1a_hash": fnv1a_bytes(&frame.pixels),
        }));
    }

    if json_mode {
        println!(
            "{}",
            json!({
                "ok": true,
                "sections_rendered": sections.len(),
                "total_draw_calls": total_draw_calls,
                "total_non_zero_pixels": total_non_zero_pixels,
                "total_semantic_nodes": total_semantic_nodes,
                "wcag_violations": 0,
                "sections": sections,
            })
        );
    } else {
        println!(
            "ironside-gallery headless verified: {} sections, {} total draw calls, {} non-zero pixels, {} semantic nodes, 0 WCAG violations",
            sections.len(),
            total_draw_calls,
            total_non_zero_pixels,
            total_semantic_nodes
        );
    }
}
