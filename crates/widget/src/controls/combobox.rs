//! Filterable searchable [`ComboBox`] control.

use std::rc::Rc;

use ironside_core::component::{
    BuildContext, Component, Event, EventPropagation, Key, OverlaySpec, PointerButton,
    PointerEventKind, WidgetNode, WidgetSemantics,
};
use ironside_core::geometry::Insets;
use ironside_core::semantic::{SemanticKey, SemanticRole, SemanticState};
use ironside_core::style::{
    Border, BorderStyle, CursorShape, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Style,
};
use ironside_core::text::TextEditor;
use ironside_reactivity::Signal;

use crate::theme::current_theme_tokens;

use super::select::SelectOption;
use super::text_input::TextInput;

type ComboCallback = Rc<dyn Fn(String)>;

/// Filterable searchable [`ComboBox`] combining [`TextInput`] filtering with an overlay option list.
pub struct ComboBox {
    options: Vec<SelectOption>,
    selected: Signal<String>,
    query: Signal<TextEditor>,
    open: Signal<bool>,
    highlighted: Signal<usize>,
    placeholder: String,
    width: f32,
    on_change: Option<ComboCallback>,
    semantic_key: Option<SemanticKey>,
}

impl ComboBox {
    pub fn new(options: Vec<SelectOption>, selected: Signal<String>) -> Self {
        Self {
            options,
            selected,
            query: Signal::new(TextEditor::new()),
            open: Signal::new(false),
            highlighted: Signal::new(0),
            placeholder: "Search...".into(),
            width: 220.0,
            on_change: None,
            semantic_key: None,
        }
    }

    pub fn query_signal(mut self, query: Signal<TextEditor>) -> Self {
        self.query = query;
        self
    }

    pub fn open_signal(mut self, open: Signal<bool>) -> Self {
        self.open = open;
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(80.0);
        self
    }

    pub fn on_change(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    pub fn semantic_key(mut self, key: SemanticKey) -> Self {
        self.semantic_key = Some(key);
        self
    }
}

struct ComboOptionRow {
    option: SelectOption,
    highlighted: bool,
    selected: Signal<String>,
    query: Signal<TextEditor>,
    open: Signal<bool>,
    on_change: Option<ComboCallback>,
}

impl Component for ComboOptionRow {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let opt = self.option.clone();
        let selected = self.selected.clone();
        let query = self.query.clone();
        let open = self.open.clone();
        let on_change = self.on_change.clone();
        ctx.on_event(move |event| {
            if let Event::Pointer(p) = event
                && p.kind == PointerEventKind::Down
                && p.button == PointerButton::Left
            {
                selected.set(opt.value.clone());
                query.set(TextEditor::with_text(opt.label.clone()));
                open.set(false);
                if let Some(cb) = &on_change {
                    cb(opt.value.clone());
                }
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });
        let tokens = current_theme_tokens();
        WidgetNode::container(vec![
            WidgetNode::text(self.option.label.clone()).with_style(Style {
                color: Some(if self.highlighted {
                    tokens.text_on_accent
                } else {
                    tokens.text_primary
                }),
                ..Style::empty()
            }),
        ])
        .with_style(Style {
            padding: Some(Insets::new(4.0, 8.0, 4.0, 8.0)),
            background_color: Some(if self.highlighted {
                tokens.accent_primary
            } else {
                tokens.surface_popup
            }),
            cursor: Some(CursorShape::Pointer),
            ..Style::default()
        })
    }
}

impl Component for ComboBox {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let needle = self.query.get().text.to_lowercase();
        let filtered: Vec<SelectOption> = self
            .options
            .iter()
            .filter(|o| needle.is_empty() || o.label.to_lowercase().contains(&needle))
            .cloned()
            .collect();

        let filtered_ev = filtered.clone();
        let selected = self.selected.clone();
        let query = self.query.clone();
        let open = self.open.clone();
        let highlighted = self.highlighted.clone();
        let on_change = self.on_change.clone();

        ctx.on_event(move |event| match event {
            Event::Dismiss(_) => {
                if open.get() {
                    open.set(false);
                    EventPropagation::Stop
                } else {
                    EventPropagation::Continue
                }
            }
            Event::Keyboard(k) if !filtered_ev.is_empty() => match k.key {
                Key::ArrowDown => {
                    open.set(true);
                    highlighted.set((highlighted.get() + 1) % filtered_ev.len());
                    EventPropagation::Stop
                }
                Key::ArrowUp => {
                    open.set(true);
                    let cur = highlighted.get();
                    highlighted.set(if cur == 0 {
                        filtered_ev.len() - 1
                    } else {
                        cur - 1
                    });
                    EventPropagation::Stop
                }
                Key::Enter if open.get() => {
                    let idx = highlighted.get().min(filtered_ev.len() - 1);
                    let picked = &filtered_ev[idx];
                    selected.set(picked.value.clone());
                    query.set(TextEditor::with_text(picked.label.clone()));
                    open.set(false);
                    if let Some(cb) = &on_change {
                        cb(picked.value.clone());
                    }
                    EventPropagation::Stop
                }
                Key::Escape if open.get() => {
                    open.set(false);
                    EventPropagation::Stop
                }
                _ => EventPropagation::Continue,
            },
            _ => EventPropagation::Continue,
        });

        let open_on_change = self.open.clone();
        let hi_reset = self.highlighted.clone();
        let filtered_submit = filtered.clone();
        let selected_submit = self.selected.clone();
        let query_submit = self.query.clone();
        let open_submit = self.open.clone();
        let hi_submit = self.highlighted.clone();
        let on_change_submit = self.on_change.clone();
        let input = TextInput::new(self.query.clone())
            .placeholder(self.placeholder.clone())
            .width(self.width)
            .on_change(move |_| {
                open_on_change.set(true);
                hi_reset.set(0);
            })
            .on_submit(move |_| {
                if open_submit.get() && !filtered_submit.is_empty() {
                    let idx = hi_submit.get().min(filtered_submit.len() - 1);
                    let picked = &filtered_submit[idx];
                    selected_submit.set(picked.value.clone());
                    query_submit.set(TextEditor::with_text(picked.label.clone()));
                    open_submit.set(false);
                    if let Some(cb) = &on_change_submit {
                        cb(picked.value.clone());
                    }
                }
            });

        let tokens = current_theme_tokens();
        let mut children = vec![WidgetNode::component(input)];
        if self.open.get() && !filtered.is_empty() {
            let hi = self.highlighted.get().min(filtered.len() - 1);
            let rows: Vec<WidgetNode> = filtered
                .into_iter()
                .enumerate()
                .map(|(idx, opt)| {
                    WidgetNode::keyed_component(
                        format!("combo-opt-{}", opt.value),
                        ComboOptionRow {
                            option: opt,
                            highlighted: idx == hi,
                            selected: self.selected.clone(),
                            query: self.query.clone(),
                            open: self.open.clone(),
                            on_change: self.on_change.clone(),
                        },
                    )
                })
                .collect();
            let popup = WidgetNode::container(rows).with_style(Style {
                width: Some(self.width),
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Column,
                    main_align: FlexAlign::Start,
                    cross_align: FlexAlign::Stretch,
                    gap: 2.0,
                })),
                background_color: Some(tokens.surface_popup),
                border: Some(Border {
                    width: 1.0,
                    color: tokens.border_normal,
                    style: BorderStyle::Solid,
                }),
                corner_radius: Some(6.0),
                ..Style::default()
            });
            children.push(WidgetNode::overlay(OverlaySpec::popover(), popup));
        }

        let mut node = WidgetNode::container(children);
        if let Some(key) = &self.semantic_key {
            node = node.semantics(
                WidgetSemantics::new(key.clone(), SemanticRole::Select)
                    .with_value(self.selected.get())
                    .with_state(SemanticState {
                        expanded: Some(self.open.get()),
                        ..SemanticState::default()
                    }),
            );
        }
        node
    }
}
