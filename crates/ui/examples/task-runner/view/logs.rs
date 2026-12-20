//! Right-hand tabbed inspector: live streaming stdout/stderr viewer, job command details, and
//! AgentKernel approval + Action Log governance console.

use std::rc::Rc;

use ironside_core::agent::ApprovalStatus;
use ironside_core::component::WidgetNode;
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderStyle, FlexDirection, FlexLayout, LayoutMode, Overflow, Style,
};
use ironside_widget::{
    Button, Checkbox, SelectableText, TabItem, Tabs, TextInput, current_theme_tokens,
};

use crate::state::RunnerState;
use crate::theme::{
    badge, body, card, danger_button, divider, hstack, key, muted, subtle_button, title, vstack,
};

pub fn build_inspector_pane(st: &Rc<RunnerState>) -> WidgetNode {
    let t = current_theme_tokens();

    let s_logs = Rc::clone(st);
    let logs_tab = TabItem::new("logs", "实时日志流", move |_| {
        build_logs_panel(&s_logs)
    });

    let s_approvals = Rc::clone(st);
    let pending = st.pending_approval_count();
    let app_title = if pending > 0 {
        format!("审批 ({pending})")
    } else {
        "Agent 审批".to_string()
    };
    let approvals_tab = TabItem::new("approvals", app_title, move |_| {
        build_approvals_panel(&s_approvals)
    });

    let tabs = Tabs::new(vec![logs_tab, approvals_tab], st.inspector_tab.clone())
        .semantic_key(key("runner/inspector/tabs"));

    WidgetNode::container(vec![WidgetNode::component(tabs)]).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 8.0,
            ..FlexLayout::default()
        })),
        width: Some(400.0),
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

fn build_logs_panel(st: &Rc<RunnerState>) -> WidgetNode {
    let t = current_theme_tokens();
    let focused = st.focused_job_id.get();
    let job_title = focused
        .as_deref()
        .and_then(|id| st.jobs.get().into_iter().find(|j| j.id == id))
        .map(|j| format!("{} (`{}`)", j.name, j.command_line()))
        .unwrap_or_else(|| "全部作业汇总日志".to_string());

    let lines = st.logs_for_job(focused.as_deref());
    let rendered = if lines.is_empty() {
        "尚无日志输出。点击「全部运行」或右键某作业启动真实子进程。".to_string()
    } else {
        lines
            .iter()
            .rev()
            .take(120)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|l| format!("[{:>6}ms][{}] {}", l.elapsed_ms, l.stream.tag(), l.text))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let s_all = Rc::clone(st);
    let s_copy = Rc::clone(st);
    let s_clear = Rc::clone(st);
    let rendered_copy = rendered.clone();

    vstack(
        vec![
            muted(job_title),
            hstack(
                vec![
                    WidgetNode::component(
                        TextInput::new(st.log_filter_text.clone())
                            .placeholder("过滤日志关键字...")
                            .width(170.0)
                            .clipboard(std::sync::Arc::clone(&st.clipboard))
                            .semantic_key(key("runner/logs/filter")),
                    ),
                    WidgetNode::component(
                        Checkbox::new("仅 stderr", st.log_only_stderr.clone())
                            .semantic_key(key("runner/logs/stderr")),
                    ),
                ],
                6.0,
            ),
            hstack(
                vec![
                    subtle_button("看全部日志", "runner/logs/all", move || {
                        s_all.focused_job_id.set(None);
                    }),
                    subtle_button("复制日志", "runner/logs/copy", move || {
                        s_copy.clipboard.write_text(&rendered_copy);
                        s_copy.status.set("已复制当前过滤后的日志".to_string());
                    }),
                    subtle_button("清空缓冲", "runner/logs/clear", move || {
                        s_clear.logs.set(Vec::new());
                    }),
                ],
                6.0,
            ),
            divider(),
            WidgetNode::container(vec![WidgetNode::component(
                SelectableText::new(rendered)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("runner/logs/content")),
            )])
            .with_style(Style {
                padding: Some(Insets::all(8.0)),
                background_color: Some(t.surface_canvas),
                corner_radius: Some(6.0),
                overflow: Some(Overflow::Auto),
                height: Some(460.0),
                ..Style::default()
            }),
        ],
        8.0,
    )
}

fn build_approvals_panel(st: &Rc<RunnerState>) -> WidgetNode {
    let t = current_theme_tokens();
    let approvals = st.approvals.get();
    let logs = st.action_log.get();
    let s_sim = Rc::clone(st);

    let mut nodes = vec![
        WidgetNode::component(
            Button::new("模拟 AI Agent 注册高危命令")
                .semantic_key(key("runner/approvals/sim"))
                .on_click(move || s_sim.simulate_agent_custom_job()),
        ),
        muted("AI Agent 注册任意外部命令时必须经人类操作员批准。"),
    ];

    if approvals.is_empty() {
        nodes.push(muted("当前无审批记录。"));
    } else {
        for rec in approvals.iter().rev().take(6) {
            let color = match rec.status {
                ApprovalStatus::Pending => t.status_warning,
                ApprovalStatus::Approved => t.status_success,
                _ => t.status_danger,
            };
            let mut row = vec![
                badge(format!("#{}", rec.id), color),
                body(format!("{} ({:?})", rec.request.action, rec.status)),
            ];
            if rec.status == ApprovalStatus::Pending {
                let id = rec.id;
                let s_ok = Rc::clone(st);
                let s_no = Rc::clone(st);
                row.push(WidgetNode::component(
                    Button::new("批准")
                        .semantic_key(key(&format!("runner/approve/{id}")))
                        .on_click(move || s_ok.decide_approval(id, true)),
                ));
                row.push(danger_button(
                    "拒绝",
                    &format!("runner/reject/{id}"),
                    move || s_no.decide_approval(id, false),
                ));
            }
            nodes.push(card(
                vec![hstack(row, 6.0), muted(rec.impact_summary.clone())],
                4.0,
            ));
        }
    }

    nodes.push(divider());
    nodes.push(title("Action Log 审计", 13.0));
    for entry in logs.iter().rev().take(8) {
        nodes.push(muted(format!(
            "#{} [r{}] {} ({:?})",
            entry.seq, entry.revision_after.0, entry.action, entry.actor.kind
        )));
    }

    vstack(nodes, 6.0)
}
