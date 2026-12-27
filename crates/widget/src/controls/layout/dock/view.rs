//! Declarative [`DockWorkspace`] widget rendering a reactive [`DockLayoutState`].

use std::rc::Rc;

use ironside_core::component::{BuildContext, Component, WidgetNode, WidgetSemantics};
use ironside_core::semantic::{SemanticKey, SemanticRole};
use ironside_core::style::CursorShape;
use ironside_reactivity::Signal;

use crate::ergonomics::{Interactive, StyledNode, col, row, spacer, text};
use crate::theme::current_theme_tokens;

use super::tree::{DockLayoutState, DockNode, DockSplitAxis};

type PanelRenderer = Rc<dyn Fn(&str, &mut BuildContext) -> WidgetNode>;

/// Declarative dockable workspace widget with nested splits, collapsible tab bars, and
/// single-panel maximize mode.
pub struct DockWorkspace {
    state: Signal<DockLayoutState>,
    render_panel: PanelRenderer,
}

impl DockWorkspace {
    pub fn new(
        state: Signal<DockLayoutState>,
        render_panel: impl Fn(&str, &mut BuildContext) -> WidgetNode + 'static,
    ) -> Self {
        Self {
            state,
            render_panel: Rc::new(render_panel),
        }
    }

    fn render_node(&self, node: &DockNode, ctx: &mut BuildContext) -> WidgetNode {
        let tokens = current_theme_tokens();
        match node {
            DockNode::Tabs {
                group_id,
                tabs,
                active_index,
                collapsed,
            } => {
                let mut tab_bar_items = Vec::with_capacity(tabs.len() + 2);
                for (i, tab) in tabs.iter().enumerate() {
                    let is_active = i == *active_index;
                    let sig = self.state.clone();
                    let gid = group_id.clone();
                    let pid = tab.id.clone();
                    let bg = if is_active {
                        tokens.accent_primary
                    } else {
                        tokens.surface_control
                    };
                    let fg = if is_active {
                        tokens.text_on_accent
                    } else {
                        tokens.text_primary
                    };
                    let btn = Interactive::new(
                        text(tab.title.clone())
                            .font_size(12.0)
                            .text_color(fg)
                            .bg(bg)
                            .px(10.0)
                            .py(5.0)
                            .rounded(5.0)
                            .style_with(
                                ironside_core::style::Style::empty().cursor(CursorShape::Pointer),
                            )
                            .semantics(
                                WidgetSemantics::new(
                                    SemanticKey::new(format!("dock/tab/{}", tab.id))
                                        .unwrap_or_else(|_| {
                                            SemanticKey::new("dock/tab/item").unwrap()
                                        }),
                                    SemanticRole::Tab,
                                )
                                .with_label(tab.title.clone()),
                            ),
                    )
                    .focusable(true)
                    .on_click(move || {
                        sig.update(|s| {
                            s.focus_tab(&gid, &pid);
                        });
                    })
                    .into_node();
                    tab_bar_items.push(btn);
                }

                let collapse_sig = self.state.clone();
                let gid_col = group_id.clone();
                tab_bar_items.push(spacer());
                tab_bar_items.push(
                    Interactive::new(
                        text(if *collapsed { "+" } else { "−" })
                            .muted()
                            .px(6.0)
                            .py(4.0),
                    )
                    .focusable(true)
                    .on_click(move || {
                        collapse_sig.update(|s| {
                            s.toggle_collapse(&gid_col);
                        });
                    })
                    .into_node(),
                );

                let tab_bar = row(tab_bar_items)
                    .items_center()
                    .gap(4.0)
                    .p(6.0)
                    .bg(tokens.surface_panel);

                if *collapsed {
                    return col([tab_bar])
                        .border(1.0, tokens.border_normal)
                        .rounded(6.0);
                }

                let body = tabs
                    .get(*active_index)
                    .map(|t| (self.render_panel)(&t.id, ctx))
                    .unwrap_or_else(|| text("Empty group").muted())
                    .grow(1.0)
                    .p(8.0);

                col([tab_bar, body])
                    .surface()
                    .border(1.0, tokens.border_normal)
                    .rounded(6.0)
                    .grow(1.0)
            }
            DockNode::Split {
                axis,
                ratio,
                first,
                second,
                ..
            } => {
                let first_node = self.render_node(first, ctx).grow(*ratio);
                let second_node = self.render_node(second, ctx).grow(1.0 - *ratio);
                match axis {
                    DockSplitAxis::Horizontal => row([first_node, second_node]).gap(6.0).grow(1.0),
                    DockSplitAxis::Vertical => col([first_node, second_node]).gap(6.0).grow(1.0),
                }
            }
        }
    }
}

impl Component for DockWorkspace {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let state = self.state.get();
        if let Some(max_id) = &state.maximized_panel {
            let sig = self.state.clone();
            let pid = max_id.clone();
            let restore = Interactive::new(text("Restore").body().px(8.0).py(4.0))
                .focusable(true)
                .on_click(move || {
                    sig.update(|s| {
                        s.toggle_maximize(&pid);
                    });
                })
                .into_node();
            let bar = row([text(max_id.clone()).title_md(), spacer(), restore])
                .items_center()
                .p(8.0);
            let body = (self.render_panel)(max_id, ctx).grow(1.0).p(8.0);
            return col([bar, body]).surface().grow(1.0);
        }
        self.render_node(&state.root, ctx)
    }
}
