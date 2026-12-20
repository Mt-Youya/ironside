//! Right-hand file inspector showing metadata, line-budget gauge, and real selectable source code.

use std::rc::Rc;

use ironside_core::component::WidgetNode;
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderStyle, FlexDirection, FlexLayout, LayoutMode, Overflow, Style,
};
use ironside_widget::{CircularProgress, SelectableText, current_theme_tokens};

use crate::scanner::format_bytes;
use crate::state::PilotState;
use crate::theme::{badge, body, divider, hstack, key, muted, subtle_button, title, vstack};

pub fn build_inspector(st: &Rc<PilotState>) -> WidgetNode {
    let t = current_theme_tokens();
    let selected = st.selected_path.get();
    let snap = st.snapshot.get();
    let max_lines = st.max_lines_usize();
    let entry = selected
        .as_deref()
        .and_then(|p| snap.files.iter().find(|f| f.rel_path == p));

    let mut nodes = vec![title("文件源码检查器", 14.5), divider()];

    if let Some(file) = entry {
        let ratio = (file.line_count as f32 / max_lines.max(1) as f32).clamp(0.0, 1.0);
        let ring_color = if file.is_oversized(max_lines) {
            t.status_warning
        } else {
            t.status_success
        };
        let path_copy = file.rel_path.clone();
        let path_open = file.rel_path.clone();
        let s_copy = Rc::clone(st);
        let s_open = Rc::clone(st);

        nodes.push(hstack(
            vec![
                WidgetNode::component(
                    CircularProgress::new(ratio)
                        .size(40.0)
                        .stroke_width(4.0)
                        .fill_color(ring_color)
                        .label("行数占比"),
                ),
                vstack(
                    vec![
                        body(file.name.clone()),
                        muted(file.rel_path.clone()),
                        hstack(
                            vec![
                                badge(file.language.clone(), t.accent_primary),
                                badge(format!("{} 行", file.line_count), ring_color),
                                badge(format_bytes(file.size_bytes), t.text_muted),
                            ],
                            4.0,
                        ),
                    ],
                    3.0,
                ),
            ],
            10.0,
        ));

        nodes.push(hstack(
            vec![
                subtle_button("复制路径", "pilot/insp/copy-path", move || {
                    s_copy.clipboard.write_text(&path_copy);
                    s_copy.status.set(format!("已复制路径：{path_copy}"));
                }),
                subtle_button("打开所在目录", "pilot/insp/open-dir", move || {
                    s_open.open_in_file_manager(&path_open);
                }),
            ],
            6.0,
        ));
    } else {
        nodes.push(muted("点击表格行或检索结果以预览真实文件内容。"));
    }

    nodes.push(divider());
    nodes.push(
        WidgetNode::container(vec![WidgetNode::component(
            SelectableText::new(st.preview_text.get())
                .clipboard(std::sync::Arc::clone(&st.clipboard))
                .semantic_key(key("pilot/insp/preview")),
        )])
        .with_style(Style {
            padding: Some(Insets::all(8.0)),
            background_color: Some(t.surface_canvas),
            corner_radius: Some(6.0),
            overflow: Some(Overflow::Auto),
            flex_grow: Some(1.0),
            ..Style::default()
        }),
    );

    WidgetNode::container(nodes).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 8.0,
            ..FlexLayout::default()
        })),
        width: Some(340.0),
        padding: Some(Insets::all(10.0)),
        background_color: Some(t.surface_panel),
        corner_radius: Some(8.0),
        border: Some(Border {
            width: 1.0,
            color: t.border_normal,
            style: BorderStyle::Solid,
        }),
        ..Style::default()
    })
}
