//! Runs one `Component::build`, passing runtime focus and caret state through `BuildContext`.

use ironside_core::component::{BuildContext, Component, EventHandler, WidgetNode};
use ironside_core::types::WidgetId;

use super::Reconciler;
use crate::runtime::adapter::TrackedDependencies;

impl Reconciler<'_> {
    pub(super) fn run_build(
        &self,
        id: WidgetId,
        component: &dyn Component,
    ) -> (WidgetNode, TrackedDependencies, Vec<EventHandler>, bool) {
        let focused = self.focused == Some(id);
        let mut ctx = BuildContext::new(id)
            .with_focused(focused)
            .with_caret_visible(self.caret.tracked_visible());
        // Reading the phase inside the tracked build subscribes a caret-drawing widget to blinks.
        let (node, deps) = self.adapter.track_build(id, || {
            let node = component.build(&mut ctx);
            if focused && ctx.caret_requested() {
                let _ = self.caret.tracked_visible();
            }
            node
        });
        if focused && ctx.caret_requested() {
            self.caret.mark_active();
        }
        let (event_handlers, focusable) = ctx.into_parts();
        (node, deps, event_handlers, focusable)
    }
}
