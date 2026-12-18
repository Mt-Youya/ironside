use std::cell::Cell;
use std::fmt;

use crate::types::WidgetId;

use super::event::{Event, EventHandler, EventPropagation};

/// Context provided by `Runtime` during `Component::build`.
pub struct BuildContext {
    widget_id: WidgetId,
    event_handlers: Vec<EventHandler>,
    focusable: bool,
    focused: bool,
    caret_visible: bool,
    caret_requested: Cell<bool>,
}

impl BuildContext {
    pub fn new(widget_id: WidgetId) -> Self {
        Self {
            widget_id,
            event_handlers: Vec::new(),
            focusable: false,
            focused: false,
            caret_visible: true,
            caret_requested: Cell::new(false),
        }
    }

    /// Marks whether the runtime currently focuses this widget (set by the reconciler).
    pub fn with_focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Sets the runtime's current caret blink phase (set by the reconciler).
    pub fn with_caret_visible(mut self, visible: bool) -> Self {
        self.caret_visible = visible;
        self
    }

    /// Whether a text caret should be painted in this frame (CSS UI 4 `caret-animation: auto`).
    ///
    /// Calling this tells the runtime that this widget draws a caret: while it holds focus the
    /// runtime blinks the caret and rebuilds the widget at each phase change, and it restarts the
    /// blink (caret shown) whenever focus arrives or the widget receives keyboard or IME input.
    pub fn caret_visible(&self) -> bool {
        self.caret_requested.set(true);
        self.caret_visible
    }

    /// Returns `true` when the build called [`BuildContext::caret_visible`].
    pub fn caret_requested(&self) -> bool {
        self.caret_requested.get()
    }

    /// Returns `true` when the runtime currently focuses this widget.
    ///
    /// Unlike state a component tracks itself from `Event::Focus`, this survives the component
    /// being rebuilt by an ancestor, because the runtime owns focus by widget id.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn widget_id(&self) -> WidgetId {
        self.widget_id
    }

    pub fn on_event(&mut self, handler: impl Fn(&Event) -> EventPropagation + 'static) {
        self.event_handlers.push(Box::new(handler));
    }

    pub fn set_focusable(&mut self, focusable: bool) {
        self.focusable = focusable;
    }

    pub fn is_focusable(&self) -> bool {
        self.focusable
    }

    pub fn into_event_handlers(self) -> Vec<EventHandler> {
        self.event_handlers
    }

    /// Consumes the context and returns `(event_handlers, focusable)`.
    pub fn into_parts(self) -> (Vec<EventHandler>, bool) {
        (self.event_handlers, self.focusable)
    }
}

impl fmt::Debug for BuildContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BuildContext")
            .field("widget_id", &self.widget_id)
            .field("event_handler_count", &self.event_handlers.len())
            .field("focusable", &self.focusable)
            .finish()
    }
}
