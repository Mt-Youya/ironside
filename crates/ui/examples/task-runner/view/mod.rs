//! Main shell, sidebar controls, job queue DataTable, and new-job modal for `task-runner`.

mod logs;
mod windows;

pub use windows::{DetachedLogWindow, FloatingHudWindow};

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
    Button, ContextMenuItem, DataTable, NumberInput, ProgressSegment, SegmentedProgressBar, Select,
    SelectOption, Switch, TextInput, ThemeMode, current_theme_tokens, set_theme_mode,
};

use crate::recipe::PipelineRecipe;
use crate::state::RunnerState;
use crate::theme::{
    badge, body, card, danger_button, divider, hstack, hstack_stretch, key, modal, muted,
    nav_button, subtle_button, title, vstack,
};

pub struct RunnerRoot {
    pub state: Rc<RunnerState>,
    pub table_height: f32,
}

impl Component for RunnerRoot {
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
                let path = PathBuf::from(&first.name);
                if path.is_dir() {
                    drop_st.rediscover_jobs(path);
                    return EventPropagation::Stop;
                }
                if path.extension().and_then(|e| e.to_str()) == Some("json")
                    && let Ok(raw) = std::fs::read_to_string(&path)
                    && let Ok(recipe) = PipelineRecipe::from_json(&raw)
                {
                    drop_st.apply_recipe(recipe);
                    return EventPropagation::Stop;
                }
            }
            EventPropagation::Continue
        });

        let top_bar = build_top_bar(st);
        let sidebar = build_sidebar(st);
        let center = build_queue_pane(st, self.table_height);
        let inspector = logs::build_inspector_pane(st);

        let middle = hstack_stretch(vec![sidebar, center, inspector], 12.0);
        let footer = hstack(
            vec![
                muted(format!("状态：{}", st.status.get())),
                badge(
                    format!("工作目录：{}", st.workspace.get().display()),
                    t.text_muted,
                ),
            ],
            10.0,
        );

        let mut children = vec![top_bar, divider(), middle, divider(), footer];
        if st.add_dialog_open.get() {
            children.push(build_add_job_modal(st));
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

fn build_top_bar(st: &Rc<RunnerState>) -> WidgetNode {
    let t = current_theme_tokens();
    let (ok, running, queued, failed, _) = st.queue_counts();
    let pending_approvals = st.pending_approval_count();

    let s_run = Rc::clone(st);
    let s_retry = Rc::clone(st);
    let s_stop = Rc::clone(st);
    let s_add = Rc::clone(st);
    let s_hud = Rc::clone(st);
    let s_pick = Rc::clone(st);

    let mut left = vec![
        title("Task Runner · 并发流水线", 17.0),
        badge(format!("运行 {running} · 排队 {queued}"), t.accent_primary),
        badge(format!("成功 {ok}"), t.status_success),
    ];
    if failed > 0 {
        left.push(badge(format!("失败 {failed}"), t.status_danger));
    }
    if pending_approvals > 0 {
        left.push(badge(
            format!("待审批 {pending_approvals}"),
            t.status_warning,
        ));
    }

    let right = hstack(
        vec![
            WidgetNode::component(
                Button::new("全部运行")
                    .semantic_key(key("runner/top/run-all"))
                    .on_click(move || s_run.run_all_visible(false)),
            ),
            subtle_button(
                "仅跑未完成/失败",
                "runner/top/run-pending",
                move || {
                    s_retry.run_all_visible(true);
                },
            ),
            danger_button("全部停止", "runner/top/stop-all", move || {
                s_stop.cancel_all();
            }),
            subtle_button("新建作业", "runner/top/add", move || {
                s_add.add_dialog_open.set(true);
            }),
            subtle_button("切目录…", "runner/top/pick", move || {
                if let Some(cb) = s_pick.bridge.borrow().pick_workspace.clone() {
                    cb();
                } else {
                    s_pick.status.set("当前宿主不支持目录选择弹窗".to_string());
                }
            }),
            subtle_button("悬浮进度窗", "runner/top/hud", move || {
                if let Some(cb) = s_hud.bridge.borrow().open_hud_window.clone() {
                    cb();
                } else {
                    s_hud.status.set("当前宿主不支持独立子窗口".to_string());
                }
            }),
            subtle_button("浅色", "runner/theme/light", || {
                set_theme_mode(ThemeMode::Light)
            }),
            subtle_button("深色", "runner/theme/dark", || {
                set_theme_mode(ThemeMode::Dark)
            }),
        ],
        6.0,
    );

    WidgetNode::container(vec![hstack(left, 8.0), right]).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            main_align: FlexAlign::SpaceBetween,
            cross_align: FlexAlign::Center,
            gap: 10.0,
        })),
        ..Style::default()
    })
}

fn build_sidebar(st: &Rc<RunnerState>) -> WidgetNode {
    let t = current_theme_tokens();
    let active_group = st.group_filter.get();
    let jobs = st.jobs.get();

    let groups = [
        ("all", "全部作业"),
        ("build", "构建"),
        ("check", "校验"),
        ("test", "测试"),
        ("git", "Git"),
        ("custom", "自定义"),
    ];
    let nav_items: Vec<WidgetNode> = groups
        .into_iter()
        .map(|(id, label)| {
            let count = if id == "all" {
                jobs.len()
            } else {
                jobs.iter().filter(|j| j.group.as_str() == id).count()
            };
            let s = Rc::clone(st);
            nav_button(
                format!("{label} ({count})"),
                &format!("runner/group/{id}"),
                active_group == id,
                move || s.group_filter.set(id.to_string()),
            )
        })
        .collect();

    let (ok, running, queued, failed, idle) = st.queue_counts();
    let total = (ok + running + queued + failed + idle).max(1) as f32;
    let segments = vec![
        ProgressSegment::new((ok as f32 / total).max(0.05)).with_color(t.status_success),
        ProgressSegment::new((running as f32 / total).max(0.05)).with_color(t.accent_primary),
        ProgressSegment::new((queued as f32 / total).max(0.05)).with_color(t.status_warning),
        ProgressSegment::new((failed as f32 / total).max(0.05)).with_color(t.status_danger),
    ];

    let s_apply_conc = Rc::clone(st);
    let s_imp = Rc::clone(st);
    let s_exp = Rc::clone(st);

    let concurrency_card = card(
        vec![
            title("并发与断点续跑", 13.5),
            muted("最大同时运行子进程数（1-8）："),
            WidgetNode::component(
                NumberInput::new(st.max_concurrency.clone(), 1.0, 8.0)
                    .step(1.0)
                    .precision(0)
                    .label("并发数")
                    .semantic_key(key("runner/cfg/concurrency")),
            ),
            WidgetNode::component(
                Switch::new("批量时跳过已完成", st.skip_succeeded.clone())
                    .semantic_key(key("runner/cfg/skip-done")),
            ),
            subtle_button("应用并发策略", "runner/cfg/apply", move || {
                s_apply_conc.sync_concurrency();
                s_apply_conc.status.set(format!(
                    "已同步并发上限为 {}",
                    s_apply_conc.concurrency_usize()
                ));
            }),
        ],
        6.0,
    );

    let recipe_card = card(
        vec![
            title("流水线配方 (.json)", 13.5),
            hstack(
                vec![
                    subtle_button("导入配方…", "runner/recipe/import", move || {
                        if let Some(cb) = s_imp.bridge.borrow().import_recipe.clone() {
                            cb();
                        } else {
                            s_imp.status.set("当前宿主不支持文件选择弹窗".to_string());
                        }
                    }),
                    subtle_button("导出配方…", "runner/recipe/export", move || {
                        if let Ok(json) = s_exp.build_recipe().to_pretty_json() {
                            if let Some(cb) = s_exp.bridge.borrow().export_recipe.clone() {
                                cb(json);
                            } else {
                                s_exp.clipboard.write_text(&json);
                                s_exp.status.set("已复制配方 JSON 到剪贴板".to_string());
                            }
                        }
                    }),
                ],
                6.0,
            ),
        ],
        6.0,
    );

    WidgetNode::container(vec![
        vstack(nav_items, 5.0),
        divider(),
        card(
            vec![
                title("队列状态分布", 13.0),
                WidgetNode::component(
                    SegmentedProgressBar::new(segments)
                        .width(204.0)
                        .height(10.0)
                        .label("队列进度"),
                ),
                muted(format!(
                    "成 {ok} / 跑 {running} / 排 {queued} / 败 {failed}"
                )),
            ],
            5.0,
        ),
        concurrency_card,
        recipe_card,
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 8.0,
            ..FlexLayout::default()
        })),
        width: Some(244.0),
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

fn build_queue_pane(st: &Rc<RunnerState>, table_height: f32) -> WidgetNode {
    let rows = st.table_rows();
    let total = rows.len();
    let selected_ids: Vec<String> = st.table_state.get().selected_rows.iter().cloned().collect();

    let s_run_sel = Rc::clone(st);
    let sel_run = selected_ids.clone();
    let s_stop_sel = Rc::clone(st);
    let sel_stop = selected_ids.clone();
    let s_log_sel = Rc::clone(st);
    let sel_log = selected_ids.clone();
    let s_pop_sel = Rc::clone(st);
    let sel_pop = selected_ids.clone();

    let toolbar = hstack(
        vec![
            subtle_button("运行选中", "runner/queue/run-sel", move || {
                if !sel_run.is_empty() {
                    s_run_sel.run_jobs(&sel_run, false);
                }
            }),
            subtle_button("停止选中", "runner/queue/stop-sel", move || {
                for id in &sel_stop {
                    s_stop_sel.cancel_job(id);
                }
            }),
            subtle_button("聚焦日志", "runner/queue/focus-log", move || {
                if let Some(first) = sel_log.first() {
                    s_log_sel.focused_job_id.set(Some(first.clone()));
                }
            }),
            subtle_button("弹出独立日志窗", "runner/queue/pop-log", move || {
                let target = sel_pop
                    .first()
                    .cloned()
                    .or_else(|| s_pop_sel.focused_job_id.get());
                if let Some(jid) = target {
                    if let Some(cb) = s_pop_sel.bridge.borrow().open_log_window.clone() {
                        cb(jid);
                    } else {
                        s_pop_sel.status.set("当前宿主不支持独立子窗口".to_string());
                    }
                }
            }),
            muted(format!("显示 {total} 项 · 已选 {} 项", selected_ids.len())),
        ],
        6.0,
    );

    let s_ctx = Rc::clone(st);
    let table = DataTable::new(
        rows,
        st.table_state.clone(),
        28.0,
        (table_height - 96.0).max(200.0),
    )
    .scroll_y(st.table_scroll.clone())
    .semantic_key(key("runner/queue/table"))
    .context_menu_items(vec![
        ContextMenuItem::new("run", "立即运行 / 重跑"),
        ContextMenuItem::new("stop", "停止该作业"),
        ContextMenuItem::new("focus", "查看实时日志"),
        ContextMenuItem::new("pop-log", "在独立窗口打开日志"),
        ContextMenuItem::new("copy-cmd", "复制命令行"),
        ContextMenuItem::new("delete", "删除作业"),
    ])
    .on_context_action(move |action, row_id| match action.as_str() {
        "run" => s_ctx.run_jobs(std::slice::from_ref(&row_id), false),
        "stop" => s_ctx.cancel_job(&row_id),
        "focus" => s_ctx.focused_job_id.set(Some(row_id)),
        "pop-log" => {
            if let Some(cb) = s_ctx.bridge.borrow().open_log_window.clone() {
                cb(row_id);
            }
        }
        "copy-cmd" => {
            if let Some(job) = s_ctx.jobs.get().into_iter().find(|j| j.id == row_id) {
                s_ctx.clipboard.write_text(&job.command_line());
                s_ctx
                    .status
                    .set(format!("已复制命令：{}", job.command_line()));
            }
        }
        "delete" => s_ctx.remove_job(&row_id),
        _ => {}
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

fn build_add_job_modal(st: &Rc<RunnerState>) -> WidgetNode {
    let s_submit = Rc::clone(st);
    let s_cancel = Rc::clone(st);
    modal(
        "新建本地命令作业",
        460.0,
        vec![
            body("作业名称"),
            WidgetNode::component(
                TextInput::new(st.form_name.clone())
                    .placeholder("例如：构建发布版本")
                    .width(400.0)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("runner/dialog/name")),
            ),
            body("分组"),
            WidgetNode::component(
                Select::new(
                    vec![
                        SelectOption::new("build", "构建"),
                        SelectOption::new("check", "校验"),
                        SelectOption::new("test", "测试"),
                        SelectOption::new("git", "Git"),
                        SelectOption::new("custom", "自定义"),
                    ],
                    st.form_group.clone(),
                )
                .width(180.0)
                .semantic_key(key("runner/dialog/group")),
            ),
            body("可执行程序"),
            WidgetNode::component(
                TextInput::new(st.form_program.clone())
                    .placeholder("例如：cargo / git / rustc / echo")
                    .width(400.0)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("runner/dialog/program")),
            ),
            body("命令参数（空格分隔，支持引号）"),
            WidgetNode::component(
                TextInput::new(st.form_args.clone())
                    .placeholder("例如：test --workspace --locked")
                    .width(400.0)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("runner/dialog/args")),
            ),
            hstack(
                vec![
                    WidgetNode::component(
                        Button::new("创建作业")
                            .semantic_key(key("runner/dialog/create"))
                            .on_click(move || {
                                s_submit.submit_add_job();
                            }),
                    ),
                    subtle_button("取消", "runner/dialog/cancel", move || {
                        s_cancel.add_dialog_open.set(false);
                    }),
                ],
                8.0,
            ),
        ],
    )
}
