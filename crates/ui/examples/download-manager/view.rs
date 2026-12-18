//! Declarative views: toolbar, downloads page, settings tabs, and the "new download" modal.

use std::rc::Rc;

use ironside_core::component::{
    BuildContext, Component, DropPayload, Event, EventPropagation, ExternalDropKind, OverlaySpec,
    WidgetNode,
};
use ironside_core::geometry::Insets;
use ironside_core::semantic::SemanticKey;
use ironside_core::style::{
    Border, BorderStyle, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style,
};
use ironside_widget::{
    Button, ContextMenuItem, DataTable, NumberInput, Select, SelectOption, Slider, Switch, TabItem,
    Tabs, TextInput, current_theme_tokens,
};

use crate::state::AppState;

pub fn key(raw: &str) -> SemanticKey {
    SemanticKey::new(raw).expect("valid static semantic key")
}

fn column(gap: f32, children: Vec<WidgetNode>) -> WidgetNode {
    WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap,
            ..FlexLayout::default()
        })),
        ..Style::default()
    })
}

fn row(gap: f32, children: Vec<WidgetNode>) -> WidgetNode {
    WidgetNode::container(children).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            cross_align: FlexAlign::Center,
            gap,
            ..FlexLayout::default()
        })),
        ..Style::default()
    })
}

fn label(text: impl Into<String>) -> WidgetNode {
    let t = current_theme_tokens();
    WidgetNode::text(text).with_style(Style {
        color: Some(t.text_primary),
        ..Style::empty()
    })
}

fn press_button(state: &Rc<AppState>, text: &str, semantic: &'static str) -> WidgetNode {
    let s = Rc::clone(state);
    WidgetNode::component(
        Button::new(text)
            .semantic_key(key(semantic))
            .on_click(move || s.press(semantic)),
    )
}

pub struct Root {
    pub state: Rc<AppState>,
    pub rows_visible: f32,
}

impl Component for Root {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let st = &self.state;
        let t = current_theme_tokens();
        let drop_state = Rc::clone(st);
        ctx.on_event(move |event| {
            let Event::ExternalDrop(drop) = event else {
                return EventPropagation::Continue;
            };
            let ExternalDropKind::Drop { payload, .. } = &drop.kind else {
                return EventPropagation::Continue;
            };
            match payload {
                DropPayload::Files(files) => {
                    for f in files {
                        drop_state.add_dropped(&f.name);
                    }
                }
                DropPayload::Url(text) | DropPayload::Text(text) => drop_state.add_dropped(text),
                _ => {}
            }
            EventPropagation::Stop
        });
        let page = st.page.get();

        let nav = row(
            8.0,
            ["downloads", "settings"]
                .into_iter()
                .map(|id| {
                    let s = Rc::clone(st);
                    let text = if id == "downloads" {
                        "下载"
                    } else {
                        "设置"
                    };
                    WidgetNode::component(
                        Button::new(text)
                            .semantic_key(key(&format!("dm/nav/{id}")))
                            .on_click(move || s.page.set(id.to_string())),
                    )
                })
                .collect(),
        );
        let theme_row = row(
            8.0,
            vec![
                label("主题"),
                press_button(st, "浅色", "dm/theme/light"),
                press_button(st, "深色", "dm/theme/dark"),
                press_button(st, "跟随系统", "dm/theme/system"),
            ],
        );
        let header = row(16.0, vec![nav, theme_row]);

        let body = if page == "settings" {
            WidgetNode::component(SettingsPage {
                state: Rc::clone(st),
            })
        } else {
            WidgetNode::component(DownloadsPage {
                state: Rc::clone(st),
                rows_visible: self.rows_visible,
            })
        };
        let footer = label(format!("状态：{}", st.status.get()));

        let mut children = vec![header, body, footer];
        if st.dialog_open.get() {
            children.push(WidgetNode::overlay(
                OverlaySpec::modal(),
                WidgetNode::component(NewDownloadDialog {
                    state: Rc::clone(st),
                }),
            ));
        }
        column(10.0, children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 10.0,
                ..FlexLayout::default()
            })),
            padding: Some(Insets::all(12.0)),
            background_color: Some(t.surface_canvas),
            ..Style::default()
        })
    }
}

struct DownloadsPage {
    state: Rc<AppState>,
    rows_visible: f32,
}

impl Component for DownloadsPage {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let st = &self.state;
        let rows: Vec<_> = st.downloads.get().iter().map(|d| d.to_row()).collect();
        let total = rows.len();
        let s = Rc::clone(st);
        let table = DataTable::new(rows, st.table.clone(), 28.0, self.rows_visible * 28.0)
            .scroll_y(st.scroll_y.clone())
            .semantic_key(key("dm/table"))
            .context_menu_items(vec![
                ContextMenuItem::new("pause", "暂停 / 继续"),
                ContextMenuItem::new("delete", "删除"),
                ContextMenuItem::new("open-dir", "打开目录"),
            ])
            .on_context_action(move |action, row_id| {
                let mut ids = s.selected_ids();
                if let Ok(id) = row_id.parse() {
                    if !ids.contains(&id) {
                        ids = vec![id];
                    }
                }
                match action.as_str() {
                    "pause" => s.toggle_pause(&ids),
                    "delete" => s.delete(&ids),
                    "open-dir" => s.open_dir(&ids),
                    _ => {}
                }
            });
        let toolbar = row(
            8.0,
            vec![
                press_button(st, "新建下载", "dm/new"),
                press_button(st, "暂停/继续", "dm/pause"),
                press_button(st, "删除", "dm/delete"),
                press_button(st, "打开目录", "dm/open-dir"),
                label(format!(
                    "共 {total} 个任务，已选 {} 个",
                    st.table.get().selected_rows.len()
                )),
            ],
        );
        column(8.0, vec![toolbar, WidgetNode::component(table)])
    }
}

struct SettingsPage {
    state: Rc<AppState>,
}

impl Component for SettingsPage {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let st = Rc::clone(&self.state);
        let active = ironside_reactivity::Signal::new("general".to_string());
        let general = {
            let st = Rc::clone(&st);
            TabItem::new("general", "常规", move |_| {
                column(
                    10.0,
                    vec![
                        WidgetNode::component(
                            Switch::new("下载完成通知", st.notifications.clone())
                                .semantic_key(key("dm/settings/notify")),
                        ),
                        WidgetNode::component(
                            Switch::new("开机自动启动", st.autostart.clone())
                                .semantic_key(key("dm/settings/autostart")),
                        ),
                    ],
                )
            })
        };
        let network = {
            let st = Rc::clone(&st);
            TabItem::new("network", "网络", move |_| {
                let limit = st.speed_limit.get();
                column(
                    10.0,
                    vec![
                        label(if limit <= 0.0 {
                            "限速：不限制".to_string()
                        } else {
                            format!("限速：{limit:.0} MB/s")
                        }),
                        WidgetNode::component(
                            Slider::new(st.speed_limit.clone(), 0.0, 50.0)
                                .step(1.0)
                                .width(260.0)
                                .label("速度上限")
                                .semantic_key(key("dm/settings/limit")),
                        ),
                        label("最大同时下载数"),
                        WidgetNode::component(
                            NumberInput::new(st.max_concurrent.clone(), 1.0, 16.0)
                                .step(1.0)
                                .precision(0)
                                .label("最大并发")
                                .semantic_key(key("dm/settings/concurrent")),
                        ),
                    ],
                )
            })
        };
        WidgetNode::component(
            Tabs::new(vec![general, network], active).semantic_key(key("dm/settings/tabs")),
        )
    }
}

struct NewDownloadDialog {
    state: Rc<AppState>,
}

impl Component for NewDownloadDialog {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let st = &self.state;
        let t = current_theme_tokens();
        let s_submit = Rc::clone(st);
        let url = TextInput::new(st.url.clone())
            .placeholder("粘贴或输入下载地址（支持中文输入法）")
            .width(380.0)
            .clipboard(std::sync::Arc::clone(&st.clipboard))
            .label("下载地址")
            .semantic_key(key("dm/dialog/url"))
            .on_submit(move |_| {
                s_submit.submit_dialog();
            });
        let dir = TextInput::new(st.save_dir.clone())
            .width(280.0)
            .clipboard(std::sync::Arc::clone(&st.clipboard))
            .label("保存目录")
            .semantic_key(key("dm/dialog/dir"));
        let category = Select::new(
            vec![
                SelectOption::new("software", "软件"),
                SelectOption::new("video", "视频"),
                SelectOption::new("document", "文档"),
                SelectOption::new("other", "其他"),
            ],
            st.category.clone(),
        )
        .width(160.0)
        .semantic_key(key("dm/dialog/category"));
        column(
            10.0,
            vec![
                label("新建下载"),
                WidgetNode::component(url),
                row(
                    8.0,
                    vec![
                        WidgetNode::component(dir),
                        press_button(st, "浏览…", "dm/dialog/browse"),
                    ],
                ),
                row(8.0, vec![label("分类"), WidgetNode::component(category)]),
                row(
                    8.0,
                    vec![
                        press_button(st, "创建", "dm/dialog/create"),
                        press_button(st, "取消", "dm/dialog/cancel"),
                    ],
                ),
            ],
        )
        .with_style(Style {
            padding: Some(Insets::all(16.0)),
            background_color: Some(t.surface_popup),
            corner_radius: Some(8.0),
            border: Some(Border {
                width: 1.0,
                color: t.border_normal,
                style: BorderStyle::Solid,
            }),
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 10.0,
                ..FlexLayout::default()
            })),
            ..Style::default()
        })
    }
}
