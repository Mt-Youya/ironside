use ironside_core::component::{
    BuildContext, Component, PointerButton, PointerEvent, PointerEventKind, WidgetNode,
};
use ironside_core::geometry::Size;
use ironside_core::style::{Color, LayoutMode};
use ironside_engine::layout::{Constraints, LayoutTree, MonospaceTextMeasurer};
use ironside_engine::runtime::Runtime;
use ironside_reactivity::{Signal, signal};
use ironside_widget::{StyledNode, col, primary_button, row, spacer, text, ui};

struct FluentCounter(Signal<usize>);

impl Component for FluentCounter {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let n = self.0.get();
        col([
            row([
                text(format!("Count: {n}")).title_md(),
                spacer(),
                primary_button("Add", self.0.updater(|v| *v += 1)),
            ])
            .items_center()
            .gap(8.0),
            text("Subtitle").muted().p_start(4.0),
        ])
        .surface()
        .p(16.0)
        .gap(10.0)
    }
}

struct MacroShorthandCard(Signal<usize>);

impl Component for MacroShorthandCard {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let n = self.0.get();
        ui! {
            col {
                p: 16.0,
                gap: 10.0,
                bg: Color::rgb(18, 22, 32),
                rounded: 8.0,
                row {
                    items_center: true,
                    gap: 8.0,
                    text(format!("Macro: {n}")) {
                        font_size: 18.0,
                        bold: true,
                        color: Color::white(),
                    }
                    container {
                        px: 10.0,
                        py: 6.0,
                        bg: Color::rgb(59, 130, 246),
                        rounded: 6.0,
                        cursor_pointer: true,
                        focusable: true,
                        on_click: self.0.updater(|v| *v += 1),
                        text("Bump") { color: Color::white() }
                    }
                }
            }
        }
    }
}

#[test]
fn zero_macro_fluent_builders_and_signal_updater_drive_interactive_counter() {
    let count = signal(0usize);
    let mut rt = Runtime::new();
    let root = rt.mount(FluentCounter(count.clone()));
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(
        Constraints::tight(Size::new(360.0, 120.0)),
        &MonospaceTextMeasurer::default(),
    );

    // Verify fluent chained calls merge styles cumulatively rather than overwriting earlier props.
    let root_style = rt
        .widget_tree()
        .unwrap()
        .get(root)
        .unwrap()
        .style()
        .unwrap();
    assert!(root_style.background_color.is_some());
    assert!(root_style.padding.is_some());
    assert!(
        matches!(root_style.layout, Some(LayoutMode::Flex(ref f)) if (f.gap - 10.0).abs() < 1e-4)
    );

    // Find the clickable Button inside the row and dispatch a left click.
    let tree = rt.widget_tree().unwrap();
    let row_id = tree.get(root).unwrap().children()[0];
    let btn_id = tree.get(row_id).unwrap().children()[2];
    let rect = layout.geometry(btn_id).unwrap().rect;
    let pos = (rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
    rt.dispatch_pointer(
        Some(btn_id),
        PointerEvent::down(btn_id, pos, PointerButton::Left),
    )
    .unwrap();
    let mut up = PointerEvent::down(btn_id, pos, PointerButton::Left);
    up.kind = PointerEventKind::Up;
    rt.dispatch_pointer(Some(btn_id), up).unwrap();
    rt.update();
    assert_eq!(count.get(), 1);
}

#[test]
fn compact_ui_macro_style_shorthands_compile_and_handle_clicks() {
    let count = signal(5usize);
    let mut rt = Runtime::new();
    let root = rt.mount(MacroShorthandCard(count.clone()));
    let mut layout = LayoutTree::new();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(
        Constraints::tight(Size::new(360.0, 120.0)),
        &MonospaceTextMeasurer::default(),
    );

    let root_style = rt
        .widget_tree()
        .unwrap()
        .get(root)
        .unwrap()
        .style()
        .unwrap();
    assert!(
        matches!(root_style.layout, Some(LayoutMode::Flex(ref f)) if (f.gap - 10.0).abs() < 1e-4)
    );
    assert_eq!(root_style.corner_radius, Some(8.0));

    let row_id = rt.widget_tree().unwrap().get(root).unwrap().children()[0];
    let btn_id = rt.widget_tree().unwrap().get(row_id).unwrap().children()[1];
    let rect = layout.geometry(btn_id).unwrap().rect;
    let pos = (rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
    rt.dispatch_pointer(
        Some(btn_id),
        PointerEvent::down(btn_id, pos, PointerButton::Left),
    )
    .unwrap();
    rt.update();
    assert_eq!(count.get(), 6);
}
