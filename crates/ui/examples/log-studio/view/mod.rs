//! Main shell for `log-studio`: live-tail toolbar, severity distribution bar, multi-axis filter
//! bar, virtualized log DataTable, right-hand structured Inspector, and incident report modal/window.

mod inspector;

use std::path::PathBuf;
use std::rc::Rc;

use ironside_core::component::{
    BuildContext, Component, DropPayload, Event, EventPropagation, ExternalDropKind, WidgetNode,
};
use ironside_core::geometry::Insets;
use ironside_core::style::{FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style};
use ironside_widget::{
    Button, Checkbox, ContextMenuItem, DataTable, ProgressSegment, SegmentedProgressBar, Select,
    SelectOption, SelectableText, Switch, TextInput, ThemeMode, current_theme_tokens,
    set_theme_mode,
};

use crate::parser::{LogLevel, compute_stats};
use crate::state::StudioState;
use crate::theme::{
    badge, card, divider, hstack, hstack_stretch, key, modal, muted, subtle_button, title, vstack,
};

pub struct StudioRoot {
    pub state: Rc<StudioState>,
    pub table_height: f32,
}

impl Component for StudioRoot {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let st = &self.state;
        let t = current_theme_tokens();

        let drop_st = Rc::clone(st);
        ctx.on_event(move |ev| {
            let Event::ExternalDrop(drop) = ev else {
                return EventPropagation::Continue;
            };
            let ExternalDropKind::Drop {
                payload: DropPayload::Files(files),
                ..
            } = &drop.kind
            else {
                return EventPropagation::Continue;
            };
            if let Some(first) = files.first() {
                drop_st.load_file(PathBuf::from(&first.name));
                return EventPropagation::Stop;
            }
            EventPropagation::Continue
        });

        let top = build_top_bar(st);
        let summary = build_stats_and_filters(st);
        let table_pane = build_log_table(st, self.table_height);
        let insp = inspector::build_inspector(st);

        let middle = hstack_stretch(vec![table_pane, insp], 12.0);
        let footer = hstack(
            vec![
                muted(format!("状态：{}", st.status.get())),
                badge(
                    format!("书签 {} 条", st.bookmarks.get().len()),
                    t.accent_primary,
                ),
            ],
            10.0,
        );

        let mut children = vec![top, divider(), summary, middle, divider(), footer];
        if st.report_modal_open.get() {
            children.push(build_report_modal(st));
        }

        WidgetNode::container(children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                main_align: FlexAlign::Start,
                cross_align: FlexAlign::Stretch,
                gap: 8.0,
            })),
            padding: Some(Insets::all(12.0)),
            background_color: Some(t.surface_canvas),
            ..Style::default()
        })
    }
}

fn build_top_bar(st: &Rc<StudioState>) -> WidgetNode {
    let t = current_theme_tokens();
    let file_label = st
        .file_path
        .get()
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("log")
        .to_string();

    let s_open = Rc::clone(st);
    let s_tail = Rc::clone(st);
    let s_probe = Rc::clone(st);
    let s_report = Rc::clone(st);
    let s_pop = Rc::clone(st);

    let left = hstack(
        vec![
            title("Log Studio · 取证与审计分析台", 16.5),
            badge(file_label, t.text_primary),
            WidgetNode::component(
                Switch::new("Live Tail", st.live_tail.clone())
                    .semantic_key(key("studio/top/live-tail")),
            ),
        ],
        8.0,
    );

    let right = hstack(
        vec![
            subtle_button("打开日志…", "studio/top/open", move || {
                if let Some(cb) = s_open.host.borrow().pick_file.clone() {
                    cb();
                } else {
                    s_open.status.set("当前宿主不支持文件选择弹窗".to_string());
                }
            }),
            subtle_button("拉取增量", "studio/top/poll", move || {
                let n = s_tail.poll_tail_delta();
                if n == 0 {
                    s_tail.status.set("文件无新增行".to_string());
                }
            }),
            subtle_button("写入探针行", "studio/top/probe", move || {
                s_probe.append_live_probe_line();
            }),
            WidgetNode::component(
                Button::new("复盘报告")
                    .semantic_key(key("studio/top/report"))
                    .on_click(move || {
                        let _ = s_report.generate_incident_report();
                        s_report.report_modal_open.set(true);
                    }),
            ),
            subtle_button("独立复盘窗", "studio/top/popout", move || {
                let _ = s_pop.generate_incident_report();
                if let Some(cb) = s_pop.host.borrow().open_report_window.clone() {
                    cb();
                } else {
                    s_pop.report_modal_open.set(true);
                }
            }),
            subtle_button("浅色", "studio/theme/light", || {
                set_theme_mode(ThemeMode::Light)
            }),
            subtle_button("深色", "studio/theme/dark", || {
                set_theme_mode(ThemeMode::Dark)
            }),
        ],
        6.0,
    );

    WidgetNode::container(vec![left, right]).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            main_align: FlexAlign::SpaceBetween,
            cross_align: FlexAlign::Center,
            gap: 10.0,
        })),
        ..Style::default()
    })
}

fn build_stats_and_filters(st: &Rc<StudioState>) -> WidgetNode {
    let entries = st.entries.get();
    let stats = compute_stats(&entries);
    let denom = stats.total.max(1) as f32;
    let segments = vec![
        ProgressSegment::new((stats.errors as f32 / denom).max(0.04))
            .with_color(LogLevel::Error.color()),
        ProgressSegment::new((stats.warns as f32 / denom).max(0.04))
            .with_color(LogLevel::Warn.color()),
        ProgressSegment::new((stats.infos as f32 / denom).max(0.04))
            .with_color(LogLevel::Info.color()),
        ProgressSegment::new(((stats.debugs + stats.traces) as f32 / denom).max(0.04))
            .with_color(LogLevel::Debug.color()),
    ];

    let mut source_opts = vec![SelectOption::new("all", "全部来源")];
    for s in st.distinct_sources().into_iter().take(20) {
        source_opts.push(SelectOption::new(s.clone(), s));
    }

    let stats_row = hstack(
        vec![
            badge(
                format!("总计 {}", stats.total),
                current_theme_tokens().text_title,
            ),
            badge(format!("ERROR {}", stats.errors), LogLevel::Error.color()),
            badge(format!("WARN {}", stats.warns), LogLevel::Warn.color()),
            badge(format!("INFO {}", stats.infos), LogLevel::Info.color()),
            badge(
                format!("DEBUG {}", stats.debugs + stats.traces),
                LogLevel::Debug.color(),
            ),
            badge(
                format!("ActionLog {}", stats.action_entries),
                current_theme_tokens().accent_primary,
            ),
            WidgetNode::component(
                SegmentedProgressBar::new(segments)
                    .width(280.0)
                    .height(10.0)
                    .label("日志级别占比"),
            ),
        ],
        8.0,
    );

    let filter_row = hstack(
        vec![
            WidgetNode::component(
                TextInput::new(st.keyword_editor.clone())
                    .placeholder("关键字 / JSON 字段值过滤...")
                    .width(260.0)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("studio/filter/keyword")),
            ),
            WidgetNode::component(
                Select::new(source_opts, st.source_filter.clone())
                    .width(160.0)
                    .semantic_key(key("studio/filter/source")),
            ),
            WidgetNode::component(Checkbox::new("ERROR", st.show_error.clone())),
            WidgetNode::component(Checkbox::new("WARN", st.show_warn.clone())),
            WidgetNode::component(Checkbox::new("INFO", st.show_info.clone())),
            WidgetNode::component(Checkbox::new("DEBUG", st.show_debug.clone())),
            WidgetNode::component(
                Checkbox::new("仅看书签", st.only_bookmarked.clone())
                    .semantic_key(key("studio/filter/bookmarked")),
            ),
        ],
        8.0,
    );

    card(vec![stats_row, filter_row], 8.0)
}

fn build_log_table(st: &Rc<StudioState>, table_height: f32) -> WidgetNode {
    let filtered = st.filtered_entries();
    let total = filtered.len();
    let bms = st.bookmarks.get();
    let rows: Vec<_> = filtered
        .iter()
        .map(|e| e.to_table_row(bms.contains_key(&e.line_no)))
        .collect();

    let s_insp = Rc::clone(st);
    let s_bm = Rc::clone(st);
    let toolbar = hstack(
        vec![
            subtle_button("检视选中行", "studio/table/inspect", move || {
                if let Some(first) = s_insp.table_state.get().selected_rows.iter().next()
                    && let Ok(ln) = first.parse::<usize>()
                {
                    s_insp.inspect_line(ln);
                }
            }),
            subtle_button("切换选中书签", "studio/table/bookmark", move || {
                if let Some(first) = s_bm.table_state.get().selected_rows.iter().next()
                    && let Ok(ln) = first.parse::<usize>()
                {
                    s_bm.toggle_bookmark(ln);
                }
            }),
            muted(format!(
                "匹配 {total} 条日志（右键任意行可检视 JSON 树、打书签、按来源筛选或复制原文）"
            )),
        ],
        8.0,
    );

    let s_ctx = Rc::clone(st);
    let table = DataTable::new(
        rows,
        st.table_state.clone(),
        26.0,
        (table_height - 190.0).max(200.0),
    )
    .scroll_y(st.table_scroll.clone())
    .semantic_key(key("studio/table"))
    .context_menu_items(vec![
        ContextMenuItem::new("inspect", "检视 JSON / 上下文"),
        ContextMenuItem::new("bookmark", "添加 / 取消书签"),
        ContextMenuItem::new("filter-source", "仅看此来源"),
        ContextMenuItem::new("copy-raw", "复制原始日志行"),
        ContextMenuItem::new("copy-json", "复制格式化 JSON"),
    ])
    .on_context_action(move |action, row_id| {
        let Ok(ln) = row_id.parse::<usize>() else {
            return;
        };
        match action.as_str() {
            "inspect" => s_ctx.inspect_line(ln),
            "bookmark" => s_ctx.toggle_bookmark(ln),
            "filter-source" => {
                if let Some(e) = s_ctx.entries.get().into_iter().find(|e| e.line_no == ln) {
                    s_ctx.source_filter.set(e.source);
                }
            }
            "copy-raw" => {
                if let Some(e) = s_ctx.entries.get().into_iter().find(|e| e.line_no == ln) {
                    s_ctx.clipboard.write_text(&e.raw);
                    s_ctx.status.set(format!("已复制第 {ln} 行原文"));
                }
            }
            "copy-json" => {
                if let Some(e) = s_ctx.entries.get().into_iter().find(|e| e.line_no == ln) {
                    let out = e
                        .json_fields
                        .as_ref()
                        .and_then(|v| serde_json::to_string_pretty(v).ok())
                        .unwrap_or(e.raw);
                    s_ctx.clipboard.write_text(&out);
                    s_ctx.status.set(format!("已复制第 {ln} 行格式化内容"));
                }
            }
            _ => {}
        }
    });

    WidgetNode::container(vec![toolbar, WidgetNode::component(table)]).with_style(Style {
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

fn build_report_modal(st: &Rc<StudioState>) -> WidgetNode {
    let md = st.report_markdown.get();
    let s_copy = Rc::clone(st);
    let s_save = Rc::clone(st);
    let s_close = Rc::clone(st);
    let md_copy = md.clone();
    let md_save = md.clone();

    modal(
        "故障取证与审计复盘报告（Markdown）",
        660.0,
        vec![
            WidgetNode::component(
                SelectableText::new(md)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("studio/report/body")),
            ),
            hstack(
                vec![
                    subtle_button("复制报告", "studio/report/copy", move || {
                        s_copy.clipboard.write_text(&md_copy);
                        s_copy.status.set("已复制复盘报告到剪贴板".to_string());
                    }),
                    WidgetNode::component(
                        Button::new("保存为 Markdown…")
                            .semantic_key(key("studio/report/save"))
                            .on_click(move || {
                                if let Some(cb) = s_save.host.borrow().save_report.clone() {
                                    cb(md_save.clone());
                                } else {
                                    s_save.status.set("当前宿主不支持文件保存弹窗".to_string());
                                }
                            }),
                    ),
                    subtle_button("关闭", "studio/report/close", move || {
                        s_close.report_modal_open.set(false);
                    }),
                ],
                8.0,
            ),
        ],
    )
}

/// Independent child window showing the generated incident report.
pub struct IncidentReportWindow {
    pub state: Rc<StudioState>,
}

impl Component for IncidentReportWindow {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let t = current_theme_tokens();
        let md = self.state.report_markdown.get();
        let s_refresh = Rc::clone(&self.state);
        let s_copy = Rc::clone(&self.state);
        let md_copy = md.clone();

        vstack(
            vec![
                hstack(
                    vec![
                        title("独立事故复盘窗", 15.5),
                        subtle_button("刷新", "studio/child/refresh", move || {
                            let _ = s_refresh.generate_incident_report();
                        }),
                        subtle_button("复制全文", "studio/child/copy", move || {
                            s_copy.clipboard.write_text(&md_copy);
                        }),
                    ],
                    8.0,
                ),
                divider(),
                WidgetNode::component(
                    SelectableText::new(if md.is_empty() {
                        "点击「刷新」生成最新事故复盘报告。".to_string()
                    } else {
                        md
                    })
                    .clipboard(std::sync::Arc::clone(&self.state.clipboard)),
                ),
            ],
            10.0,
        )
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 10.0,
                ..FlexLayout::default()
            })),
            padding: Some(Insets::all(14.0)),
            background_color: Some(t.surface_canvas),
            ..Style::default()
        })
    }
}
