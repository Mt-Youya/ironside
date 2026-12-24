//! Syntax-highlighted row layout, gutter geometry, caret bar, and pointer hit-testing for [`super::CodeEditor`].

use ironside_core::component::WidgetNode;
use ironside_core::geometry::Insets;
use ironside_core::rich_text::TextSpan;
use ironside_core::style::{
    CaretShape, Color, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style,
};

use crate::theme::ThemeTokens;

use super::super::rich_content::{CodeLanguage, highlight_code_line};
use super::{LINE_GAP, PADDING, ROW_GAP};

const LINE_HEIGHT_RATIO: f32 = 1.4;
const CHAR_ADVANCE_RATIO: f32 = 0.6;
const CARET_WIDTH: f32 = 1.5;

fn gutter_metrics(line_count: usize, font_size: f32) -> (usize, f32) {
    let chars = line_count.max(1).to_string().len().max(2);
    (chars, (chars as f32) * (font_size * 0.65) + 8.0)
}

pub(super) fn hit_byte(text: &str, local: (f32, f32), font_size: f32, show_nums: bool) -> usize {
    if text.is_empty() {
        return 0;
    }
    let gutter_px = if show_nums {
        gutter_metrics(text.split('\n').count(), font_size).1 + ROW_GAP
    } else {
        0.0
    };
    let x = (local.0 - PADDING - gutter_px).max(0.0);
    let y = (local.1 - PADDING).max(0.0);
    let char_w = (font_size * CHAR_ADVANCE_RATIO).max(4.0);
    let row_h = (font_size * LINE_HEIGHT_RATIO).ceil() + LINE_GAP;
    let target_line = (y / row_h).floor().max(0.0) as usize;
    let mut line_start = 0usize;
    for (idx, line) in text.split('\n').enumerate() {
        let line_end = line_start + line.len();
        if idx == target_line {
            let mut acc = 0.0_f32;
            for (byte_idx, ch) in line.char_indices() {
                let w = if ch.is_ascii() { char_w } else { char_w * 1.8 };
                if x < acc + w * 0.5 {
                    return line_start + byte_idx;
                }
                acc += w;
            }
            return line_end;
        }
        line_start = (line_end + 1).min(text.len());
    }
    text.len()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_code_rows(
    display: &str,
    cursor: usize,
    sel: Option<(usize, usize)>,
    is_focused: bool,
    caret_visible: bool,
    language: CodeLanguage,
    show_line_numbers: bool,
    font_size: f32,
    tokens: ThemeTokens,
) -> Vec<WidgetNode> {
    let raw_lines: Vec<&str> = display.split('\n').collect();
    let (gutter_chars, gutter_w) = gutter_metrics(raw_lines.len(), font_size);
    let sel_bg = Color::rgba(
        tokens.accent_primary.r,
        tokens.accent_primary.g,
        tokens.accent_primary.b,
        110,
    );
    let mut line_start = 0usize;
    let mut rows = Vec::with_capacity(raw_lines.len());

    for (idx, line) in raw_lines.iter().enumerate() {
        let line_end = line_start + line.len();
        let on_line = is_focused && cursor >= line_start && cursor <= line_end;
        let line_sel = sel.and_then(|(s, e)| {
            let s2 = s.max(line_start).min(line_end);
            let e2 = e.max(line_start).min(line_end);
            (s2 < e2).then_some((s2 - line_start, e2 - line_start))
        });

        let code_cell = if on_line {
            let col = cursor - line_start;
            let mut parts = Vec::with_capacity(3);
            if col > 0 {
                let left = apply_selection(
                    highlight_code_line(&line[..col], language, tokens),
                    0,
                    line_sel,
                    sel_bg,
                );
                parts.push(rich_code_node(left, font_size, tokens.text_primary));
            }
            parts.push(caret_bar(caret_visible, font_size, tokens.text_primary));
            if col < line.len() {
                let right = apply_selection(
                    highlight_code_line(&line[col..], language, tokens),
                    col,
                    line_sel,
                    sel_bg,
                );
                parts.push(rich_code_node(right, font_size, tokens.text_primary));
            }
            WidgetNode::container(parts).with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    cross_align: FlexAlign::Stretch,
                    ..FlexLayout::default()
                })),
                ..Style::default()
            })
        } else {
            let spans = apply_selection(
                highlight_code_line(line, language, tokens),
                0,
                line_sel,
                sel_bg,
            );
            rich_code_node(spans, font_size, tokens.text_primary)
        };

        let mut row_children = Vec::with_capacity(2);
        if show_line_numbers {
            row_children.push(
                WidgetNode::text(format!("{:>width$}", idx + 1, width = gutter_chars)).with_style(
                    Style {
                        width: Some(gutter_w),
                        font_size: Some(font_size),
                        font_family: Some("monospace".into()),
                        color: Some(if on_line {
                            tokens.text_primary
                        } else {
                            tokens.text_muted
                        }),
                        ..Style::empty()
                    },
                ),
            );
        }
        row_children.push(code_cell);
        rows.push(WidgetNode::container(row_children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                gap: ROW_GAP,
                ..FlexLayout::default()
            })),
            ..Style::default()
        }));
        line_start = (line_end + 1).min(display.len());
    }
    rows
}

fn rich_code_node(spans: Vec<TextSpan>, font_size: f32, color: Color) -> WidgetNode {
    WidgetNode::rich_text(spans).with_style(Style {
        font_size: Some(font_size),
        font_family: Some("monospace".into()),
        color: Some(color),
        ..Style::empty()
    })
}

fn caret_bar(visible: bool, font_size: f32, color: Color) -> WidgetNode {
    WidgetNode::container(vec![]).with_style(Style {
        width: Some(CARET_WIDTH),
        min_height: Some((font_size * LINE_HEIGHT_RATIO).ceil()),
        margin: Some(Insets::new(0.0, -CARET_WIDTH, 0.0, 0.0)),
        caret_shape: Some(CaretShape::Bar),
        background_color: Some(if visible { color } else { Color::transparent() }),
        ..Style::default()
    })
}

fn apply_selection(
    spans: Vec<TextSpan>,
    base: usize,
    sel: Option<(usize, usize)>,
    bg: Color,
) -> Vec<TextSpan> {
    let Some((s, e)) = sel else { return spans };
    let mut out = Vec::with_capacity(spans.len() + 2);
    let mut pos = base;
    for span in spans {
        let len = span.text.len();
        let end = pos + len;
        if e <= pos || s >= end {
            out.push(span);
        } else {
            let a = s.saturating_sub(pos).min(len);
            let b = e.saturating_sub(pos).min(len);
            if a > 0 {
                out.push(TextSpan {
                    text: span.text[..a].to_string(),
                    style: span.style.clone(),
                });
            }
            if b > a {
                let mut hi = span.style.clone();
                hi.background_color = Some(bg);
                out.push(TextSpan {
                    text: span.text[a..b].to_string(),
                    style: hi,
                });
            }
            if b < len {
                out.push(TextSpan {
                    text: span.text[b..].to_string(),
                    style: span.style,
                });
            }
        }
        pos = end;
    }
    out
}
