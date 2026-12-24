use std::borrow::Cow;

use ironside_core::geometry::{Point, Rect};
use ironside_core::types::WidgetId;
use ironside_core::widget::{WidgetKind, WidgetTree};

use super::tree::LayoutTree;

/// Resolves a child's effective `z_index` (default `0`), unwrapping transparent `Component` nodes.
pub(crate) fn widget_z_index(tree: &WidgetTree, id: WidgetId) -> i32 {
    let mut current = id;
    let max_steps = tree.len();
    for _ in 0..=max_steps {
        let Some(widget) = tree.get(current) else {
            return 0;
        };
        if let Some(z) = widget.style().and_then(|s| s.z_index) {
            return z;
        }
        match widget.kind() {
            WidgetKind::Component => {
                let Some(&next) = widget.children().first() else {
                    return 0;
                };
                current = next;
            }
            _ => return 0,
        }
    }
    0
}

/// Returns `children` stably sorted by ascending `z_index` (paint order: lowest first, highest
/// last, ties preserve declaration order). Borrows without allocation when all `z_index` are `0`.
pub(crate) fn children_ordered_by_z<'a>(
    tree: &WidgetTree,
    children: &'a [WidgetId],
) -> Cow<'a, [WidgetId]> {
    if children.len() <= 1 || children.iter().all(|&cid| widget_z_index(tree, cid) == 0) {
        return Cow::Borrowed(children);
    }
    let mut ordered = children.to_vec();
    ordered.sort_by_key(|&cid| widget_z_index(tree, cid));
    Cow::Owned(ordered)
}

impl LayoutTree {
    /// Returns the topmost concrete `WidgetId` hit by a point in global logical coordinates.
    pub fn hit_test(&self, tree: &WidgetTree, point: Point<f32>) -> Option<WidgetId> {
        self.hit_test_with_scroll(tree, point, |_| (0.0, 0.0))
    }

    /// Scroll-aware hit test translating coordinates across `Overflow::Scroll`/`Auto` containers.
    pub fn hit_test_with_scroll(
        &self,
        tree: &WidgetTree,
        point: Point<f32>,
        scroll_for: impl Fn(WidgetId) -> (f32, f32),
    ) -> Option<WidgetId> {
        let hit = self.hit_test_node(tree, tree.root_id(), point, None, &scroll_for, tree.len());
        #[cfg(feature = "debug")]
        ironside_debug::debug_event!(
            ironside_debug::DebugLayer::Layout,
            ironside_debug::DebugEventKind::HitTest,
            "ui.layout.hit_test",
            match hit {
                Some(id) => format!("({:.1},{:.1}) -> widget:{}", point.x, point.y, id.as_u64()),
                None => format!("({:.1},{:.1}) -> none", point.x, point.y),
            };
            "pointer.x" => point.x,
            "pointer.y" => point.y,
            "hit.widget_id" => hit.map_or(-1i64, |id| i64::try_from(id.as_u64()).unwrap_or(i64::MAX)),
        );
        hit
    }

    /// Hit-tests a specific overlay subtree rooted at `overlay_id` (skipping nested overlays).
    pub fn hit_test_subtree(
        &self,
        tree: &WidgetTree,
        overlay_id: WidgetId,
        point: Point<f32>,
        scroll_for: impl Fn(WidgetId) -> (f32, f32),
    ) -> Option<WidgetId> {
        let widget = tree.get(overlay_id)?;
        for &child_id in children_ordered_by_z(tree, widget.children()).iter().rev() {
            if let Some(hit) =
                self.hit_test_node(tree, child_id, point, None, &scroll_for, tree.len())
            {
                return Some(hit);
            }
        }
        let geom = self.computed_entry(overlay_id)?.geometry;
        rect_contains_half_open(geom.rect, point).then_some(overlay_id)
    }

    fn hit_test_node<F: Fn(WidgetId) -> (f32, f32)>(
        &self,
        tree: &WidgetTree,
        id: WidgetId,
        point: Point<f32>,
        clip: Option<Rect<f32>>,
        scroll_for: &F,
        remaining_steps: usize,
    ) -> Option<WidgetId> {
        if remaining_steps == 0 {
            return None;
        }
        let widget = tree.get(id)?;

        match widget.kind() {
            WidgetKind::Empty | WidgetKind::Overlay(_) => None,
            WidgetKind::Component => {
                let &child_id = widget.children().first()?;
                self.hit_test_node(tree, child_id, point, clip, scroll_for, remaining_steps - 1)
            }
            WidgetKind::Container
            | WidgetKind::Text(_)
            | WidgetKind::RichText(_)
            | WidgetKind::Placeholder { .. }
            | WidgetKind::Image { .. }
            | WidgetKind::VectorGraphic(_) => {
                let entry = self.computed_entry(id)?;
                let geom = entry.geometry;

                let overflow = widget.style().and_then(|s| s.overflow).unwrap_or_default();
                let is_scroll = overflow.is_scrollable();

                // When not inside a scrolled coordinate space, fast-prune via subtree_bounds.
                if !is_scroll
                    && let Some(bounds) = entry.subtree_bounds
                    && !bounds.contains_half_open(point.x, point.y)
                {
                    return None;
                }

                let (child_clip, child_point) = if overflow.clips_children() {
                    let effective_clip = match clip {
                        Some(parent_clip) => intersect_rects(parent_clip, geom.rect)?,
                        None => geom.rect,
                    };
                    if !rect_contains_half_open(effective_clip, point) {
                        return None;
                    }
                    if is_scroll {
                        let (sx, sy) = scroll_for(id);
                        let shifted_clip = Rect::new(
                            effective_clip.x + sx,
                            effective_clip.y + sy,
                            effective_clip.width,
                            effective_clip.height,
                        );
                        (Some(shifted_clip), Point::new(point.x + sx, point.y + sy))
                    } else {
                        (Some(effective_clip), point)
                    }
                } else {
                    (clip, point)
                };

                for &child_id in children_ordered_by_z(tree, widget.children()).iter().rev() {
                    if let Some(hit) = self.hit_test_node(
                        tree,
                        child_id,
                        child_point,
                        child_clip,
                        scroll_for,
                        remaining_steps - 1,
                    ) {
                        return Some(hit);
                    }
                }

                let in_self = rect_contains_half_open(geom.rect, point);
                let in_clip = clip.is_none_or(|c| rect_contains_half_open(c, point));
                if in_self && in_clip { Some(id) } else { None }
            }
        }
    }
}

fn rect_contains_half_open(rect: Rect<f32>, point: Point<f32>) -> bool {
    rect.width > 0.0
        && rect.height > 0.0
        && point.x >= rect.x
        && point.x < rect.x + rect.width
        && point.y >= rect.y
        && point.y < rect.y + rect.height
}

fn intersect_rects(a: Rect<f32>, b: Rect<f32>) -> Option<Rect<f32>> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    let width = right - left;
    let height = bottom - top;
    if width > 0.0 && height > 0.0 {
        Some(Rect::new(left, top, width, height))
    } else {
        None
    }
}
