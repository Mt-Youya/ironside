# Ironside Feature & Platform Capability Matrix (v0.6.0)

Status legend:

- **Verified**: Implemented and backed by automated tests or cross-target CI gates in this repository.
- **Partial**: Core implementation exists and passes automated checks on subset platforms or headless mode, with known platform-specific gaps documented below.
- **Scaffold**: Thin native host template / C-FFI contract / build wiring exists, requiring external platform SDK toolchains (Xcode / Android NDK / DevEco Studio) for on-device execution.
- **Unsupported**: Not implemented in this version.

## 1. Platform Matrix

| Platform / Target | Status | Rendering & Host Backend | Automated Verification Evidence |
| --- | --- | --- | --- |
| Headless / CLI / MCP (`is`, `ironside-protocol`) | **Verified** | Sans-I/O `AgentKernel` + JSON Schema Draft 2020-12 + MCP `2026-07-28` (stdio, Streamable HTTP `/mcp`, Unix Socket, Win32 Named Pipe) | `cargo test -p ironside-kernel -p ironside-protocol -p ironside-cli --locked`, `http`/`otel`/`sqlite-store` feature tests |
| Terminal TUI (`ironside-render-terminal`) | **Verified** | `crossterm` + `CellBuffer` + external wakeup sync | `cargo test -p ironside-render-terminal --locked`, `wasm32-unknown-unknown` & `wasm32-wasip2` clippy |
| macOS Desktop | **Verified** | `wgpu` (Metal) + `cosmic-text` + `winit` + AppKit Native View Island + Carbon Global Hotkeys + AccessKit + Desktop Services | macOS CI runner (`native-desktop`), headless Metal GPU tests (`ironside-render-gpu`, `debug_mode_e2e`), `ironside-platform` tests |
| Linux Desktop | **Verified** | `wgpu` (Vulkan / Mesa lavapipe) + `cosmic-text` + `winit` + X11/Wayland Native Island + X11 Global Hotkeys + AccessKit + Desktop Services | Ubuntu CI runner (`check` with Mesa lavapipe), `x86_64-unknown-linux-gnu` cross-clippy |
| Windows Desktop | **Verified** | `wgpu` (DX12 / Vulkan) + `cosmic-text` + `winit` + Win32 Native Island + `RegisterHotKey`/`WM_HOTKEY` + Win32 Named Pipe Attach + AccessKit + Desktop Services | Windows CI runner (`native-desktop`), `x86_64-pc-windows-msvc` cross-clippy (`--all-targets`) |
| WebAssembly (`wasm32-unknown-unknown`, `wasm32-wasip2`) | **Verified** | Tier A headless crates (`reactivity`, `debug`, `core`, `kernel`, `engine`, `widget`, `widget-macros`, `protocol`), `render-terminal`, `ui` facade check | CI `wasm32-wasip2` tests via `wasmtime`, `wasm32-unknown-unknown` clippy |
| iOS (`platform-shells/ios`) | **Scaffold** | C-FFI `IronsideBridge.h` + `IronsideViewController.swift` + `register_mobile_app_factory` / `ironside_app_create_registered` + 4-sided Safe Area & inverse `viewport_offset` hit-test | `bash platform-shells/scripts/check-mobile-env.sh --skip-cargo` (43 FFI symbols 100% parity), `mobile_safe_area_and_ffi` & `mobile_input_gaps` tests |
| Android (`platform-shells/android`) | **Scaffold** | JNI / C-FFI bridge + `AppController` + 4-sided Safe Area & soft-keyboard IME contract | `check-mobile-env.sh --skip-cargo`, `mobile_safe_area_and_ffi` tests |
| HarmonyOS (`platform-shells/harmonyos`) | **Scaffold** | ArkUI NAPI thin shell template + `AppController` bridge | `check-mobile-env.sh --skip-cargo` |
| WebGPU Browser Canvas Runner | **Unsupported** | — | Not shipped in v0.6.0 (Tier A headless + facade WASM builds are supported; browser DOM/Canvas host is out of scope) |

## 2. Core Subsystem Matrix

| Subsystem | Status | Highlights | Verification Evidence |
| --- | --- | --- | --- |
| Reactivity (`ironside-reactivity`) | **Verified** | Zero-dependency default; zero-copy `with`/`update`/`update_if_changed`; `Scope` + `on_cleanup`; glitch-free `Memo` (equality cutoff) + `Effect` + `batch` + `untrack` | `crates/reactivity/tests/reactivity_graph.rs`, `cargo tree -p ironside-reactivity --locked` |
| Runtime & Layout (`ironside-engine`) | **Verified** | Retained per-`WidgetId` `LocalStateStore` & `Scope`, Taffy incremental layout, scroll viewport `SubtreeBounds` culling, binary-search text truncation, pointer capture & deferred timers | `crates/widget/tests/retained_component_state.rs`, `crates/engine/tests/scene_culling.rs` |
| GPU Renderer (`ironside-render-gpu`) | **Verified** | Linear/sRGB pipeline, MSAA 4x, rounded clip SDF, `Path` fill (lyon tessellation), persistent vertex/instance buffer pools, ROI Dual-Kawase backdrop blur, 64px bucketed layer pool, 512-entry LRU shaping cache + Skyline LRU glyph atlas | `crates/render-gpu/tests/pool_and_roi_blur.rs`, `text_cache_and_atlas.rs`, `headless_text.rs` |
| Standard Controls & Macros (`ironside-widget`, `ironside-widget-macros`) | **Verified** | Fluent `Style` builders, `ui!` macro (`row`/`col`/`stack`/`spacer`/`on_click`/`on_event`/`focusable` scoped to target node), non-blocking `ToastHost` with TTL, `DataTable` numeric/custom sort & pointer-capture resize, scrollable `ComboBox`, keyboard-navigable `DropdownMenu` | `crates/widget/tests/ergonomics_and_macro_scope.rs`, `controls_production_polish.rs` |
| Agent Kernel & Governance (`ironside-kernel`) | **Verified** | Sans-I/O deterministic `AgentKernel`, `Semantic Tree` (8 families), `Action` pipeline, optimistic `Revision`, `EditLease`, Default-Deny `Capability`, `Approval`, NDJSON / SQLite `Action Log` | `cargo test -p ironside-kernel --features "sqlite-store,async-handle" --locked` |
| Protocol & MCP `2026-07-28` (`ironside-protocol`) | **Verified** | Stateless `server/discover` + `_meta` version negotiation (`2025-03-26` fallback), Streamable HTTP `/mcp` sessions + SSE push, stdio push, Unix Socket + Win32 Named Pipe, OpenTelemetry OTLP | `cargo test -p ironside-protocol --features "http,otel,otel-otlp" --locked` |
| Debug Mode & Inspector (`ironside-debug`, `ironside-devtools`) | **Verified** | Zero-residue default build (`xtask` guard), on-demand `TreeDoctor` (only when F12 or Inspector active), persistent multi-request Unix Socket & Win32 Named Pipe attach, read-only `debug.capture_frame` MCP tool, Perfetto export, `Revision` time-travel | `crates/devtools/tests/devtools_e2e.rs`, `crates/ui/tests/debug_mode_e2e.rs`, `crates/xtask/src/release/tests.rs` |
| Platform Decoupling (`ironside-platform`, `ironside-ui`) | **Verified** | Optional `winit-host` feature; `--no-default-features --features bitmap` builds with zero `winit` dependency; async file dialogs; system visual preferences; `DesktopWakeEvent` proxy | `cargo tree -p ironside-ui --no-default-features --features bitmap`, `cargo test -p ironside-platform --features "a11y-accesskit,desktop-services,desktop-menus,desktop-tray" --locked` |
| Slang Shader / Ray Tracing Pipelines | **Unsupported** | — | Not part of Ironside; GPU rendering uses pure WGSL via `wgpu` |
