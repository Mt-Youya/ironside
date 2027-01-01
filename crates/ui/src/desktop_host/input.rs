//! Pointer, wheel, keyboard, IME, external drop, and clock-driven input dispatch for [`DesktopApp`].

use std::time::Duration;

use ironside_core::types::WidgetId;
use ironside_engine::runtime::{
    Event, ExternalDropEvent, ExternalDropKind, ImeEvent, ImeEventKind, Key,
    Modifiers as KeyModifiers, PointerButton, PointerEvent, PointerEventKind, PointerType,
    ScrollDelta, WheelEvent,
};

use super::DesktopApp;

impl DesktopApp {
    /// Dispatches a pointer click at physical pixel coordinates and returns whether a redraw is needed.
    pub fn handle_physical_click(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        button: PointerButton,
    ) -> bool {
        self.handle_physical_pointer(
            PointerEventKind::Down,
            physical_x,
            physical_y,
            button,
            PointerType::Mouse,
            KeyModifiers::default(),
        )
    }

    /// Dispatches any full-lifecycle pointer event at physical pixel coordinates.
    pub fn handle_physical_pointer(
        &mut self,
        kind: PointerEventKind,
        physical_x: f64,
        physical_y: f64,
        button: PointerButton,
        pointer_type: PointerType,
        modifiers: KeyModifiers,
    ) -> bool {
        let logical = self.logical_content_point(physical_x, physical_y);
        let mut inspector_changed = false;
        if self.inspector_overlay.is_enabled() {
            match kind {
                PointerEventKind::Down => {
                    let prev_selected = self.inspector_overlay.selected_widget();
                    let consumed = self.inspector_overlay.handle_pointer_down(
                        &self.runtime,
                        &self.layout,
                        self.logical_size,
                        logical,
                    );
                    if consumed {
                        self.mark_needs_redraw();
                        return true;
                    }
                    inspector_changed = self.inspector_overlay.selected_widget() != prev_selected;
                }
                PointerEventKind::Move => {
                    inspector_changed = self.inspector_overlay.handle_pointer_move(
                        &self.runtime,
                        &self.layout,
                        self.logical_size,
                        logical,
                    );
                }
                PointerEventKind::Leave if self.inspector_overlay.hovered_widget().is_some() => {
                    self.inspector_overlay.set_hovered_widget(None);
                    inspector_changed = true;
                }
                _ => {}
            }
        }
        if kind == PointerEventKind::Down
            && self
                .runtime
                .handle_overlay_pointer_down(&self.layout, logical)
                .unwrap_or(false)
        {
            return self.flush_changes();
        }
        let prev_debug_hover = self
            .debug_overlay
            .is_enabled()
            .then(|| self.runtime.hovered_widgets().last().copied());
        let hit = (kind != PointerEventKind::Leave)
            .then(|| self.runtime.hit_test_with_overlays(&self.layout, logical))
            .flatten();
        if kind == PointerEventKind::Down {
            let focus_target = hit.and_then(|id| self.runtime.nearest_focusable(id));
            if focus_target.is_some() || !self.runtime.has_modal_overlay() {
                let _ = self
                    .runtime
                    .set_focus_with_layout(&self.layout, focus_target);
            }
        }
        let fallback_id = self
            .runtime
            .widget_tree()
            .map_or(WidgetId::new(0), |t| t.root().id());
        let mut ev = PointerEvent::down(hit.unwrap_or(fallback_id), (logical.x, logical.y), button);
        ev.kind = if kind == PointerEventKind::Leave {
            PointerEventKind::Move
        } else {
            kind
        };
        ev.pointer_type = pointer_type;
        ev.click_count = u8::from(kind == PointerEventKind::Down);
        ev.modifiers = modifiers;
        let _ = self
            .runtime
            .dispatch_pointer_with_layout(&self.layout, hit, ev);
        let dirty = self.flush_changes();
        if inspector_changed
            || prev_debug_hover.is_some_and(|p| self.runtime.hovered_widgets().last().copied() != p)
        {
            self.mark_needs_redraw();
            return true;
        }
        dirty
    }

    pub fn handle_physical_wheel(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        delta: ScrollDelta,
        modifiers: KeyModifiers,
    ) -> bool {
        let logical = self.logical_content_point(physical_x, physical_y);
        if let Some(hit_id) = self.runtime.hit_test_with_overlays(&self.layout, logical) {
            let handled = self
                .runtime
                .dispatch_event_handled(Event::Wheel(WheelEvent {
                    widget_id: hit_id,
                    delta,
                    position: (logical.x, logical.y),
                    modifiers,
                }))
                .unwrap_or(false);
            if !handled {
                let _ = self.runtime.handle_wheel(&self.layout, hit_id, delta);
            }
        }
        self.flush_changes()
    }

    /// Dispatches a wheel event at `(physical_x, physical_y)` and returns whether a widget
    /// handler consumed it (`EventPropagation::Stop`). Runtime scroll containers are not touched,
    /// so callers can fall back to nested scroll only when no manual consumer claimed the delta.
    pub fn try_dispatch_wheel_consumed(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        delta: ScrollDelta,
        modifiers: KeyModifiers,
    ) -> bool {
        let logical = self.logical_content_point(physical_x, physical_y);
        let Some(hit_id) = self.runtime.hit_test_with_overlays(&self.layout, logical) else {
            return false;
        };
        let handled = self
            .runtime
            .dispatch_event_handled(Event::Wheel(WheelEvent {
                widget_id: hit_id,
                delta,
                position: (logical.x, logical.y),
                modifiers,
            }))
            .unwrap_or(false);
        let _ = self.flush_changes();
        handled
    }

    pub fn handle_ime(&mut self, kind: ImeEventKind) -> bool {
        if let Some(focused) = self.runtime.focused_widget() {
            let _ = self.runtime.dispatch_event(Event::Ime(ImeEvent {
                widget_id: focused,
                kind,
            }));
        }
        self.flush_changes()
    }

    pub fn handle_external_drop(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        kind: ExternalDropKind,
    ) -> bool {
        let logical = self.logical_content_point(physical_x, physical_y);
        let target_id = self
            .runtime
            .hit_test_with_overlays(&self.layout, logical)
            .or_else(|| self.runtime.focused_widget())
            .or_else(|| self.runtime.widget_tree().map(|t| t.root().id()));
        if let Some(widget_id) = target_id {
            let _ = self
                .runtime
                .dispatch_event(Event::ExternalDrop(ExternalDropEvent { widget_id, kind }));
        }
        self.flush_changes()
    }

    pub fn advance_time(&mut self, now: Duration) -> bool {
        self.debug_overlay.record_frame_timestamp(now);
        self.inspector_overlay.record_frame_timestamp(now);
        let _ = self.runtime.advance_time(now);
        self.flush_changes()
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        self.runtime.next_deadline()
    }

    pub fn handle_keyboard(&mut self, key: Key, modifiers: KeyModifiers) -> bool {
        if key == Key::F(12) {
            if modifiers == KeyModifiers::default() {
                self.toggle_inspector_overlay();
                return true;
            }
            if modifiers.shift && !modifiers.ctrl && !modifiers.alt && !modifiers.meta {
                self.toggle_debug_overlay();
                return true;
            }
        }
        let _ = self
            .runtime
            .dispatch_keyboard_with_layout(&self.layout, key, modifiers);
        self.flush_changes()
    }
}
