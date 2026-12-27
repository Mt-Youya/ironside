<p style="text-align: center;">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/ironside-logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/ironside-logo-light.svg">
    <img alt="Ironside" src="docs/assets/brand/ironside-logo-light.svg" height="44">
  </picture>
</p>

# Ironside - 面向人类与 AI Agent 的 Rust-first 跨平台框架

[English](README.md) | **简体中文**

Ironside 是一个**面向人类与 AI Agent 双主体的纯原生六端 Rust-first 跨平台应用与混合渲染框架**，官方生产渲染目标严格限定为六大原生操作系统（**Windows / macOS / Linux / Android / iOS / HarmonyOS**），外加 **Terminal TUI** 与 **Headless CLI / MCP**，核心与渲染器零 HTML、CSS、DOM 或 WebView 依赖。明确不支持生产 Web 浏览器端（`wasm-debug-host` 仅限默认关闭的开发期调试宿主；未来若支持类 Web 声明式语法，仅允许编译期 AOT 降低为 **Native Atom** 原生二进制，详见 ADR-0024 与 ADR-0026）。

## 核心特性

- **Agent-First 无头内核**：模型无关、Sans-I/O 确定性 `Agent Kernel`（`ironside-kernel`），原生提供 `KernelApp`、类型化 `Action` 管线、乐观并发（`Revision`）、`EditLease`、默认拒绝 `Capability`、挂起审批 `Approval` 与可回放 `Action Log`
- **统一语义树（Semantic Tree）**：单一语义真相源（稳定 `SemanticKey` 路径 + 8 大标准语义族），统一服务 AI Agent 观测、无头自动化、终端降级与无障碍树投影
- **权威规范协议适配**：独立的 `ironside-protocol` 层承载 JSON Schema Draft 2020-12 契约校验、无状态 JSON-RPC 2.0 / MCP（`2026-07-28`，向后兼容 `2025-03-26`）stdio / Unix socket / Win32 Named Pipe / Streamable HTTP `/mcp` 适配器以及遵循 `clig.dev` 的无头 CLI（`--json` + 确定性退出码）
- **统一 `is` CLI、开发者 MCP 与公开 Agent Skills**：纯 Rust 统一二进制 `is`（`crates/cli`，内置 `is mcp` 开发者 MCP `2026-07-28` 服务端）与符合 `agentskills.io/specification` 的根目录 `skills/`（支持 `npx skills add yundu-ai/ironside`）
- **Rust First & No Web Runtime**：核心组件、响应式状态、Taffy 布局与事件分发均以 Rust 原生实现，零 HTML、CSS、DOM 或 WebView 依赖
- **Renderer Independent**：组件模型、语义默认渲染映射面与 `RenderScene` 同具体 Renderer 解耦
- **GPU First + Native Island**：默认采用 GPU 自绘（`wgpu` + `cosmic-text`），按需通过 Native View Island 混合原生控件
- **Terminal Is First-class**：独立的 Terminal Cell Renderer 后端（`crossterm` + `CellBuffer`），支持外部异步唤醒同步
- **清晰分层模块化**：20 包 Cargo Workspace（v0.6.0），渲染后端统一收敛于 `crates/render/`，严格五层单向依赖（含纯 Rust CPU `ironside-render-software` 自动兜底后端）
- **Plugin System**：正式的运行期插件协议、清单模型与统一的默认拒绝 `Capability` 治理

## 目标平台

完整实证能力矩阵（`Verified` / `Partial` / `Scaffold` / `Unsupported`）见 [FEATURE_MATRIX.md](FEATURE_MATRIX.md)。

| 平台                                   | 状态        | Renderer / 架构边界                                              |
| -------------------------------------- | ----------- | ---------------------------------------------------------------- |
| Headless / CLI / MCP                   | Verified    | Agent Kernel + Protocol Adapter                                  |
| Windows                                | Verified    | GPU（`wgpu` DX12/Vulkan）/ CPU `SoftwareRenderer` / Win32 Native Island |
| macOS                                  | Verified    | GPU（`wgpu` Metal）/ CPU `SoftwareRenderer` / AppKit Native Island |
| Linux                                  | Verified    | GPU（`wgpu` Vulkan）/ CPU `SoftwareRenderer` / Wayland 与 X11 Native Island |
| Terminal                               | Verified    | Terminal Cell（`crossterm` + `CellBuffer`）                      |
| 无头 WebAssembly（`wasm32-wasip2`）    | Verified    | 无头内核单测与 Wasmtime 插件沙箱（零浏览器 DOM）                 |
| iOS                                    | Partial     | GPU（Metal 120Hz + CoreText `hvgl`）/ UIKit（47 符号分层 ABI；物理 iPhone 17 Pro `xctrace` 实测通过） |
| Android                                | Scaffold    | GPU / Native（多模块 Gradle APK+AAR + 生成 Layer B Kotlin/JNI + `NotoSansCJK` 内存映射） |
| HarmonyOS                              | Scaffold    | GPU / ArkUI `XComponent`（DevEco HAP+HAR + 生成 Layer B ArkTS/N-API + `HarmonyOS_Sans_SC` 内存映射） |
| Web 浏览器端 / DOM 生产交付            | Unsupported | 明确不支持生产交付（`wasm-debug-host` 仅限开发调试；Native Atom AOT） |

## 项目结构

按功能域组织的 20 包 Cargo Workspace，渲染后端统一收敛于 `crates/render/`（ADR-0045），严格五层单向依赖（详见 [.agents/rules/ironside-architecture.md](.agents/rules/ironside-architecture.md)）：

```text
crates/
├── reactivity/       # 第 1 层 · ironside-reactivity：独立零依赖响应式内核（Signal / Memo / Effect / Scope）
├── debug/            # 第 1 层 · ironside-debug：零依赖调试事件、环形缓冲与零残留埋点宏
├── core/             # 第 2 层 · ironside-core：纯数据与协议内核（types / geometry / style / component / widget / scene / render / text / a11y / semantic / agent）
├── kernel/           # 第 3 层 · ironside-kernel：Sans-I/O 无头 Agent Kernel、Semantic Tree、Action/Revision/EditLease/Capability/Approval/Action Log
├── engine/           # 第 3 层 · ironside-engine：核心引擎（runtime、组件持久状态、Taffy layout、Hit Test、SceneBuilder、dirty_diff、memory_renderer）
├── platform/         # 第 4 层 · ironside-platform：平台宿主（可选 winit-host、Window、Surface、Native View Island、桌面系统服务与 AppUpdater）
├── render/           # 第 4 层 · 渲染后端家族统一分组（`crates/render/*`，ADR-0045）
│   ├── gpu/          # 第 4 层 · ironside-render-gpu：wgpu（WGSL）+ cosmic-text GPU 自绘后端、独立渲染线程、PipelineCache 与零拷贝 YUV 媒体
│   ├── pdf/          # 第 4 层 · ironside-render-pdf：可选纯 Rust 可检索矢量 PDF 1.4 导出与原生打印桥接
│   ├── embedded/     # 第 4 层 · ironside-render-embedded：`#![no_std]` 嵌入式渲染器、像素编码、COBS+CRC-32 BinaryV1 协议与可选 scene 光栅器
│   ├── software/     # 第 4 层 · ironside-render-software：纯 Rust CPU tiny-skia + cosmic-text 软件兜底后端（局部脏区增量重绘）
│   └── terminal/     # 第 4 层 · ironside-render-terminal：crossterm 独立终端 Cell 渲染后端
├── widget/           # 第 4 层 · ironside-widget：标准 UI 控件库与 Semantic Tree 默认渲染映射（semantic_surface）
├── widget-macros/    # 第 4 层 · ironside-widget-macros：声明式界面过程宏（仅编译期依赖）
├── plugins/          # 第 4 层 · ironside-plugins：插件协议、清单模型与统一 Capability 运行时
├── protocol/         # 第 4 层 · ironside-protocol：JSON Schema Draft 2020-12 校验、JSON-RPC 2.0 / MCP 2026-07-28 适配与无头 CLI
├── ui/               # 第 5 层 · ironside-ui：应用开发者统一门面（DesktopHost / AppController / TodoKernelApp / 示例）
├── devtools/         # 第 5 层 · ironside-devtools：Debug Mode Sink、Perfetto 导出、TreeDoctor、时间旅行回放与 Unix/Named-Pipe 本地 Inspector
├── cli/              # 第 5 层 · ironside-cli（`is`）：统一开发者 CLI 与 MCP 2026-07-28 开发者服务
└── xtask/            # 第 5 层 · ironside-xtask：内部维护、分层拓扑守卫与一键发版 CLI（cargo release）

platform-shells/      # Android / iOS / HarmonyOS 原生薄壳模板（对接 AppController）
```

## 快速开始

```bash
# 统一 CLI（`is`）、MCP 2026-07-28 开发者服务与公开 Agent Skills
cargo install --path crates/cli --locked
is --json doctor
is --json schema list
is mcp --transport stdio
npx skills add yundu-ai/ironside

# 最小基础示例
cargo run -p ironside-ui --example hello-world

# Agent-First 无头 CLI 观测（输出受 JSON Schema Draft 2020-12 约束的 JSON）
cargo run -p ironside-ui --example todo-agent -- --json observe

# 启动标准 MCP（JSON-RPC 2.0 stdio）服务端对接 TodoKernelApp
cargo run -p ironside-ui --example todo-agent -- --mcp-stdio

# 将同一 AgentKernel 附着到终端或桌面 GPU 协同渲染面
cargo run -p ironside-ui --example todo-agent -- --terminal
cargo run -p ironside-ui --example todo-agent -- --gpu

# 终端 / 桌面 GPU Todo List 示例
cargo run -p ironside-ui --example todo-list
cargo run -p ironside-ui --example todo-list-gpu

# macOS 混合渲染示例（GPU + AppKit Native View Island）
cargo run -p ironside-ui --example native-island-macos

# 完整实用级多端应用（多窗口 GPU 桌面 + 终端 TUI + 无头 CLI + MCP 协作）
cargo run -p ironside-ui --example workspace-pilot -- --root .
cargo run -p ironside-ui --example task-runner -- --dir .
cargo run -p ironside-ui --example log-studio
```

## 开发

CI 使用的完整质量门禁命令（本地可直接原样运行）：

```bash
# 格式检查
cargo fmt --all -- --check

# 全量与跨平台目标 Clippy 检查（警告视为错误）
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc -- -D warnings

# 运行全部测试
cargo test --workspace --locked

# 校验全部示例编译
cargo build -p ironside-ui --examples --locked

# 校验可发布 crate 的打包结果
cargo publish --workspace --dry-run --locked
```

## 发布

发布通过本地一键 CLI（`cargo release`，由 `crates/xtask` 提供）与 GitHub Actions（`.github/workflows/release.yml`）协同执行。当前自动发布 **13 个可发布 crate**（`ironside-reactivity`、`ironside-debug`、`ironside-core`、`ironside-kernel`、`ironside-engine`、`ironside-platform`、`ironside-render-gpu`、`ironside-render-terminal`、`ironside-widget-macros`、`ironside-widget`、`ironside-protocol`、`ironside-devtools`、`ironside-cli`），工作区内部/门面 crate（`ironside-plugins`、`ironside-ui`、`ironside-xtask`）均通过 `publish = false` 自动跳过。

```bash
# 1. 本地演练（自动改版本、同步 Cargo.lock、跑完全量门禁与打包干跑，结束后自动还原）
cargo release 0.6.0 --dry-run

# 2. 一键正式发布（改版本 → 全量门禁 → commit → 打 v0.6.0 Tag → 推送触发 GitHub Actions）
cargo release 0.6.0 --push
```

完整的首次 Token / Environment 配置、可发布 crate 清单与常见问题见 [docs/RELEASE.md](docs/RELEASE.md)。

## 文档导航

- [README.md](README.md)：英文版 README（默认）
- [.agents/rules/ironside-architecture.md](.agents/rules/ironside-architecture.md)：16 包五层扁平架构、依赖分层与编码规范
- [GLOSSARY.md](GLOSSARY.md)：核心领域术语表（权威定义）/ [docs/glossary.md](docs/glossary.md)（英文速查）
- [docs/RELEASE.md](docs/RELEASE.md)：发版流程与一键 CLI 使用指南
- [docs/adr/](docs/adr/)：架构决策记录（ADR-001 ~ ADR-0027）

## 许可证

Apache License 2.0
