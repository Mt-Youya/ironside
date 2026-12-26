//! First-class layout composition primitives (`row`, `col`, `stack`, `spacer`), zero-macro fluent
//! styling (`StyledNode`, `text`, `primary_button`), and inline interactive event wrappers.

mod fluent;

pub use fluent::{StyledNode, primary_button, text};

use std::cell::RefCell;
use std::rc::Rc;

use ironside_core::component::{
    BuildContext, Component, Event, EventPropagation, PointerButton, PointerEventKind, WidgetNode,
};
use ironside_core::style::{CursorShape, Style};

/// Builds a horizontal flex container (`FlexDirection::Row`).
pub fn row(children: impl IntoIterator<Item = WidgetNode>) -> WidgetNode {
    WidgetNode::container(children.into_iter().collect()).with_style(Style::empty().flex_row())
}

/// Builds a vertical flex container (`FlexDirection::Column`).
pub fn col(children: impl IntoIterator<Item = WidgetNode>) -> WidgetNode {
    WidgetNode::container(children.into_iter().collect()).with_style(Style::empty().flex_col())
}

/// Builds a layered stack container (`LayoutMode::Stack`).
pub fn stack(children: impl IntoIterator<Item = WidgetNode>) -> WidgetNode {
    WidgetNode::container(children.into_iter().collect()).with_style(Style::empty().stack())
}

/// Builds a flexible spacer that expands to fill remaining space (`flex_grow: 1.0`).
pub fn spacer() -> WidgetNode {
    WidgetNode::container(Vec::new()).with_style(Style::empty().flex_grow(1.0))
}

/// Builds a fixed-size spacer (`width = size`, `height = size`).
pub fn spacer_px(size: f32) -> WidgetNode {
    WidgetNode::container(Vec::new()).with_style(Style::empty().size(size, size))
}

type InlineEventHandler = Rc<dyn Fn(&Event) -> EventPropagation>;

/// Lightweight inline [`Component`] wrapper that attaches event handlers and focusability
/// directly to a single target [`WidgetNode`] without defining a dedicated component struct.
pub struct Interactive {
    node: RefCell<Option<WidgetNode>>,
    handlers: Vec<InlineEventHandler>,
    focusable: Option<bool>,
}

impl Interactive {
    pub fn new(node: WidgetNode) -> Self {
        Self {
            node: RefCell::new(Some(node)),
            handlers: Vec::new(),
            focusable: None,
        }
    }

    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = Some(focusable);
        self
    }

    pub fn on_event(mut self, handler: impl Fn(&Event) -> EventPropagation + 'static) -> Self {
        self.handlers.push(Rc::new(handler));
        self
    }

    pub fn on_click(self, handler: impl Fn() + 'static) -> Self {
        self.on_event(move |ev| {
            if let Event::Pointer(p) = ev
                && p.kind == PointerEventKind::Down
                && p.button == PointerButton::Left
            {
                handler();
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        })
    }

    pub fn into_node(self) -> WidgetNode {
        WidgetNode::component(self)
    }
}

impl Component for Interactive {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        if let Some(focusable) = self.focusable {
            ctx.set_focusable(focusable);
        }
        for handler in &self.handlers {
            let h = Rc::clone(handler);
            ctx.on_event(move |ev| h(ev));
        }
        self.node
            .borrow_mut()
            .take()
            .unwrap_or_else(WidgetNode::empty)
    }
}

/// Wraps any [`WidgetNode`] in an [`Interactive`] builder for inline event/focus attachment.
pub fn interactive(node: WidgetNode) -> Interactive {
    Interactive::new(node)
}

/// Attaches a left-click callback directly to `node` (also sets `CursorShape::Pointer` if unset).
pub fn on_click(node: WidgetNode, handler: impl Fn() + 'static) -> WidgetNode {
    let styled = node.with_style(Style::empty().cursor(CursorShape::Pointer));
    Interactive::new(styled).on_click(handler).into_node()
}

/// Attaches a general [`Event`] handler directly to `node`.
pub fn on_event(
    node: WidgetNode,
    handler: impl Fn(&Event) -> EventPropagation + 'static,
) -> WidgetNode {
    Interactive::new(node).on_event(handler).into_node()
}
