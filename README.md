<p style="text-align: center;">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/ironside-logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/ironside-logo-light.svg">
    <img alt="Ironside" src="docs/assets/brand/ironside-logo-light.svg" height="44">
  </picture>
</p>

# Ironside — Agent-First, Rust-First Cross-Platform Framework

**English** | [简体中文](README.zh-CN.md)

Ironside is a **Rust-first, zero-Web-runtime, pure-native seven-platform application and hybrid rendering framework** built for both humans and AI Agents across seven native production targets (**Windows, macOS, Linux, Android, iOS, HarmonyOS, and Embedded MCU (ESP32)**), **Terminal TUI**, and **Headless CLI / MCP**—with zero HTML, CSS, DOM, or WebView dependencies in its official core and renderers. Production Web browser targets are explicitly out of scope (`wasm-debug-host` is strictly an opt-in development-only debug host; any future web-like declarative syntax is strictly compile-time AOT lowered to **Native Atom** native binaries per ADR-0024 & ADR-0026).

## Core Features

- **Agent-First Headless Kernel**: Model-agnostic, Sans-I/O deterministic `Agent Kernel` (`ironside-kernel`) supporting `KernelApp`, typed `Action` pipelines, optimistic concurrency (`Revision`), `EditLease`, Default-Deny `Capability`, native `Approval`, and replayable `Action Log`.
- **Unified Semantic Tree**: Single semantic source of truth (`Semantic Tree` with stable `SemanticKey` paths and 8 standard semantic node families) serving AI Agent observation, headless automation, terminal fallback, and accessibility projection.
- **Standards-Based Protocol Adapters**: Dedicated `ironside-protocol` crate providing JSON Schema Draft 2020-12 contract validation, stateless JSON-RPC 2.0 / MCP (`2026-07-28`, with `2025-03-26` fallback) over stdio, Unix socket, Win32 Named Pipe, and Streamable HTTP `/mcp`, plus a `clig.dev`-aligned headless CLI (`--json` + POSIX exit codes).
- **Unified CLI (`is`), Developer MCP & Agent Skills**: Standalone pure-Rust `is` CLI (`crates/cli`, built-in `is mcp` developer server) and open-standard `skills/` (`agentskills.io/specification`) installable via `npx skills add yundu-ai/ironside`.
- **Rust First & No Web Runtime**: Components, reactive state, Taffy layout, hit testing, and event dispatch are built natively in Rust without HTML, CSS, DOM, or embedded WebView.
- **Renderer Independent**: The component/widget model, `Semantic Tree` default surface mapping, and `RenderScene` are decoupled from concrete rendering backends.
- **GPU First with Native Islands**: Defaults to custom GPU rendering (`wgpu` + `cosmic-text`) with opt-in Native View Islands for platform controls.
- **Terminal as a First-Class Citizen**: Dedicated `TerminalRenderer` backend (`crossterm` + `CellBuffer`) with external wakeup sync.
- **Clean Layered Modularity**: 21-crate Cargo workspace (v0.6.0) with a publishable single-crate entry point (`crates/ironside`), all five render backends grouped under `crates/render/`, and strict 5-layer unidirectional dependencies (including pure-Rust CPU `ironside-render-software` automatic fallback).
- **Plugin System**: Formal runtime plugin API, manifest model, and unified Default-Deny `Capability` governance.

## Target Platforms

See [FEATURE_MATRIX.md](FEATURE_MATRIX.md) for the full evidence-backed capability matrix (`Verified` / `Partial` / `Scaffold` / `Unsupported`).

| Platform                                 | Status      | Renderer / Boundary                                                  |
| ---------------------------------------- | ----------- | -------------------------------------------------------------------- |
| Headless / CLI / MCP                     | Verified    | Agent Kernel + Protocol Adapter                                      |
| Windows                                  | Verified    | GPU (`wgpu` DX12/Vulkan) / CPU `SoftwareRenderer` / Win32 Native Island |
| macOS                                    | Verified    | GPU (`wgpu` Metal) / CPU `SoftwareRenderer` / AppKit Native Island   |
| Linux                                    | Verified    | GPU (`wgpu` Vulkan) / CPU `SoftwareRenderer` / Wayland & X11 Native Island |
| Terminal                                 | Verified    | Terminal Cell (`crossterm` + `CellBuffer`)                           |
| Headless WebAssembly (`wasm32-wasip2`)   | Verified    | Headless Kernel tests / Wasmtime plugin sandbox (zero browser DOM)   |
| iOS                                      | Partial     | GPU (Metal 120Hz + CoreText `hvgl`) / UIKit (58-symbol tiered ABI; verified on physical iPhone 17 Pro via `xctrace`) |
| Android                                  | Scaffold    | GPU / Native (multi-module Gradle APK+AAR + generated Layer B Kotlin/JNI 58-symbol parity + `NotoSansCJK` mmap) |
| HarmonyOS                                | Scaffold    | GPU / ArkUI `XComponent` (DevEco HAP+HAR + generated Layer B ArkTS/N-API 58-symbol parity + `HarmonyOS_Sans_SC` mmap) |
| Embedded MCU (ESP32-S3 / ESP32-C3)       | Partial     | `#![no_std]` `ironside-render-embedded` (MIPI DBI-2 RGB565 / SSD1306 Mono1, 2 KB tile streaming, zero-reflash COBS+CRC-32 BinaryV1 live preview) |
| Web Browser / DOM Production             | Unsupported | Out of scope (`wasm-debug-host` dev debug only; Native Atom AOT)     |

## Project Structure

A 21-crate Cargo workspace organized by functional domain—with all five render backends grouped under `crates/render/` (ADR-0045) and a publishable single-crate `ironside` facade—enforcing strict 5-layer unidirectional dependencies (see [.agents/rules/ironside-architecture.md](.agents/rules/ironside-architecture.md)):

```text
crates/
├── reactivity/       # Layer 1 · ironside-reactivity: zero-dependency reactive kernel (Signal / Memo / Effect / Scope)
├── debug/            # Layer 1 · ironside-debug: zero-dependency debug events, ring buffer & zero-residue macros
├── core/             # Layer 2 · ironside-core: pure data & protocol kernel (types / geometry / style / component / widget / scene / render / text / a11y / semantic / agent)
├── kernel/           # Layer 3 · ironside-kernel: Sans-I/O headless Agent Kernel, Semantic Tree, Action/Revision/EditLease/Capability/Approval/Action Log
├── engine/           # Layer 3 · ironside-engine: reactive runtime, retained component state, Taffy layout, LazyAsset, Hit Test, SceneBuilder, dirty_diff, memory_renderer
├── platform/         # Layer 4 · ironside-platform: platform host (optional winit-host, Window, Surface, Native View Island, desktop services & AppUpdater)
├── render/           # Layer 4 · grouped render backends (`crates/render/*`, ADR-0045)
│   ├── gpu/          # Layer 4 · ironside-render-gpu: wgpu (WGSL) + cosmic-text GPU renderer, render thread, PipelineCache & Metal IOSurface zero-copy YUV media
│   ├── pdf/          # Layer 4 · ironside-render-pdf: optional pure-Rust searchable vector PDF 1.4 renderer (CJK Type0/SVG/Shading/Image) & SystemPrintBridge
│   ├── embedded/     # Layer 4 · ironside-render-embedded: `#![no_std]` Embedded Renderer, pixel codecs, COBS+CRC-32 BinaryV1 wire protocol & optional scene rasterizer
│   ├── software/     # Layer 4 · ironside-render-software: pure-Rust CPU tiny-skia + cosmic-text fallback renderer with dirty-rect partial redraws
│   └── terminal/     # Layer 4 · ironside-render-terminal: standalone crossterm Terminal Cell rendering backend
├── widget/           # Layer 4 · ironside-widget: standard UI component library, LazyRoute & Semantic Tree surface projection
├── widget-macros/    # Layer 4 · ironside-widget-macros: declarative UI procedural macros (`rsx!` / `ui!`, compile-time only)
├── plugins/          # Layer 4 · ironside-plugins: plugin API, manifest model, lazy activation_events, and unified Capability runtime
├── protocol/         # Layer 4 · ironside-protocol: JSON Schema Draft 2020-12, JSON-RPC 2.0 / MCP 2026-07-28 adapter, and headless CLI
├── ironside/         # Layer 5 · ironside (publishable): single-crate 60-second entry point (`ironside::prelude::*`, `run_window`, `HeadlessSession`)
├── ui/               # Layer 5 · ironside-ui: workspace showcase facade (DesktopHost, AppController, Daypulse, Gallery, examples)
├── devtools/         # Layer 5 · ironside-devtools: Debug Mode sinks, Perfetto export, TreeDoctor, time-travel replay, local Unix/Named-Pipe Inspector
├── testing/          # Layer 5 · ironside-testing: headless TestHarness, cross-backend visual goldens, fuzzing & public benchmarks
├── cli/              # Layer 5 · ironside-cli (`is`): unified developer CLI & MCP 2026-07-28 developer server
└── xtask/            # Layer 5 · ironside-xtask: internal release, topology, Platform Slice audit & quality-gate CLI (cargo release)

platform-shells/      # Native host shells for iOS, Android, HarmonyOS, and ESP32 MCU (`bridge-esp-hal` & `standalone-esp-idf`)
```

## Quick Start (60-Second Onboarding)

Get a pure-native GPU window running in **22 lines of `rsx!`** via the publishable single-crate `ironside` entry point (`crates/ironside/examples/counter.rs`):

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
                    <PrimaryButton on_click={count.updater(|n| *n += 1)}>"Increment"</PrimaryButton>
                </Row>
                <Text muted>"Pure-native Ironside UI — zero Web DOM / WebView."</Text>
            </Col>
        }
    }
}

fn main() {
    run_window("Ironside Counter", 420, 180, Counter(signal(0))).unwrap();
}
```

```bash
# 1. Run the 22-line pure-native GPU counter (`crates/ironside`)
cargo run -p ironside --example counter --locked

# 2. One-command 60-second Agent-First demo (Semantic Tree + MCP 2026-07-28 + Default-Deny Approval + NDJSON Replay)
bash scripts/demo-agent-first.sh

# 3. Agent-First flagship workbench (GPU / Terminal TUI / MCP 2026-07-28 / NDJSON replay)
#    Full walkthrough: docs/AGENT_FIRST_SHOWCASE.md | Reproducible --release metrics: docs/BENCHMARKS.md
cargo run -p ironside-ui --example workspace-pilot -- --gpu

# 4. Unified CLI (`is`), one-line installer (`scripts/install.sh`), MCP server, and Agent Skills
cargo install --path crates/cli --locked
is --json doctor
is --json schema list
is mcp --transport stdio
npx skills add yundu-ai/ironside
```

### Verified Benchmarks & Flagship Showcase

- **Reproducible `--release` Benchmarks ([docs/BENCHMARKS.md](docs/BENCHMARKS.md))**: 10,000-row variable-height virtual list scroll P50 **`185 µs`** (47 mounted nodes), 1,000-node single-signal update P50 **`289 µs`** (1 dirty node), `AgentKernel` deterministic dispatch **`39.4 µs`** P50 (`15,000+ ops/sec`), and **`0` idle frames** over 5 seconds.
- **Agent-First Flagship Showcase ([docs/AGENT_FIRST_SHOWCASE.md](docs/AGENT_FIRST_SHOWCASE.md))**: Experience `workspace-pilot` and `daypulse` across Desktop GPU, Terminal TUI, MCP `2026-07-28`, `EditLease`, Default-Deny `Capability` / inline `Approval`, and deterministic NDJSON time-travel replay.

<details>
<summary>More workspace examples (Headless CLI, MCP stdio, Terminal, Hybrid Native Island)</summary>

```bash
# Minimal hello-world example
cargo run -p ironside-ui --example hello-world

# Agent-First headless CLI observation (JSON Schema Draft 2020-12 output)
cargo run -p ironside-ui --example todo-agent -- --json observe

# MCP (JSON-RPC 2.0 stdio) server over TodoKernelApp
cargo run -p ironside-ui --example todo-agent -- --mcp-stdio

# Agent-First Todo attached to Terminal / Desktop GPU surfaces
cargo run -p ironside-ui --example todo-agent -- --terminal
cargo run -p ironside-ui --example todo-agent -- --gpu

# Interactive Terminal & Desktop GPU Todo List examples
cargo run -p ironside-ui --example todo-list
cargo run -p ironside-ui --example todo-list-gpu

# macOS hybrid rendering demo (GPU + AppKit Native View Island)
cargo run -p ironside-ui --example native-island-macos

# Full-featured multi-surface applications (Desktop GPU multi-window + Terminal TUI + CLI + MCP)
cargo run -p ironside-ui --example workspace-pilot -- --root .
cargo run -p ironside-ui --example task-runner -- --dir .
cargo run -p ironside-ui --example log-studio
```

</details>

## Development

Full CI quality gates (runnable locally as-is):

```bash
# Format check
cargo fmt --all -- --check

# Workspace Clippy check (host + Linux/Windows cross-target checks, warnings denied)
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc -- -D warnings

# Run the entire test suite
cargo test --workspace --locked

# Build all facade examples
cargo build -p ironside-ui --examples --locked

# Verify crates.io packaging
cargo publish --workspace --dry-run --locked
```

## Release

Releases are orchestrated via the built-in CLI (`cargo release`, powered by `crates/xtask`) together with GitHub Actions (`.github/workflows/release.yml`). Seventeen publishable crates are published automatically in topological order (`ironside-reactivity`, `ironside-debug`, `ironside-core`, `ironside-kernel`, `ironside-engine`, `ironside-platform`, `ironside-render-embedded`, `ironside-render-gpu`, `ironside-render-pdf`, `ironside-render-software`, `ironside-render-terminal`, `ironside-widget-macros`, `ironside-widget`, `ironside-protocol`, `ironside-devtools`, `ironside-cli`, `ironside`), while four workspace-only crates (`ironside-plugins`, `ironside-testing`, `ironside-ui`, `ironside-xtask`) opt out via `publish = false`.

```bash
# 1. Local dry run (bumps versions, syncs Cargo.lock, runs all gates & publish dry-run, then restores)
cargo release 0.6.0 --dry-run

# 2. Full automated release (bump -> gates -> commit -> tag v0.6.0 -> push to trigger GitHub Actions)
cargo release 0.6.0 --push
```

See [docs/RELEASE.md](docs/RELEASE.md) for one-time token/environment setup, publish scope, and troubleshooting.

## Documentation

- [README.zh-CN.md](README.zh-CN.md): Simplified Chinese README
- [docs/AGENT_FIRST_SHOWCASE.md](docs/AGENT_FIRST_SHOWCASE.md): 3-command Agent-First flagship walkthrough (`workspace-pilot` & `daypulse`)
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md): Reproducible `--release` runtime, GPU, memory, and binary-size benchmarks
- [FEATURE_MATRIX.md](FEATURE_MATRIX.md): Evidence-backed 7-target capability matrix
- [.agents/rules/ironside-architecture.md](.agents/rules/ironside-architecture.md): 21-crate five-layer workspace architecture, dependency layers, and coding standards
- [GLOSSARY.md](GLOSSARY.md): Canonical domain glossary (Chinese) / [docs/glossary.md](docs/glossary.md) (English quick reference)
- [docs/RELEASE.md](docs/RELEASE.md): Release workflow and `cargo release` CLI guide
- [docs/adr/](docs/adr/): Architecture Decision Records (ADR-0001 – ADR-0046)

## License

Apache License 2.0
