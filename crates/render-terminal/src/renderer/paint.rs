//! Cell-grid rasterization helpers for [`super::TerminalRenderer`]: rectangles, thin rules,
//! borders, linear gradients, and clipped multi-line styled text.

use ironside_core::geometry::{Point, Rect};
use ironside_core::style::{Border, Color, LinearGradient, TextModifiers};
use unicode_width::UnicodeWidthChar;

use crate::cell::{CellBuffer, CellRect};

use super::primitives::{BorderGlyphs, LogicalRect, sample_linear_gradient};

pub(super) fn render_rectangle(
    buffer: &mut CellBuffer,
    rect: Rect<f32>,
    color: Color,
    corner_radius: f32,
    border: Option<Border>,
    active_clip: CellRect,
) {
    let Some(logical) = LogicalRect::from_rect(rect) else {
        render_thin_rule(buffer, rect, color, border, active_clip);
        return;
    };

    if color.a > 0 {
        if let Some(fill_area) = logical.intersect_cell_rect(active_clip) {
            buffer.fill_rect(fill_area, color, Some(active_clip));
        }
    }

    if let Some(border) = border {
        if border.width.is_finite() && border.width > 0.0 && border.color.a > 0 {
            draw_border(buffer, logical, border, corner_radius, active_clip);
        }
    }
}

/// Renders sub-cell thin dividers or left/right accent stripes (`0 < width < 1` or
/// `0 < height < 1`) as hairline box-drawing glyphs instead of dropping them.
fn render_thin_rule(
    buffer: &mut CellBuffer,
    rect: Rect<f32>,
    color: Color,
    border: Option<Border>,
    active_clip: CellRect,
) {
    if border.is_some()
        || color.a == 0
        || !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
        || rect.width <= 0.0
        || rect.height <= 0.0
    {
        return;
    }
    let thin_v = rect.width < 1.0 && rect.height >= 1.0;
    let thin_h = rect.height < 1.0 && rect.width >= 1.0;
    if thin_v {
        let col_i = rect.x.floor() as i64;
        let top = (rect.y.floor() as i64).max(active_clip.y as i64);
        let bottom = ((rect.y + rect.height).floor() as i64).min(active_clip.bottom() as i64);
        let glyph = if rect.width >= 0.5 { '▌' } else { '▎' };
        for y in top..bottom {
            draw_border_cell(buffer, col_i, y, glyph, color, active_clip);
        }
    } else if thin_h {
        let row_i = rect.y.floor() as i64;
        let left = (rect.x.floor() as i64).max(active_clip.x as i64);
        let right = ((rect.x + rect.width).floor() as i64).min(active_clip.right() as i64);
        for x in left..right {
            draw_border_cell(buffer, x, row_i, '─', color, active_clip);
        }
    }
}

pub(super) fn render_gradient_rect(
    buffer: &mut CellBuffer,
    rect: Rect<f32>,
    gradient: LinearGradient,
    active_clip: CellRect,
) {
    let Some(logical) = LogicalRect::from_rect(rect) else {
        return;
    };
    let Some(area) = logical.intersect_cell_rect(active_clip) else {
        return;
    };
    let total_w = (logical.right - logical.left).max(1) as f32;
    let total_h = (logical.bottom - logical.top).max(1) as f32;

    for row in area.y..area.bottom() {
        let v = ((row as i64 - logical.top) as f32 + 0.5) / total_h;
        for col in area.x..area.right() {
            let u = ((col as i64 - logical.left) as f32 + 0.5) / total_w;
            let color = sample_linear_gradient(gradient, u, v);
            if color.a > 0 {
                buffer.fill_rect(CellRect::new(col, row, 1, 1), color, Some(active_clip));
            }
        }
    }
}

fn draw_border(
    buffer: &mut CellBuffer,
    logical: LogicalRect,
    border: Border,
    corner_radius: f32,
    clip: CellRect,
) {
    let glyphs = BorderGlyphs::for_border(border, corner_radius);
    let width = logical.right.saturating_sub(logical.left);
    let height = logical.bottom.saturating_sub(logical.top);
    let last_x = logical.right - 1;
    let last_y = logical.bottom - 1;

    let clip_left = clip.x as i64;
    let clip_right = clip.right() as i64;
    let clip_top = clip.y as i64;
    let clip_bottom = clip.bottom() as i64;

    if width == 1 && height == 1 {
        draw_border_cell(buffer, logical.left, logical.top, '□', border.color, clip);
        return;
    }
    if width == 1 {
        let y_start = logical.top.max(clip_top);
        let y_end = logical.bottom.min(clip_bottom);
        for y in y_start..y_end {
            draw_border_cell(buffer, logical.left, y, glyphs.vertical, border.color, clip);
        }
        return;
    }
    if height == 1 {
        let x_start = logical.left.max(clip_left);
        let x_end = logical.right.min(clip_right);
        for x in x_start..x_end {
            draw_border_cell(
                buffer,
                x,
                logical.top,
                glyphs.horizontal,
                border.color,
                clip,
            );
        }
        return;
    }

    draw_border_cell(
        buffer,
        logical.left,
        logical.top,
        glyphs.top_left,
        border.color,
        clip,
    );
    draw_border_cell(
        buffer,
        last_x,
        logical.top,
        glyphs.top_right,
        border.color,
        clip,
    );
    draw_border_cell(
        buffer,
        logical.left,
        last_y,
        glyphs.bottom_left,
        border.color,
        clip,
    );
    draw_border_cell(
        buffer,
        last_x,
        last_y,
        glyphs.bottom_right,
        border.color,
        clip,
    );

    let inner_x_start = (logical.left + 1).max(clip_left);
    let inner_x_end = last_x.min(clip_right);
    if inner_x_start < inner_x_end {
        if logical.top >= clip_top && logical.top < clip_bottom {
            for x in inner_x_start..inner_x_end {
                draw_border_cell(
                    buffer,
                    x,
                    logical.top,
                    glyphs.horizontal,
                    border.color,
                    clip,
                );
            }
        }
        if last_y >= clip_top && last_y < clip_bottom {
            for x in inner_x_start..inner_x_end {
                draw_border_cell(buffer, x, last_y, glyphs.horizontal, border.color, clip);
            }
        }
    }

    let inner_y_start = (logical.top + 1).max(clip_top);
    let inner_y_end = last_y.min(clip_bottom);
    if inner_y_start < inner_y_end {
        if logical.left >= clip_left && logical.left < clip_right {
            for y in inner_y_start..inner_y_end {
                draw_border_cell(buffer, logical.left, y, glyphs.vertical, border.color, clip);
            }
        }
        if last_x >= clip_left && last_x < clip_right {
            for y in inner_y_start..inner_y_end {
                draw_border_cell(buffer, last_x, y, glyphs.vertical, border.color, clip);
            }
        }
    }
}

fn draw_border_cell(buffer: &mut CellBuffer, x: i64, y: i64, ch: char, fg: Color, clip: CellRect) {
    let (Ok(col), Ok(row)) = (usize::try_from(x), usize::try_from(y)) else {
        return;
    };
    if !clip.contains(col, row) {
        return;
    }
    let existing_bg = buffer.get(col, row).and_then(|cell| cell.bg);
    buffer.set_cell(col, row, ch, Some(fg), existing_bg);
}

pub(super) fn render_text(
    buffer: &mut CellBuffer,
    position: Point<f32>,
    text: &str,
    color: Color,
    modifiers: TextModifiers,
    active_clip: CellRect,
) {
    if !position.x.is_finite() || !position.y.is_finite() || text.is_empty() || color.a == 0 {
        return;
    }

    let start_col = position.x.floor() as i64;
    if start_col >= active_clip.right() as i64 {
        return;
    }

    let base_row = position.y.floor() as i64;
    let clip_top = active_clip.y as i64;
    let clip_bottom = active_clip.bottom() as i64;
    let fg = Some(color);

    for (line_idx, raw_line) in text.split('\n').enumerate() {
        let row_i = base_row.saturating_add(line_idx as i64);
        if row_i >= clip_bottom {
            break;
        }
        if row_i < clip_top {
            continue;
        }
        let Ok(row) = usize::try_from(row_i) else {
            continue;
        };
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        write_line_at(buffer, start_col, row, line, fg, modifiers, active_clip);
    }
}

pub(super) fn write_line_at(
    buffer: &mut CellBuffer,
    start_col: i64,
    row: usize,
    line: &str,
    fg: Option<Color>,
    modifiers: TextModifiers,
    active_clip: CellRect,
) {
    if start_col >= 0 {
        if let Ok(col) = usize::try_from(start_col) {
            buffer.write_str_styled(col, row, line, fg, None, modifiers, Some(active_clip));
        }
        return;
    }

    let mut cursor = start_col;
    let mut rest_start = line.len();
    for (byte_idx, ch) in line.char_indices() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0) as i64;
        if char_width == 0 {
            continue;
        }
        if cursor >= 0 {
            rest_start = byte_idx;
            break;
        }
        let next = cursor.saturating_add(char_width);
        if next > 0 {
            // Wide char straddles column 0; leave blank space instead of half-glyph.
            if active_clip.contains(0, row) {
                buffer.write_str(0, row, " ", None, None, Some(active_clip));
            }
            cursor = next;
            rest_start = byte_idx + ch.len_utf8();
            break;
        }
        cursor = next;
    }

    if cursor >= 0 && rest_start < line.len() {
        if let Ok(col) = usize::try_from(cursor) {
            buffer.write_str_styled(
                col,
                row,
                &line[rest_start..],
                fg,
                None,
                modifiers,
                Some(active_clip),
            );
        }
    }
}
