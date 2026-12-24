# Ironside 16-Crate Five-Layer Architecture & Red Lines

`crates/` is a flat Cargo workspace (`members = ["crates/*"]`, `exclude = ["crates-publish/*"]`) with 16 crates enforcing strict top-down five-layer unidirectional dependencies.

## 1. Five-Layer Unidirectional Dependency Table

| Layer | Directory | Crate | Responsibilities & Dependency Boundaries |
| --- | --- | --- | --- |
| **Layer 1** | `crates/reactivity` | `ironside-reactivity` | Standalone reactive kernel (`Signal`, `ReadSignal`, `WriteSignal`, `Observer`); **zero external/internal dependencies by default** (optional `debug` feature depends only on `ironside-debug`). |
| **Layer 1** | `crates/debug` | `ironside-debug` | Zero-dependency `Debug Event` primitives, `Debug Sink` trait, thread-local ring buffer, and zero-residue release stripping macros. |
| **Layer 2** | `crates/core` | `ironside-core` | Shared pure-data & protocol layer (`types`, `geometry`, `style`, `component`, `widget`, `scene`, `render`, `text`, `a11y`, `semantic`, `agent`); `schemars` isolated behind optional `schema` feature. Never depends on `taffy`, `wgpu`, `winit`, `crossterm`, or async runtimes. |
| **Layer 3** | `crates/kernel` | `ironside-kernel` | Sans-I/O headless deterministic `Agent Kernel`, `KernelApp`, `Semantic Tree` observation/patches, `Action` pipeline, `Revision` concurrency, `EditLease`, `Capability`, `Approval`, and `Action Log`. Zero graphics/window/terminal/network dependencies. |
| **Layer 3** | `crates/engine` | `ironside-engine` | Unidirectionally depends on `core`, `reactivity`, `kernel`, `debug` (optional), and `taffy`; owns `runtime/`, `layout/` (Taffy mapping, half-open `Hit Test`, shared `SceneBuilder`), and `memory_renderer.rs`. |
| **Layer 4** | `crates/platform` | `ironside-platform` | `Platform Host`: window events, `Surface`, and `Native View Island` hosting (`winit` and platform bindings). |
| **Layer 4** | `crates/render-gpu` | `ironside-render-gpu` | `GPU Renderer` (`wgpu` + `cosmic-text`). |
| **Layer 4** | `crates/render-terminal` | `ironside-render-terminal` | `Terminal Renderer` (`crossterm` + `unicode-width`, `CellBuffer`). |
| **Layer 4** | `crates/widget` | `ironside-widget` | Standard UI controls (`controls/`) and `Semantic Tree` default projection (`semantic_surface/`); exempt under ADR-0015 to depend on its compile-time proc-macro companion `ironside-widget-macros`. |
| **Layer 4** | `crates/widget-macros` | `ironside-widget-macros` | Declarative UI proc-macros (`proc-macro = true`); compile-time only (`proc-macro2`/`quote`/`syn`), zero Ironside runtime deps. |
| **Layer 4** | `crates/plugins` | `ironside-plugins` | `Plugin` host API, `Plugin Manifest` parser, and runtime reusing `ironside-core` `Capability` contracts. |
| **Layer 4** | `crates/protocol` | `ironside-protocol` | External **Protocol Adapter**: JSON Schema Draft 2020-12 (`schema`), JSON-RPC 2.0 & MCP `2026-07-28` (`mcp`), headless CLI (`cli`), HTTP/OpenAPI/SSE/Streamable HTTP `/mcp` (`http`), and OpenTelemetry (`otel`). |
| **Layer 5** | `crates/ui` | `ironside-ui` | Unpublishable application facade assembling all layers (`DesktopHost`, `AppController`, shared `TodoApp`, cross-platform `examples/`). |
| **Layer 5** | `crates/devtools` | `ironside-devtools` | Publishable debugging infrastructure: `Debug Sink`, `.ironside-trace` / Perfetto export, `TreeDoctor` / `FrameAnalyzer`, read-only MCP `Inspector`, `TimeTravelReplayer`, `DiscoveryRegistry`, and `ironside-inspector` TUI/CLI (ADR-0019). |
| **Layer 5** | `crates/cli` | `ironside-cli` | Publishable pure-Rust unified CLI (`is`) and MCP `2026-07-28` developer server (`is mcp`, ADR-0020). |
| **Layer 5** | `crates/xtask` | `ironside-xtask` | Zero-external-dependency release & packaging orchestrator (`cargo release`). |

## 2. Four Non-Negotiable Architecture Red Lines

1. **Strict Unidirectional Layering**: Only higher layers may depend on lower layers (Layer 5 -> Layer 4 -> Layer 3 -> Layer 2 -> Layer 1).
2. **Zero Lateral Dependencies in Layer 4**: `platform`, `render-gpu`, `render-terminal`, `widget`, `plugins`, and `protocol` must never depend on one another (only exemption: `ironside-widget` -> `ironside-widget-macros`).
3. **Publishable Crates Never Depend on `ironside-ui`**: All Layer 1–4 crates plus publishable Layer 5 crates (`ironside-devtools`, `ironside-cli`) must never depend on `ironside-ui` (`publish = false`).
4. **Hard 500-Line Limit per Production Source File**:
   - Any handwritten file under `crates/*/src/**/*.rs` must be `<= 500` lines.
   - Split multi-file responsibilities into a dedicated subdirectory (`<module>/mod.rs` + submodules); never scatter same-prefix files in the parent directory.
   - Place unit tests in sibling `tests.rs` (`#[cfg(test)] mod tests;`) or `<file>_tests.rs`; never use `#[path = "..."]`.
