//! Lightweight Unicode UAX #9 BiDi run segmentation and logical <-> visual coordinate mapping.

use super::boundaries::{next_grapheme_boundary, prev_grapheme_boundary};

/// Text directionality for a paragraph or visual run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDirection {
    Ltr,
    Rtl,
}

/// A single contiguous visual run within a line after BiDi reordering.
#[derive(Debug, Clone, PartialEq)]
pub struct VisualRun {
    pub byte_start: usize,
    pub byte_end: usize,
    pub direction: TextDirection,
    pub visual_x_start: f32,
    pub visual_x_end: f32,
}

/// Returns `true` when `c` is a strong right-to-left character (Hebrew, Arabic, Syriac, Thaana,
/// NKo, and Arabic presentation forms).
pub fn is_strong_rtl(c: char) -> bool {
    let u = c as u32;
    matches!(
        u,
        0x0590..=0x08FF
            | 0xFB1D..=0xFDFF
            | 0xFE70..=0xFEFF
            | 0x10800..=0x10FFF
            | 0x1E800..=0x1EEFF
    )
}

/// Returns `true` when `c` is a strong left-to-right character.
pub fn is_strong_ltr(c: char) -> bool {
    c.is_alphabetic() && !is_strong_rtl(c)
}

/// Resolves the base paragraph direction from the first strong character (defaulting to LTR).
pub fn base_direction(text: &str) -> TextDirection {
    for c in text.chars() {
        if is_strong_rtl(c) {
            return TextDirection::Rtl;
        }
        if is_strong_ltr(c) {
            return TextDirection::Ltr;
        }
    }
    TextDirection::Ltr
}

fn grapheme_width(grapheme: &str, base_advance: f32) -> f32 {
    let first = grapheme.chars().next().unwrap_or(' ');
    let u = first as u32;
    let is_wide = matches!(
        u,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF00..=0xFF60
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x2FFFD
    );
    if is_wide {
        base_advance * 1.8
    } else {
        base_advance
    }
}

/// Segments a single line into BiDi visual runs with logical byte ranges and visual X extents.
pub fn layout_bidi_line(line: &str, base_advance: f32) -> Vec<VisualRun> {
    if line.is_empty() {
        return Vec::new();
    }
    let para_dir = base_direction(line);
    let mut logical_runs: Vec<(usize, usize, TextDirection, f32)> = Vec::new();

    let mut pos = 0usize;
    let mut cur_start = 0usize;
    let mut cur_dir = para_dir;
    let mut cur_width = 0.0_f32;
    let mut has_any = false;

    while pos < line.len() {
        let next = next_grapheme_boundary(line, pos);
        let grapheme = &line[pos..next];
        let g_dir = grapheme
            .chars()
            .find_map(|c| {
                if is_strong_rtl(c) {
                    Some(TextDirection::Rtl)
                } else if is_strong_ltr(c) {
                    Some(TextDirection::Ltr)
                } else {
                    None
                }
            })
            .unwrap_or(cur_dir);
        let w = grapheme_width(grapheme, base_advance);

        if has_any && g_dir != cur_dir {
            logical_runs.push((cur_start, pos, cur_dir, cur_width));
            cur_start = pos;
            cur_dir = g_dir;
            cur_width = w;
        } else {
            if !has_any {
                cur_dir = g_dir;
                has_any = true;
            }
            cur_width += w;
        }
        pos = next;
    }
    if has_any {
        logical_runs.push((cur_start, line.len(), cur_dir, cur_width));
    }

    if para_dir == TextDirection::Rtl {
        logical_runs.reverse();
    }

    let mut x = 0.0_f32;
    logical_runs
        .into_iter()
        .map(|(byte_start, byte_end, direction, width)| {
            let run = VisualRun {
                byte_start,
                byte_end,
                direction,
                visual_x_start: x,
                visual_x_end: x + width,
            };
            x += width;
            run
        })
        .collect()
}

/// Maps a logical UTF-8 byte offset within `line` to its visual X coordinate.
pub fn logical_to_visual_x(line: &str, byte_offset: usize, base_advance: f32) -> f32 {
    let clamped = byte_offset.min(line.len());
    let runs = layout_bidi_line(line, base_advance);
    if runs.is_empty() {
        return 0.0;
    }
    for run in &runs {
        if clamped >= run.byte_start && clamped <= run.byte_end {
            let prefix_w = measure_slice_width(&line[run.byte_start..clamped], base_advance);
            return match run.direction {
                TextDirection::Ltr => run.visual_x_start + prefix_w,
                TextDirection::Rtl => (run.visual_x_end - prefix_w).max(run.visual_x_start),
            };
        }
    }
    runs.last().map_or(0.0, |r| r.visual_x_end)
}

/// Maps a visual X coordinate within `line` to the nearest grapheme-aligned logical byte offset.
pub fn visual_x_to_logical(line: &str, visual_x: f32, base_advance: f32) -> usize {
    let runs = layout_bidi_line(line, base_advance);
    if runs.is_empty() || visual_x <= 0.0 {
        return 0;
    }
    let target_run = runs
        .iter()
        .find(|r| visual_x >= r.visual_x_start && visual_x <= r.visual_x_end)
        .or_else(|| runs.last());
    let Some(run) = target_run else {
        return 0;
    };
    let local_offset = match run.direction {
        TextDirection::Ltr => (visual_x - run.visual_x_start).max(0.0),
        TextDirection::Rtl => (run.visual_x_end - visual_x).max(0.0),
    };
    let mut acc = 0.0_f32;
    let mut pos = run.byte_start;
    while pos < run.byte_end {
        let next = next_grapheme_boundary(line, pos).min(run.byte_end);
        let w = grapheme_width(&line[pos..next], base_advance);
        if local_offset < acc + w * 0.5 {
            return pos;
        }
        acc += w;
        pos = next;
    }
    prev_grapheme_boundary(line, run.byte_end).max(run.byte_end)
}

/// Computes visual `(x_start, x_end)` highlight spans for logical byte selection `(sel_start, sel_end)`.
pub fn selection_visual_spans(
    line: &str,
    sel_start: usize,
    sel_end: usize,
    base_advance: f32,
) -> Vec<(f32, f32)> {
    let (start, end) = if sel_start <= sel_end {
        (sel_start.min(line.len()), sel_end.min(line.len()))
    } else {
        (sel_end.min(line.len()), sel_start.min(line.len()))
    };
    if start == end {
        return Vec::new();
    }
    let runs = layout_bidi_line(line, base_advance);
    let mut spans = Vec::new();
    for run in &runs {
        let s = start.max(run.byte_start);
        let e = end.min(run.byte_end);
        if s >= e {
            continue;
        }
        let pre = measure_slice_width(&line[run.byte_start..s], base_advance);
        let seg = measure_slice_width(&line[s..e], base_advance);
        let (x0, x1) = match run.direction {
            TextDirection::Ltr => (run.visual_x_start + pre, run.visual_x_start + pre + seg),
            TextDirection::Rtl => (
                (run.visual_x_end - pre - seg).max(run.visual_x_start),
                (run.visual_x_end - pre).max(run.visual_x_start),
            ),
        };
        if x1 > x0 {
            spans.push((x0, x1));
        }
    }
    spans
}

fn measure_slice_width(slice: &str, base_advance: f32) -> f32 {
    let mut total = 0.0_f32;
    let mut pos = 0usize;
    while pos < slice.len() {
        let next = next_grapheme_boundary(slice, pos);
        total += grapheme_width(&slice[pos..next], base_advance);
        pos = next;
    }
    total
}
