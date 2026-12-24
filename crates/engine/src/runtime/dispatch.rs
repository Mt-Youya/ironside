use ironside_core::component::{Event, EventPropagation, PointerEventKind};
use ironside_core::types::{Error, WidgetId};
use ironside_core::widget::{Widget, WidgetTree};

use crate::WidgetMap;
use crate::layout::LayoutTree;

use super::dirty::ActiveWidgetScope;
use super::reconcile::MountedEntry;
use super::scroll::ScrollOffset;

pub(crate) fn dispatch_event_with_handled(
    widget_tree: Option<&WidgetTree>,
    mounted: &WidgetMap<MountedEntry>,
    event: Event,
) -> Result<bool, Error> {
    dispatch_event_with_layout(widget_tree, mounted, None, None, event)
}

pub(crate) fn dispatch_event_with_layout(
    widget_tree: Option<&WidgetTree>,
    mounted: &WidgetMap<MountedEntry>,
    layout: Option<&LayoutTree>,
    scroll_offsets: Option<&WidgetMap<ScrollOffset>>,
    event: Event,
) -> Result<bool, Error> {
    let bubbles = !matches!(
        &event,
        Event::Pointer(p) if matches!(p.kind, PointerEventKind::Enter | PointerEventKind::Leave)
    );
    dispatch_event_inner(widget_tree, mounted, layout, scroll_offsets, event, bubbles)
}

pub(crate) fn dispatch_event_direct_with_layout(
    widget_tree: Option<&WidgetTree>,
    mounted: &WidgetMap<MountedEntry>,
    layout: Option<&LayoutTree>,
    scroll_offsets: Option<&WidgetMap<ScrollOffset>>,
    event: Event,
) -> Result<(), Error> {
    dispatch_event_inner(widget_tree, mounted, layout, scroll_offsets, event, false).map(|_| ())
}

fn visual_origin_for(
    tree: &WidgetTree,
    layout: &LayoutTree,
    scroll_offsets: Option<&WidgetMap<ScrollOffset>>,
    widget_id: WidgetId,
) -> Option<(f32, f32)> {
    let geom = layout.geometry(widget_id)?;
    let mut sx = 0.0_f32;
    let mut sy = 0.0_f32;
    if let Some(offsets) = scroll_offsets {
        let mut cur = Some(widget_id);
        while let Some(anc_id) = cur {
            if let Some(off) = offsets.get(&anc_id) {
                sx += off.x;
                sy += off.y;
            }
            cur = tree.get(anc_id).and_then(Widget::parent);
        }
    }
    Some((geom.rect.x - sx, geom.rect.y - sy))
}

fn localize_event_for_widget(
    tree: &WidgetTree,
    layout: Option<&LayoutTree>,
    scroll_offsets: Option<&WidgetMap<ScrollOffset>>,
    widget_id: WidgetId,
    event: &Event,
) -> Option<Event> {
    let (Event::Pointer(p), Some(layout)) = (event, layout) else {
        return None;
    };
    let (ox, oy) = visual_origin_for(tree, layout, scroll_offsets, widget_id)?;
    Some(Event::Pointer(
        p.clone()
            .with_local_position((p.position.0 - ox, p.position.1 - oy)),
    ))
}

fn dispatch_event_inner(
    widget_tree: Option<&WidgetTree>,
    mounted: &WidgetMap<MountedEntry>,
    layout: Option<&LayoutTree>,
    scroll_offsets: Option<&WidgetMap<ScrollOffset>>,
    event: Event,
    bubbles: bool,
) -> Result<bool, Error> {
    let Some(target_id) = event.target_widget_id() else {
        return Ok(false);
    };

    let Some(tree) = widget_tree.filter(|tree| tree.get(target_id).is_some()) else {
        return Err(Error::WidgetError(format!(
            "widget {:?} not found",
            target_id
        )));
    };

    let mut current = Some(target_id);
    while let Some(widget_id) = current {
        if let Some(entry) = mounted.get(&widget_id) {
            let localized =
                localize_event_for_widget(tree, layout, scroll_offsets, widget_id, &event);
            let delivered = localized.as_ref().unwrap_or(&event);
            let _widget_scope = ActiveWidgetScope::enter(widget_id);
            let mut stopped = false;
            for handler in &entry.event_handlers {
                if handler(delivered) == EventPropagation::Stop {
                    stopped = true;
                }
            }
            if stopped {
                return Ok(true);
            }
        }
        if !bubbles {
            break;
        }
        current = tree.get(widget_id).and_then(Widget::parent);
    }

    Ok(false)
}
