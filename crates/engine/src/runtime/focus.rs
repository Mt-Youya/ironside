//! Focus changes and the caret-blink restarts they drive.

use ironside_core::component::{Event, FocusEvent, Key, KeyboardEvent, Modifiers};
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

    /// Routes untargeted keyboard input: `Escape` dismisses the topmost overlay when allowed,
    /// `Tab`/`Shift+Tab` cycle focus (trapped inside any active modal overlay), and other keys
    /// dispatch to the focused widget (returning `Ok(false)` if none).
    pub fn dispatch_keyboard(&mut self, key: Key, modifiers: Modifiers) -> Result<bool, Error> {
        if matches!(key, Key::Escape) && self.try_dismiss_on_escape()? {
            return Ok(true);
        }
        if matches!(key, Key::Tab) {
            self.cycle_focus(!modifiers.shift);
            return Ok(true);
        }

        if let Some(widget_id) = self.focused_widget {
            self.dispatch_event(Event::Keyboard(KeyboardEvent {
                widget_id,
                key,
                modifiers,
            }))?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Routes untargeted keyboard input like [`Self::dispatch_keyboard`], returning `Ok(true)`
    /// only when an overlay dismissed, focus cycled, or a widget handler explicitly stopped
    /// propagation (`EventPropagation::Stop`).
    pub fn dispatch_keyboard_handled(
        &mut self,
        key: Key,
        modifiers: Modifiers,
    ) -> Result<bool, Error> {
        if matches!(key, Key::Escape) && self.try_dismiss_on_escape()? {
            return Ok(true);
        }
        if matches!(key, Key::Tab) {
            self.cycle_focus(!modifiers.shift);
            return Ok(true);
        }

        if let Some(widget_id) = self.focused_widget {
            self.dispatch_event_with_handled(Event::Keyboard(KeyboardEvent {
                widget_id,
                key,
                modifiers,
            }))
        } else {
            Ok(false)
        }
    }
}
