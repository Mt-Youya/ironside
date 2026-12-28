//! Nested scrollable container chain collection, GestureArena participant registration, and
//! [`resolve_nested_scroll_delta`] application for mobile touch input (ADR-0032).

use ironside_core::types::WidgetId;
use ironside_core::widget::{Widget, WidgetTree};
use ironside_engine::layout::LayoutTree;
use ironside_engine::runtime::{
    ArenaParticipant, ArenaRecognizerKind, NestedScrollContainer, NestedScrollResult,
    ScrollAxisLock, ScrollOffset, resolve_nested_scroll_delta,
};

use crate::desktop_host::DesktopApp;

const EDGE_BACK_SWIPE_PARTICIPANT_ID: u64 = u64::MAX - 1;
const LONG_PRESS_PARTICIPANT_OFFSET: u64 = 1 << 48;
const HORIZ_DRAG_PARTICIPANT_OFFSET: u64 = 1 << 49;

/// Collects all scrollable ancestors from `target_id` up to root (innermost to outermost).
pub(super) fn collect_nested_scroll_chain(
    app: &DesktopApp,
    target_id: WidgetId,
) -> Vec<NestedScrollContainer> {
    let runtime = app.runtime();
    let Some(tree) = runtime.widget_tree() else {
        return Vec::new();
    };
    let layout = app.layout();
    let mut chain = Vec::new();
    let mut cur = Some(target_id);
    while let Some(id) = cur {
        let Some(widget) = tree.get(id) else {
            break;
        };
        let axis_lock = scrollable_axis_lock(widget);
        if axis_lock != ScrollAxisLock::None
            && let Some(max_offset) = max_scroll_bounds(tree, layout, id)
        {
            let off = runtime.scroll_offset(id);
            chain.push(NestedScrollContainer {
                id,
                axis_lock,
                offset: (off.x, off.y),
                max_offset,
            });
        }
        cur = widget.parent();
    }
    chain
}

/// Builds competing [`ArenaParticipant`] entries for a touch-down round along `target_id`'s chain.
pub(super) fn build_arena_participants(
    app: &DesktopApp,
    target_id: Option<WidgetId>,
) -> Vec<ArenaParticipant> {
    let mut participants = Vec::new();
    participants.push(ArenaParticipant {
        id: EDGE_BACK_SWIPE_PARTICIPANT_ID,
        kind: ArenaRecognizerKind::EdgeBackSwipe,
        axis_lock: ScrollAxisLock::Horizontal,
    });

    if let Some(tid) = target_id {
        let chain = collect_nested_scroll_chain(app, tid);
        for container in &chain {
            if container.axis_lock.allows_y() {
                participants.push(ArenaParticipant {
                    id: container.id.as_u64(),
                    kind: ArenaRecognizerKind::VerticalDrag,
                    axis_lock: ScrollAxisLock::Vertical,
                });
            }
            if container.axis_lock.allows_x() {
                participants.push(ArenaParticipant {
                    id: container.id.as_u64() | HORIZ_DRAG_PARTICIPANT_OFFSET,
                    kind: ArenaRecognizerKind::HorizontalDrag,
                    axis_lock: ScrollAxisLock::Horizontal,
                });
            }
        }
        participants.push(ArenaParticipant {
            id: tid.as_u64(),
            kind: ArenaRecognizerKind::Tap,
            axis_lock: ScrollAxisLock::None,
        });
        participants.push(ArenaParticipant {
            id: tid.as_u64() | LONG_PRESS_PARTICIPANT_OFFSET,
            kind: ArenaRecognizerKind::LongPress,
            axis_lock: ScrollAxisLock::None,
        });
    }
    participants
}

/// Distributes `scroll_delta` along `target_id`'s nested scrollable ancestor chain via
/// [`resolve_nested_scroll_delta`] and applies each container's consumed offset delta to `Runtime`.
pub(super) fn apply_nested_scroll_delta(
    app: &mut DesktopApp,
    target_id: WidgetId,
    scroll_delta: (f32, f32),
) -> NestedScrollResult {
    let chain = collect_nested_scroll_chain(app, target_id);
    let result = resolve_nested_scroll_delta(&chain, scroll_delta);
    if !result.consumed.is_empty() {
        for &(widget_id, (used_x, used_y)) in &result.consumed {
            let prev = app.runtime().scroll_offset(widget_id);
            app.runtime_mut().set_scroll_offset(
                widget_id,
                ScrollOffset {
                    x: prev.x + used_x,
                    y: prev.y + used_y,
                },
            );
        }
        let _ = app.flush_external_updates();
    }
    result
}

fn scrollable_axis_lock(widget: &Widget) -> ScrollAxisLock {
    let Some(style) = widget.style() else {
        return ScrollAxisLock::None;
    };
    let can_x = style.effective_overflow_x().is_scrollable();
    let can_y = style.effective_overflow_y().is_scrollable();
    match (can_x, can_y) {
        (true, true) => ScrollAxisLock::Both,
        (true, false) => ScrollAxisLock::Horizontal,
        (false, true) => ScrollAxisLock::Vertical,
        (false, false) => ScrollAxisLock::None,
    }
}

fn max_scroll_bounds(
    tree: &WidgetTree,
    layout: &LayoutTree,
    container_id: WidgetId,
) -> Option<(f32, f32)> {
    let vp = layout.geometry(container_id)?.rect;
    let widget = tree.get(container_id)?;
    let mut max_right = vp.x + vp.width;
    let mut max_bottom = vp.y + vp.height;
    collect_descendant_extents(tree, layout, widget, &mut max_right, &mut max_bottom);
    let content_w = (max_right - vp.x).max(0.0);
    let content_h = (max_bottom - vp.y).max(0.0);
    Some((
        (content_w - vp.width).max(0.0),
        (content_h - vp.height).max(0.0),
    ))
}

fn collect_descendant_extents(
    tree: &WidgetTree,
    layout: &LayoutTree,
    widget: &Widget,
    max_right: &mut f32,
    max_bottom: &mut f32,
) {
    for &child_id in widget.children() {
        let Some(child) = tree.get(child_id) else {
            continue;
        };
        if let Some(geom) = layout.geometry(child_id) {
            *max_right = max_right.max(geom.rect.x + geom.rect.width);
            *max_bottom = max_bottom.max(geom.rect.y + geom.rect.height);
        }
        collect_descendant_extents(tree, layout, child, max_right, max_bottom);
    }
}
