use ironside_ui::*;

struct HelloWorld(Signal<usize>);

impl Component for HelloWorld {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let top = row([
            text(format!("Count: {}", self.0.get())).title_md(),
            spacer(),
            primary_button("Increment", self.0.updater(|n| *n += 1)),
        ])
        .items_center()
        .gap(12.0);
        let sub = text("Hello, Ironside! Pure-native light & dark UI.").muted();
        col([top, sub]).surface().p(20.0).gap(12.0)
    }
}

fn main() {
    run_window("Ironside Hello World", 420, 180, HelloWorld(signal(0))).unwrap();
}
