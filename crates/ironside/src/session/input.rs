//! Pointer, wheel, keyboard, IME, hit-test click helpers, and text queries for [`DesktopSession`].

use ironside_core::geometry::{Point, Rect};
use ironside_core::semantic::{SemanticKey, SemanticRole};
use ironside_core::style::CursorShape;
use ironside_core::types::WidgetId;
use ironside_core::widget::{WidgetKind, WidgetTree};
use ironside_engine::runtime::{
    Event, ImeEvent, ImeEventKind, Key, Modifiers, PointerButton, PointerEvent, PointerEventKind,
    PointerType, ScrollDelta, WheelEvent,
};

use super::DesktopSession;

impl DesktopSession {
    /// Dispatches a pointer event at physical pixel coordinates.
    pub fn handle_physical_pointer(
        &mut self,
        kind: PointerEventKind,
        physical_x: f64,
        physical_y: f64,
        button: PointerButton,
        pointer_type: PointerType,
        modifiers: Modifiers,
    ) -> bool {
        let logical = self.logical_point(physical_x, physical_y);
        if kind == PointerEventKind::Down
            && self
                .runtime
                .handle_overlay_pointer_down(&self.layout, logical)
                .unwrap_or(false)
        {
            return self.flush();
        }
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
        self.flush()
    }

    /// Performs a full left-button pointer click (`Down` then `Up`) at logical coordinates `(x, y)`.
    pub fn click_logical(&mut self, x: f32, y: f32) -> bool {
        let px = f64::from(x * self.scale_factor);
        let py = f64::from(y * self.scale_factor);
        let down = self.handle_physical_pointer(
            PointerEventKind::Down,
            px,
            py,
            PointerButton::Left,
            PointerType::Mouse,
            Modifiers::default(),
        );
        let up = self.handle_physical_pointer(
            PointerEventKind::Up,
            px,
            py,
            PointerButton::Left,
            PointerType::Mouse,
            Modifiers::default(),
        );
        down || up
    }

    /// Finds the widget displaying `label` (exact match preferred, then substring match) and clicks
    /// the center of its laid-out bounding rectangle through the real hit-test and event pipeline.
    pub fn click_text(&mut self, label: &str) -> bool {
        let Some(rect) = self.find_text_rect(label) else {
            return false;
        };
        self.click_logical(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5)
    }

    /// Finds the widget annotated with `key` and clicks the center of its laid-out bounding box.
    pub fn click_semantic_key(&mut self, key: &SemanticKey) -> bool {
        let Some(rect) = self.find_semantic_rect(key) else {
            return false;
        };
        self.click_logical(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5)
    }

    pub fn handle_wheel(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        delta: ScrollDelta,
        modifiers: Modifiers,
    ) -> bool {
        let logical = self.logical_point(physical_x, physical_y);
        if let Some(hit_id) = self.runtime.hit_test_with_overlays(&self.layout, logical) {
            let _ = self.runtime.dispatch_event(Event::Wheel(WheelEvent {
                widget_id: hit_id,
                delta,
                position: (logical.x, logical.y),
                modifiers,
            }));
            let _ = self.runtime.handle_wheel(&self.layout, hit_id, delta);
        }
        self.flush()
    }

    pub fn handle_keyboard(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let _ = self
            .runtime
            .dispatch_keyboard_with_layout(&self.layout, key, modifiers);
        self.flush()
    }

    pub fn handle_ime(&mut self, kind: ImeEventKind) -> bool {
        if let Some(focused) = self.runtime.focused_widget() {
            let _ = self.runtime.dispatch_event(Event::Ime(ImeEvent {
                widget_id: focused,
                kind,
            }));
        }
        self.flush()
    }

    /// Returns the logical bounding rectangle of the focused editable widget for IME placement.
    pub fn ime_cursor_area(&self) -> Option<Rect<f32>> {
        let id = self.runtime.focused_widget()?;
        let mut cur = Some(id);
        let mut role = None;
        while let Some(wid) = cur {
            let Some(w) = self.runtime.get_widget(wid) else {
                break;
            };
            if let Some(sem) = w.semantics() {
                role = Some(sem.role);
                break;
            }
            cur = w.parent();
        }
        let editable = matches!(
            role,
            Some(SemanticRole::TextInput | SemanticRole::TextArea | SemanticRole::Combobox)
        ) || (role.is_none()
            && self
                .runtime
                .widget_tree()
                .is_some_and(|t| subtree_has_text_edit_cue(t, id)));
        editable.then(|| self.resolve_widget_rect(id)).flatten()
    }

    /// Collects all visible text strings from the currently mounted widget tree.
    pub fn visible_texts(&self) -> Vec<String> {
        let Some(tree) = self.runtime.widget_tree() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        collect_texts_preorder(tree, tree.root_id(), &mut out);
        out
    }

    /// Returns `true` if any visible widget text contains `needle`.
    pub fn contains_text(&self, needle: &str) -> bool {
        self.visible_texts().iter().any(|t| t.contains(needle))
    }

    fn logical_point(&self, px: f64, py: f64) -> Point<f32> {
        let scale = f64::from(self.scale_factor);
        let (vx, vy) = self.runtime.viewport_offset();
        Point::new((px / scale) as f32 - vx, (py / scale) as f32 - vy)
    }

    pub(super) fn resolve_widget_rect(&self, id: WidgetId) -> Option<Rect<f32>> {
        if let Some(geom) = self.layout.geometry(id)
            && (geom.rect.width > 0.0 || geom.rect.height > 0.0)
        {
            return Some(geom.rect);
        }
        let tree = self.runtime.widget_tree()?;
        let widget = tree.get(id)?;
        for &child in widget.children() {
            if let Some(rect) = self.resolve_widget_rect(child) {
                return Some(rect);
            }
        }
        self.layout.geometry(id).map(|g| g.rect)
    }

    fn find_text_rect(&self, label: &str) -> Option<Rect<f32>> {
        let tree = self.runtime.widget_tree()?;
        let needle = label.trim();
        let mut exact = None;
        let mut partial = None;
        let mut stack = vec![tree.root_id()];
        while let Some(id) = stack.pop() {
            let Some(widget) = tree.get(id) else {
                continue;
            };
            if let Some(text) = widget_own_text(widget.kind()) {
                if text.trim() == needle {
                    exact = self.resolve_widget_rect(id);
                    if exact.is_some() {
                        break;
                    }
                } else if partial.is_none() && text.contains(needle) {
                    partial = self.resolve_widget_rect(id);
                }
            }
            for &child in widget.children().iter().rev() {
                stack.push(child);
            }
        }
        exact.or(partial)
    }

    fn find_semantic_rect(&self, key: &SemanticKey) -> Option<Rect<f32>> {
        let tree = self.runtime.widget_tree()?;
        let mut stack = vec![tree.root_id()];
        while let Some(id) = stack.pop() {
            let Some(widget) = tree.get(id) else {
                continue;
            };
            if widget.semantics().is_some_and(|s| &s.key == key) {
                return self.resolve_widget_rect(id);
            }
            stack.extend_from_slice(widget.children());
        }
        None
    }
}

fn widget_own_text(kind: &WidgetKind) -> Option<String> {
    match kind {
        WidgetKind::Text(s) => Some(s.clone()),
        WidgetKind::RichText(spans) => {
            let joined: String = spans.iter().map(|sp| sp.text.as_str()).collect();
            Some(joined)
        }
        _ => None,
    }
}

fn collect_texts_preorder(tree: &WidgetTree, id: WidgetId, out: &mut Vec<String>) {
    let Some(widget) = tree.get(id) else {
        return;
    };
    if let Some(text) = widget_own_text(widget.kind())
        && !text.is_empty()
    {
        out.push(text);
    }
    for &child in widget.children() {
        collect_texts_preorder(tree, child, out);
    }
}

fn subtree_has_text_edit_cue(tree: &WidgetTree, id: WidgetId) -> bool {
    let Some(widget) = tree.get(id) else {
        return false;
    };
    if widget
        .style()
        .is_some_and(|s| s.cursor == Some(CursorShape::Text) || s.caret_shape.is_some())
    {
        return true;
    }
    widget
        .children()
        .iter()
        .any(|&child| subtree_has_text_edit_cue(tree, child))
}
