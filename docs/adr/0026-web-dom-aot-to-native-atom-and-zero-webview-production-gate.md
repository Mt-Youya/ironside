# 0026: 生产零 WebView/DOM 禁令、Web WASM 仅限 Debug 调试与 Web DOM AOT 编译至 Native Atom 架构

## 状态

已批准 - 2026-12-25（`wasm-debug-host` 调试隔离、生产零 Web DOM/WebView 依赖与打包产物门禁及 `Native Atom` 术语已落地；后续编译期前端按阶段推进）。本 ADR 正式取代 ADR-0018 中将浏览器 `<canvas>` 宿主列为生产交付目标（B 档）的决策，收紧 ADR-0013 第 8 条红线，并深化 ADR-0024 决策 1 的编译期与发布门禁边界。术语遵循 `GLOSSARY.md`。

## 背景

在确立纯原生六端渲染方向（ADR-0024）后，需要对 Web 浏览器端、WebAssembly（WASM）以及类 Web 声明式语法（Web DOM 形态）在 Ironside 中的精确角色给出无歧义的架构边界：

1. **彻底排除 Web 浏览器端生产交付**：Ironside 的图形界面生产渲染目标限定为六大原生操作系统平台——桌面三端（**Windows**、**macOS**、**Linux**）与移动/全场景三端（**Android**、**iOS**、**HarmonyOS**），并保持 **Terminal Renderer** 与无头 **Agent Kernel**（CLI / MCP）的一等地位。Web 浏览器端不属于生产交付平台。
2. **杜绝 WebView / 浏览器 DOM 渗透进生产产物**：历史上 ADR-0018 曾引入 `WebHost`、`crates/platform/src/web.rs`、`wasm-bindgen` 与 `web-sys`，若不设编译期与打包期硬隔离，浏览器宿主代码、DOM 桥接依赖或 WebView 方案极易随依赖树漂移进入生产发布包，动摇 Ironside 纯原生渲染的性能基线、包体体积与架构一致性。
3. **界定类 Web DOM 语法的唯一合法演进路径**：面向具备 Web 开发背景的开发者，框架在未来可以提供类 HTML / JSX / Web-DOM 形态的声明式源码语法以降低上手成本；但这种支持必须采用 **AOT 编译为各平台原生原子（Native Atom）** 的架构，杜绝运行时嵌入 WebView、DOM 树或 CSS 引擎的套壳模式。

## 决策

### 1. 六大原生渲染目标平台宪法（取代 ADR-0018 B 档生产定位）

- **唯一生产 GUI 渲染矩阵**：
  - 桌面端：**Windows**（DX12 / Vulkan + Win32）、**macOS**（Metal + AppKit）、**Linux**（Vulkan + Wayland / X11）。
  - 移动端与全场景：**Android**（Vulkan / GLES + `ANativeWindow`）、**iOS**（Metal + `CAMetalLayer` / UIKit）、**HarmonyOS**（Vulkan / GLES + `OHNativeWindow` / ArkUI `XComponent`）。
- **非 GUI 生产运行形态**：保留无头 **Agent Kernel**（`ironside-kernel` / `ironside-protocol` / `is` CLI / MCP）与 **Terminal Renderer**（`ironside-render-terminal`）。
- **移出 Web 浏览器生产交付**：正式撤销 ADR-0018 中「浏览器作为与六大原生操作系统平级的生产 **Platform Host**」的表述；`FEATURE_MATRIX.md`、`GLOSSARY.md` 与所有官方文档统一以六大原生平台 + Terminal + Headless 为唯一生产交付口径。

### 2. Web 浏览器 WASM 仅限开发期 Debug 调试隔离与生产零 DOM 门禁

- **开发期唯一允许的浏览器用途**：浏览器端 `wasm32-unknown-unknown` 仅允许用于开发态调试与辅助诊断（如本地 **Inspector** 可视化、无硬件真机时的布局/语义树沙盒检视、文档示例交互调试），处于显式调试特性门控之下（如 `wasm-debug-host`，默认关闭，严禁随默认 feature 激活）。
- **生产构建零 Web DOM / 零 WebView 硬红线**：
  - 任何面向 Windows、macOS、Linux、Android、iOS、HarmonyOS 的生产构建与打包上线产物，必须保证 **零浏览器 DOM 运行时、零 HTML/CSS 布局引擎、零 `WebHost`、零 WebView 主渲染承载**。
  - 在 `crates/xtask` 的发布与打包门禁以及 `.github/workflows/ci.yml` 中，建立与 ADR-0019「默认构建零 `ironside-debug` 残留」同等级别的 **生产构建零 Web 依赖审计门禁**：
    1. 校验六大原生平台生产构建的 `cargo tree` 依赖图中彻底不存在 `web-sys`、`wasm-bindgen`、`wasm-bindgen-futures`、`js-sys`、`wry`、`webkit2gtk`、`webview2-com` 等浏览器 DOM 或 WebView 依赖；
    2. 校验六大原生平台打包输出目录（`.app` / `.dmg` / `.msi` / `.AppImage` / `.xcframework` / `.ipa` / `.apk` / `.aab` / `.hap`）中不包含前端运行期 `.html` / `.css` / `.js` / `.wasm` 浏览器胶水页面；
    3. 仓库内现存的 `crates/platform/src/web.rs`、`crates/platform/src/window_control/web.rs` 与 `crates/ui/src/desktop_host/web_host.rs` 统一降级并收口到仅限开发期调试的隔离特性下，不再暴露于生产默认 API 面。
- **区分无头 WASI 与浏览器端**：保留 `wasm32-wasip2` 用于两项纯无头、零 DOM 能力——(a) `ironside-plugins` 的 Wasmtime 沙盒插件运行时，(b) 无头 **Agent Kernel** 与 `wasi:cli` 确定性测试验证。该路径不含任何浏览器 API 或 DOM 概念。

### 3. Web DOM 仅作编译期前端语法：AOT 编译至各平台 `Native Atom` 原生程序

- **确立 `Native Atom`（原生原子）核心概念**（同步增补至 `GLOSSARY.md`）：
  - **Native Atom** 指各目标操作系统上的最细粒度原生渲染与交互原语，分为两类并存形态：
    1. **GPU 渲染原子**：由 **GPU Renderer** 直接提交至 Metal / DX12 / Vulkan 硬件管线的不可分割绘制指令（圆角矩形、阴影、渐变、字形图集实例、纹理图像、矢量路径、裁剪与离屏合成层）；
    2. **平台原生控件原子**：通过 **Native Renderer** 或受控 **Native View Island** 创建的操作系统原生原子视图（macOS AppKit `NSView`、Windows Win32/WinUI 控件、Linux 原生视图、iOS UIKit `UIView`、Android `View`、HarmonyOS ArkUI 原生组件）。
- **编译期前端 → AOT 降低（Lowering）管线**：
  - Ironside 若面向前端开发者支持类 Web DOM / HTML-like / JSX 声明式编写方式，该语法严格限定为 **Compile-Time Frontend（编译期前端）**，完整编译链路为：
    ```text
    类 Web DOM 声明式源码（受限标签、属性、样式子集与事件声明）
        ──▶ 编译期词法/语法与静态类型校验（零运行期解析）
        ──▶ AOT Lowering 编译器（生成强类型 Rust Component / Widget / Style / Semantic Tree）
        ──▶ 目标平台原生编译链路（rustc / LLVM → Mach-O / PE / ELF / ARM64 原生二进制）
        ──▶ 运行期直接驱动六大原生平台 Native Atom（GPU 渲染原子 + 平台原生控件原子）
    ```
- **四条不可逾越的编译架构铁律**：
  1. **零运行期 WebView 兜底**：编译产物在运行期直接执行原生机器码与原生图形/系统 API，绝不启动 `WKWebView`、`WebView2`、`WebKitGTK`、`Android WebView`、`ArkWeb` 或任何嵌入式浏览器引擎承载主界面；
  2. **静态可降低子集约束**：所有依赖浏览器动态 DOM / BOM 语义的特性（如 `document.querySelector`、任意动态 CSS 级联、`innerHTML`、运行时 `<script>` 注入、`window` 全局对象）在编译期直接拒绝并给出明确诊断，确保 100% 源码都能确定性映射至静态 **Style**、**Layout Engine**（Taffy）与 **Native Atom**；
  3. **统一语义与内核主权**：经由 AOT 编译生成的 **Native Atom** 界面，与直接用 Rust 编写的 **Component** / `ui!` 宏共享完全一致的 **Agent Kernel**、**Semantic Tree**、**Revision** 并发协议、**Accessibility** 投影与 120Hz 原生渲染管线；
  4. **收紧 ADR-0013 第 8 条**：官方核心、官方 **Renderer**、官方标准控件库与官方打包模板严守「生产零浏览器 DOM、零 WebView 主渲染」宪法；即便第三方私有 **Plugin** 在特殊业务下通过 **Native View Island** 挂载孤立外部视图，也必须显式声明高危 **Capability** 并仅限隔离局部区域，绝不得替代主渲染管线。

### 4. 分阶段清理与实施顺序

1. **阶段 1（隔离与门禁先行）**：在 `crates/platform` 与 `crates/ui` 中将 `WebHost` / `web` 模块收口至 `wasm-debug-host` 调试特性（默认关闭），并在 `crates/xtask` 与 CI 中落地「生产构建零 `web-sys` / `wasm-bindgen` / WebView 依赖」强制检查；同步更新 `GLOSSARY.md` 与 `FEATURE_MATRIX.md`。
2. **阶段 2（六大原生平台补强）**：优先完成桌面三端原生服务加固与移动/鸿蒙三端真机编译闭环（详见 ADR-0025 与 ADR-0027），确保六大原生平台的 **Native Atom** 渲染与输入能力达到商用基线。
3. **阶段 3（可选编译期前端）**：待六大原生 **Native Atom** 原语契约稳定后，按需在独立编译期 crate（零运行时开销）中探索将受限类 Web DOM 声明式模板 AOT 编译为 Ironside 原生 **Component** 与 **Native Atom** 的前端编译器。

## Considered Options

- **采用 WebView DOM 作为第一渲染层，原生能力通过桥接补充（Electron / Tauri / Capacitor 路线）**：可复用海量 Web CSS 与 DOM 生态。放弃原因：直接违背 Ironside 原生渲染、统一 **RenderScene**、可控 120Hz 帧步调与低内存占用的核心目标，且在 iOS / Android / HarmonyOS 上会受制于系统 WebView 碎片化、首帧白屏、内存膨胀及跨进程桥接延迟。
- **在运行时内嵌轻量 JS/DOM 解释引擎再映射到原生视图**：可在运行期动态解释类 Web 模板。放弃原因：引入运行时解析开销、双语言内存管理复杂度与安全审计面扩张；采用编译期 AOT 降低至原生 Rust / **Native Atom** 能在保留声明式友好度的同时维持零运行时解释开销与 Rust 类型安全。
- **彻底删除仓库内所有 `wasm32` 相关配置（包含无头 WASI 与插件沙盒）**：依赖面最小。放弃原因：`wasm32-wasip2` 无头内核验证与 `ironside-plugins` 的 Wasmtime 沙盒完全不含浏览器 DOM，保留它们有益于安全插件隔离与跨端无头逻辑测试；将浏览器调试隔离在显式 debug 特性下即可在零生产污染前提下兼顾开发调试效率。

## 后果

- **好处**：从架构宪法层面彻底终结“是否支持 Web 浏览器生产端”与“是否做 WebView 套壳”的路线摇摆；通过 `xtask` 与 CI 门禁确保生产上线产物 100% 纯原生零 DOM 残留；为未来吸纳 Web 声明式开发体验确立了清晰且高性能的 **AOT → Native Atom** 编译技术路线。
- **代价**：需要调整现有 `WebHost` 与 `crates/platform/src/web.rs` 的特性门控与文档口径，不再承诺浏览器端面向终端用户的生产兼容性与体验优化；未来若建设类 Web DOM 编译前端，需投入独立的静态分析与 AOT Lowering 编译器开发。
- **风险**：若现有测试或示例在未显式开启 `wasm-debug-host` 时依赖 `WebHost`，收口阶段需要同步将其归入调试示例并在 CI 中明确区分「生产门禁」与「调试辅助校验」。
