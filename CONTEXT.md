# Ironside 项目全局上下文（CONTEXT.md）

> 本文档是 **跨 Agent / 跨 Session 的统一入场上下文**（当前版本：`v0.6.0`，Rust Edition 2024，`rust-version = 1.85`，约 11.4 万行生产代码）。
> 任何新开启的 Agent Session 在读完 `AGENTS.md` 后，先读本文件，再按需下钻 `.agents/rules/` 与 `docs/`。
>
> **🔁 会话成果沉淀铁律（防失忆规范）**：每次会话只要产出实质性成果（新增/修订 ADR、核心功能或架构重构落地、平台能力状态变化、关键工程缺陷修复、CI/门禁升级或新踩坑结论），**收尾前必须做一次成果沉淀，并主动检查是否需要同步更新本文件（`CONTEXT.md`）**，防止下一次开启新 Session 时遗忘最新架构边界、已修复问题与真实进度。

---

## 1. 项目定位与不可逾越的硬红线

1. **纯原生六端渲染框架（Agent-First + Human-First）**：
   - 官方生产渲染目标严格限定为六大原生平台：**Windows / macOS / Linux / Android / iOS / HarmonyOS**，外加 **Terminal TUI** 与 **Headless CLI / MCP**。
   - 核心与渲染器坚持 **零 Web 运行时、零 HTML / CSS / DOM / WebView**。
2. **生产零 Web 浏览器端与 Native Atom AOT 边界（ADR-0024 / ADR-0026）**：
   - **本项目不支持生产环境的 Web 浏览器端**。
   - 浏览器端 `wasm32` 仅允许处于默认关闭的 `wasm-debug-host` 调试特性门控之下用于开发态调试；**严禁生产打包构建上线后出现任何 Web 浏览器端 DOM、`web-sys`、`wasm-bindgen`、`js-sys`、WebView 主渲染或 `.html`/`.css`/`.js`/`.wasm` 胶水残留**（由 `ironside-xtask` 与 CI 强制守卫）。
   - 若未来支持类 Web DOM 声明式前端写法，唯一允许路径是 **编译期前端 → AOT 降低为各平台 Native Atom（GPU 渲染原子 + 平台原生控件原子）原生二进制**，绝不做 WebView DOM 第一支持。
   - `wasm32-wasip2` 仅用于无头 WASI 组件测试与 Wasmtime 插件沙箱（`ironside-plugins`）。
3. **语义优先（Semantic-First）**：
   - 应用状态、JSON Schema Draft 2020-12 类型化 `Action`、`Semantic Tree`（8 大标准语义族）、乐观并发 `Revision`、`EditLease`、Default-Deny `Capability` 与 `Approval` 全部沉淀在无 UI 的 `KernelApp` 中；人类交互与 AI Agent 调用统一收敛到 `Action`。
4. **工程纪律红线（详见 `.agents/rules/ironside-architecture.md`）**：
   - 16-crate 五层单向依赖，**第 4 层零横向依赖**（仅 `ironside-widget` -> `ironside-widget-macros` 依 ADR-0015 豁免）。
   - `crates/*/src/**/*.rs` 任何手写生产源文件严格 **`<= 500` 行**；零 `A/A.rs`（`module_inception`）；零 `#[path = "..."]`；子目录单测统一放在 `<module>/tests.rs`。
   - 回答语言最高优先级：**全程使用简体中文**（代码注释可用英文）。

---

## 2. 十六包五层单向架构速查

| 层级 | Crate | 核心职责与约束 |
| :--- | :--- | :--- |
| **Layer 1** | `ironside-reactivity`、`ironside-debug` | 零外部依赖响应式图（`Signal`/`Scope`/`Memo`/`Effect`/`batch` 无毛刺调度，零拷贝 `with`/`update`）与零残留调试原语 |
| **Layer 2** | `ironside-core` | 纯数据结构与协议：样式、几何、多模态 `Clipboard`、Unicode CLDR 6 档复数 `i18n`、组件/Widget、8 大语义族、`Actor`/`Action`/`Revision`/`EditLease`/`Capability`/`Approval`、`RenderScene`、`Renderer` trait |
| **Layer 3** | `ironside-kernel`、`ironside-engine` | Sans-I/O 确定性 `AgentKernel`（`Action Log` NDJSON/SQLite）；UI `Runtime`（按 `WidgetId` 托管局部状态、只读双向 `ImeSnapshot`）、Taffy 增量布局、视口剔除 `SceneBuilder`、Hit Test |
| **Layer 4** | `ironside-platform`、`ironside-render-gpu`、`ironside-render-terminal`、`ironside-widget`、`ironside-widget-macros`、`ironside-plugins`、`ironside-protocol` | 彼此零横向依赖。`platform` 已拆分 `winit-host` 与默认关闭的 `wasm-debug-host`，具备主线程安全异步文件框、零子进程三端通知与原生视觉偏好、Linux StatusNotifierItem/DBusMenu、双向拖放及三端自定义 `Native View Island` + macOS 委托回调；`render-gpu` 为 `wgpu` + `cosmic-text`（sRGB 线性混合、MSAA、ROI Dual-Kawase 毛玻璃、缓冲池、视口对齐 64px 桶化图层、Skyline LRU 图集与跨驱动像素黄金基线）；`protocol` 实现 MCP `2026-07-28` |
| **Layer 5** | `ironside-ui`、`ironside-devtools`、`ironside-cli` (`is`)、`ironside-xtask` | 应用门面（`DesktopHost` / `AppController` / 46 符号移动 C-FFI 含双向 IME）、Inspector/Perfetto/时间旅行回放、统一 CLI 与 `is mcp`、零外部依赖发版与六端可分发打包门禁 `cargo release` / `xtask package`（含零 Debug 与零 Web DOM 双守卫） |

> 发布边界：`ironside-ui`、`ironside-plugins`、`ironside-xtask` 为 `publish = false`；其余 13 个 crate 可独立发布，且禁止依赖 `ironside-ui`。
>
> 通信边界：进程内 crate 之间保持 Rust 原生类型、trait 与内存通道（如 `KernelHandle`）直接调用；JSON-RPC 2.0（已于 `ironside-protocol` 落地，用于本机 IPC / CLI / MCP / Debug Mode）与未来的 gRPC 专用于跨进程、跨语言或远程接入边界，后续需要 gRPC 时在 `crates/protocol` 中以独立可选 Cargo feature 扩展。

---

## 3. 当前跨端真实进度与最近会话沉淀（详见 `FEATURE_MATRIX.md`）

- **已验证（`Verified`）**：
  - Headless / CLI / MCP `2026-07-28`（`is`、`ironside-protocol`）
  - Terminal TUI（`ironside-render-terminal`，双缓冲 + 字素簇测宽 + 矢量字符降级）
  - **桌面三端（macOS / Linux / Windows）**：`wgpu`（Metal/DX12/Vulkan 跨驱动像素黄金基线 + 修复 64px 桶化离屏图层视口/UV 错位）+ `cosmic-text` + `winit` + 三端自定义 `Native View Island`（macOS AppKit Delegate 事件驱动）+ AccessKit + 主线程安全 `rfd::AsyncFileDialog` + 零子进程通知与系统偏好 + Linux StatusNotifierItem/DBusMenu + 多模态 `Clipboard` + 双向拖放 + Debug Mode（Unix Socket & Win32 Named Pipe）
  - **国际化与可分发打包**：`ironside-core::i18n` 完成 Unicode CLDR 6 档复数规则；`ironside-xtask` 完成六端打包流水线（macOS `.app`/`.icns`/`.dmg`、Windows WiX v4 + `.ico`、Linux `.AppDir`/`.deb`、移动/鸿蒙 `artifact-manifest.json`）与零 Web DOM/WebView 强制审计
- **移动端与鸿蒙（`Scaffold`，待真实 SDK/真机实测晋升 `Verified`）**：
  - **已完成本地全部软件与编译器级 ABI 闭环（2026-12-25 会话沉淀）**：
    - 46 个 C-FFI 符号 + 142 处 Swift/JNI/N-API 调用点经 `python3` 原型/参数个数强校验 + `cc -std=c11 -Werror` + `swiftc -typecheck` 100% 对齐；
    - 三端统一优先装载通用业务工厂（`ironside_app_create_default_registered` / `ironside_app_create_registered`）并回退演示 `TodoKernel`；
    - `Runtime` → `AppController` → C-FFI 双向 `IME` 几何（真实 `caret_rect` / `selection_rects`）与上下文文本同步全面接入 iOS `UITextInput`、Android `InputConnection` 与 HarmonyOS `@kit.IMEKit`；
    - 具备 `platform-shells/scripts/build-ios.sh`（`XCFramework` + ProMotion 120Hz App 工程）与 `platform-shells/scripts/build-android.sh`（NDK + Gradle），CI `macos-latest` 已补齐 Metal GPU 测试与 iOS Simulator 静态库/Swift 检查。
  - **尚未完成（诚实待办，待真实模拟器/真机端到端验收晋升）**：
    1. 本机已检测到 `/Applications/Xcode.app/Contents/Developer`（Xcode 27.3，`build-ios.sh` 已支持自动回退 `DEVELOPER_DIR`），待执行 `bash platform-shells/scripts/build-ios.sh --sim` / `--device` 并在 iOS Simulator 与真机（如 iPhone 17 Pro）完成 ADR-0025 的 6 项端到端交互验收后，晋升 iOS 为 `Verified`；
    2. 在具备 Android NDK/SDK 与 Emulator 的环境运行 `bash platform-shells/scripts/build-android.sh` 并完成模拟器端到端验收后，晋升 Android 为 `Verified`；
    3. HarmonyOS 在具备 DevEco / OHOS NDK 真机环境后验证晋升。
- **后续中长期跨端路线（ADR-0024 / ADR-0026）**：
  1. 内置纯 CPU 软件光栅化回退后端（`SoftwareRenderer`）；
  2. `RenderScene` 快照化与独立合成渲染线程解耦；
  3. 六端重型硬件能力插件接入 Default-Deny `Capability` 体系；
  4. 可选的编译期前端：类 Web DOM 声明式语法 → AOT 编译降低为各平台 **Native Atom**。

---

## 4. 关键目录与文档导航（按需下钻）

| 路径 | 用途 | 何时读取 |
| :--- | :--- | :--- |
| `.agents/rules/ironside-architecture.md` | Rust 16-crate 分层、500 行红线、测试与 CI 门禁 | 修改 `crates/` 前必读 |
| `.agents/rules/web-architecture.md` | 官网 `apps/web/` 规范（官网文档站，非框架运行时） | 修改 `apps/web/` 前必读 |
| `skills/`（软链至 `.agents/skills` & `.claude/skills`） | `ironside`、`ironside-cli`、`ironside-protocol` 三个项目专属 Skill | 涉及框架开发/CLI/MCP 时按需读取 |
| `GLOSSARY.md` | 全仓唯一领域术语真源（含 **Native Atom**、**Agent Kernel**、**SemanticKey**、**EditLease** 等） | 设计 API、写 ADR/文档时核对 |
| `FEATURE_MATRIX.md` | 全平台与子系统实证能力矩阵（`Verified`/`Partial`/`Scaffold`/`Unsupported`） | 评估或更新平台支持状态时必核对 |
| `docs/adr/` | 架构决策记录（`001`–`0027`） | 重点看 `0013`（Agent Kernel）、`0021`–`0023`（GPU/响应式/解耦）、`0024`–`0027`（纯原生六端、iOS 120Hz、零 WebView/Native Atom、OS 原生集成与 ABI 门禁） |
| `docs/avoiding-pitfalls-guide/` | 历史踩坑与避坑指南（CI、依赖、Agent 工作流、内核契约） | 遇到构建/发布/契约坑时先查 |
| `docs/agents/` & `.scratch/<feature>/` | 本地 Markdown Issue Tracker、Spec、Triage 标签与 Xcode 工具链适配清单（`docs/agents/xcode-tooling.md`） | 拆解多步骤需求或进行 iOS/macOS Xcode 调试与验收时查阅 |
| `platform-shells/` | iOS / Android / HarmonyOS 原生薄壳、46 符号 C-FFI 头文件与检查/构建脚本 | 移动端/鸿蒙开发必读 |

---

## 5. 常用验证与质量门禁速查

```bash
# 基础格式、Clippy 与全工作区测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# 跨平台交叉检查（macOS 本机必跑，守卫 Linux / Windows 条件编译）
cargo clippy --workspace --all-targets --locked --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc -- -D warnings

# 纯原生六端零 winit / 零 Web DOM 门禁与无头 WASI / 调试宿主检查
cargo check -p ironside-platform --no-default-features --locked
cargo check -p ironside-ui --no-default-features --features bitmap --locked
! cargo tree -p ironside-ui --edges normal --locked | grep -Eq "(web-sys|wasm-bindgen|js-sys|wry) "
cargo clippy -p ironside-ui --features wasm-debug-host --target wasm32-unknown-unknown --locked -- -D warnings
cargo test -p ironside-xtask --locked

# 三端移动/鸿蒙 46 符号原型与 142 处调用点 ABI 自检
bash platform-shells/scripts/check-mobile-env.sh --skip-cargo

# iOS / Android 原生打包脚本（需对应平台完整 SDK）
bash platform-shells/scripts/build-ios.sh --device
bash platform-shells/scripts/build-android.sh --sim
```
