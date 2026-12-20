//! Secondary workspace views: real full-text search, code-health threshold audit, cleanup queue,
//! and Agent Kernel human-in-the-loop Approval + Action Log governance console.

use std::rc::Rc;

use ironside_core::agent::ApprovalStatus;
use ironside_core::component::WidgetNode;
use ironside_core::style::{FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style};
use ironside_widget::{
    Button, Checkbox, NumberInput, ProgressBar, Switch, TextInput, current_theme_tokens,
};

use crate::scanner::format_bytes;
use crate::state::PilotState;
use crate::theme::{
    badge, body, card, danger_button, divider, hstack, key, muted, subtle_button, title, vstack,
};

pub fn build_search_view(st: &Rc<PilotState>) -> WidgetNode {
    let t = current_theme_tokens();
    let s_submit = Rc::clone(st);
    let s_go = Rc::clone(st);
    let results = st.search_results.get();

    let bar = hstack(
        vec![
            WidgetNode::component(
                TextInput::new(st.search_editor.clone())
                    .placeholder("输入全文检索关键字（按 Enter 检索真实源码）")
                    .width(340.0)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("pilot/search/query"))
                    .on_submit(move |_| s_submit.run_search()),
            ),
            WidgetNode::component(
                Checkbox::new("区分大小写", st.search_case_sensitive.clone())
                    .semantic_key(key("pilot/search/case")),
            ),
            WidgetNode::component(
                Button::new("立即检索")
                    .semantic_key(key("pilot/search/run"))
                    .on_click(move || s_go.run_search()),
            ),
        ],
        8.0,
    );

    let mut rows = Vec::new();
    if results.is_empty() {
        rows.push(muted(
            "暂无检索结果。输入关键字后按 Enter 或点击「立即检索」。",
        ));
    } else {
        rows.push(muted(format!(
            "共命中 {} 条匹配（展示前 18 条，点击可直接在右侧预览文件）",
            results.len()
        )));
        for (idx, hit) in results.iter().take(18).enumerate() {
            let s_open = Rc::clone(st);
            let path = hit.rel_path.clone();
            let loc = format!("{}:{}", hit.rel_path, hit.line_number);
            rows.push(card(
                vec![
                    hstack(
                        vec![
                            badge(loc, t.accent_primary),
                            subtle_button(
                                "打开预览",
                                &format!("pilot/search/open-{idx}"),
                                move || {
                                    s_open.inspect_path(&path);
                                },
                            ),
                        ],
                        8.0,
                    ),
                    body(hit.line_text.clone()),
                ],
                4.0,
            ));
        }
    }

    column_grow(vec![
        title("真实源码全文检索", 15.0),
        bar,
        divider(),
        vstack(rows, 6.0),
    ])
}

pub fn build_health_view(st: &Rc<PilotState>) -> WidgetNode {
    let t = current_theme_tokens();
    let max_lines = st.max_lines_usize();
    let snap = st.snapshot.get();
    let mut oversized: Vec<_> = snap
        .files
        .iter()
        .filter(|f| f.is_oversized(max_lines))
        .cloned()
        .collect();
    oversized.sort_by_key(|a| std::cmp::Reverse(a.line_count));

    let s_inc = Rc::clone(st);
    let controls = card(
        vec![
            title("源码行数规范巡检配置", 14.0),
            hstack(
                vec![
                    body("单文件最大行数阈值："),
                    WidgetNode::component(
                        NumberInput::new(st.max_lines.clone(), 50.0, 5000.0)
                            .step(50.0)
                            .precision(0)
                            .label("最大行数")
                            .semantic_key(key("pilot/health/max-lines")),
                    ),
                    WidgetNode::component(
                        Switch::new("扫描包含构建产物目录", st.include_build_dirs.clone())
                            .semantic_key(key("pilot/health/include-build")),
                    ),
                    subtle_button("应用并重扫", "pilot/health/rescan", move || {
                        s_inc.request_rescan(s_inc.root_path.get());
                    }),
                ],
                10.0,
            ),
        ],
        8.0,
    );

    let mut list_nodes = Vec::new();
    if oversized.is_empty() {
        list_nodes.push(badge(
            format!("全部文本文件均符合 ≤ {max_lines} 行规范"),
            t.status_success,
        ));
    } else {
        list_nodes.push(muted(format!(
            "发现 {} 个超标文件（按行数倒序展示前 16 项）：",
            oversized.len()
        )));
        for (idx, file) in oversized.iter().take(16).enumerate() {
            let ratio = (file.line_count as f32 / (max_lines as f32 * 2.0)).clamp(0.1, 1.0);
            let s_open = Rc::clone(st);
            let path = file.rel_path.clone();
            list_nodes.push(card(
                vec![
                    hstack(
                        vec![
                            body(file.rel_path.clone()),
                            badge(format!("{} 行", file.line_count), t.status_warning),
                            badge(file.language.clone(), t.text_muted),
                            subtle_button(
                                "定位源码",
                                &format!("pilot/health/open-{idx}"),
                                move || {
                                    s_open.inspect_path(&path);
                                },
                            ),
                        ],
                        8.0,
                    ),
                    WidgetNode::component(
                        ProgressBar::determinate(ratio)
                            .width(420.0)
                            .height(6.0)
                            .fill_color(t.status_warning),
                    ),
                ],
                5.0,
            ));
        }
    }

    column_grow(vec![controls, vstack(list_nodes, 6.0)])
}

pub fn build_cleanup_view(st: &Rc<PilotState>) -> WidgetNode {
    let t = current_theme_tokens();
    let snap = st.snapshot.get();
    let queue = st.cleanup_queue.get();
    let s_req = Rc::clone(st);

    let header = card(
        vec![
            hstack(
                vec![
                    title("构建缓存候选与安全清理队列", 14.5),
                    WidgetNode::component(
                        Button::new("以 AI Agent 身份发起高危清理审批")
                            .semantic_key(key("pilot/cleanup/agent-request"))
                            .on_click(move || s_req.request_agent_cleanup_approval()),
                    ),
                ],
                10.0,
            ),
            muted(
                "出于安全保护，示例仅做构建目录识别、暂存队列管理与 AgentKernel 审批演练，不会破坏真实源码文件。",
            ),
        ],
        6.0,
    );

    let mut candidate_cards = Vec::new();
    if snap.cleanup_candidates.is_empty() {
        candidate_cards.push(muted(
            "当前目录下未发现 target / node_modules / dist 等构建缓存目录。",
        ));
    } else {
        for (idx, c) in snap.cleanup_candidates.iter().take(12).enumerate() {
            let queued = queue.contains(&c.rel_path);
            let s_toggle = Rc::clone(st);
            let path = c.rel_path.clone();
            candidate_cards.push(card(
                vec![hstack(
                    vec![
                        body(c.rel_path.clone()),
                        badge(c.kind.clone(), t.text_muted),
                        badge(format_bytes(c.size_bytes), t.status_warning),
                        subtle_button(
                            if queued {
                                "移出队列"
                            } else {
                                "加入待清理"
                            },
                            &format!("pilot/cleanup/cand-{idx}"),
                            move || {
                                if queued {
                                    s_toggle.unstage_cleanup(&path);
                                } else {
                                    s_toggle.stage_cleanup(path.clone());
                                }
                            },
                        ),
                    ],
                    8.0,
                )],
                4.0,
            ));
        }
    }

    let queue_items: Vec<WidgetNode> = if queue.is_empty() {
        vec![muted("待清理队列为空。")]
    } else {
        queue
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                let s_rm = Rc::clone(st);
                let path = p.clone();
                hstack(
                    vec![
                        badge(p.clone(), t.status_danger),
                        subtle_button("移除", &format!("pilot/cleanup/rm-{idx}"), move || {
                            s_rm.unstage_cleanup(&path);
                        }),
                    ],
                    8.0,
                )
            })
            .collect()
    };

    column_grow(vec![
        header,
        card(
            vec![title("当前待清理队列", 13.5), vstack(queue_items, 6.0)],
            6.0,
        ),
        vstack(candidate_cards, 6.0),
    ])
}

pub fn build_approvals_view(st: &Rc<PilotState>) -> WidgetNode {
    let t = current_theme_tokens();
    let approvals = st.approvals.get();
    let log = st.action_log.get();
    let s_sim = Rc::clone(st);
    let s_ref = Rc::clone(st);

    let bar = hstack(
        vec![
            title("Agent Kernel 审批中心与 Action Log 审计", 14.5),
            WidgetNode::component(
                Button::new("模拟 AI Agent 提交高危清理请求")
                    .semantic_key(key("pilot/approvals/simulate"))
                    .on_click(move || s_sim.request_agent_cleanup_approval()),
            ),
            subtle_button("刷新内核状态", "pilot/approvals/refresh", move || {
                s_ref.refresh_kernel_views();
            }),
        ],
        8.0,
    );

    let mut approval_nodes = Vec::new();
    if approvals.is_empty() {
        approval_nodes.push(muted(
            "尚无审批单。你可以通过上方按钮，或启动 `--mcp-stdio` / `--http` 由外部 AI Agent 触发 `pilot.execute_cleanup`。",
        ));
    } else {
        for rec in approvals.iter().rev().take(10) {
            let status_color = match rec.status {
                ApprovalStatus::Pending => t.status_warning,
                ApprovalStatus::Approved => t.status_success,
                _ => t.status_danger,
            };
            let mut row_items = vec![
                badge(format!("审批 #{}", rec.id), status_color),
                body(format!(
                    "{} · 发起者：{} · 状态：{:?}",
                    rec.request.action, rec.request.actor.id, rec.status
                )),
            ];
            if rec.status == ApprovalStatus::Pending {
                let s_ok = Rc::clone(st);
                let s_no = Rc::clone(st);
                let id = rec.id;
                row_items.push(WidgetNode::component(
                    Button::new("批准执行")
                        .semantic_key(key(&format!("pilot/approval/approve-{id}")))
                        .on_click(move || s_ok.decide_approval(id, true)),
                ));
                row_items.push(danger_button(
                    "拒绝",
                    &format!("pilot/approval/reject-{id}"),
                    move || s_no.decide_approval(id, false),
                ));
            }
            approval_nodes.push(card(
                vec![hstack(row_items, 8.0), muted(rec.impact_summary.clone())],
                4.0,
            ));
        }
    }

    let log_nodes: Vec<WidgetNode> = if log.is_empty() {
        vec![muted("Action Log 尚无记录。")]
    } else {
        log.iter()
            .rev()
            .take(12)
            .map(|entry| {
                muted(format!(
                    "#{} [rev {} -> {}] {} ({:?}) -> {:?}",
                    entry.seq,
                    entry.revision_before.0,
                    entry.revision_after.0,
                    entry.action,
                    entry.actor.kind,
                    entry.outcome
                ))
            })
            .collect()
    };

    column_grow(vec![
        bar,
        card(
            vec![
                title("待处理与历史审批单", 13.5),
                vstack(approval_nodes, 6.0),
            ],
            8.0,
        ),
        card(
            vec![
                title("最近 Action Log 审计流", 13.5),
                vstack(log_nodes, 4.0),
            ],
            6.0,
        ),
    ])
}

fn column_grow(children: Vec<WidgetNode>) -> WidgetNode {
    WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            main_align: FlexAlign::Start,
            cross_align: FlexAlign::Stretch,
            gap: 10.0,
        })),
        flex_grow: Some(1.0),
        ..Style::default()
    })
}
