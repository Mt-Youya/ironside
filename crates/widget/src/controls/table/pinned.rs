//! Pinned-column dual-axis virtualized table planner & renderer (`ColumnPin`,
//! `PinnedVirtualTable`, ADR-0039 §2).

use std::rc::Rc;

use ironside_core::component::{BuildContext, Component, WidgetNode, WidgetSemantics};
use ironside_core::semantic::{SemanticKey, SemanticRole};
use ironside_core::style::{Border, BorderStyle, Style};
use ironside_reactivity::Signal;

use crate::controls::data::{SelectionModel, visible_row_range};
use crate::ergonomics::{StyledNode, col, row, text};
use crate::theme::current_theme_tokens;

/// Horizontal pinning side for a table column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnPin {
    #[default]
    None,
    Left,
    Right,
}

/// Column definition supporting left/right pinning and explicit logical width.
#[derive(Debug, Clone, PartialEq)]
pub struct PinnedColumnDef {
    pub id: String,
    pub title: String,
    pub width: f32,
    pub pin: ColumnPin,
}

impl PinnedColumnDef {
    pub fn new(id: impl Into<String>, title: impl Into<String>, width: f32) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            width: width.max(32.0),
            pin: ColumnPin::None,
        }
    }

    pub const fn pin(mut self, pin: ColumnPin) -> Self {
        self.pin = pin;
        self
    }
}

/// Dual-axis virtualization window computed for one frame of a pinned-column table.
#[derive(Debug, Clone, PartialEq)]
pub struct DualAxisTableWindow {
    pub left_pinned: Vec<usize>,
    pub visible_center: Vec<usize>,
    pub right_pinned: Vec<usize>,
    pub left_spacer_px: f32,
    pub right_spacer_px: f32,
    pub visible_rows: std::ops::Range<usize>,
    pub top_spacer_px: f32,
    pub bottom_spacer_px: f32,
}

/// Computes which columns (left-pinned, horizontally virtualized center slice, right-pinned) and
/// which vertical rows are mounted inside a viewport without building offscreen cells.
#[allow(clippy::too_many_arguments)]
pub fn compute_dual_axis_window(
    columns: &[PinnedColumnDef],
    row_count: usize,
    row_height: f32,
    viewport_width: f32,
    viewport_height: f32,
    scroll_x: f32,
    scroll_y: f32,
    overscan_rows: usize,
    overscan_cols: usize,
) -> DualAxisTableWindow {
    let mut left_pinned = Vec::new();
    let mut center_cols = Vec::new();
    let mut right_pinned = Vec::new();
    let mut left_w = 0.0f32;
    let mut right_w = 0.0f32;

    for (i, col) in columns.iter().enumerate() {
        match col.pin {
            ColumnPin::Left => {
                left_pinned.push(i);
                left_w += col.width;
            }
            ColumnPin::Right => {
                right_pinned.push(i);
                right_w += col.width;
            }
            ColumnPin::None => center_cols.push(i),
        }
    }

    let center_viewport = (viewport_width - left_w - right_w).max(1.0);
    let sx = scroll_x.max(0.0);
    let sx_end = sx + center_viewport;

    let mut offsets = Vec::with_capacity(center_cols.len());
    let mut acc = 0.0f32;
    for &idx in &center_cols {
        offsets.push((idx, acc, columns[idx].width));
        acc += columns[idx].width;
    }

    let first_vis = offsets
        .iter()
        .position(|&(_, start, w)| start + w > sx)
        .unwrap_or(offsets.len());
    let last_vis = offsets
        .iter()
        .rposition(|&(_, start, _)| start < sx_end)
        .map_or(first_vis, |p| p + 1);

    let start_idx = first_vis.saturating_sub(overscan_cols);
    let end_idx = (last_vis + overscan_cols).min(offsets.len());
    let visible_center: Vec<usize> = offsets[start_idx..end_idx]
        .iter()
        .map(|&(idx, _, _)| idx)
        .collect();
    let left_spacer_px = offsets.get(start_idx).map_or(0.0, |&(_, x, _)| x);
    let visible_end_x = offsets
        .get(end_idx.saturating_sub(1))
        .map_or(left_spacer_px, |&(_, x, w)| x + w);
    let right_spacer_px = (acc - visible_end_x).max(0.0);

    let visible_rows = visible_row_range(
        row_count,
        row_height,
        viewport_height,
        scroll_y,
        overscan_rows,
    );
    let top_spacer_px = (visible_rows.start as f32) * row_height;
    let bottom_spacer_px = (row_count.saturating_sub(visible_rows.end) as f32) * row_height;

    DualAxisTableWindow {
        left_pinned,
        visible_center,
        right_pinned,
        left_spacer_px,
        right_spacer_px,
        visible_rows,
        top_spacer_px,
        bottom_spacer_px,
    }
}

type CellTextFn = Rc<dyn Fn(usize, usize) -> String>;

/// Dual-axis virtualized table component supporting left/right pinned columns and unified
/// [`SelectionModel`] multi-selection.
pub struct PinnedVirtualTable {
    columns: Vec<PinnedColumnDef>,
    row_count: usize,
    row_height: f32,
    viewport_width: f32,
    viewport_height: f32,
    scroll_x: Signal<f32>,
    scroll_y: Signal<f32>,
    selection: Signal<SelectionModel>,
    cell_text: CellTextFn,
}

impl PinnedVirtualTable {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        columns: Vec<PinnedColumnDef>,
        row_count: usize,
        row_height: f32,
        viewport_width: f32,
        viewport_height: f32,
        scroll_x: Signal<f32>,
        scroll_y: Signal<f32>,
        selection: Signal<SelectionModel>,
        cell_text: impl Fn(usize, usize) -> String + 'static,
    ) -> Self {
        Self {
            columns,
            row_count,
            row_height: row_height.max(16.0),
            viewport_width: viewport_width.max(80.0),
            viewport_height: viewport_height.max(40.0),
            scroll_x,
            scroll_y,
            selection,
            cell_text: Rc::new(cell_text),
        }
    }
}

impl Component for PinnedVirtualTable {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let tokens = current_theme_tokens();
        let sx = self.scroll_x.get();
        let sy = self.scroll_y.get();
        let sel = self.selection.get();
        let win = compute_dual_axis_window(
            &self.columns,
            self.row_count,
            self.row_height,
            self.viewport_width,
            self.viewport_height,
            sx,
            sy,
            2,
            1,
        );

        let build_band = |col_indices: &[usize], row_idx: Option<usize>, is_selected: bool| {
            let cells: Vec<WidgetNode> = col_indices
                .iter()
                .map(|&ci| {
                    let cdef = &self.columns[ci];
                    let label = match row_idx {
                        Some(ri) => (self.cell_text)(ri, ci),
                        None => cdef.title.clone(),
                    };
                    let fg = if is_selected {
                        tokens.text_on_accent
                    } else {
                        tokens.text_primary
                    };
                    WidgetNode::container(vec![text(label).text_color(fg).font_size(13.0)])
                        .w(cdef.width)
                        .h(self.row_height)
                        .px(8.0)
                })
                .collect();
            row(cells)
        };

        let header = row([
            build_band(&win.left_pinned, None, false).bg(tokens.surface_panel),
            build_band(&win.visible_center, None, false).bg(tokens.surface_control),
            build_band(&win.right_pinned, None, false).bg(tokens.surface_panel),
        ])
        .border(1.0, tokens.border_normal);

        let mut rows = vec![header];
        for ri in win.visible_rows {
            let is_sel = sel.is_selected(ri);
            let bg = if is_sel {
                tokens.accent_primary
            } else if ri % 2 == 0 {
                tokens.surface_canvas
            } else {
                tokens.surface_panel
            };
            let sel_sig = self.selection.clone();
            let row_node = row([
                build_band(&win.left_pinned, Some(ri), is_sel),
                build_band(&win.visible_center, Some(ri), is_sel),
                build_band(&win.right_pinned, Some(ri), is_sel),
            ])
            .bg(bg)
            .on_click(move || sel_sig.update(|m| m.select_single(ri)))
            .semantics(
                WidgetSemantics::new(
                    SemanticKey::new(format!("table/row/{ri}")).unwrap(),
                    SemanticRole::Row,
                )
                .with_label(format!("Row {ri}")),
            );
            rows.push(row_node);
        }

        col(rows).with_style(Style {
            border: Some(Border {
                width: 1.0,
                color: tokens.border_normal,
                style: BorderStyle::Solid,
            }),
            ..Style::empty()
        })
    }
}
