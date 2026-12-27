//! Native Control Binding snapshot export, inbound control event dispatch, and mobile OS
//! system-capability synchronization (Dynamic Type, Reduce Motion, memory warning, status bar)
//! for [`AppController`] (ADR-0041).

use ironside_core::component::Event;
use ironside_core::geometry::Rect;
use ironside_core::native_control::{NativeControlEvent, NativeControlSnapshot};
use ironside_core::types::WidgetId;
use ironside_core::widget::{Widget, WidgetKind};

use super::super::AppController;

/// Unified JSON snapshot of a live `.native()` control exported to mobile Platform Embedders
/// and remote `Live Preview` (ADR-0041 / ADR-0042).
pub type NativeControlSnapshotDto = NativeControlSnapshot;

impl AppController {
    /// Collects all live `.native()` control widgets in logical viewport coordinates, applying
    /// ancestor scroll offsets, viewport safe-area/keyboard offsets, and active overlay occlusion.
    pub fn collect_native_controls(&self) -> Vec<NativeControlSnapshotDto> {
        let Some(app) = self.app.as_ref() else {
            return Vec::new();
        };
        let runtime = app.runtime();
        let Some(tree) = runtime.widget_tree() else {
            return Vec::new();
        };
        let layout = app.layout();
        let (vp_x, vp_y) = runtime.viewport_offset();

        // Collect all widgets in tree order.
        let mut all_widgets = Vec::new();
        collect_widgets(tree, tree.root_id(), &mut all_widgets);

        // Detect active overlays AND fixed floating chrome (e.g. Position::Absolute TabBar)
        // so UIKit/AppKit native subviews never draw above GPU-rendered floating chrome.
        let mut has_modal_overlay = app.has_modal_overlay();
        let mut overlay_rects: Vec<Rect<f32>> = app.non_modal_overlay_rects();
        let mut bottom_dock_top_y: Option<f32> = None;
        let viewport_h = app.logical_size().height;
        for &widget in &all_widgets {
            if let WidgetKind::Overlay(spec) = widget.kind() {
                if spec.modal {
                    has_modal_overlay = true;
                } else if let Some(geom) = layout.geometry(widget.id())
                    && geom.rect.width > 0.0
                    && geom.rect.height > 0.0
                {
                    overlay_rects.push(geom.rect);
                }
            } else if widget.style().and_then(|s| s.position)
                == Some(ironside_core::style::Position::Absolute)
                && let Some(geom) = layout.geometry(widget.id())
            {
                let screen_y = geom.rect.y + vp_y;
                if geom.rect.height > 0.0 && screen_y > viewport_h * 0.55 {
                    bottom_dock_top_y = Some(match bottom_dock_top_y {
                        Some(prev) => prev.min(screen_y),
                        None => screen_y,
                    });
                }
            }
        }

        let mut out = Vec::new();
        for widget in all_widgets {
            let Some(desc) = widget.semantics().and_then(|s| s.native_control.as_ref()) else {
                continue;
            };
            let Some(geom) = layout.geometry(widget.id()) else {
                continue;
            };
            let (sx, sy, under_overlay, clip_rect) =
                ancestor_scroll_and_clip(runtime, tree, layout, widget.id(), (vp_x, vp_y));
            let rect = if under_overlay {
                Rect::new(
                    geom.rect.x - sx,
                    geom.rect.y - sy,
                    geom.rect.width,
                    geom.rect.height,
                )
            } else {
                Rect::new(
                    geom.rect.x + vp_x - sx,
                    geom.rect.y + vp_y - sy,
                    geom.rect.width,
                    geom.rect.height,
                )
            };
            let mut effective_clip = clip_rect.unwrap_or(rect);
            if !under_overlay && let Some(dock_y) = bottom_dock_top_y {
                let clip_bottom = (effective_clip.y + effective_clip.height).min(dock_y);
                effective_clip.height = (clip_bottom - effective_clip.y).max(0.0);
            }
            let visible_box = rect_intersection(rect, effective_clip);
            let occluded = !under_overlay
                && (has_modal_overlay || overlay_rects.iter().any(|ov| rects_intersect(rect, *ov)));

            out.push(NativeControlSnapshotDto {
                id: widget.id().as_u64(),
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
                clip_x: effective_clip.x,
                clip_y: effective_clip.y,
                clip_width: effective_clip.width,
                clip_height: effective_clip.height,
                visible: !occluded && visible_box.is_some_and(|b| b.height >= 4.0),
                occluded,
                descriptor: desc.clone(),
            });
        }
        out
    }

    /// Exports all active `.native()` controls as a UTF-8 JSON array.
    pub fn export_native_controls_json(&self) -> Option<String> {
        let controls = self.collect_native_controls();
        serde_json::to_string(&controls).ok()
    }

    /// Dispatches an inbound [`NativeControlEvent`] JSON payload emitted by a real OS native
    /// control (e.g. iOS UIKit `PlatformViewHost` or `IronsideGlassTabBar`) back into the owning
    /// Rust widget (or root widget when `widget_id == 0`).
    pub fn dispatch_native_control_event_json(&mut self, event_json: &str) -> bool {
        let Ok(mut event) = serde_json::from_str::<NativeControlEvent>(event_json) else {
            return false;
        };
        let Some(app) = self.app.as_mut() else {
            return false;
        };
        if event.widget_id().as_u64() == 0
            && let Some(root_id) = app.runtime().widget_tree().map(|t| t.root_id())
        {
            event = match event {
                NativeControlEvent::SelectionChanged {
                    value, revision, ..
                } => NativeControlEvent::SelectionChanged {
                    widget_id: root_id,
                    value,
                    revision,
                },
                other => other,
            };
        }
        let _ = app.runtime().dispatch_event(Event::NativeControl(event));
        let changed = app.flush_external_updates();
        app.request_redraw();
        changed || true
    }

    /// Syncs iOS/mobile Dynamic Type text scale factor (`0.5..=3.0`).
    pub fn set_dynamic_type_scale(&mut self, scale: f32) -> bool {
        if !scale.is_finite() {
            return false;
        }
        let clamped = scale.clamp(0.5, 3.0);
        if (self.mobile.dynamic_type_scale - clamped).abs() < 1e-3 {
            return false;
        }
        self.mobile.dynamic_type_scale = clamped;
        if let Some(app) = self.app.as_mut() {
            let mut prefs = app.runtime().accessibility_preferences();
            prefs.font_scale = clamped;
            app.runtime_mut().set_accessibility_preferences(prefs);
            ironside_widget::set_accessibility_preferences(prefs);
            app.request_redraw();
        }
        true
    }

    pub fn dynamic_type_scale(&self) -> f32 {
        if self.mobile.dynamic_type_scale <= 0.0 {
            1.0
        } else {
            self.mobile.dynamic_type_scale
        }
    }

    /// Syncs OS Reduce Motion accessibility preference.
    pub fn set_reduce_motion(&mut self, enabled: bool) -> bool {
        if self.mobile.reduce_motion == enabled {
            return false;
        }
        self.mobile.reduce_motion = enabled;
        if let Some(app) = self.app.as_mut() {
            let mut prefs = app.runtime().accessibility_preferences();
            prefs.reduced_motion = enabled;
            app.runtime_mut().set_accessibility_preferences(prefs);
            ironside_widget::set_accessibility_preferences(prefs);
            app.request_redraw();
        }
        true
    }

    pub fn reduce_motion(&self) -> bool {
        self.mobile.reduce_motion
    }

    /// Handles an OS low-memory warning (`didReceiveMemoryWarning`) by requesting cache trim
    /// and a clean next-frame rebuild.
    pub fn on_memory_warning(&mut self) -> bool {
        if let Some(app) = self.app.as_mut() {
            app.request_redraw();
            true
        } else {
            false
        }
    }

    /// Returns `true` when the active widget tree pins fixed floating chrome (such as a bottom
    /// floating TabBar using `Position::Absolute`), in which case root `viewport_offset` must
    /// stay locked to safe-area insets instead of drifting on overscroll.
    pub(super) fn has_fixed_chrome(&self) -> bool {
        let Some(app) = self.app.as_ref() else {
            return false;
        };
        let Some(tree) = app.runtime().widget_tree() else {
            return false;
        };
        let mut widgets = Vec::new();
        collect_widgets(tree, tree.root_id(), &mut widgets);
        widgets.iter().any(|w| {
            w.style().and_then(|s| s.position) == Some(ironside_core::style::Position::Absolute)
        })
    }

    /// Returns the preferred iOS status-bar foreground style (`1 = DarkContent`, `2 = LightContent`)
    /// derived from the active theme surface luminance.
    pub fn preferred_status_bar_style(&self) -> i32 {
        let tokens = ironside_widget::current_theme_tokens();
        if tokens.surface_canvas.r < 128 { 2 } else { 1 }
    }
}

fn collect_widgets<'a>(
    tree: &'a ironside_core::widget::WidgetTree,
    id: WidgetId,
    out: &mut Vec<&'a Widget>,
) {
    let Some(widget) = tree.get(id) else {
        return;
    };
    out.push(widget);
    for &child_id in widget.children() {
        collect_widgets(tree, child_id, out);
    }
}

fn ancestor_scroll_and_clip(
    runtime: &ironside_engine::runtime::Runtime,
    tree: &ironside_core::widget::WidgetTree,
    layout: &ironside_engine::layout::LayoutTree,
    node_id: WidgetId,
    vp_offset: (f32, f32),
) -> (f32, f32, bool, Option<Rect<f32>>) {
    let mut ancestors = Vec::new();
    let mut cur = tree.get(node_id).and_then(Widget::parent);
    while let Some(anc_id) = cur {
        let Some(anc) = tree.get(anc_id) else {
            break;
        };
        ancestors.push(anc);
        if matches!(anc.kind(), WidgetKind::Overlay(_)) {
            break;
        }
        cur = anc.parent();
    }
    ancestors.reverse();

    let under_overlay = ancestors
        .first()
        .is_some_and(|w| matches!(w.kind(), WidgetKind::Overlay(_)));
    let (base_x, base_y) = if under_overlay { (0.0, 0.0) } else { vp_offset };

    let mut sx = 0.0_f32;
    let mut sy = 0.0_f32;
    let mut clip: Option<Rect<f32>> = None;

    for anc in ancestors {
        if let Some(tr) = anc.style().and_then(|s| s.transform) {
            sx -= tr.e;
            sy -= tr.f;
        }
        let clips = anc.style().is_some_and(|s| {
            s.effective_overflow_x().clips_children() || s.effective_overflow_y().clips_children()
        });
        if clips && let Some(geom) = layout.geometry(anc.id()) {
            let anc_rect = Rect::new(
                geom.rect.x + base_x - sx,
                geom.rect.y + base_y - sy,
                geom.rect.width,
                geom.rect.height,
            );
            clip = Some(match clip {
                Some(prev) => rect_intersection(prev, anc_rect)
                    .unwrap_or_else(|| Rect::new(anc_rect.x, anc_rect.y, 0.0, 0.0)),
                None => anc_rect,
            });
        }
        if anc.style().is_some_and(|s| {
            s.effective_overflow_x().is_scrollable() || s.effective_overflow_y().is_scrollable()
        }) {
            let off = runtime.scroll_offset(anc.id());
            sx += off.x;
            sy += off.y;
        }
    }
    (sx, sy, under_overlay, clip)
}

fn rect_intersection(a: Rect<f32>, b: Rect<f32>) -> Option<Rect<f32>> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    if right > left && bottom > top {
        Some(Rect::new(left, top, right - left, bottom - top))
    } else {
        None
    }
}

fn rects_intersect(a: Rect<f32>, b: Rect<f32>) -> bool {
    a.width > 0.0
        && a.height > 0.0
        && b.width > 0.0
        && b.height > 0.0
        && a.x < b.x + b.width
        && a.x + a.width > b.x
        && a.y < b.y + b.height
        && a.y + a.height > b.y
}
