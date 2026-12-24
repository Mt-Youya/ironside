//! Subtree walker and rich-text selection rectangle measurement for [`super::ImeSnapshot`].

use ironside_core::geometry::Rect;
use ironside_core::rich_text::TextSpan;
use ironside_core::semantic::SemanticRole;
use ironside_core::style::{
    Color, CursorShape, FlexDirection, FontWeight, LayoutMode, Style, TextModifiers,
};
use ironside_core::theme::ThemeTokens;
use ironside_core::types::WidgetId;
use ironside_core::widget::{WidgetKind, WidgetTree};

use crate::layout::{LayoutTree, TextMeasurer};

use super::super::Runtime;

const DEFAULT_FONT_SIZE: f32 = 14.0;
const DEFAULT_LINE_HEIGHT_RATIO: f32 = 1.4;

pub(super) struct ImeCollector<'a> {
    runtime: &'a Runtime,
    tree: &'a WidgetTree,
    layout: &'a LayoutTree,
    measurer: &'a dyn TextMeasurer,
    caret_id: Option<WidgetId>,
    caret_color: Option<Color>,
    semantic_empty: bool,
    seen_caret: bool,
    pub(super) text_before: String,
    pub(super) text_after: String,
    pub(super) selection_rects: Vec<Rect<f32>>,
    pub(super) sel_range: Option<(usize, usize)>,
    pub(super) comp_range: Option<(usize, usize)>,
}

impl<'a> ImeCollector<'a> {
    pub(super) fn new(
        runtime: &'a Runtime,
        tree: &'a WidgetTree,
        layout: &'a LayoutTree,
        measurer: &'a dyn TextMeasurer,
        caret_id: Option<WidgetId>,
        caret_color: Option<Color>,
        semantic_empty: bool,
    ) -> Self {
        Self {
            runtime,
            tree,
            layout,
            measurer,
            caret_id,
            caret_color,
            semantic_empty,
            seen_caret: false,
            text_before: String::new(),
            text_after: String::new(),
            selection_rects: Vec::new(),
            sel_range: None,
            comp_range: None,
        }
    }

    fn current_byte_len(&self) -> usize {
        self.text_before.len() + self.text_after.len()
    }

    fn push_text(&mut self, text: &str) {
        if self.seen_caret {
            self.text_after.push_str(text);
        } else {
            self.text_before.push_str(text);
        }
    }

    fn record_selection(&mut self, start: usize, end: usize) {
        if start >= end {
            return;
        }
        self.sel_range = Some(match self.sel_range {
            Some((s, e)) => (s.min(start), e.max(end)),
            None => (start, end),
        });
    }

    fn record_composing(&mut self, start: usize, end: usize) {
        if start >= end {
            return;
        }
        self.comp_range = Some(match self.comp_range {
            Some((s, e)) => (s.min(start), e.max(end)),
            None => (start, end),
        });
    }

    pub(super) fn visit(
        &mut self,
        id: WidgetId,
        parent_dir: Option<FlexDirection>,
        sibling_idx: usize,
        sibling_count: usize,
    ) {
        if self.caret_id == Some(id) {
            self.seen_caret = true;
            return;
        }
        let Some(widget) = self.tree.get(id) else {
            return;
        };
        match widget.kind() {
            WidgetKind::Component => {
                let children = widget.children();
                for (idx, &child_id) in children.iter().enumerate() {
                    self.visit(child_id, parent_dir, idx, children.len());
                }
            }
            WidgetKind::Container => {
                let dir = container_flex_direction(widget.style());
                let is_col = dir == Some(FlexDirection::Column);
                let children = widget.children();
                for (idx, &child_id) in children.iter().enumerate() {
                    if is_col && idx > 0 {
                        self.push_text("\n");
                    }
                    self.visit(child_id, dir, idx, children.len());
                }
            }
            WidgetKind::Text(text) => {
                if self.is_decorative_or_placeholder(
                    text,
                    widget.style(),
                    parent_dir,
                    sibling_idx,
                    sibling_count,
                ) {
                    return;
                }
                self.push_text(text);
            }
            WidgetKind::RichText(spans) => {
                let tx = self.runtime.viewport_translation_for_node(self.tree, id);
                if let Some(geom) = self.layout.geometry(id) {
                    collect_rich_text_selection_rects(
                        spans,
                        translate_rect(geom.rect, tx),
                        widget.style(),
                        self.measurer,
                        &mut self.selection_rects,
                    );
                }
                for span in spans {
                    if span.text.is_empty() {
                        continue;
                    }
                    let start = self.current_byte_len();
                    self.push_text(&span.text);
                    let end = self.current_byte_len();
                    if span.style.background_color.is_some_and(|bg| bg.a > 0) {
                        self.record_selection(start, end);
                    }
                    if span.style.underline {
                        self.record_composing(start, end);
                    }
                }
            }
            _ => {}
        }
    }

    fn is_decorative_or_placeholder(
        &self,
        text: &str,
        style: Option<&Style>,
        parent_dir: Option<FlexDirection>,
        sibling_idx: usize,
        sibling_count: usize,
    ) -> bool {
        // Decorative `SemanticTextInput` / `TodoInput` prompt (`"❯ "`).
        if !self.seen_caret
            && parent_dir == Some(FlexDirection::Row)
            && sibling_idx == 0
            && text == "❯ "
            && style.and_then(|s| s.font_weight) == Some(FontWeight::Bold)
        {
            return true;
        }
        // Decorative `CodeEditor` line-number gutter.
        if parent_dir == Some(FlexDirection::Row)
            && sibling_idx == 0
            && sibling_count == 2
            && style.and_then(|s| s.font_family.as_deref()) == Some("monospace")
            && style.and_then(|s| s.width).is_some()
            && !text.trim().is_empty()
            && text.trim().chars().all(|c| c.is_ascii_digit())
        {
            return true;
        }
        // Placeholder hint shown only when the input buffer is empty.
        if self.seen_caret && self.text_before.is_empty() && self.text_after.is_empty() {
            if self.semantic_empty {
                return true;
            }
            if style.and_then(|s| s.text_modifiers).is_some_and(|m| m.dim) {
                return true;
            }
            if let Some(color) = style.and_then(|s| s.color) {
                if color == ThemeTokens::dark().text_muted
                    || color == ThemeTokens::light().text_muted
                {
                    return true;
                }
                if let Some(caret_c) = self.caret_color
                    && color != caret_c
                {
                    return true;
                }
            }
        }
        false
    }
}

pub(super) fn find_caret_descendant(tree: &WidgetTree, root_id: WidgetId) -> Option<WidgetId> {
    let widget = tree.get(root_id)?;
    if widget.style().and_then(|s| s.caret_shape).is_some() {
        return Some(root_id);
    }
    for &child_id in widget.children() {
        if let Some(found) = find_caret_descendant(tree, child_id) {
            return Some(found);
        }
    }
    None
}

pub(super) fn is_editable_widget(tree: &WidgetTree, root_id: WidgetId) -> bool {
    let Some(widget) = tree.get(root_id) else {
        return false;
    };
    if widget.style().and_then(|s| s.cursor) == Some(CursorShape::Text) {
        return true;
    }
    if widget.semantics().is_some_and(|sem| {
        matches!(
            sem.role,
            SemanticRole::TextInput | SemanticRole::TextArea | SemanticRole::Combobox
        )
    }) {
        return true;
    }
    matches!(widget.kind(), WidgetKind::Component)
        && widget
            .children()
            .iter()
            .any(|&child| is_editable_widget(tree, child))
}

fn container_flex_direction(style: Option<&Style>) -> Option<FlexDirection> {
    match style.and_then(|s| s.layout.as_ref()) {
        Some(LayoutMode::Flex(flex)) => Some(flex.direction),
        _ => None,
    }
}

pub(super) fn translate_rect(rect: Rect<f32>, (dx, dy): (f32, f32)) -> Rect<f32> {
    Rect::new(rect.x + dx, rect.y + dy, rect.width, rect.height)
}

fn collect_rich_text_selection_rects(
    spans: &[TextSpan],
    rect: Rect<f32>,
    style: Option<&Style>,
    measurer: &dyn TextMeasurer,
    out: &mut Vec<Rect<f32>>,
) {
    if !spans
        .iter()
        .any(|s| s.style.background_color.is_some_and(|bg| bg.a > 0))
    {
        return;
    }
    let base_font_size = style
        .and_then(|s| s.font_size)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(DEFAULT_FONT_SIZE);
    let line_height_ratio = style
        .and_then(|s| s.line_height)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(DEFAULT_LINE_HEIGHT_RATIO);
    let base_font_family = style.and_then(|s| s.font_family.clone());
    let padding = style.and_then(|s| s.padding);
    let left_x = rect.x + padding.map_or(0.0, |p| p.left);
    let inner_w = (rect.width - padding.map_or(0.0, |p| p.left + p.right)).max(0.0);
    let max_x = if inner_w > 0.0 {
        left_x + inner_w
    } else {
        f32::INFINITY
    };

    let mut cursor_x = left_x;
    let mut cursor_y = rect.y + padding.map_or(0.0, |p| p.top);
    let mut line_h = (base_font_size * line_height_ratio).max(base_font_size);

    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let font_size = span
            .style
            .font_size
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(base_font_size);
        let span_style = Style {
            font_size: Some(font_size),
            font_family: if span.style.monospace {
                Some("monospace".to_string())
            } else {
                base_font_family.clone()
            },
            text_modifiers: span.style.bold.then_some(TextModifiers::BOLD),
            ..Style::default()
        };
        let selected = span.style.background_color.is_some_and(|bg| bg.a > 0);

        for (seg_idx, raw_line) in span.text.split('\n').enumerate() {
            if seg_idx > 0 {
                cursor_x = left_x;
                cursor_y += line_h;
                line_h = (font_size * line_height_ratio).max(font_size);
            }
            if raw_line.is_empty() {
                continue;
            }
            let mut rest = raw_line;
            while !rest.is_empty() {
                let measured = measurer.measure(rest, Some(&span_style), None);
                let chunk_len = if cursor_x + measured.width <= max_x + 0.5 || !max_x.is_finite() {
                    rest.len()
                } else if cursor_x > left_x + 0.5 {
                    cursor_x = left_x;
                    cursor_y += line_h;
                    continue;
                } else {
                    fit_prefix_bytes(rest, max_x - cursor_x, &span_style, measurer)
                };
                let chunk = &rest[..chunk_len];
                let chunk_size = measurer.measure(chunk, Some(&span_style), None);
                let h = chunk_size.height.max(font_size * line_height_ratio);
                line_h = line_h.max(h);
                if selected && chunk_size.width > 0.0 {
                    out.push(Rect::new(cursor_x, cursor_y, chunk_size.width, h));
                }
                cursor_x += chunk_size.width;
                rest = &rest[chunk_len..];
                if !rest.is_empty() {
                    cursor_x = left_x;
                    cursor_y += line_h;
                }
            }
        }
    }
}

fn fit_prefix_bytes(text: &str, avail_w: f32, style: &Style, measurer: &dyn TextMeasurer) -> usize {
    let first_len = text.chars().next().map_or(0, char::len_utf8);
    if avail_w <= 0.0 || text.len() <= first_len {
        return first_len;
    }
    let mut bounds: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    bounds.push(text.len());
    let (mut lo, mut hi, mut best) = (1usize, bounds.len() - 1, first_len);
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let end = bounds[mid];
        if measurer.measure(&text[..end], Some(style), None).width <= avail_w {
            best = end;
            lo = mid + 1;
        } else {
            if mid <= 1 {
                break;
            }
            hi = mid - 1;
        }
    }
    best.max(first_len)
}

pub(super) fn merge_adjacent_line_rects(rects: &mut Vec<Rect<f32>>) {
    if rects.len() <= 1 {
        return;
    }
    let mut merged: Vec<Rect<f32>> = Vec::with_capacity(rects.len());
    for rect in rects.drain(..) {
        if let Some(last) = merged.last_mut()
            && (last.y - rect.y).abs() <= 1.0
            && (last.height - rect.height).abs() <= 1.0
            && (rect.x - (last.x + last.width)).abs() <= 1.5
        {
            let right = (last.x + last.width).max(rect.x + rect.width);
            last.width = right - last.x;
        } else {
            merged.push(rect);
        }
    }
    *rects = merged;
}
