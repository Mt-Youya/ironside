//! X11 inbound event dispatch and destruction reconciliation for [`X11HostCore`].

use super::super::NativeIslandEvent;
use super::backend::{X11Backend, X11RawEvent};
use super::input::apply_key_input;
use super::model::{X11HostCore, X11WindowSlot};

impl<B: X11Backend> X11HostCore<B> {
    pub(super) fn drain_events_inner(&mut self) -> Vec<NativeIslandEvent> {
        let mut raw_events = std::mem::take(&mut self.pending_events);
        raw_events.extend(self.backend.poll_raw_events());
        let mut out = std::mem::take(&mut self.pending_outbound);
        let mut needs_flush = false;

        for event in raw_events {
            match event {
                X11RawEvent::ParentDestroyed => {
                    self.parent_alive = false;
                    self.clear_all_maps();
                }
                X11RawEvent::DestroyNotify { window } => {
                    self.remove_destroyed_window(window, &mut out);
                }
                X11RawEvent::Expose { window } => {
                    if let Some(X11WindowSlot::TextField(id)) =
                        self.window_to_slot.get(&window).copied()
                        && let Some(rec) = self.fields.get(&id)
                    {
                        self.backend.redraw_text(
                            rec.window,
                            &rec.text,
                            &rec.placeholder,
                            rec.caret,
                            rec.focused,
                        );
                        needs_flush = true;
                    }
                }
                X11RawEvent::ButtonPress { window } => {
                    match self.window_to_slot.get(&window).copied() {
                        Some(X11WindowSlot::TextField(id)) => {
                            if let Some(rec) = self.fields.get_mut(&id) {
                                self.backend.focus_window(rec.window);
                                if !rec.focused {
                                    rec.focused = true;
                                    out.push(NativeIslandEvent::Focused { id });
                                }
                                self.backend.redraw_text(
                                    rec.window,
                                    &rec.text,
                                    &rec.placeholder,
                                    rec.caret,
                                    true,
                                );
                                needs_flush = true;
                            }
                        }
                        Some(X11WindowSlot::CustomView(id)) => {
                            if let Some(rec) = self.custom_views.get_mut(&id) {
                                self.backend.focus_window(rec.window);
                                if !rec.focused {
                                    rec.focused = true;
                                    out.push(NativeIslandEvent::Focused { id });
                                }
                                needs_flush = true;
                            }
                        }
                        None => {}
                    }
                }
                X11RawEvent::FocusIn { window } => {
                    needs_flush |= self.apply_focus_event(window, true, &mut out);
                }
                X11RawEvent::FocusOut { window } => {
                    needs_flush |= self.apply_focus_event(window, false, &mut out);
                }
                X11RawEvent::KeyPress { window, input } => {
                    if let Some(X11WindowSlot::TextField(id)) =
                        self.window_to_slot.get(&window).copied()
                        && let Some(rec) = self.fields.get_mut(&id)
                    {
                        let changed = apply_key_input(&mut rec.text, &mut rec.caret, &input);
                        self.backend.redraw_text(
                            rec.window,
                            &rec.text,
                            &rec.placeholder,
                            rec.caret,
                            rec.focused,
                        );
                        needs_flush = true;
                        if changed {
                            out.push(NativeIslandEvent::TextChanged {
                                id,
                                value: rec.text.clone(),
                            });
                        }
                    }
                }
            }
        }

        if needs_flush && self.parent_alive {
            self.backend.flush();
        }
        out
    }

    fn apply_focus_event(
        &mut self,
        window: B::WindowId,
        focused: bool,
        out: &mut Vec<NativeIslandEvent>,
    ) -> bool {
        match self.window_to_slot.get(&window).copied() {
            Some(X11WindowSlot::TextField(id)) => {
                if let Some(rec) = self.fields.get_mut(&id)
                    && rec.focused != focused
                {
                    rec.focused = focused;
                    out.push(if focused {
                        NativeIslandEvent::Focused { id }
                    } else {
                        NativeIslandEvent::Blurred { id }
                    });
                    self.backend.redraw_text(
                        rec.window,
                        &rec.text,
                        &rec.placeholder,
                        rec.caret,
                        focused,
                    );
                    return true;
                }
            }
            Some(X11WindowSlot::CustomView(id)) => {
                if let Some(rec) = self.custom_views.get_mut(&id)
                    && rec.focused != focused
                {
                    rec.focused = focused;
                    out.push(if focused {
                        NativeIslandEvent::Focused { id }
                    } else {
                        NativeIslandEvent::Blurred { id }
                    });
                }
            }
            None => {}
        }
        false
    }
}
