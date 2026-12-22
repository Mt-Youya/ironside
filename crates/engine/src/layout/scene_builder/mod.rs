mod helpers;

use std::borrow::Cow;
use std::sync::Arc;

use ironside_core::geometry::{Point, Rect};
use ironside_core::scene::{Clip, DrawCall, RenderScene};
use ironside_core::style::{Color, Overflow, Style, TextOverflow, WidgetInteractionState};
use ironside_core::types::WidgetId;
use ironside_core::widget::{Widget, WidgetKind, WidgetTree};

use crate::runtime::{OverlayEntry, Runtime};

use super::text::{MonospaceTextMeasurer, TextMeasurer, truncate_with_ellipsis};
use super::tree::LayoutTree;
use helpers::{
    emit_rect_if_visible, record_caret_if_present, resolve_text_modifiers, sanitize_corner_radius,
    sanitize_font_size,
};

/// Translates a `WidgetTree` and computed `LayoutTree` into a backend-agnostic `RenderScene`.
pub struct SceneBuilder;

impl SceneBuilder {
    pub fn build(tree: &WidgetTree, layout: &LayoutTree) -> RenderScene {
        Self::build_with_state(tree, layout, |_| WidgetInteractionState::default())
    }

    /// Builds a `RenderScene` using `measurer` for inline text span advances, ellipsis truncation,
    /// and coordinate-aware scrollbars (cell grid vs. logical pixels).
    pub fn build_with_measurer(
        tree: &WidgetTree,
        layout: &LayoutTree,
        measurer: &dyn TextMeasurer,
    ) -> RenderScene {
        let overlay_ids: Vec<WidgetId> = layout.overlay_roots.iter().map(|o| o.widget_id).collect();
        Self::build_with_state_scroll_overlays_and_measurer(
            tree,
            layout,
            |_| WidgetInteractionState::default(),
            |_| (0.0, 0.0),
            &overlay_ids,
            measurer,
        )
    }

    /// Builds a `RenderScene` resolving each widget's `StateStyle` against `state_for(widget_id)`.
    pub fn build_with_state(
        tree: &WidgetTree,
        layout: &LayoutTree,
        state_for: impl Fn(WidgetId) -> WidgetInteractionState,
    ) -> RenderScene {
        Self::build_with_state_and_scroll(tree, layout, state_for, |_| (0.0, 0.0))
    }

    /// Builds a `RenderScene` resolving both `StateStyle` and scroll container offsets, plus any
    /// overlays discovered in `layout`.
    pub fn build_with_state_and_scroll(
        tree: &WidgetTree,
        layout: &LayoutTree,
        state_for: impl Fn(WidgetId) -> WidgetInteractionState,
        scroll_for: impl Fn(WidgetId) -> (f32, f32),
    ) -> RenderScene {
        let overlay_ids: Vec<WidgetId> = layout.overlay_roots.iter().map(|o| o.widget_id).collect();
        let measurer = MonospaceTextMeasurer::default();
        Self::build_with_state_scroll_overlays_and_measurer(
            tree,
            layout,
            state_for,
            scroll_for,
            &overlay_ids,
            &measurer,
        )
    }

    /// Builds a `RenderScene` outputting the main tree followed by overlays in stack order.
    pub fn build_with_state_scroll_and_overlays(
        tree: &WidgetTree,
        layout: &LayoutTree,
        state_for: impl Fn(WidgetId) -> WidgetInteractionState,
        scroll_for: impl Fn(WidgetId) -> (f32, f32),
        overlays: &[OverlayEntry],
    ) -> RenderScene {
        let overlay_ids: Vec<WidgetId> = overlays.iter().map(|o| o.widget_id).collect();
        let measurer = MonospaceTextMeasurer::default();
        Self::build_with_state_scroll_overlays_and_measurer(
            tree,
            layout,
            state_for,
            scroll_for,
            &overlay_ids,
            &measurer,
        )
    }

    fn build_with_state_scroll_overlays_and_measurer(
        tree: &WidgetTree,
        layout: &LayoutTree,
        state_for: impl Fn(WidgetId) -> WidgetInteractionState,
        scroll_for: impl Fn(WidgetId) -> (f32, f32),
        overlay_ids: &[WidgetId],
        measurer: &dyn TextMeasurer,
    ) -> RenderScene {
        let cell_width = measurer.measure("M", None, None).width;
        let is_cell_grid = cell_width > 0.0 && cell_width <= 1.5;

        let mut scene = RenderScene::new();
        let mut ctx = BuildCtx {
            tree,
            layout,
            state_for: &state_for,
            scroll_for: &scroll_for,
            measurer,
            is_cell_grid,
            scroll_offset: (0.0, 0.0),
            clip_stack: Vec::new(),
            scene: &mut scene,
        };
        ctx.visit(tree.root());

        let viewport_rect = layout
            .geometry(tree.root_id())
            .map(|g| g.rect)
            .unwrap_or_else(|| Rect::new(0.0, 0.0, 0.0, 0.0));
        for &overlay_id in overlay_ids {
            if let Some(overlay_widget) = tree.get(overlay_id) {
                ctx.visit_overlay_root(overlay_widget, viewport_rect);
            }
        }
        scene
    }

    /// Convenience helper building a `RenderScene` with interaction flags, scroll offsets, and
    /// overlay stack order from `runtime`.
    pub fn build_for_runtime(runtime: &Runtime, layout: &LayoutTree) -> Option<RenderScene> {
        let measurer = MonospaceTextMeasurer::default();
        Self::build_for_runtime_with_measurer(runtime, layout, &measurer)
    }

    /// Builds a runtime `RenderScene` using `measurer` for text span layout, ellipsis truncation,
    /// and coordinate-aware scrollbar metrics.
    pub fn build_for_runtime_with_measurer(
        runtime: &Runtime,
        layout: &LayoutTree,
        measurer: &dyn TextMeasurer,
    ) -> Option<RenderScene> {
        let tree = runtime.widget_tree()?;
        let overlay_ids: Vec<WidgetId> = runtime
            .overlay_stack()
            .iter()
            .map(|o| o.widget_id)
            .collect();
        Some(Self::build_with_state_scroll_overlays_and_measurer(
            tree,
            layout,
            |id| runtime.widget_state(id),
            |id| {
                let off = runtime.scroll_offset(id);
                (off.x, off.y)
            },
            &overlay_ids,
            measurer,
        ))
    }
}

struct BuildCtx<'a, F: Fn(WidgetId) -> WidgetInteractionState, S: Fn(WidgetId) -> (f32, f32)> {
    tree: &'a WidgetTree,
    layout: &'a LayoutTree,
    state_for: &'a F,
    scroll_for: &'a S,
    measurer: &'a dyn TextMeasurer,
    is_cell_grid: bool,
    scroll_offset: (f32, f32),
    clip_stack: Vec<Rect<f32>>,
    scene: &'a mut RenderScene,
}

impl<F: Fn(WidgetId) -> WidgetInteractionState, S: Fn(WidgetId) -> (f32, f32)> BuildCtx<'_, F, S> {
    fn shifted_rect(&self, rect: Rect<f32>) -> Rect<f32> {
        Rect::new(
            rect.x - self.scroll_offset.0,
            rect.y - self.scroll_offset.1,
            rect.width,
            rect.height,
        )
    }

    fn effective_style<'w>(&self, widget: &'w Widget) -> Option<Cow<'w, Style>> {
        let style = widget.style()?;
        if style.states.is_some() {
            Some(Cow::Owned(
                style.resolve_for_state((self.state_for)(widget.id())),
            ))
        } else {
            Some(Cow::Borrowed(style))
        }
    }

    fn visit_overlay_root(&mut self, widget: &Widget, viewport_rect: Rect<f32>) {
        let WidgetKind::Overlay(spec) = widget.kind() else {
            return;
        };
        if let Some(backdrop) = spec.backdrop
            && backdrop.a > 0
            && viewport_rect.width > 0.0
            && viewport_rect.height > 0.0
        {
            self.scene.add_draw_call(DrawCall::Rectangle {
                rect: viewport_rect,
                color: backdrop,
                corner_radius: 0.0,
                border: None,
            });
        }
        let prev_offset = self.scroll_offset;
        self.scroll_offset = (0.0, 0.0);
        if let Some(geom) = self.layout.geometry(widget.id()) {
            let resolved = self.effective_style(widget);
            emit_rect_if_visible(self.scene, geom.rect, resolved.as_deref());
            record_caret_if_present(self.scene, geom.rect, resolved.as_deref(), &self.clip_stack);
        }
        self.visit_children(widget);
        self.scroll_offset = prev_offset;
    }

    fn visit(&mut self, widget: &Widget) {
        match widget.kind() {
            WidgetKind::Empty | WidgetKind::Overlay(_) => {}
            WidgetKind::Component => {
                self.visit_children(widget);
            }
            WidgetKind::Container => {
                let Some(geom) = self.layout.geometry(widget.id()) else {
                    return;
                };
                let rect = self.shifted_rect(geom.rect);
                let resolved = self.effective_style(widget);
                let style = resolved.as_deref();
                emit_rect_if_visible(self.scene, rect, style);
                record_caret_if_present(self.scene, rect, style, &self.clip_stack);

                let overflow = style.and_then(|s| s.overflow).unwrap_or_default();
                if overflow.clips_children() {
                    let len_before = self.scene.draw_calls.len();
                    self.scene.add_draw_call(DrawCall::PushClip(Clip {
                        rect,
                        corner_radius: sanitize_corner_radius(style),
                    }));
                    self.clip_stack.push(rect);
                    let prev_offset = self.scroll_offset;
                    if overflow.is_scrollable() {
                        let (sx, sy) = (self.scroll_for)(widget.id());
                        self.scroll_offset = (prev_offset.0 + sx, prev_offset.1 + sy);
                    }
                    self.visit_children(widget);
                    self.scroll_offset = prev_offset;
                    self.clip_stack.pop();
                    if self.scene.draw_calls.len() == len_before + 1 {
                        self.scene.draw_calls.pop();
                    } else {
                        self.scene.add_draw_call(DrawCall::PopClip);
                    }
                    if overflow.is_scrollable() {
                        self.emit_scrollbar_if_needed(widget.id(), rect, overflow);
                    }
                } else {
                    self.visit_children(widget);
                }
            }
            WidgetKind::RichText(spans) => {
                let Some(geom) = self.layout.geometry(widget.id()) else {
                    return;
                };
                let rect = self.shifted_rect(geom.rect);
                let resolved = self.effective_style(widget);
                let style = resolved.as_deref();
                emit_rect_if_visible(self.scene, rect, style);
                record_caret_if_present(self.scene, rect, style, &self.clip_stack);

                let base_color = style.and_then(|s| s.color).unwrap_or(Color::black());
                let base_font_size = sanitize_font_size(style);
                let base_modifiers = resolve_text_modifiers(style);
                let padding = style.and_then(|s| s.padding);
                let mut cursor_x = rect.x + padding.map_or(0.0, |p| p.left);
                let text_y = rect.y + padding.map_or(0.0, |p| p.top);

                for span in spans {
                    if span.text.is_empty() {
                        continue;
                    }
                    let font_size = span
                        .style
                        .font_size
                        .filter(|s| s.is_finite() && *s > 0.0)
                        .unwrap_or(base_font_size);
                    let color = span.style.color.unwrap_or(base_color);
                    let mut span_style = Style {
                        font_size: Some(font_size),
                        ..Style::default()
                    };
                    if span.style.monospace {
                        span_style.font_family = Some("monospace".to_string());
                    }
                    let span_size = self.measurer.measure(&span.text, Some(&span_style), None);
                    let bold_factor = if !self.is_cell_grid && span.style.bold {
                        1.05
                    } else {
                        1.0
                    };
                    let advance = span_size.width * bold_factor;

                    if let Some(bg) = span.style.background_color
                        && bg.a > 0
                    {
                        self.scene.add_draw_call(DrawCall::Rectangle {
                            rect: Rect::new(cursor_x, text_y, advance, span_size.height),
                            color: bg,
                            corner_radius: if self.is_cell_grid { 0.0 } else { 2.0 },
                            border: None,
                        });
                    }
                    let modifiers = base_modifiers.union(span.style.modifiers());
                    self.scene.add_styled_text(
                        Point::new(cursor_x, text_y),
                        span.text.clone(),
                        color,
                        font_size,
                        modifiers,
                    );
                    cursor_x += advance;
                }
            }
            WidgetKind::Text(text) => {
                let Some(geom) = self.layout.geometry(widget.id()) else {
                    return;
                };
                let rect = self.shifted_rect(geom.rect);
                let resolved = self.effective_style(widget);
                let style = resolved.as_deref();
                emit_rect_if_visible(self.scene, rect, style);
                record_caret_if_present(self.scene, rect, style, &self.clip_stack);
                if !text.is_empty() {
                    let color = style.and_then(|s| s.color).unwrap_or(Color::black());
                    let font_size = sanitize_font_size(style);
                    let modifiers = resolve_text_modifiers(style);
                    let padding = style.and_then(|s| s.padding);
                    let inner_w = (rect.width - padding.map_or(0.0, |p| p.left + p.right)).max(0.0);
                    let rendered_text =
                        if style.and_then(|s| s.text_overflow) == Some(TextOverflow::Ellipsis) {
                            let spacing = style.and_then(|s| s.letter_spacing).unwrap_or(0.0);
                            truncate_with_ellipsis(text, inner_w, font_size, spacing, self.measurer)
                        } else {
                            text.clone()
                        };
                    let position = Point::new(
                        rect.x + padding.map_or(0.0, |p| p.left),
                        rect.y + padding.map_or(0.0, |p| p.top),
                    );
                    self.scene.add_styled_text(
                        position,
                        rendered_text,
                        color,
                        font_size,
                        modifiers,
                    );
                }
            }
            WidgetKind::Placeholder { .. } => {
                let Some(geom) = self.layout.geometry(widget.id()) else {
                    return;
                };
                let rect = self.shifted_rect(geom.rect);
                let resolved = self.effective_style(widget);
                emit_rect_if_visible(self.scene, rect, resolved.as_deref());
                record_caret_if_present(self.scene, rect, resolved.as_deref(), &self.clip_stack);
            }
            WidgetKind::Image { image_id, alt_text } => {
                let Some(geom) = self.layout.geometry(widget.id()) else {
                    return;
                };
                let rect = self.shifted_rect(geom.rect);
                let resolved = self.effective_style(widget);
                emit_rect_if_visible(self.scene, rect, resolved.as_deref());
                self.scene.add_draw_call(DrawCall::Image {
                    rect,
                    image_id: *image_id,
                    alt_text: alt_text.clone(),
                });
            }
            WidgetKind::VectorGraphic(data) => {
                let Some(geom) = self.layout.geometry(widget.id()) else {
                    return;
                };
                let rect = self.shifted_rect(geom.rect);
                let resolved = self.effective_style(widget);
                let style = resolved.as_deref();
                emit_rect_if_visible(self.scene, rect, style);
                self.scene.add_draw_call(DrawCall::VectorGraphic {
                    rect,
                    data: Arc::clone(data),
                    current_color: style.and_then(|s| s.color).unwrap_or(Color::black()),
                });
            }
        }
    }

    fn emit_scrollbar_if_needed(&mut self, id: WidgetId, rect: Rect<f32>, overflow: Overflow) {
        let Some((_, content_h)) =
            crate::runtime::scroll::content_extent(self.tree, self.layout, id)
        else {
            return;
        };
        let min_width = if self.is_cell_grid { 3.0 } else { 6.0 };
        if rect.height <= 0.0 || rect.width < min_width {
            return;
        }
        let overflows = content_h > rect.height + 0.5;
        if !overflows && overflow != Overflow::Scroll {
            return;
        }
        let bar_w = if self.is_cell_grid {
            1.0
        } else {
            6.0_f32.min(rect.width * 0.25)
        };
        let radius = if self.is_cell_grid { 0.0 } else { bar_w * 0.5 };
        let track_x = rect.x + rect.width - bar_w;
        self.scene.add_draw_call(DrawCall::Rectangle {
            rect: Rect::new(track_x, rect.y, bar_w, rect.height),
            color: Color::rgba(120, 130, 145, 50),
            corner_radius: radius,
            border: None,
        });
        if overflows {
            let ratio = (rect.height / content_h).clamp(0.1, 1.0);
            let min_thumb = if self.is_cell_grid { 1.0 } else { 12.0 };
            let thumb_h = (rect.height * ratio).max(min_thumb).min(rect.height);
            let max_scroll = (content_h - rect.height).max(1.0);
            let (_, sy) = (self.scroll_for)(id);
            let thumb_y = rect.y + (sy / max_scroll).clamp(0.0, 1.0) * (rect.height - thumb_h);
            self.scene.add_draw_call(DrawCall::Rectangle {
                rect: Rect::new(track_x, thumb_y, bar_w, thumb_h),
                color: Color::rgba(160, 170, 185, 160),
                corner_radius: radius,
                border: None,
            });
        }
    }

    fn visit_children(&mut self, widget: &Widget) {
        for &child_id in widget.children() {
            if let Some(child) = self.tree.get(child_id) {
                self.visit(child);
            }
        }
    }
}
