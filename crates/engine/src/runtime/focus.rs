//! Focus changes and the caret-blink restarts they drive.

use ironside_core::component::{Event, FocusEvent};
use ironside_core::types::{Error, WidgetId};

impl super::Runtime {
    /// Moves focus to `target`, dispatching a blur `FocusEvent` to the previous target and a focus event to the new one.
    pub fn set_focus(&mut self, target: Option<WidgetId>) -> Result<(), Error> {
        if let Some(id) = target {
            if self.get_widget(id).is_none() {
                return Err(Error::WidgetError(format!("widget {:?} not found", id)));
            }
        }

        if target == self.focused_widget {
            return Ok(());
        }

        let prev = self.focused_widget;
        self.focused_widget = target;
        self.clock.caret.restart(false);

        if let Some(old_id) = prev {
            if self.get_widget(old_id).is_some() {
                self.dispatch_event(Event::Focus(FocusEvent {
                    widget_id: old_id,
                    focused: false,
                }))?;
            }
        }
        if let Some(new_id) = target {
            self.dispatch_event(Event::Focus(FocusEvent {
                widget_id: new_id,
                focused: true,
            }))?;
        }
        Ok(())
    }

    /// Typing into or composing in the focused widget shows the caret again and restarts its
    /// blink, as browsers do.
    pub(super) fn restart_caret_on_input(&self, event: &Event) {
        let target = match event {
            Event::Keyboard(kb) => kb.widget_id,
            Event::Ime(ime) => ime.widget_id,
            _ => return,
        };
        if self.focused_widget == Some(target) {
            self.clock.caret.restart(true);
        }
    }
}
