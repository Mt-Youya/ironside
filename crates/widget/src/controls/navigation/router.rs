//! Cross-platform declarative navigation stack and [`RouterView`].

use std::collections::BTreeMap;
use std::rc::Rc;

use ironside_core::component::{BuildContext, Component, Event, EventPropagation, Key, WidgetNode};
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderStyle, FlexAlign, FlexDirection, FlexLayout, FontWeight, LayoutMode, Style,
};
use ironside_reactivity::Signal;

use crate::theme::current_theme_tokens;

use crate::controls::forms::basic::Button;

/// Single route entry on a [`NavigationStack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteEntry {
    pub path: String,
    pub title: String,
    pub params: BTreeMap<String, String>,
}

impl RouteEntry {
    pub fn new(path: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            title: title.into(),
            params: BTreeMap::new(),
        }
    }

    pub fn with_param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.insert(key.into(), value.into());
        self
    }
}

/// Reactive cross-platform navigation stack supporting push, pop, replace, and deep-link reset.
#[derive(Clone)]
pub struct NavigationStack {
    entries: Signal<Vec<RouteEntry>>,
}

impl NavigationStack {
    pub fn new(initial: RouteEntry) -> Self {
        Self {
            entries: Signal::new(vec![initial]),
        }
    }

    pub fn push(&self, entry: RouteEntry) {
        let mut stack = self.entries.get();
        stack.push(entry);
        self.entries.set(stack);
    }

    /// Pops the top route if more than one route remains, returning the popped entry.
    pub fn pop(&self) -> Option<RouteEntry> {
        let mut stack = self.entries.get();
        if stack.len() <= 1 {
            return None;
        }
        let popped = stack.pop();
        self.entries.set(stack);
        popped
    }

    pub fn replace(&self, entry: RouteEntry) {
        let mut stack = self.entries.get();
        if let Some(last) = stack.last_mut() {
            *last = entry;
        } else {
            stack.push(entry);
        }
        self.entries.set(stack);
    }

    pub fn reset(&self, root: RouteEntry) {
        self.entries.set(vec![root]);
    }

    pub fn can_go_back(&self) -> bool {
        self.entries.get().len() > 1
    }

    pub fn depth(&self) -> usize {
        self.entries.get().len()
    }

    pub fn current(&self) -> RouteEntry {
        self.entries
            .get()
            .last()
            .cloned()
            .unwrap_or_else(|| RouteEntry::new("/", ""))
    }
}

type RouteRenderer = Rc<dyn Fn(&RouteEntry, &NavigationStack, &mut BuildContext) -> WidgetNode>;

/// Component rendering the active route of a [`NavigationStack`] with optional header bar and
/// Alt+Left back shortcut.
pub struct RouterView {
    stack: NavigationStack,
    render_route: RouteRenderer,
    show_header: bool,
}

impl RouterView {
    pub fn new(
        stack: NavigationStack,
        render_route: impl Fn(&RouteEntry, &NavigationStack, &mut BuildContext) -> WidgetNode + 'static,
    ) -> Self {
        Self {
            stack,
            render_route: Rc::new(render_route),
            show_header: true,
        }
    }

    pub fn show_header(mut self, show: bool) -> Self {
        self.show_header = show;
        self
    }
}

impl Component for RouterView {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let nav_kb = self.stack.clone();
        ctx.on_event(move |event| {
            if let Event::Keyboard(k) = event
                && k.modifiers.alt
                && k.key == Key::ArrowLeft
                && nav_kb.pop().is_some()
            {
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });

        let tokens = current_theme_tokens();
        let current = self.stack.current();
        let can_back = self.stack.can_go_back();
        let mut children = Vec::new();

        if self.show_header {
            let mut header_items = Vec::new();
            if can_back {
                let nav_btn = self.stack.clone();
                header_items.push(WidgetNode::component(Button::new("← Back").on_click(
                    move || {
                        let _ = nav_btn.pop();
                    },
                )));
            }
            header_items.push(WidgetNode::text(current.title.clone()).with_style(Style {
                color: Some(tokens.text_title),
                font_size: Some(15.0),
                font_weight: Some(FontWeight::Bold),
                ..Style::empty()
            }));
            children.push(WidgetNode::container(header_items).with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    main_align: FlexAlign::Start,
                    cross_align: FlexAlign::Center,
                    gap: 10.0,
                })),
                padding: Some(Insets::new(8.0, 12.0, 8.0, 12.0)),
                background_color: Some(tokens.surface_panel),
                border: Some(Border {
                    width: 1.0,
                    color: tokens.border_normal,
                    style: BorderStyle::Solid,
                }),
                ..Style::default()
            }));
        }

        children.push((self.render_route)(&current, &self.stack, ctx));
        WidgetNode::container(children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                main_align: FlexAlign::Start,
                cross_align: FlexAlign::Stretch,
                gap: 8.0,
            })),
            ..Style::default()
        })
    }
}
