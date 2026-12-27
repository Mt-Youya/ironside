<p style="text-align: center;">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/ironside-logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/ironside-logo-light.svg">
    <img alt="Ironside" src="docs/assets/brand/ironside-logo-light.svg" height="44">
  </picture>
</p>

# Ironside — Agent-First, Rust-First Cross-Platform Framework

**English** | [简体中文](README.zh-CN.md)

Ironside is a **Rust-first, zero-Web-runtime, pure-native six-platform application and hybrid rendering framework** built for both humans and AI Agents across six native OS targets (**Windows, macOS, Linux, Android, iOS, HarmonyOS**), **Terminal TUI**, and **Headless CLI / MCP**—with zero HTML, CSS, DOM, or WebView dependencies in its official core and renderers. Production Web browser targets are explicitly out of scope (`wasm-debug-host` is strictly an opt-in development-only debug host; any future web-like declarative syntax is strictly compile-time AOT lowered to **Native Atom** native binaries per ADR-0024 & ADR-0026).

## Core Features

- **Agent-First Headless Kernel**: Model-agnostic, Sans-I/O deterministic `Agent Kernel` (`ironside-kernel`) supporting `KernelApp`, typed `Action` pipelines, optimistic concurrency (`Revision`), `EditLease`, Default-Deny `Capability`, native `Approval`, and replayable `Action Log`.
- **Unified Semantic Tree**: Single semantic source of truth (`Semantic Tree` with stable `SemanticKey` paths and 8 standard semantic node families) serving AI Agent observation, headless automation, terminal fallback, and accessibility projection.
- **Standards-Based Protocol Adapters**: Dedicated `ironside-protocol` crate providing JSON Schema Draft 2020-12 contract validation, stateless JSON-RPC 2.0 / MCP (`2026-07-28`, with `2025-03-26` fallback) over stdio, Unix socket, Win32 Named Pipe, and Streamable HTTP `/mcp`, plus a `clig.dev`-aligned headless CLI (`--json` + POSIX exit codes).
- **Unified CLI (`is`), Developer MCP & Agent Skills**: Standalone pure-Rust `is` CLI (`crates/cli`, built-in `is mcp` developer server) and open-standard `skills/` (`agentskills.io/specification`) installable via `npx skills add yundu-ai/ironside`.
- **Rust First & No Web Runtime**: Components, reactive state, Taffy layout, hit testing, and event dispatch are built natively in Rust without HTML, CSS, DOM, or embedded WebView.
- **Renderer Independent**: The component/widget model, `Semantic Tree` default surface mapping, and `RenderScene` are decoupled from concrete rendering backends.
- **GPU First with Native Islands**: Defaults to custom GPU rendering (`wgpu` + `cosmic-text`) with opt-in Native View Islands for platform controls.
- **Terminal as a First-Class Citizen**: Dedicated `TerminalRenderer` backend (`crossterm` + `CellBuffer`) with external wakeup sync.
- **Clean Layered Modularity**: 20-crate Cargo workspace (v0.6.0) with all render backends grouped under `crates/render/` and strict 5-layer unidirectional dependencies (including pure-Rust CPU `ironside-render-software` automatic fallback).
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
| iOS                                      | Partial     | GPU (Metal 120Hz + CoreText `hvgl`) / UIKit (47-symbol tiered ABI; verified on physical iPhone 17 Pro via `xctrace`) |
| Android                                  | Scaffold    | GPU / Native (multi-module Gradle APK+AAR + generated Layer B Kotlin/JNI + `NotoSansCJK` mmap) |
| HarmonyOS                                | Scaffold    | GPU / ArkUI `XComponent` (DevEco HAP+HAR + generated Layer B ArkTS/N-API + `HarmonyOS_Sans_SC` mmap) |
| Web Browser / DOM Production             | Unsupported | Out of scope (`wasm-debug-host` dev debug only; Native Atom AOT)     |

## Project Structure

A 20-crate Cargo workspace organized by functional domain—with all five render backends grouped under `crates/render/` (ADR-0045)—and strict 5-layer unidirectional dependencies (see [.agents/rules/ironside-architecture.md](.agents/rules/ironside-architecture.md)):

```text
crates/
├── reactivity/       # Layer 1 · ironside-reactivity: zero-dependency reactive kernel (Signal / Memo / Effect / Scope)
├── debug/            # Layer 1 · ironside-debug: zero-dependency debug events, ring buffer & zero-residue macros
├── core/             # Layer 2 · ironside-core: pure data & protocol kernel (types / geometry / style / component / widget / scene / render / text / a11y / semantic / agent)
├── kernel/           # Layer 3 · ironside-kernel: Sans-I/O headless Agent Kernel, Semantic Tree, Action/Revision/EditLease/Capability/Approval/Action Log
├── engine/           # Layer 3 · ironside-engine: reactive runtime, retained component state, Taffy layout, Hit Test, SceneBuilder, dirty_diff, memory_renderer
├── platform/         # Layer 4 · ironside-platform: platform host (optional winit-host, Window, Surface, Native View Island, desktop services & AppUpdater)
├── render/           # Layer 4 · grouped render backends (`crates/render/*`, ADR-0045)
│   ├── gpu/          # Layer 4 · ironside-render-gpu: wgpu (WGSL) + cosmic-text GPU renderer, render thread, PipelineCache & zero-copy YUV media
│   ├── pdf/          # Layer 4 · ironside-render-pdf: optional pure-Rust searchable vector PDF 1.4 renderer & native print bridge
│   ├── embedded/     # Layer 4 · ironside-render-embedded: `#![no_std]` Embedded Renderer, pixel codecs, COBS+CRC-32 BinaryV1 wire protocol & optional scene rasterizer
│   ├── software/     # Layer 4 · ironside-render-software: pure-Rust CPU tiny-skia + cosmic-text fallback renderer with dirty-rect partial redraws
│   └── terminal/     # Layer 4 · ironside-render-terminal: standalone crossterm Terminal Cell rendering backend
├── widget/           # Layer 4 · ironside-widget: standard UI component library & Semantic Tree surface projection
├── widget-macros/    # Layer 4 · ironside-widget-macros: declarative UI procedural macros (compile-time only)
├── plugins/          # Layer 4 · ironside-plugins: plugin API, manifest model, and unified Capability runtime
├── protocol/         # Layer 4 · ironside-protocol: JSON Schema Draft 2020-12, JSON-RPC 2.0 / MCP 2026-07-28 adapter, and headless CLI
├── ui/               # Layer 5 · ironside-ui: application-facing facade (DesktopHost, AppController, TodoKernelApp, examples)
├── devtools/         # Layer 5 · ironside-devtools: Debug Mode sinks, Perfetto export, TreeDoctor, time-travel replay, local Unix/Named-Pipe Inspector
├── cli/              # Layer 5 · ironside-cli (`is`): unified developer CLI & MCP 2026-07-28 developer server
└── xtask/            # Layer 5 · ironside-xtask: internal release, topology & quality-gate CLI (cargo release)

platform-shells/      # Thin native host shells for Android, iOS, and HarmonyOS (AppController bridge)
```

## Quick Start

```bash
# Unified CLI (`is`), MCP 2026-07-28 developer server, and Agent Skills
cargo install --path crates/cli --locked
is --json doctor
is --json schema list
is mcp --transport stdio
npx skills add yundu-ai/ironside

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

Releases are orchestrated via the built-in CLI (`cargo release`, powered by `crates/xtask`) together with GitHub Actions (`.github/workflows/release.yml`). Thirteen publishable crates are published automatically in topological order (`ironside-reactivity`, `ironside-debug`, `ironside-core`, `ironside-kernel`, `ironside-engine`, `ironside-platform`, `ironside-render-gpu`, `ironside-render-terminal`, `ironside-widget-macros`, `ironside-widget`, `ironside-protocol`, `ironside-devtools`, `ironside-cli`), while three workspace-only crates (`ironside-plugins`, `ironside-ui`, `ironside-xtask`) opt out via `publish = false`.

```bash
# 1. Local dry run (bumps versions, syncs Cargo.lock, runs all gates & publish dry-run, then restores)
cargo release 0.6.0 --dry-run

# 2. Full automated release (bump -> gates -> commit -> tag v0.6.0 -> push to trigger GitHub Actions)
cargo release 0.6.0 --push
```

See [docs/RELEASE.md](docs/RELEASE.md) for one-time token/environment setup, publish scope, and troubleshooting.

## Documentation

- [README.zh-CN.md](README.zh-CN.md): Simplified Chinese README
- [.agents/rules/ironside-architecture.md](.agents/rules/ironside-architecture.md): 16-crate five-layer workspace architecture, dependency layers, and coding standards
- [GLOSSARY.md](GLOSSARY.md): Canonical domain glossary (Chinese) / [docs/glossary.md](docs/glossary.md) (English quick reference)
- [docs/RELEASE.md](docs/RELEASE.md): Release workflow and `cargo release` CLI guide
- [docs/adr/](docs/adr/): Architecture Decision Records (ADR-001 – ADR-0027)

## License

Apache License 2.0
