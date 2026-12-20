//! Main files workbench view: KPI metrics, language distribution bar, filter controls, and
//! virtualized `DataTable` with context actions.

use std::rc::Rc;

use ironside_core::component::WidgetNode;
use ironside_core::style::{FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style};
use ironside_widget::{
    Checkbox, ContextMenuItem, DataTable, ProgressSegment, SegmentedProgressBar, Select,
    SelectOption, TextInput, current_theme_tokens,
};

use crate::scanner::{format_bytes, language_color};
use crate::state::PilotState;
use crate::theme::{badge, card, hstack, key, kpi_card, muted, subtle_button, title};

pub fn build_files_view(st: &Rc<PilotState>, table_height: f32) -> WidgetNode {
    let t = current_theme_tokens();
    let snap = st.snapshot.get();
    let max_lines = st.max_lines_usize();
    let oversized = snap.oversized_count(max_lines);
    let cache_bytes: u64 = snap.cleanup_candidates.iter().map(|c| c.size_bytes).sum();

    let kpis = hstack(
        vec![
            kpi_card(
                "真实文件",
                snap.files.len().to_string(),
                format!("跳过 {} 个缓存/版本目录", snap.skipped_dirs),
                t.accent_primary,
            ),
            kpi_card(
                "代码行数",
                snap.total_lines.to_string(),
                format!("总体积 {}", format_bytes(snap.total_bytes)),
                t.status_success,
            ),
            kpi_card(
                "超标源文件",
                oversized.to_string(),
                format!("阈值 > {max_lines} 行"),
                if oversized > 0 {
                    t.status_warning
                } else {
                    t.status_success
                },
            ),
            kpi_card(
                "构建缓存体积",
                format_bytes(cache_bytes),
                format!("{} 个候选目录", snap.cleanup_candidates.len()),
                t.text_title,
            ),
        ],
        8.0,
    );

    let segments: Vec<ProgressSegment> = snap
        .languages
        .iter()
        .take(6)
        .map(|stat| {
            ProgressSegment::new(stat.share.max(0.08)).with_color(language_color(&stat.language))
        })
        .collect();
    let lang_badges: Vec<WidgetNode> = snap
        .languages
        .iter()
        .take(6)
        .map(|stat| {
            badge(
                format!(
                    "{} {:.1}% ({})",
                    stat.language,
                    stat.share * 100.0,
                    stat.files
                ),
                language_color(&stat.language),
            )
        })
        .collect();
    let lang_card = card(
        vec![
            hstack(
                vec![
                    title("语言体量分布", 13.5),
                    muted(if st.scanning.get() {
                        "正在后台刷新扫描...".to_string()
                    } else {
                        format!("共识别 {} 类文件", snap.languages.len())
                    }),
                ],
                10.0,
            ),
            WidgetNode::component(
                SegmentedProgressBar::new(segments)
                    .width(560.0)
                    .height(10.0)
                    .label("语言分布")
                    .semantic_key(key("pilot/lang/bar")),
            ),
            hstack(lang_badges, 6.0),
        ],
        6.0,
    );

    let mut lang_options = vec![SelectOption::new("all", "全部语言")];
    for stat in snap.languages.iter().take(12) {
        lang_options.push(SelectOption::new(
            stat.language.clone(),
            format!("{} ({})", stat.language, stat.files),
        ));
    }

    let filter_bar = hstack(
        vec![
            WidgetNode::component(
                TextInput::new(st.path_filter.clone())
                    .placeholder("按路径筛选（如 crates/ui 或 .rs）")
                    .width(240.0)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("pilot/filter/path")),
            ),
            WidgetNode::component(
                Select::new(lang_options, st.language_filter.clone())
                    .width(150.0)
                    .semantic_key(key("pilot/filter/lang")),
            ),
            WidgetNode::component(
                Checkbox::new(format!("仅超标(>{max_lines})"), st.only_oversized.clone())
                    .semantic_key(key("pilot/filter/oversized")),
            ),
            {
                let s = Rc::clone(st);
                subtle_button("查看选中源码", "pilot/files/inspect", move || {
                    if let Some(first) = s.table_state.get().selected_rows.iter().next().cloned() {
                        s.inspect_path(&first);
                    }
                })
            },
        ],
        8.0,
    );

    let queue = st.cleanup_queue.get();
    let filtered = st.filtered_files();
    let matched_count = filtered.len();
    let rows: Vec<_> = filtered
        .iter()
        .map(|f| f.to_table_row(max_lines, queue.contains(&f.rel_path)))
        .collect();

    let s_ctx = Rc::clone(st);
    let table = DataTable::new(
        rows,
        st.table_state.clone(),
        28.0,
        (table_height - 230.0).max(180.0),
    )
    .scroll_y(st.table_scroll.clone())
    .semantic_key(key("pilot/files/table"))
    .context_menu_items(vec![
        ContextMenuItem::new("inspect", "预览源码"),
        ContextMenuItem::new("copy-path", "复制相对路径"),
        ContextMenuItem::new("stage-cleanup", "加入清理队列"),
        ContextMenuItem::new("open-dir", "在系统文件管理器打开"),
    ])
    .on_context_action(move |action, row_id| match action.as_str() {
        "inspect" => s_ctx.inspect_path(&row_id),
        "copy-path" => {
            s_ctx.clipboard.write_text(&row_id);
            s_ctx.status.set(format!("已复制路径：{row_id}"));
        }
        "stage-cleanup" => s_ctx.stage_cleanup(row_id),
        "open-dir" => s_ctx.open_in_file_manager(&row_id),
        _ => {}
    });

    WidgetNode::container(vec![
        kpis,
        lang_card,
        filter_bar,
        muted(format!(
            "当前匹配 {matched_count} / {} 个文件（右键任意行可预览源码、复制路径或加入清理队列）",
            snap.files.len()
        )),
        WidgetNode::component(table),
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            main_align: FlexAlign::Start,
            cross_align: FlexAlign::Stretch,
            gap: 8.0,
        })),
        flex_grow: Some(1.0),
        ..Style::default()
    })
}
