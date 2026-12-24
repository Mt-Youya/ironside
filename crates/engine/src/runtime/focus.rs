//! Focus changes and the caret-blink restarts they drive.

use ironside_core::component::{Event, FocusEvent, Key, KeyboardEvent, Modifiers};
use ironside_core::types::{Error, WidgetId};
use ironside_core::widget::WidgetTree;

impl super::Runtime {
    pub fn focused_widget(&self) -> Option<WidgetId> {
        self.focused_widget
    }

    pub fn is_focusable(&self, id: WidgetId) -> bool {
        self.mounted.get(&id).is_some_and(|entry| entry.focusable)
    }

    /// Walks upward from `id` (inclusive) to the root and returns the nearest focusable `WidgetId`.
    pub fn nearest_focusable(&self, id: WidgetId) -> Option<WidgetId> {
        let tree = self.widget_tree()?;
        let mut current = Some(id);
        while let Some(cur) = current {
            let widget = tree.get(cur)?;
            if self.is_focusable(cur) {
                return Some(cur);
            }
            current = widget.parent();
        }
        None
    }

    /// Advances focus to the next focusable widget in pre-order traversal, wrapping from last to first.
    pub fn focus_next(&mut self) -> Option<WidgetId> {
        self.cycle_focus(true)
    }

    /// Moves focus to the previous focusable widget in pre-order traversal, wrapping from first to last.
    pub fn focus_prev(&mut self) -> Option<WidgetId> {
        self.cycle_focus(false)
    }

    pub(super) fn cycle_focus(&mut self, forward: bool) -> Option<WidgetId> {
        let focusables = self.collect_focusable_preorder();
        if focusables.is_empty() {
            let _ = self.set_focus(None);
            return None;
        }
        let current_idx = self
            .focused_widget
            .and_then(|cur| focusables.iter().position(|&id| id == cur));
        let next = match (forward, current_idx) {
            (true, Some(idx)) => focusables[(idx + 1) % focusables.len()],
            (true, None) => focusables[0],
            (false, Some(0)) | (false, None) => focusables[focusables.len() - 1],
            (false, Some(idx)) => focusables[idx - 1],
        };
        let _ = self.set_focus(Some(next));
        Some(next)
    }

    fn collect_focusable_preorder(&self) -> Vec<WidgetId> {
        let Some(tree) = self.widget_tree() else {
            return Vec::new();
        };
        let start = self.top_modal_overlay().unwrap_or_else(|| tree.root_id());
        let mut out = Vec::new();
        self.collect_focusable_node(tree, start, &mut out);
        out
    }

    pub(super) fn collect_focusable_node(
        &self,
        tree: &WidgetTree,
        id: WidgetId,
        out: &mut Vec<WidgetId>,
    ) {
        let Some(widget) = tree.get(id) else {
            return;
        };
        if self.is_focusable(id) {
            out.push(id);
        }
        for &child_id in widget.children() {
            self.collect_focusable_node(tree, child_id, out);
        }
    }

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
