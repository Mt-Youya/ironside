//! Standalone overlay [`DropdownMenu`] and [`MenuItem`] control.

use std::rc::Rc;

use ironside_core::component::{
    BuildContext, Component, Event, EventPropagation, Key, OverlaySpec, PointerButton,
    PointerEventKind, WidgetNode, WidgetSemantics,
};
use ironside_core::geometry::{Insets, Point};
use ironside_core::semantic::{SemanticKey, SemanticRole, SemanticState};
use ironside_core::style::{
    Border, BorderStyle, CursorShape, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style,
};
use ironside_reactivity::Signal;

use crate::theme::current_theme_tokens;

type MenuActionCallback = Rc<dyn Fn(String)>;

/// Entry inside a standalone [`DropdownMenu`] / context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub disabled: bool,
}

impl MenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Standalone overlay menu supporting keyboard Arrow/Enter/Escape navigation and anchor positioning.
pub struct DropdownMenu {
    open: Signal<bool>,
    items: Vec<MenuItem>,
    highlighted: Signal<usize>,
    anchor: Option<Point<f32>>,
    on_select: Option<MenuActionCallback>,
    semantic_key: Option<SemanticKey>,
}

impl DropdownMenu {
    pub fn new(open: Signal<bool>, items: Vec<MenuItem>) -> Self {
        Self {
            open,
            items,
            highlighted: Signal::new(0),
            anchor: None,
            on_select: None,
            semantic_key: None,
        }
    }

    pub fn anchor_point(mut self, point: Point<f32>) -> Self {
        self.anchor = Some(point);
        self
    }

    pub fn on_select(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }

    pub fn semantic_key(mut self, key: SemanticKey) -> Self {
        self.semantic_key = Some(key);
        self
    }
}

struct MenuItemRow {
    item: MenuItem,
    highlighted: bool,
    open: Signal<bool>,
    on_select: Option<MenuActionCallback>,
    semantic_key: Option<SemanticKey>,
}

impl Component for MenuItemRow {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let id = self.item.id.clone();
        let disabled = self.item.disabled;
        let open = self.open.clone();
        let on_select = self.on_select.clone();
        ctx.on_event(move |event| {
            if disabled {
                return EventPropagation::Continue;
            }
            if let Event::Pointer(p) = event
                && p.kind == PointerEventKind::Down
                && p.button == PointerButton::Left
            {
                open.set(false);
                if let Some(cb) = &on_select {
                    cb(id.clone());
                }
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });

        let tokens = current_theme_tokens();
        let mut node =
            WidgetNode::container(vec![WidgetNode::text(self.item.label.clone()).with_style(
                Style {
                    color: Some(if self.item.disabled {
                        tokens.text_muted
                    } else if self.highlighted {
                        tokens.text_on_accent
                    } else {
                        tokens.text_primary
                    }),
                    ..Style::empty()
                },
            )])
            .with_style(Style {
                padding: Some(Insets::new(5.0, 10.0, 5.0, 10.0)),
                background_color: Some(if self.highlighted && !self.item.disabled {
                    tokens.accent_primary
                } else {
                    tokens.surface_popup
                }),
                corner_radius: Some(4.0),
                cursor: Some(if self.item.disabled {
                    CursorShape::NotAllowed
                } else {
                    CursorShape::Pointer
                }),
                ..Style::default()
            });
        if let Some(key) = &self.semantic_key {
            node = node.semantics(
                WidgetSemantics::new(key.clone(), SemanticRole::MenuItem)
                    .with_label(self.item.label.clone())
                    .with_state(SemanticState {
                        disabled: self.item.disabled,
                        ..SemanticState::default()
                    }),
            );
        }
        node
    }
}

impl Component for DropdownMenu {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        ctx.set_focusable(true);
        let open = self.open.clone();
        let items = self.items.clone();
        let highlighted = self.highlighted.clone();
        let on_select = self.on_select.clone();

        ctx.on_event(move |event| match event {
            Event::Dismiss(_) => {
                if open.get() {
                    open.set(false);
                    EventPropagation::Stop
                } else {
                    EventPropagation::Continue
                }
            }
            Event::Keyboard(k) if open.get() && !items.is_empty() => match k.key {
                Key::ArrowDown => {
                    highlighted.set((highlighted.get() + 1) % items.len());
                    EventPropagation::Stop
                }
                Key::ArrowUp => {
                    let cur = highlighted.get();
                    highlighted.set(if cur == 0 { items.len() - 1 } else { cur - 1 });
                    EventPropagation::Stop
                }
                Key::Enter | Key::Space => {
                    let idx = highlighted.get().min(items.len() - 1);
                    if !items[idx].disabled {
                        open.set(false);
                        if let Some(cb) = &on_select {
                            cb(items[idx].id.clone());
                        }
                    }
                    EventPropagation::Stop
                }
                Key::Escape => {
                    open.set(false);
                    EventPropagation::Stop
                }
                _ => EventPropagation::Continue,
            },
            _ => EventPropagation::Continue,
        });

        if !self.open.get() {
            return WidgetNode::empty();
        }

        let tokens = current_theme_tokens();
        let hi = self.highlighted.get();
        let rows: Vec<WidgetNode> = self
            .items
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let item_key = self
                    .semantic_key
                    .as_ref()
                    .and_then(|b| SemanticKey::new(format!("{}/item-{idx}", b.as_str())).ok());
                WidgetNode::keyed_component(
                    format!("menu-item-{}", item.id),
                    MenuItemRow {
                        item: item.clone(),
                        highlighted: idx == hi,
                        open: self.open.clone(),
                        on_select: self.on_select.clone(),
                        semantic_key: item_key,
                    },
                )
            })
            .collect();

        let mut panel = WidgetNode::container(rows).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                main_align: FlexAlign::Start,
                cross_align: FlexAlign::Stretch,
                gap: 2.0,
            })),
            padding: Some(Insets::all(4.0)),
            background_color: Some(tokens.surface_popup),
            border: Some(Border {
                width: 1.0,
                color: tokens.border_normal,
                style: BorderStyle::Solid,
            }),
            corner_radius: Some(6.0),
            ..Style::default()
        });
        if let Some(key) = &self.semantic_key {
            panel = panel.semantics(WidgetSemantics::new(key.clone(), SemanticRole::Menu));
        }

        let spec = match self.anchor {
            Some(pt) => OverlaySpec::menu(pt),
            None => OverlaySpec::popover(),
        };
        WidgetNode::overlay(spec, panel)
    }
}
