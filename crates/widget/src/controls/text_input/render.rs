//! Caret, selection highlight, inline IME preedit, and pointer hit-mapping helpers for [`super::TextInput`].

use ironside_core::component::WidgetNode;
use ironside_core::geometry::Insets;
use ironside_core::rich_text::{TextSpan, TextSpanStyle};
use ironside_core::style::{
    CaretShape, Color, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style, TextModifiers,
};
use ironside_core::text::TextEditor;
use ironside_core::theme::ThemeTokens;

/// Caret thickness in logical pixels (1 CSS px bar).
pub(crate) const CARET_WIDTH: f32 = 1.0;
/// Line box height as a multiple of font size, matching the GPU text measurer.
const LINE_HEIGHT_RATIO: f32 = 1.4;
/// Average glyph advance ratio for local-coordinate pointer hit estimation.
const CHAR_ADVANCE_RATIO: f32 = 0.6;

/// Estimates how many characters fit inside a single-line input box of logical `width`.
pub(super) fn visible_char_capacity(width: f32, padding_x: f32, font_size: f32) -> usize {
    let char_w = (font_size * CHAR_ADVANCE_RATIO).max(4.0);
    let inner_w = (width - padding_x * 2.0 - 2.0).max(char_w);
    ((inner_w / char_w).floor() as usize).max(1)
}

/// Computes the horizontal character scroll offset keeping `cursor_byte` inside the visible window.
pub(super) fn compute_scroll_x_chars(
    display: &str,
    cursor_byte: usize,
    prev_scroll: usize,
    visible_chars: usize,
) -> usize {
    let total_chars = display.chars().count();
    let cap = visible_chars.max(1);
    if total_chars <= cap {
        return 0;
    }
    let mut clamped_byte = cursor_byte.min(display.len());
    while clamped_byte > 0 && !display.is_char_boundary(clamped_byte) {
        clamped_byte -= 1;
    }
    let cursor_char = display[..clamped_byte].chars().count();
    let window = cap.saturating_sub(1).max(1);
    let max_scroll = total_chars.saturating_sub(window);
    let mut scroll = prev_scroll.min(max_scroll);
    if cursor_char < scroll {
        scroll = cursor_char;
    } else if cursor_char > scroll + window {
        scroll = cursor_char - window;
    }
    scroll
}

fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(b, _)| b)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_input_lines(
    ed: &TextEditor,
    display: &str,
    is_focused: bool,
    caret_visible: bool,
    is_password: bool,
    placeholder: Option<&str>,
    font_size: f32,
    single_line_window: Option<(usize, usize)>,
    tokens: ThemeTokens,
) -> Vec<WidgetNode> {
    let sel_bg = Color::rgba(
        tokens.accent_primary.r,
        tokens.accent_primary.g,
        tokens.accent_primary.b,
        110,
    );
    let full_cursor = display_cursor(ed, is_password);
    let full_sel = if is_focused && ed.has_selection() {
        Some(display_selection_range(ed, is_password))
    } else {
        None
    };
    let full_preedit = display_preedit_range(ed, is_password);

    let (view_text, view_cursor, sel_range, preedit_range) =
        if let Some((scroll_chars, visible_chars)) = single_line_window {
            let win_start = char_to_byte(display, scroll_chars);
            let win_end = char_to_byte(display, scroll_chars.saturating_add(visible_chars))
                .max(full_cursor.min(display.len()));
            let slice = &display[win_start..win_end];
            let clip_range = |r: (usize, usize)| -> Option<(usize, usize)> {
                let s = r.0.max(win_start).min(win_end);
                let e = r.1.max(win_start).min(win_end);
                (s < e).then_some((s - win_start, e - win_start))
            };
            (
                slice,
                full_cursor.saturating_sub(win_start).min(slice.len()),
                full_sel.and_then(clip_range),
                full_preedit.and_then(clip_range),
            )
        } else {
            (display, full_cursor, full_sel, full_preedit)
        };

    if is_focused {
        let caret = Caret {
            visible: caret_visible,
            font_size,
            color: tokens.text_primary,
            muted: tokens.text_muted,
            accent: tokens.accent_primary,
            sel_bg,
        };
        caret.lines(
            view_text,
            view_cursor,
            placeholder,
            sel_range,
            preedit_range,
        )
    } else {
        vec![text_node(
            placeholder.unwrap_or(view_text),
            if placeholder.is_some() {
                tokens.text_muted
            } else {
                tokens.text_primary
            },
            font_size,
        )]
    }
}

/// Maps local `(x, y)` coordinates inside the input's padded content box to a UTF-8 byte offset.
pub(super) fn byte_offset_for_point(
    text: &str,
    local_x: f32,
    local_y: f32,
    font_size: f32,
    multiline: bool,
    scroll_x_chars: usize,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let char_w = (font_size * CHAR_ADVANCE_RATIO).max(4.0);
    if !multiline {
        let start_byte = char_to_byte(text, scroll_x_chars);
        let line = text[start_byte..].split('\n').next().unwrap_or("");
        return start_byte + byte_in_line_for_x(line, local_x, char_w);
    }
    let line_h = (font_size * LINE_HEIGHT_RATIO).max(12.0);
    let target_line = (local_y / line_h).floor().max(0.0) as usize;

    let mut line_start = 0usize;
    let mut line_idx = 0usize;
    for (idx, line) in text.split('\n').enumerate() {
        line_idx = idx;
        let line_end = line_start + line.len();
        if idx == target_line {
            return line_start + byte_in_line_for_x(line, local_x, char_w);
        }
        line_start = (line_end + 1).min(text.len());
    }
    if target_line > line_idx {
        text.len()
    } else {
        0
    }
}

fn byte_in_line_for_x(line: &str, local_x: f32, char_w: f32) -> usize {
    if !local_x.is_finite() || local_x <= 0.0 || line.is_empty() {
        return 0;
    }
    let mut acc = 0.0_f32;
    for (byte_idx, ch) in line.char_indices() {
        let w = if ch.is_ascii() { char_w } else { char_w * 1.8 };
        if local_x < acc + w * 0.5 {
            return byte_idx;
        }
        acc += w;
    }
    line.len()
}

fn text_node(text: &str, color: Color, font_size: f32) -> WidgetNode {
    WidgetNode::text(text).with_style(Style {
        color: Some(color),
        font_size: Some(font_size),
        ..Style::default()
    })
}

fn display_byte_offset(ed: &TextEditor, raw_pos: usize, masked: bool) -> usize {
    let mut idx = raw_pos.min(ed.text.len());
    while idx > 0 && !ed.text.is_char_boundary(idx) {
        idx -= 1;
    }
    if masked {
        ed.text[..idx].chars().count() * '•'.len_utf8()
    } else {
        idx
    }
}

pub(super) fn display_cursor(ed: &TextEditor, masked: bool) -> usize {
    display_byte_offset(ed, ed.cursor_position, masked) + ed.preedit.as_ref().map_or(0, String::len)
}

fn display_selection_range(ed: &TextEditor, masked: bool) -> (usize, usize) {
    let (s, e) = ed.selection_range();
    (
        display_byte_offset(ed, s, masked),
        display_byte_offset(ed, e, masked),
    )
}

fn display_preedit_range(ed: &TextEditor, masked: bool) -> Option<(usize, usize)> {
    let pre = ed.preedit.as_ref()?;
    if pre.is_empty() {
        return None;
    }
    let start = display_byte_offset(ed, ed.cursor_position, masked);
    Some((start, start + pre.len()))
}

struct Caret {
    visible: bool,
    font_size: f32,
    color: Color,
    muted: Color,
    accent: Color,
    sel_bg: Color,
}

impl Caret {
    fn bar(&self) -> WidgetNode {
        WidgetNode::container(vec![]).with_style(Style {
            width: Some(CARET_WIDTH),
            min_height: Some((self.font_size * LINE_HEIGHT_RATIO).ceil()),
            margin: Some(Insets::new(0.0, -CARET_WIDTH, 0.0, 0.0)),
            caret_shape: Some(CaretShape::Bar),
            background_color: Some(if self.visible {
                self.color
            } else {
                Color::rgba(0, 0, 0, 0)
            }),
            ..Style::default()
        })
    }

    fn styled_segment(
        &self,
        full_display: &str,
        seg_start: usize,
        seg_end: usize,
        sel: Option<(usize, usize)>,
        preedit: Option<(usize, usize)>,
    ) -> WidgetNode {
        let seg = &full_display[seg_start..seg_end];
        let has_sel = sel.is_some_and(|(s, e)| s < seg_end && e > seg_start);
        let has_pre = preedit.is_some_and(|(s, e)| s < seg_end && e > seg_start);
        if !has_sel && !has_pre {
            return text_node(seg, self.color, self.font_size);
        }

        let mut cuts = vec![seg_start, seg_end];
        for range in [sel, preedit].into_iter().flatten() {
            if range.0 > seg_start && range.0 < seg_end {
                cuts.push(range.0);
            }
            if range.1 > seg_start && range.1 < seg_end {
                cuts.push(range.1);
            }
        }
        cuts.sort_unstable();
        cuts.dedup();

        let mut spans = Vec::with_capacity(cuts.len());
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a >= b {
                continue;
            }
            let in_sel = sel.is_some_and(|(s, e)| a >= s && b <= e);
            let in_pre = preedit.is_some_and(|(s, e)| a >= s && b <= e);
            let mut style = TextSpanStyle {
                color: Some(if in_pre { self.accent } else { self.color }),
                font_size: Some(self.font_size),
                underline: in_pre,
                background_color: in_sel.then_some(self.sel_bg),
                ..TextSpanStyle::default()
            };
            if in_pre {
                style.color = Some(self.accent);
            }
            spans.push(TextSpan {
                text: full_display[a..b].to_string(),
                style,
            });
        }
        WidgetNode::rich_text(spans).with_style(Style {
            color: Some(self.color),
            font_size: Some(self.font_size),
            text_modifiers: has_pre.then_some(TextModifiers::UNDERLINE),
            ..Style::default()
        })
    }

    fn lines(
        &self,
        display: &str,
        cursor: usize,
        placeholder: Option<&str>,
        sel: Option<(usize, usize)>,
        preedit: Option<(usize, usize)>,
    ) -> Vec<WidgetNode> {
        let cursor = cursor.min(display.len());
        let line_start = display[..cursor].rfind('\n').map_or(0, |i| i + 1);
        let line_end = display[cursor..]
            .find('\n')
            .map_or(display.len(), |i| cursor + i);

        let mut out = Vec::new();
        if line_start > 0 {
            out.push(self.styled_segment(display, 0, line_start - 1, sel, preedit));
        }
        let mut row = Vec::new();
        if cursor > line_start {
            row.push(self.styled_segment(display, line_start, cursor, sel, preedit));
        }
        row.push(self.bar());
        if line_end > cursor {
            row.push(self.styled_segment(display, cursor, line_end, sel, preedit));
        } else if let Some(hint) = placeholder {
            row.push(text_node(hint, self.muted, self.font_size));
        }
        out.push(WidgetNode::container(row).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                main_align: FlexAlign::Start,
                cross_align: FlexAlign::Stretch,
                gap: 0.0,
            })),
            ..Style::default()
        }));
        if line_end < display.len() {
            out.push(self.styled_segment(display, line_end + 1, display.len(), sel, preedit));
        }
        out
    }
}

#[cfg(test)]
pub(crate) fn caret_lines_for_test(ed: &TextEditor) -> usize {
    let tokens = ThemeTokens::dark();
    let caret = Caret {
        visible: true,
        font_size: 14.0,
        color: tokens.text_primary,
        muted: tokens.text_muted,
        accent: tokens.accent_primary,
        sel_bg: Color::rgba(59, 130, 246, 110),
    };
    caret
        .lines(
            &ed.display_text(false),
            display_cursor(ed, false),
            None,
            None,
            None,
        )
        .len()
}
