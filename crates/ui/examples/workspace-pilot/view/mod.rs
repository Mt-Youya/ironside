//! Root layout shell for `workspace-pilot`: top command bar, sidebar + TreeView, main workbench,
//! right-hand source inspector, and Markdown report modal.

mod inspector;
mod panels;
mod workbench;

use std::path::PathBuf;
use std::rc::Rc;

use ironside_core::component::{
    BuildContext, Component, DropPayload, Event, EventPropagation, ExternalDropKind, WidgetNode,
};
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderStyle, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style,
};
use ironside_widget::{
    Button, SelectableText, ThemeMode, TreeView, current_theme_tokens, set_theme_mode,
};

use crate::state::{PilotState, PilotTab};
use crate::theme::{
    badge, body, divider, hstack, hstack_stretch, key, modal, muted, nav_button, subtle_button,
    title, vstack,
};

pub struct PilotRoot {
    pub state: Rc<PilotState>,
    pub table_height: f32,
}

impl Component for PilotRoot {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let st = &self.state;
        let t = current_theme_tokens();

        let drop_st = Rc::clone(st);
        ctx.on_event(move |ev| {
            let Event::ExternalDrop(drop) = ev else {
                return EventPropagation::Continue;
            };
            let ExternalDropKind::Drop { payload, .. } = &drop.kind else {
                return EventPropagation::Continue;
            };
            if let DropPayload::Files(files) = payload
                && let Some(first) = files.first()
            {
                let path = PathBuf::from(&first.name);
                if path.is_dir() {
                    drop_st.request_rescan(path);
                } else if let Some(parent) = path.parent() {
                    drop_st.request_rescan(parent.to_path_buf());
                }
                return EventPropagation::Stop;
            }
            EventPropagation::Continue
        });

        let top_bar = build_top_bar(st);
        let sidebar = build_sidebar(st, (self.table_height - 140.0).max(160.0));
        let main_pane = match st.active_tab.get() {
            PilotTab::Files => workbench::build_files_view(st, self.table_height),
            PilotTab::Search => panels::build_search_view(st),
            PilotTab::Health => panels::build_health_view(st),
            PilotTab::Cleanup => panels::build_cleanup_view(st),
            PilotTab::Approvals => panels::build_approvals_view(st),
        };
        let inspector_pane = inspector::build_inspector(st);

        let middle = hstack_stretch(vec![sidebar, main_pane, inspector_pane], 12.0);
        let footer = hstack(
            vec![
                muted(format!("状态：{}", st.status.get())),
                badge(
                    format!("Action Log {} 条", st.action_log.get().len()),
                    t.text_muted,
                ),
            ],
            12.0,
        );

        let mut children = vec![top_bar, divider(), middle, divider(), footer];
        if st.report_modal_open.get() {
            children.push(build_report_modal(st));
        }

        WidgetNode::container(children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                main_align: FlexAlign::Start,
                cross_align: FlexAlign::Stretch,
                gap: 10.0,
            })),
            padding: Some(Insets::all(12.0)),
            background_color: Some(t.surface_canvas),
            ..Style::default()
        })
    }
}

fn build_top_bar(st: &Rc<PilotState>) -> WidgetNode {
    let t = current_theme_tokens();
    let root_label = st.root_path.get().display().to_string();
    let pending = st.pending_approval_count();

    let s_pick = Rc::clone(st);
    let s_rescan = Rc::clone(st);
    let s_report = Rc::clone(st);
    let s_win = Rc::clone(st);

    let mut left_items = vec![
        title("Workspace Pilot", 17.0),
        badge(root_label, t.text_primary),
    ];
    if pending > 0 {
        left_items.push(badge(format!("待审批 {pending}"), t.status_warning));
    }

    let actions = hstack(
        vec![
            subtle_button("选择目录…", "pilot/top/pick", move || {
                if let Some(cb) = s_pick.host.borrow().pick_folder.clone() {
                    cb();
                } else {
                    s_pick.status.set("当前宿主不支持目录选择弹窗".to_string());
                }
            }),
            subtle_button("重新扫描", "pilot/top/rescan", move || {
                s_rescan.request_rescan(s_rescan.root_path.get());
            }),
            WidgetNode::component(
                Button::new("巡检报告")
                    .semantic_key(key("pilot/top/report"))
                    .on_click(move || {
                        let _ = s_report.generate_report();
                        s_report.report_modal_open.set(true);
                    }),
            ),
            subtle_button("独立报告窗", "pilot/top/popout", move || {
                let _ = s_win.generate_report();
                if let Some(cb) = s_win.host.borrow().open_report_window.clone() {
                    cb();
                } else {
                    s_win.report_modal_open.set(true);
                }
            }),
            subtle_button("浅色", "pilot/theme/light", || {
                set_theme_mode(ThemeMode::Light)
            }),
            subtle_button("深色", "pilot/theme/dark", || {
                set_theme_mode(ThemeMode::Dark)
            }),
            subtle_button("系统", "pilot/theme/system", || {
                set_theme_mode(ThemeMode::System)
            }),
        ],
        6.0,
    );

    WidgetNode::container(vec![hstack(left_items, 8.0), actions]).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            main_align: FlexAlign::SpaceBetween,
            cross_align: FlexAlign::Center,
            gap: 12.0,
        })),
        ..Style::default()
    })
}

fn build_sidebar(st: &Rc<PilotState>, tree_height: f32) -> WidgetNode {
    let t = current_theme_tokens();
    let active = st.active_tab.get();
    let snap = st.snapshot.get();
    let max_lines = st.max_lines_usize();
    let over_cnt = snap.oversized_count(max_lines);
    let queue_cnt = st.cleanup_queue.get().len();
    let pending_cnt = st.pending_approval_count();

    let tab_btn = |tab: PilotTab, label: String, sem: &'static str| {
        let s = Rc::clone(st);
        nav_button(label, sem, active == tab, move || s.active_tab.set(tab))
    };

    let nav = vstack(
        vec![
            tab_btn(
                PilotTab::Files,
                format!("文件总览 ({})", snap.files.len()),
                "pilot/nav/files",
            ),
            tab_btn(
                PilotTab::Search,
                format!("全文检索 ({})", st.search_results.get().len()),
                "pilot/nav/search",
            ),
            tab_btn(
                PilotTab::Health,
                format!("规范巡检 ({over_cnt})"),
                "pilot/nav/health",
            ),
            tab_btn(
                PilotTab::Cleanup,
                format!("清理队列 ({queue_cnt})"),
                "pilot/nav/cleanup",
            ),
            tab_btn(
                PilotTab::Approvals,
                format!("Agent 审批 ({pending_cnt})"),
                "pilot/nav/approvals",
            ),
        ],
        6.0,
    );

    let s_clear = Rc::clone(st);
    let checked_cnt = st.tree_state.get().checked_leaves.len();
    let tree_header = hstack(
        vec![
            muted(if checked_cnt == 0 {
                "目录树过滤（勾选联动）".to_string()
            } else {
                format!("已勾选 {checked_cnt} 项")
            }),
            subtle_button("重置", "pilot/tree/clear", move || {
                let mut ts = s_clear.tree_state.get();
                ts.checked_leaves.clear();
                s_clear.tree_state.set(ts);
            }),
        ],
        6.0,
    );

    let tree = TreeView::new(
        st.tree_nodes.get(),
        st.tree_state.clone(),
        24.0,
        tree_height,
    )
    .scroll_y(st.tree_scroll.clone())
    .width(236.0)
    .semantic_key(key("pilot/tree"));

    WidgetNode::container(vec![
        nav,
        divider(),
        tree_header,
        WidgetNode::component(tree),
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 8.0,
            ..FlexLayout::default()
        })),
        width: Some(256.0),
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

fn build_report_modal(st: &Rc<PilotState>) -> WidgetNode {
    let md = st.report_markdown.get();
    let s_copy = Rc::clone(st);
    let s_save = Rc::clone(st);
    let s_close = Rc::clone(st);
    let md_copy = md.clone();
    let md_save = md.clone();

    modal(
        "工程规范巡检与体积分析报告（Markdown）",
        680.0,
        vec![
            WidgetNode::component(
                SelectableText::new(md)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("pilot/report/body")),
            ),
            hstack(
                vec![
                    subtle_button("复制 Markdown", "pilot/report/copy", move || {
                        s_copy.clipboard.write_text(&md_copy);
                        s_copy
                            .status
                            .set("已复制 Markdown 报告到剪贴板".to_string());
                    }),
                    WidgetNode::component(
                        Button::new("保存为文件…")
                            .semantic_key(key("pilot/report/save"))
                            .on_click(move || {
                                if let Some(cb) = s_save.host.borrow().save_report.clone() {
                                    cb(md_save.clone());
                                } else {
                                    s_save.status.set("当前宿主不支持文件保存弹窗".to_string());
                                }
                            }),
                    ),
                    subtle_button("关闭", "pilot/report/close", move || {
                        s_close.report_modal_open.set(false);
                    }),
                ],
                8.0,
            ),
        ],
    )
}

/// Independent child window showing the generated Markdown audit report.
pub struct ReportChildWindow {
    pub state: Rc<PilotState>,
}

impl Component for ReportChildWindow {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let t = current_theme_tokens();
        let md = self.state.report_markdown.get();
        let s_copy = Rc::clone(&self.state);
        let s_refresh = Rc::clone(&self.state);
        let md_copy = md.clone();

        vstack(
            vec![
                hstack(
                    vec![
                        title("独立审计报告窗", 16.0),
                        subtle_button("刷新报告", "pilot/child/refresh", move || {
                            let _ = s_refresh.generate_report();
                        }),
                        subtle_button("复制全文", "pilot/child/copy", move || {
                            s_copy.clipboard.write_text(&md_copy);
                            s_copy.status.set("已从独立报告窗复制 Markdown".to_string());
                        }),
                    ],
                    8.0,
                ),
                divider(),
                body(format!("工作区：{}", self.state.root_path.get().display())),
                WidgetNode::component(
                    SelectableText::new(if md.is_empty() {
                        "点击「刷新报告」生成最新工作区巡检报告。".to_string()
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
