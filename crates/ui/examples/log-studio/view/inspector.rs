//! Right-hand tabbed forensic inspector: JSON/ActionLog field TreeView, surrounding ±8-line raw
//! context viewer, and forensic bookmark notes + Agent Approval guard.

use std::rc::Rc;

use ironside_core::agent::ApprovalStatus;
use ironside_core::component::WidgetNode;
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderStyle, FlexDirection, FlexLayout, LayoutMode, Overflow, Style,
};
use ironside_widget::{
    Button, SelectableText, TabItem, Tabs, TextInput, TreeView, current_theme_tokens,
};

use crate::state::StudioState;
use crate::theme::{
    badge, body, card, danger_button, divider, hstack, key, muted, subtle_button, title, vstack,
};

pub fn build_inspector(st: &Rc<StudioState>) -> WidgetNode {
    let t = current_theme_tokens();

    let s_fields = Rc::clone(st);
    let fields_tab = TabItem::new("fields", "字段树", move |_| build_fields_tab(&s_fields));

    let s_ctx = Rc::clone(st);
    let ctx_tab = TabItem::new("context", "上下文", move |_| build_context_tab(&s_ctx));

    let s_bm = Rc::clone(st);
    let pending = st.pending_approvals();
    let bm_label = if pending > 0 {
        format!("书签·审批({pending})")
    } else {
        format!("书签 ({})", st.bookmarks.get().len())
    };
    let bm_tab = TabItem::new("bookmarks", bm_label, move |_| build_bookmarks_tab(&s_bm));

    let tabs = Tabs::new(vec![fields_tab, ctx_tab, bm_tab], st.inspector_tab.clone())
        .semantic_key(key("studio/inspector/tabs"));

    WidgetNode::container(vec![WidgetNode::component(tabs)]).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 8.0,
            ..FlexLayout::default()
        })),
        width: Some(410.0),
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

fn build_fields_tab(st: &Rc<StudioState>) -> WidgetNode {
    let t = current_theme_tokens();
    let selected = st.selected_line.get();
    let entry = selected.and_then(|ln| st.entries.get().into_iter().find(|e| e.line_no == ln));

    let mut nodes = Vec::new();
    if let Some(e) = entry {
        nodes.push(hstack(
            vec![
                badge(format!("Line #{}", e.line_no), t.accent_primary),
                badge(e.level.as_str(), e.level.color()),
                badge(e.source.clone(), t.text_muted),
            ],
            6.0,
        ));
        if let Some(meta) = e.action_meta {
            nodes.push(card(
                vec![
                    title("Ironside Action Log 审计元数据", 13.0),
                    body(format!(
                        "seq #{} · rev {} -> {} · {}",
                        meta.seq, meta.revision_before, meta.revision_after, meta.action
                    )),
                    muted(format!("actor: {} · outcome: {}", meta.actor, meta.outcome)),
                ],
                4.0,
            ));
        }
        nodes.push(divider());
        nodes.push(WidgetNode::component(
            TreeView::new(
                st.json_tree_nodes.get(),
                st.json_tree_state.clone(),
                24.0,
                320.0,
            )
            .scroll_y(st.json_tree_scroll.clone())
            .width(370.0)
            .semantic_key(key("studio/inspector/json-tree")),
        ));
    } else {
        nodes.push(muted(
            "选择任意日志行以展开结构化 JSON 或 Action Log 字段树。",
        ));
    }
    vstack(nodes, 8.0)
}

fn build_context_tab(st: &Rc<StudioState>) -> WidgetNode {
    let t = current_theme_tokens();
    let ctx_text = st.context_window_text(8);
    let s_copy = Rc::clone(st);
    let copy_buf = ctx_text.clone();

    vstack(
        vec![
            hstack(
                vec![
                    muted("当前行前后 ±8 行真实日志上下文（>> 标记命中行）："),
                    subtle_button("复制上下文", "studio/ctx/copy", move || {
                        s_copy.clipboard.write_text(&copy_buf);
                        s_copy.status.set("已复制日志上下文".to_string());
                    }),
                ],
                8.0,
            ),
            WidgetNode::container(vec![WidgetNode::component(
                SelectableText::new(ctx_text)
                    .clipboard(std::sync::Arc::clone(&st.clipboard))
                    .semantic_key(key("studio/ctx/text")),
            )])
            .with_style(Style {
                padding: Some(Insets::all(8.0)),
                background_color: Some(t.surface_canvas),
                corner_radius: Some(6.0),
                overflow: Some(Overflow::Auto),
                height: Some(410.0),
                ..Style::default()
            }),
        ],
        8.0,
    )
}

fn build_bookmarks_tab(st: &Rc<StudioState>) -> WidgetNode {
    let t = current_theme_tokens();
    let selected = st.selected_line.get();
    let s_save = Rc::clone(st);
    let s_sim = Rc::clone(st);

    let mut nodes = vec![
        muted(match selected {
            Some(ln) => format!("为第 {ln} 行添加取证排障批注："),
            None => "先选中一行日志以添加批注：".to_string(),
        }),
        WidgetNode::component(
            TextInput::new(st.note_editor.clone())
                .placeholder("输入根因分析或待跟进事项...")
                .width(360.0)
                .clipboard(std::sync::Arc::clone(&st.clipboard))
                .semantic_key(key("studio/bm/note")),
        ),
        hstack(
            vec![
                WidgetNode::component(
                    Button::new("保存书签批注")
                        .semantic_key(key("studio/bm/save"))
                        .on_click(move || s_save.save_bookmark_note()),
                ),
                subtle_button(
                    "模拟 Agent 请求清空书签",
                    "studio/bm/agent-clear",
                    move || {
                        s_sim.simulate_agent_clear_bookmarks();
                    },
                ),
            ],
            6.0,
        ),
        divider(),
    ];

    let approvals = st.approvals.get();
    for rec in approvals
        .iter()
        .rev()
        .filter(|a| a.status == ApprovalStatus::Pending)
    {
        let id = rec.id;
        let s_ok = Rc::clone(st);
        let s_no = Rc::clone(st);
        nodes.push(card(
            vec![
                body(format!(
                    "待审批 #{id}：{} ({})",
                    rec.request.action, rec.request.actor.id
                )),
                hstack(
                    vec![
                        WidgetNode::component(
                            Button::new("批准清空")
                                .semantic_key(key(&format!("studio/approve/{id}")))
                                .on_click(move || s_ok.decide_approval(id, true)),
                        ),
                        danger_button("拒绝", &format!("studio/reject/{id}"), move || {
                            s_no.decide_approval(id, false);
                        }),
                    ],
                    6.0,
                ),
            ],
            5.0,
        ));
    }

    let bms = st.bookmarks.get();
    if bms.is_empty() {
        nodes.push(muted("尚无取证书签。"));
    } else {
        for (&ln, note) in bms.iter().take(12) {
            let s_jump = Rc::clone(st);
            nodes.push(card(
                vec![hstack(
                    vec![
                        badge(format!("Line #{ln}"), t.accent_primary),
                        body(if note.is_empty() {
                            "（无批注）".to_string()
                        } else {
                            note.clone()
                        }),
                        subtle_button("定位", &format!("studio/bm/jump-{ln}"), move || {
                            s_jump.inspect_line(ln);
                        }),
                    ],
                    6.0,
                )],
                4.0,
            ));
        }
    }

    vstack(nodes, 6.0)
}
