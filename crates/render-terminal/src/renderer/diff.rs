//! Double-buffered minimal ANSI diff encoder with DEC Mode 2026 synchronized output framing
//! and DECSCUSR hardware cursor synchronization.

use std::fmt::Write as _;

use ironside_core::style::{CaretShape, Color, TextModifiers};
use unicode_width::UnicodeWidthChar;

use crate::cell::CellBuffer;
use crate::color::{
    ANSI_BSU, ANSI_ESU, ANSI_RESET, TerminalColorMode, encode_cursor_shape, write_sgr_transition,
};

const ANSI_CURSOR_HIDE: &str = "\x1b[?25l";
const ANSI_CURSOR_SHOW: &str = "\x1b[?25h";

/// Hardware terminal cursor position and shape resolved for the current frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalCursor {
    pub col: u16,
    pub row: u16,
    pub shape: CaretShape,
}

/// Encodes either a full frame (when `previous` is absent or resized) or a minimal ANSI diff
/// against `previous`, optionally anchored at `origin_row` (for inline viewports) and wrapped in
/// DEC Mode 2026 synchronized output markers (`BSU`/`ESU`).
///
/// Returns an empty string when no cells and no cursor state changed.
#[allow(clippy::too_many_arguments)]
pub(super) fn encode_diff_frame(
    current: &CellBuffer,
    previous: Option<&CellBuffer>,
    cursor: Option<TerminalCursor>,
    prev_cursor: Option<TerminalCursor>,
    mode: TerminalColorMode,
    origin_row: u16,
    synchronized: bool,
) -> String {
    let full_redraw = previous
        .is_none_or(|prev| prev.width() != current.width() || prev.height() != current.height());

    let mut body = String::new();
    let mut dirty = false;

    if full_redraw {
        dirty = true;
        body.push_str(ANSI_CURSOR_HIDE);
        encode_full_rows(&mut body, current, mode, origin_row);
    } else if let Some(prev) = previous {
        let patches = current.diff(prev);
        if !patches.is_empty() {
            dirty = true;
            // Hide cursor during multi-cell writes when it was visible to avoid cursor flicker.
            if prev_cursor.is_some() {
                body.push_str(ANSI_CURSOR_HIDE);
            }
            encode_patches(&mut body, &patches, mode, origin_row);
        }
    }

    let cursor_changed = full_redraw || cursor != prev_cursor || (dirty && cursor.is_some());
    if cursor_changed {
        dirty = true;
        match cursor {
            Some(c) => {
                let target_row = origin_row.saturating_add(c.row).saturating_add(1);
                let target_col = c.col.saturating_add(1);
                body.push_str(encode_cursor_shape(c.shape));
                let _ = write!(body, "\x1b[{target_row};{target_col}H");
                body.push_str(ANSI_CURSOR_SHOW);
            }
            None => {
                if !full_redraw {
                    body.push_str(ANSI_CURSOR_HIDE);
                }
            }
        }
    }

    if !dirty {
        return String::new();
    }

    if synchronized {
        let mut out = String::with_capacity(ANSI_BSU.len() + body.len() + ANSI_ESU.len());
        out.push_str(ANSI_BSU);
        out.push_str(&body);
        out.push_str(ANSI_ESU);
        out
    } else {
        body
    }
}

fn encode_full_rows(
    out: &mut String,
    buffer: &CellBuffer,
    mode: TerminalColorMode,
    origin_row: u16,
) {
    let width = buffer.width();
    let height = buffer.height();
    let mut active_fg: Option<Color> = None;
    let mut active_bg: Option<Color> = None;
    let mut active_mods = TextModifiers::NONE;

    for row in 0..height {
        let term_row = usize::from(origin_row) + row + 1;
        let _ = write!(out, "\x1b[{term_row};1H");
        for col in 0..width {
            let Some(cell) = buffer.get(col, row) else {
                continue;
            };
            if cell.continuation {
                continue;
            }
            write_sgr_transition(
                out,
                &mut active_fg,
                &mut active_bg,
                &mut active_mods,
                cell.fg,
                cell.bg,
                cell.modifiers,
                mode,
            );
            cell.write_grapheme(out);
        }
    }

    if active_fg.is_some() || active_bg.is_some() || !active_mods.is_empty() {
        out.push_str(ANSI_RESET);
    }
}

fn encode_patches(
    out: &mut String,
    patches: &[crate::cell::CellPatch],
    mode: TerminalColorMode,
    origin_row: u16,
) {
    let mut active_fg: Option<Color> = None;
    let mut active_bg: Option<Color> = None;
    let mut active_mods = TextModifiers::NONE;
    let mut cursor_pos: Option<(usize, usize)> = None;

    for patch in patches {
        let need_move = cursor_pos != Some((patch.col, patch.row));
        if need_move {
            let term_row = usize::from(origin_row) + patch.row + 1;
            let term_col = patch.col + 1;
            let _ = write!(out, "\x1b[{term_row};{term_col}H");
        }

        write_sgr_transition(
            out,
            &mut active_fg,
            &mut active_bg,
            &mut active_mods,
            patch.cell.fg,
            patch.cell.bg,
            patch.cell.modifiers,
            mode,
        );
        patch.cell.write_grapheme(out);

        let advance = UnicodeWidthChar::width(patch.cell.ch).unwrap_or(1).max(1);
        cursor_pos = Some((patch.col + advance, patch.row));
    }

    if active_fg.is_some() || active_bg.is_some() || !active_mods.is_empty() {
        out.push_str(ANSI_RESET);
    }
}
