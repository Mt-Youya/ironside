use ironside_ui::*;

struct HelloWorld {
    count: Signal<usize>,
}

impl Component for HelloWorld {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let count = self.count.get();
        let counter = self.count.clone();
        ui! {
            col {
                style: Style::empty()
                    .padding_all(16.0)
                    .gap(12.0)
                    .bg(Color::rgb(20, 24, 32)),
                row {
                    style: Style::empty().gap(8.0).cross_align(FlexAlign::Center),
                    text(format!("Count: {count}")) {
                        style: Style::empty().font_size(18.0).bold().color(Color::white()),
                    }
                    spacer
                    container {
                        style: Style::empty()
                            .padding_xy(12.0, 6.0)
                            .radius(6.0)
                            .bg(Color::rgb(59, 130, 246))
                            .cursor(CursorShape::Pointer)
                            .on_hover(Style::empty().bg(Color::rgb(96, 165, 250))),
                        focusable: true,
                        on_click: move || {
                            counter.update(|n| *n += 1);
                        },
                        text("Increment") {
                            style: Style::empty().color(Color::white()),
                        }
                    }
                }
                text("Hello, Ironside!") {
                    style: Style::empty().color(Color::rgb(148, 163, 184)),
                }
            }
        }
    }
}

fn main() {
    let _app = Application::new().with_component(HelloWorld { count: signal(0) });
    println!("Ironside Hello World!");
}
