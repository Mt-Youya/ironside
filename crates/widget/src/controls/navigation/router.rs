//! Cross-platform declarative navigation stack and [`RouterView`].

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use ironside_core::component::{BuildContext, Component, Event, EventPropagation, Key, WidgetNode};
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderStyle, FlexAlign, FlexDirection, FlexLayout, FontWeight, LayoutMode, Style,
};
use ironside_reactivity::{Scope, Signal};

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
type LazyRouteFactory = Rc<dyn Fn(&RouteEntry, &NavigationStack, &Scope) -> Box<dyn Component>>;

/// Lifecycle policy controlling what happens to a [`LazyRoute`]'s reactive [`Scope`] and
/// component instance when navigation leaves the route (ADR-0043 / Ticket 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnmountPolicy {
    /// Immediately disposes the route's [`Scope`] (running `on_cleanup` hooks) and drops its
    /// component state as soon as the route is no longer active.
    #[default]
    DestroyOnPop,
    /// Retains the route's [`Scope`] and component instance across tab/route switches so form
    /// drafts and scroll positions survive without rebuild.
    KeepAlive,
}

/// Declarative lazy route definition registered on [`RouterView::lazy`].
///
/// The factory closure is never invoked until the route is first visited.
#[derive(Clone)]
pub struct LazyRoute {
    pub path: String,
    pub unmount_policy: UnmountPolicy,
    factory: LazyRouteFactory,
}

impl LazyRoute {
    /// Registers a lazy route for `path` with the default [`UnmountPolicy::DestroyOnPop`].
    pub fn new<C: Component + 'static>(
        path: impl Into<String>,
        factory: impl Fn(&RouteEntry, &NavigationStack, &Scope) -> C + 'static,
    ) -> Self {
        Self {
            path: path.into(),
            unmount_policy: UnmountPolicy::DestroyOnPop,
            factory: Rc::new(move |entry, nav, scope| Box::new(factory(entry, nav, scope))),
        }
    }

    pub fn with_unmount_policy(mut self, policy: UnmountPolicy) -> Self {
        self.unmount_policy = policy;
        self
    }

    pub fn keep_alive(mut self) -> Self {
        self.unmount_policy = UnmountPolicy::KeepAlive;
        self
    }

    pub fn destroy_on_pop(mut self) -> Self {
        self.unmount_policy = UnmountPolicy::DestroyOnPop;
        self
    }
}

struct MountedLazyRoute {
    scope: Scope,
    unmount_policy: UnmountPolicy,
    component: Rc<dyn Component>,
}

struct LazyRoutePool {
    routes: Vec<LazyRoute>,
    mounted: HashMap<String, MountedLazyRoute>,
    active_path: Option<String>,
    fallback: Option<RouteRenderer>,
}

impl LazyRoutePool {
    fn resolve_active(
        &mut self,
        entry: &RouteEntry,
        stack: &NavigationStack,
        ctx: &mut BuildContext,
    ) -> WidgetNode {
        if let Some(prev) = self.active_path.as_deref()
            && prev != entry.path
        {
            let should_destroy = self
                .mounted
                .get(prev)
                .is_some_and(|m| m.unmount_policy == UnmountPolicy::DestroyOnPop);
            if should_destroy
                && let Some(removed) = self.mounted.remove(prev)
            {
                removed.scope.dispose();
            }
        }
        self.active_path = Some(entry.path.clone());

        if !self.mounted.contains_key(&entry.path)
            && let Some(def) = self.routes.iter().find(|r| r.path == entry.path)
        {
            let scope = Scope::new();
            let factory = Rc::clone(&def.factory);
            let boxed = scope.run(|| factory(entry, stack, &scope));
            self.mounted.insert(
                entry.path.clone(),
                MountedLazyRoute {
                    scope,
                    unmount_policy: def.unmount_policy,
                    component: Rc::from(boxed),
                },
            );
        }

        if let Some(mounted) = self.mounted.get(&entry.path) {
            mounted.component.build(ctx)
        } else if let Some(fb) = &self.fallback {
            fb(entry, stack, ctx)
        } else {
            WidgetNode::text(format!("Route not found: {}", entry.path))
        }
    }

    fn evict(&mut self, path: &str) -> bool {
        if let Some(removed) = self.mounted.remove(path) {
            removed.scope.dispose();
            true
        } else {
            false
        }
    }

    fn clear_all(&mut self) {
        for (_, mounted) in self.mounted.drain() {
            mounted.scope.dispose();
        }
    }
}

enum RouterMode {
    Eager(RouteRenderer),
    Lazy(Rc<RefCell<LazyRoutePool>>),
}

/// Component rendering the active route of a [`NavigationStack`] with optional header bar,
/// Alt+Left back shortcut, and optional lazy route mounting with [`UnmountPolicy`].
pub struct RouterView {
    stack: NavigationStack,
    mode: RouterMode,
    show_header: bool,
}

impl RouterView {
    pub fn new(
        stack: NavigationStack,
        render_route: impl Fn(&RouteEntry, &NavigationStack, &mut BuildContext) -> WidgetNode + 'static,
    ) -> Self {
        Self {
            stack,
            mode: RouterMode::Eager(Rc::new(render_route)),
            show_header: true,
        }
    }

    /// Creates a lazy [`RouterView`] whose routes are instantiated on demand only when visited,
    /// with per-route [`Scope`] lifecycle management (`DestroyOnPop` vs `KeepAlive`).
    pub fn lazy(stack: NavigationStack, routes: Vec<LazyRoute>) -> Self {
        Self {
            stack,
            mode: RouterMode::Lazy(Rc::new(RefCell::new(LazyRoutePool {
                routes,
                mounted: HashMap::new(),
                active_path: None,
                fallback: None,
            }))),
            show_header: true,
        }
    }

    /// Sets an optional fallback renderer for unmatched paths in [`RouterView::lazy`].
    pub fn with_fallback(
        self,
        fallback: impl Fn(&RouteEntry, &NavigationStack, &mut BuildContext) -> WidgetNode + 'static,
    ) -> Self {
        if let RouterMode::Lazy(pool) = &self.mode {
            pool.borrow_mut().fallback = Some(Rc::new(fallback));
        }
        self
    }

    /// Explicitly evicts and disposes a mounted (including `KeepAlive`) lazy route by path.
    pub fn evict_route(&self, path: &str) -> bool {
        match &self.mode {
            RouterMode::Lazy(pool) => pool.borrow_mut().evict(path),
            RouterMode::Eager(_) => false,
        }
    }

    /// Disposes and clears all mounted lazy route instances (including `KeepAlive` routes).
    pub fn clear_mounted_routes(&self) {
        if let RouterMode::Lazy(pool) = &self.mode {
            pool.borrow_mut().clear_all();
        }
    }

    /// Returns the number of currently mounted lazy route instances (zero for eager mode).
    pub fn mounted_route_count(&self) -> usize {
        match &self.mode {
            RouterMode::Lazy(pool) => pool.borrow().mounted.len(),
            RouterMode::Eager(_) => 0,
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

        let active_body = match &self.mode {
            RouterMode::Eager(render_route) => render_route(&current, &self.stack, ctx),
            RouterMode::Lazy(pool) => pool.borrow_mut().resolve_active(&current, &self.stack, ctx),
        };
        children.push(active_body);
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
