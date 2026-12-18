//! Multi-window desktop GPU acceptance example: primary window + frameless always-on-top drop
//! target child window + independent child status window sharing reactive `Signal`s.
//!
//! Run: `cargo run -p ironside-ui --example multi-window --locked`

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::cell::RefCell;
    use std::rc::Rc;

    use ironside_core::component::{
        BuildContext, Component, DropPayload, Event, EventPropagation, ExternalDropKind, WidgetNode,
    };
    use ironside_core::geometry::Insets;
    use ironside_core::style::{FlexDirection, FlexLayout, LayoutMode, Style};
    use ironside_platform::{WindowConfig, WindowController, WindowHandle};
    use ironside_reactivity::Signal;
    use ironside_ui::desktop_host::{
        CloseAction, DesktopEventProxy, HostExtensionHooks, WinitHost,
    };
    use ironside_widget::{Button, current_theme_tokens};

    #[derive(Debug, Clone)]
    enum AppCommand {
        OpenDropTarget,
        OpenProgress,
        DragDropTarget,
        CloseDropTarget,
    }

    struct MainWindow {
        status: Signal<String>,
        proxy: Rc<RefCell<Option<DesktopEventProxy<AppCommand>>>>,
    }

    impl Component for MainWindow {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            let tokens = current_theme_tokens();
            let p1 = Rc::clone(&self.proxy);
            let p2 = Rc::clone(&self.proxy);
            WidgetNode::container(vec![
                WidgetNode::text("Ironside Multi-Window Demo").with_style(Style {
                    color: Some(tokens.text_title),
                    font_size: Some(18.0),
                    ..Style::empty()
                }),
                WidgetNode::text(self.status.get()).with_style(Style {
                    color: Some(tokens.text_muted),
                    font_size: Some(13.0),
                    ..Style::empty()
                }),
                WidgetNode::container(vec![
                    WidgetNode::component(Button::new("打开置顶无边框拖放窗").on_click(
                        move || {
                            if let Some(p) = p1.borrow().as_ref() {
                                let _ = p.send_custom(AppCommand::OpenDropTarget);
                            }
                        },
                    )),
                    WidgetNode::component(Button::new("打开独立进度子窗").on_click(move || {
                        if let Some(p) = p2.borrow().as_ref() {
                            let _ = p.send_custom(AppCommand::OpenProgress);
                        }
                    })),
                ])
                .with_style(Style {
                    layout: Some(LayoutMode::Flex(FlexLayout {
                        direction: FlexDirection::Row,
                        gap: 10.0,
                        ..FlexLayout::default()
                    })),
                    ..Style::default()
                }),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Column,
                    gap: 12.0,
                    ..FlexLayout::default()
                })),
                padding: Some(Insets::all(18.0)),
                background_color: Some(tokens.surface_canvas),
                ..Style::default()
            })
        }
    }

    struct DropTargetWindow {
        status: Signal<String>,
        proxy: Rc<RefCell<Option<DesktopEventProxy<AppCommand>>>>,
    }

    impl Component for DropTargetWindow {
        fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
            let status = self.status.clone();
            ctx.on_event(move |ev| {
                if let Event::ExternalDrop(drop) = ev
                    && let ExternalDropKind::Drop {
                        payload: DropPayload::Files(files),
                        ..
                    } = &drop.kind
                {
                    let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
                    status.set(format!("拖放窗收到文件: {}", names.join(", ")));
                    return EventPropagation::Stop;
                }
                EventPropagation::Continue
            });

            let tokens = current_theme_tokens();
            let p_drag = Rc::clone(&self.proxy);
            let p_close = Rc::clone(&self.proxy);
            WidgetNode::container(vec![
                WidgetNode::text("悬浮拖放篮（置顶 / 无边框）").with_style(Style {
                    color: Some(tokens.text_title),
                    font_size: Some(13.0),
                    ..Style::empty()
                }),
                WidgetNode::text("将文件拖入此窗口").with_style(Style {
                    color: Some(tokens.text_muted),
                    font_size: Some(12.0),
                    ..Style::empty()
                }),
                WidgetNode::container(vec![
                    WidgetNode::component(Button::new("拖动窗口").on_click(move || {
                        if let Some(p) = p_drag.borrow().as_ref() {
                            let _ = p.send_custom(AppCommand::DragDropTarget);
                        }
                    })),
                    WidgetNode::component(Button::new("关闭").on_click(move || {
                        if let Some(p) = p_close.borrow().as_ref() {
                            let _ = p.send_custom(AppCommand::CloseDropTarget);
                        }
                    })),
                ])
                .with_style(Style {
                    layout: Some(LayoutMode::Flex(FlexLayout {
                        direction: FlexDirection::Row,
                        gap: 8.0,
                        ..FlexLayout::default()
                    })),
                    ..Style::default()
                }),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Column,
                    gap: 8.0,
                    ..FlexLayout::default()
                })),
                padding: Some(Insets::all(12.0)),
                background_color: Some(tokens.surface_panel),
                ..Style::default()
            })
        }
    }

    struct ProgressChildWindow {
        status: Signal<String>,
    }

    impl Component for ProgressChildWindow {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            let tokens = current_theme_tokens();
            WidgetNode::container(vec![
                WidgetNode::text("独立进度子窗").with_style(Style {
                    color: Some(tokens.text_title),
                    font_size: Some(15.0),
                    ..Style::empty()
                }),
                WidgetNode::text(self.status.get()).with_style(Style {
                    color: Some(tokens.text_primary),
                    font_size: Some(13.0),
                    ..Style::empty()
                }),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Column,
                    gap: 8.0,
                    ..FlexLayout::default()
                })),
                padding: Some(Insets::all(16.0)),
                background_color: Some(tokens.surface_canvas),
                ..Style::default()
            })
        }
    }

    pub fn run() {
        let status = Signal::new("就绪：点击按钮打开子窗口，关闭子窗口不会退出主程序".to_string());
        let proxy_slot: Rc<RefCell<Option<DesktopEventProxy<AppCommand>>>> = Rc::default();
        let drop_handle: Rc<RefCell<Option<WindowHandle>>> = Rc::default();

        let p_ready = Rc::clone(&proxy_slot);
        let status_ev = status.clone();
        let p_ev = Rc::clone(&proxy_slot);
        let dh_ev = Rc::clone(&drop_handle);
        let dh_closed = Rc::clone(&drop_handle);
        let status_closed = status.clone();

        let hooks = HostExtensionHooks {
            on_window_ready: Some(Box::new(move |_ctrl, proxy| {
                *p_ready.borrow_mut() = Some(proxy);
            })),
            on_multi_window_event: Some(Box::new(move |cmd, ctx| match cmd {
                AppCommand::OpenDropTarget => {
                    if let Some(existing) = *dh_ev.borrow()
                        && ctx.focus_window(existing).is_ok()
                    {
                        return;
                    }
                    let cfg = WindowConfig::new("Floating Drop Target", 240, 140)
                        .with_min_size(220, 130)
                        .with_resizable(false)
                        .with_decorations(false)
                        .with_always_on_top(true);
                    if let Ok(h) = ctx.open_window(
                        cfg,
                        DropTargetWindow {
                            status: status_ev.clone(),
                            proxy: Rc::clone(&p_ev),
                        },
                    ) {
                        *dh_ev.borrow_mut() = Some(h);
                        status_ev.set(format!("已打开置顶无边框拖放窗 #{:?}", h.0));
                    }
                }
                AppCommand::OpenProgress => {
                    let cfg = WindowConfig::new("Task Progress", 420, 220).with_min_size(320, 180);
                    if let Ok(h) = ctx.open_window(
                        cfg,
                        ProgressChildWindow {
                            status: status_ev.clone(),
                        },
                    ) {
                        status_ev.set(format!("已打开独立进度子窗 #{:?}", h.0));
                    }
                }
                AppCommand::DragDropTarget => {
                    if let Some(h) = *dh_ev.borrow()
                        && let Some(ctrl) = ctx.controller(h)
                    {
                        let _ = ctrl.drag_window();
                    }
                }
                AppCommand::CloseDropTarget => {
                    if let Some(h) = dh_ev.borrow_mut().take() {
                        ctx.close_window(h);
                    }
                }
            })),
            on_window_close_requested: Some(Box::new(|_handle, _ctrl| CloseAction::Close)),
            on_window_closed: Some(Box::new(move |handle| {
                if *dh_closed.borrow() == Some(handle) {
                    *dh_closed.borrow_mut() = None;
                }
                status_closed.set(format!("子窗口 #{} 已关闭并释放资源", handle.0));
            })),
            ..HostExtensionHooks::default()
        };

        let root = MainWindow {
            status,
            proxy: proxy_slot,
        };
        let _ = WinitHost::run_with_extensions(
            WindowConfig::new("Ironside Multi-Window Demo", 560, 280).with_min_size(420, 220),
            root,
            None,
            hooks,
        );
    }
}

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    desktop::run();
}
