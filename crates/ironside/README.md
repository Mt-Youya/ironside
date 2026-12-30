# `ironside`

Lightweight Layer-5 single-crate public entry point for the **Ironside** pure-native Rust-first & Agent-first cross-platform framework (ADR-0038, ADR-0043, ADR-0049, ADR-0052, ADR-0053).

- **Zero Web DOM / WebView**: Pure-native GPU rendering (`wgpu` + `cosmic-text`) with default desktop **AccessKit** accessibility enabled out of the box.
- **Zero unpublished transitive dependencies**: Composes only published Layer 1–4 crates (`ironside-reactivity`, `ironside-core`, `ironside-kernel`, `ironside-engine`, `ironside-widget`, `ironside-widget-macros`, plus optional `ironside-platform`, `ironside-render-gpu`, `ironside-render-software`, `ironside-render-terminal`, `ironside-protocol`).
- **Platform Slice pruning**: Disable default features (`default-features = false, features = ["bitmap"]`) on mobile or headless targets for zero `winit`, zero `accesskit`, and zero Web DOM dependencies.

## Quick Start

```rust
use ironside::prelude::*;

struct Counter(Signal<usize>);

impl Component for Counter {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let count = self.0;
        rsx! {
            <Col surface p={20} gap={12}>
                <Row items-center gap={12}>
                    <Text title_md>"Count: " {count.get()}</Text>
                    <Spacer />
                    <PrimaryButton on_click={count.updater(|n| *n += 1)}>
                        "Increment"
                    </PrimaryButton>
                </Row>
                <Text muted>"Pure-native Ironside counter with default AccessKit."</Text>
            </Col>
        }
    }
}

fn main() {
    run_window("Ironside Counter", 420, 180, Counter(signal(0))).unwrap();
}
```

## Feature Flags

| Feature | Default | Purpose |
| :--- | :---: | :--- |
| `desktop` | Yes | Native `winit` desktop window host + `GpuRenderer` (`wgpu` + `cosmic-text`) + default `a11y-accesskit` + system clipboard |
| `bitmap` | Yes | PNG/JPEG image decoding via `ironside-engine/bitmap` |
| `software` | No | Pure-Rust CPU `tiny-skia` `SoftwareRenderer` (`ironside-render-software`) |
| `terminal` | No | Terminal Cell `TerminalRenderer` (`ironside-render-terminal`) |
| `protocol` | No | JSON Schema Draft 2020-12 & MCP `2026-07-28` adapter (`ironside-protocol`) |
