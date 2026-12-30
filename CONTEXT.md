# Ironside 项目全局上下文（CONTEXT.md）

> 本文档是 **跨 Agent / 跨 Session 的统一入场上下文**（当前版本：`v0.6.0`，Rust Edition 2024，`rust-version = 1.85`，20-crate 五层单向架构）。
> 任何新开启的 Agent Session 在读完 `AGENTS.md` 后，先读本文件，再按需下钻 `.agents/rules/` 与 `docs/`。
>
> **🔁 会话成果沉淀铁律（防失忆规范）**：每次会话只要产出实质性成果（新增/修订 ADR、核心功能或架构重构落地、平台能力状态变化、关键工程缺陷修复、CI/门禁升级或新踩坑结论），**收尾前必须做一次成果沉淀，并主动检查是否需要同步更新本文件（`CONTEXT.md`）**，防止下一次开启新 Session 时遗忘最新架构边界、已修复问题与真实进度。

---

## 1. 项目定位与不可逾越的硬红线

1. **纯原生七端渲染框架（Agent-First + Human-First）**：
   - 官方生产渲染目标覆盖七大原生平台：**Windows / macOS / Linux / Android / iOS / HarmonyOS / Embedded MCU（ESP32-S3 / ESP32-C3 为首个参考实现，协议层 MCU 无关）**，外加 **Terminal TUI** 与 **Headless CLI / MCP**。
   - 核心与渲染器坚持 **零 Web 运行时、零 HTML / CSS / DOM / WebView**。
2. **生产零 Web 浏览器端与 Native Atom AOT 边界（ADR-0024 / ADR-0026）**：
   - **本项目不支持生产环境的 Web 浏览器端**。
   - 浏览器端 `wasm32` 仅允许处于默认关闭的 `wasm-debug-host` 调试特性门控之下用于开发态调试；**严禁生产打包构建上线后出现任何 Web 浏览器端 DOM、`web-sys`、`wasm-bindgen`、`js-sys`、WebView 主渲染或 `.html`/`.css`/`.js`/`.wasm` 胶水残留**（由 `ironside-xtask` 与 CI 强制守卫）。
   - 若未来支持类 Web DOM 声明式前端写法，唯一允许路径是 **编译期前端 → AOT 降低为各平台 Native Atom（GPU 渲染原子 + 平台原生控件原子）原生二进制**，绝不做 WebView DOM 第一支持。
   - `wasm32-wasip2` 仅用于无头 WASI 组件测试与 Wasmtime 插件沙箱（`ironside-plugins`）。
3. **语义优先（Semantic-First）**：
   - 应用状态、JSON Schema Draft 2020-12 类型化 `Action`、`Semantic Tree`（8 大标准语义族）、乐观并发 `Revision`、`EditLease`、Default-Deny `Capability` 与 `Approval` 全部沉淀在无 UI 的 `KernelApp` 中；人类交互与 AI Agent 调用统一收敛到 `Action`。
4. **工程纪律红线（最高优先级，详见 `AGENTS.md` 与 `.agents/rules/ironside-architecture.md` 第 2 节）**：
   - 20-crate 五层单向依赖，**第 4 层零横向依赖**（仅 `ironside-widget` -> `ironside-widget-macros` 依 ADR-0015 豁免）。
   - `crates/**/src/**/*.rs` 任何手写生产源文件严格 **`<= 500` 行**；零 `A/A.rs`（`module_inception`）；禁重复父目录前缀/后缀；禁同前缀平铺（同职责多文件必须收敛进子目录）；子目录单测统一放 `<module>/tests.rs`，单文件伴生测试放 `<file>_tests.rs`，全仓零 `#[path = "..."]`。
   - 回答语言最高优先级：**全程使用简体中文**（代码注释可用英文）。

---

## 2. 二十包五层单向架构速查

| 层级 | Crate | 核心职责与约束 |
| :--- | :--- | :--- |
| **Layer 1** | `ironside-reactivity`、`ironside-debug` | 零外部依赖响应式图（`Signal`/`Scope`/`Memo`/`Effect`/`batch` 无毛刺调度，零拷贝 `with`/`update`）与零残留调试原语 |
| **Layer 2** | `ironside-core` | 纯数据结构与协议：逻辑方向 `start`/`end` 样式、几何、`hardware`（`DisplayTarget`/`PixelFormat`/`HardwareInputEvent`/`HardwareDeviceDescriptor`/`HardwareBridgeStatus`）、字形级 `ShapedParagraph` 协议、多模态 `Clipboard`、Unicode CLDR 6 档复数 `i18n` 与轻量/可选 `icu4x` 格式化、8 大 `os_capabilities` 与 `MobileIslandSpec` 纯协议、`AccessibilityPreferences` 与增量 `A11yTreeUpdateDto`、`ViewportClass`、`NativeControlDescriptor`、8 大语义族、`Actor`/`Action`/`Revision`/`EditLease`/`Capability`/`Approval`、`RenderScene`、`Renderer` trait |
| **Layer 3** | `ironside-kernel`、`ironside-engine` | Sans-I/O 确定性 `AgentKernel`（含 8 大 OS 能力 `Capability`/`Approval`/`ActionLog` 治理融合与 NDJSON/SQLite `Action Log`）；UI `Runtime`（托管局部状态槽、统一 `RuntimeDirtyFlags`、单调纳秒自适应高刷动效引擎与 `prefers-reduced-motion` 降级、`GestureArena`、`ImeSnapshot`）、Taffy 增量与 RTL 镜像布局、视口剔除 `SceneBuilder`、帧间局部脏区差分 `dirty_diff`、Hit Test |
| **Layer 4** | `ironside-platform`、`ironside-render-gpu`、`ironside-render-software`、`ironside-render-pdf`、`ironside-render-embedded`、`ironside-render-terminal`、`ironside-widget`、`ironside-widget-macros`、`ironside-plugins`、`ironside-protocol` | 彼此零横向依赖（仅 `widget` -> `widget-macros` 豁免）。`platform` 已拆分 `winit-host` 与 `wasm-debug-host`，具备零子进程 8 大桌面 OS 能力、`MobileNativeIslandCoordinator`、6 类 AppKit `.native()` 控件与 `AppUpdater`；`render-gpu` 落地 `CosmicTextLayoutEngine`、`R8`+`RGBA8` 双通道彩色 Emoji 图集与低 DPI 1/4px 子像素、独立渲染线程、`PipelineCache` 与 `ExternalTextureHandle`；`render-software` 为纯 Rust CPU 兜底后端；`render-pdf` 为可选纯 Rust 分页 `RenderScene` 可检索矢量 PDF 1.4 导出与原生打印桥接（仅依赖 `ironside-core`）；`render-embedded` 为纯 Rust `#![no_std]` 第七生产目标嵌入式渲染器与 `BinaryV1` COBS+CRC-32 硬件预览帧协议（零默认依赖，可选 `scene` 本地光栅化，ADR-0044）；`widget` 涵盖流畅 Builder + `ui!` + 基于 `rstml` 的 XML/JSX 风格 `rsx!`、`.native()` 6 控件、`AdaptiveScaffold`/`AdaptiveSheet`、`PinnedVirtualTable`、`StreamingMarkdownView`、`DockWorkspace`；`protocol` 实现 MCP `2026-07-28` 与 22 个核心 Draft 2020-12 Schema |
| **Layer 5** | `ironside-ui`、`ironside-devtools`、`ironside-testing`、`ironside-cli` (`is`)、`ironside-xtask` | 仓内展示门面 `ironside-ui`（`DesktopHost`、`WindowRegistry` 多窗口协同、`AppController`、58 符号分层 ABI、交互式 `ironside-gallery`、`Daypulse`、`workspace-pilot`、可选 `--features hot-reload` 两级热重载）；Inspector/Perfetto/时间旅行/`WcagAuditor`/Remote & Hardware `Live Preview`；生产隔离的无头 `TestHarness`/视觉黄金/属性模糊/6 项性能预算与公开可复现基准套件；统一 CLI（含 `is new --template six-platform` 切片模板 / `is dev --qr` / `is dev --target esp32` / `is hardware` / `is mcp` 14 个工具）；零外部依赖发版/打包/`bindgen`/`budget`/`audit` 工具链 |

> 发布边界：`ironside-ui`、`ironside-plugins`、`ironside-testing`、`ironside-xtask` 为 `publish = false`；其余 16 个包均已纳入三档 1.0 SemVer 稳定度契约（详见 `docs/STABILITY.md`），且禁止反向依赖 `ironside-ui`。
>
> 通信边界：进程内 crate 之间保持 Rust 原生类型、trait 与内存通道（如 `KernelHandle`）直接调用；JSON-RPC 2.0（已于 `ironside-protocol` 落地，用于本机 IPC / CLI / MCP / Debug Mode）与未来的 gRPC 专用于跨进程、跨语言或远程接入边界，后续需要 gRPC 时在 `crates/protocol` 中以独立可选 Cargo feature 扩展。

---

## 3. 当前跨端真实进度与最近会话沉淀（详见 `FEATURE_MATRIX.md`）

> **当前优先级（2026-12-30）**　按 [ADR-0049](docs/adr/0049-distributable-starters-and-native-entrypoints.md) 优先完成 [iOS 真机验收](.scratch/native-release-validation/issues/08-ios-device.md)，从仓内构建 Daypulse，按 [iOS 专项规格](.scratch/ios-daypulse-acceptance/spec.md) 验证输入、VoiceOver、后台恢复和实际呈现。三个脚手架待发布权限恢复，Android 后续排期，ESP32 固件和实测待开发板就绪。三项均不阻塞 iOS。

> **2026-12-29 版本验收决策（已采纳，部分实施）**　[ADR-0046](docs/adr/0046-native-platform-release-evidence.md) 保留能力等级，按候选产物、配置和场景独立判定发布证据。[ADR-0047](docs/adr/0047-installed-app-and-board-validation.md) 以六端安装后的 Daypulse 和 MCU 实板分阶段验收，分开报告微基准与实际呈现。[实施规格](.scratch/native-release-validation/spec.md) 已登记。[验收工具](scripts/native_validation/README.md)已支持固定候选清单、按配置归并证据和归一化轨迹分析。尚未完成七端实测。下方单包入口与发包记录为历史描述，当前 Cargo 元数据中没有 `ironside` 包。
>
> **2026-12-30 鸿蒙嵌入与跨端定位决策（已采纳，待实施）**　[ADR-0048](docs/adr/0048-harmonyos-arkui-node-embedding-and-cross-platform-focus.md) 确立鸿蒙主嵌入路径改为 ArkUI C-API `NodeContent` + `ContentSlot` 节点挂载（`XComponent` Surface 保留为纹理/媒体与兼容回退）、ArkTS 壳瘦身与 ohpm HAR 分发、不与 ArkUI-X 正面竞争 ArkTS 移动三端的差异化定位（Rust 单一代码 + Agent-First + 七端）、生产态动态代码下发保持不支持，并按 ADR-0046/0047 优先收口文档一致性、鸿蒙/Android/ESP32 真机证据与 0.6.0 公开发布。
>
> **2026-12-30 跨平台交付决策（已采纳，待实施）**　[ADR-0049](docs/adr/0049-distributable-starters-and-native-entrypoints.md) 明确仓外模板、演示入口、宿主接线与固件交付条件。[ADR-0050](docs/adr/0050-unicode-editing-and-native-input.md) 统一 Unicode 编辑、输入法与辅助技术验证。[ADR-0051](docs/adr/0051-incremental-frame-work-and-correctness.md) 要求分段测量帧成本，以完整重建校验增量路径。依据见[跨平台对标](docs/CROSS_PLATFORM_REVIEW.md)。本次未调整平台支持等级。
>
> **2026-12-30 跨端战略收口与工程治理决策（已采纳，待实施）**　[ADR-0052](docs/adr/0052-tiered-platform-commitment-and-public-facade.md) 确立 Tier 1/2/3 三级平台维护与发版阻断承诺（Headless/Terminal/桌面三端/iOS 为 Tier 1，HarmonyOS/Android 为 Tier 2，MCU 协议独立发布且板端逐板认证为 Tier 3）、v0.6.0 与 Tier 1 证据收口前的新特性冻结及空壳零容忍红线、以及轻量单一公开入口与文档单源机器校验。[ADR-0053](docs/adr/0053-pragmatic-dev-loop-zero-copy-boundaries-and-default-a11y.md) 正式修订 ADR-0031/0038/0040/0042：撤回自研 `dylib` Level 2 热补丁回归 Level 1 令牌热载 + `Action Log` 保活重启，确立 **Live Preview** Fail-Loud 契约与 iOS 一期独占闭环，将零拷贝硬件媒体按实证分为已验证（Apple `IOSurface`）与显式上传回退，并将 `a11y-accesskit` 纳入桌面默认特性、维持 `v0.6.x`–`v0.7.x` 渲染主干稳态。[ADR-0054](docs/adr/0054-platform-embedder-governance-and-abi-integrity.md) 强制移动/鸿蒙 **Platform Embedder** 启动注册 OS 能力回调、确立生成 ABI 只读铁律与双模式（离线/SDK）C11 门禁、剥离通用宿主中的业务硬编码、引入单调事件序号防输入竞态、设定非 Rust 手写宿主文件 `<= 600` 行上限，并将 `is doctor` 与构建脚本依赖探测收口为单一真源。[实施规格](.scratch/platform-tiering-and-embedder-governance/spec.md) 已登记（`ready-for-agent`）。

- **已验证（`Verified`）**：
  - Headless / CLI / MCP `2026-07-28`（`is`、`ironside-protocol`）
  - Terminal TUI（`ironside-render-terminal`，双缓冲 + 字素簇测宽 + 矢量字符降级）
  - **桌面三端（macOS / Linux / Windows）**：`wgpu`（Metal/DX12/Vulkan 跨驱动像素黄金基线 + 修复 64px 桶化离屏图层视口/UV 错位）+ `cosmic-text` + `winit` + 三端自定义 `Native View Island`（macOS AppKit Delegate 事件驱动）+ AccessKit + 主线程安全 `rfd::AsyncFileDialog` + 零子进程通知与系统偏好 + Linux StatusNotifierItem/DBusMenu + 多模态 `Clipboard` + 双向拖放 + Debug Mode（Unix Socket & Win32 Named Pipe）
  - **国际化与可分发打包**：`ironside-core::i18n` 完成 Unicode CLDR 6 档复数规则；`ironside-xtask` 完成六端打包流水线（macOS `.app`/`.icns`/`.dmg`、Windows WiX v4 + `.ico`、Linux `.AppDir`/`.deb`、移动/鸿蒙 `artifact-manifest.json`）与零 Web DOM/WebView 强制审计
- **iOS 原生真机（`Partial`，iPhone 17 Pro 实机渲染与性能已实证，待手动触控/VoiceOver 终验晋升 `Verified`）**：
  - **2026-12-25 iPhone 17 Pro (`iPhone18,1`, iOS 27.2.1) 真机实测沉淀**：
    - `bash platform-shells/scripts/build-ios.sh --all --release` 产出零 `winit`、零 Web DOM 的真机 + 模拟器 `IronsideCore.xcframework`，`xcodebuild` 自动签名（`LocalSigning.xcconfig`）安装并启动至物理 iPhone 17 Pro，Release Mach-O 经 `otool -L` 确认彻底零 `WebKit`/`JavaScriptCore`/前端静态文件；
    - **攻克 iOS 18+/27 Apple `hvgl` 私有字体格式难题**：`crates/render/gpu/src/text/apple_raster.rs` 通过 CoreText 动态解析系统字体路径（零 100MB 堆拷贝，Simulator 与物理真机通用）并在 `swash` 无法解析 `PingFangUI.ttc`（`hvgl` 表）时回退 CoreText + CoreGraphics 原生光栅化，彻底根除简体中文缺字豆腐块；
    - 同步修复 4 项移动端实机体验问题：灵动岛/底部安全区画布底色无缝铺满、`Nav`/`TabList` 自动换行防按钮溢出、`AppController::set_system_color_scheme` 自动切 `ThemeMode::System` 实时响应亮/暗模式、以及 `canBecomeFirstResponder` 受控于 `soft_keyboard_visible` 防止启动首帧自动弹出软键盘；
    - 物理 **iPhone 17 Pro `xctrace` 实测数据**：`Metal System Trace` 单帧 `ironside-scene-pass` GPU 仅 **`62.17 µs`**（冷启动首帧 `1.20s`，连续帧间隔 `8.9–9.6 ms` ProMotion 区间，静止 5 秒 `0` 帧 GPU 空转）；`Animation Hitches` & `triage --style hangs` 实证 **`0 Hitches`、`0 Hangs`**；iOS 27.3 Simulator 亮/暗模式双图已逐像素目测验收通过。
  - **2026-12-25 移动端交互保真、富组件、120Hz 物理动效与 `is` CLI 落地沉淀（ADR-0032 – ADR-0034）**：
    - `ironside-engine` 新增确定性 `GestureArena`（点击/双击/长按/纵横拖拽/双指缩放/边缘侧滑让渡）、嵌套滚动余量移交与分平台 `AxisScrollPhysics`（120Hz 步进、非可滚动轴严锁），以及 `motion` 子系统（`SpringState` 临界阻尼弹簧、`AnimatedReorderState` FLIP 重排、`CoverflowCarouselState` 透视轮播与形变分页胶囊、`SheetTransitionState`）；
    - `ironside-core` 新增 `TextEditorModel` + 轻量 UAX #9 BiDi 视觉运行映射（字素簇 ZWJ Emoji/国旗/组合音标安全、IME 预编辑隔离层、500ms 合并撤销栈、`EditLease` 并发仲裁）；
    - `ironside-widget` 新增 `VariableHeightIndex`（Fenwick Tree $O(\log N)$ 支持 10 万条变高虚拟化）、`ScrollAnchor` 顶部插入零跳屏锚定、`VirtualKeyedStatePool`、`VirtualGridMetrics` 与 `WindowedSemanticsSnapshot`；
    - `platform-shells/ios/IronsideViewController.swift` 将 `UITextInput` 迁至独立透明穿透 `UIView`（`IronsideTextInputView`），显式同步亮/暗 `keyboardAppearance` 并接入原生 `UIEditMenuInteraction`（复制/剪切/粘贴/全选）与 `UISelectionFeedbackGenerator`；
    - `ironside-ui` 新增原创旗舰触感交互吃狗粮应用 **Daypulse**（`crates/ui/src/flagship/`，`DaypulseApp` + `DaypulseKernelApp`），并已作为 iOS 默认展示应用；
    - `ironside-cli`（`is`）落地 `is doctor --target <desktop|ios>`、`is run`、`is dev`（基于 `Action Log` 的无脚本 `DevReloadSnapshot` 状态保活重载）与 `is package`，并已用 `is run --target ios --device 00008150-001870C80CA1401C` 一键完成零 `winit`/零 Web DOM 编签并安装 **Daypulse** 至物理 iPhone 17 Pro。
  - **2026-12-25 统一 6 类 `.native()` 原生控件规范、6+1 模块化 iOS `Platform Embedder` 与滚动裁剪修复落地沉淀（ADR-0041）**：
    - **引擎滚动裁剪与局部滚动路由根治**：修复 `SceneBuilder`、`runtime::scroll` 与 `runtime::ime` 仅检查 `style.overflow` 遗漏 `effective_overflow_x`/`effective_overflow_y` 的根因，确保 `overflow-y: auto` / `overflow-x: clip` 容器严格压入几何裁剪且按轴消费局部滚动；同步修复 `crates/render/gpu/src/renderer/encode.rs` 在有 Taffy `box_width` 时误用裁剪框剩余宽度压缩文本折行的底层 Bug（根治 Coverflow 侧边卡片文字单字母折行）；
    - **统一 6 类 `.native()` 原生控件规范（双轨）**：`ironside-core::native_control` 定义零平台依赖的 `TextInput`/`NumberInput`/`TextArea`/`DatePicker`/`Select`/`Switch` 契约与 `NativeControlEvent`；`ironside-widget` 全部 6 类标准控件暴露显式 `.native()` 链式开关（默认 GPU 自绘，显式 `.native()` 挂载 **Native View Island**）；`ironside-platform` 落地带单调 `sync_revision` 回环去重与浮层遮挡保护的 `NativeIslandManager::sync_controls`，并在 macOS AppKit（`controls.rs`）落地 6 类真原生控件，Windows/Linux 交叉 Clippy 零警告；
    - **工业级 6+1 模块化 iOS `Platform Embedder` & 声明式控制面**：扩展 `abi_schema.rs`（53 符号）并经 `xtask bindgen --check` 零漂移生成三端控制面绑定；将 1121 行单体 `IronsideViewController.swift` 拆分为 `IronsideMetalView`、`IronsideKeyboardInsetAnimator`（`CADisplayLink` 键盘动画曲线逐帧插值）、`IronsidePlatformViewHost`（6 类真实 UIKit 原生控件挂载与双向同步）、`IronsideTextInputBridge`、`IronsideAccessibility`、`IronsideSystemCapabilities`（Dynamic Type / Reduce Motion / 低内存警告 / 动态状态栏 / 触觉）+ `173` 行薄协调器；**Daypulse** `New session` 表单已实装 `.native()` 控件并与 GPU 自绘卡片/轮播同屏共存，通过真实 iPhoneOS SDK 编译与物理 iPhone 17 Pro 编签部署。
  - **2026-12-27 跨平台体验补齐与生态标杆化闭环（ADR-0035 – ADR-0040 全 18 单收口 + ADR-0041 自动化验结）落地沉淀**：
    - **文本、色彩、高刷动效与视觉/性能门禁（Tickets 01–06）**：全仓清退固定等宽估算（`glyph_hit_testing`、`glyph_layout_accuracy` 误差 `<= 1.0 lp`）；`render-gpu` 与 `render-software` 落地 `R8` + `RGBA8` 双通道彩色 Emoji 图集与低 DPI 1/4px 子像素定位；`motion` 彻底移除 `16ms` 硬编码支持 60/90/120/144/240Hz 速度继承弹簧与 `prefers-reduced-motion` 自动降级；`ironside-testing` 落地语义优先无头 `TestHarness`、跨后端视觉黄金矩阵（`Tuffy.ttf` + ΔE/SSIM + 三联差异热力图）、4 领域固定种子属性模糊测试及 `xtask budget --json` 6 项性能/体积预算门禁；
    - **六端 OS 能力、移动原生岛、RTL、动态字号与无障碍合规（Tickets 07–13）**：8 大 OS 能力接入 `AgentKernel` 治理并完成桌面三端零子进程实现及三端声明式 `IronsideControlPlane` 绑定（`IronsideOsCapabilities.{swift,kt,ets}`）；三端落地双模式 `Native View Island`（`OverlayHost` + `TextureBacked`、`IronsideNativeIslandHost.{swift,kt,ets}`）；补齐全链路 `start`/`end` 逻辑布局与 RTL 镜像、`0.8×–2.0×` 动态字号弹性控件、轻量与可选 `--features icu4x` 本地化格式化、读屏器门控增量 `A11yTreeUpdateDto` + `LiveRegion` 语音播报与离线 `WcagAuditor`；
    - **人体工学、两级热重载、企业重组件、多窗/PDF、陈列馆与 1.0 稳定契约（Tickets 14–18）**：双轨流畅 API + 21 行可弹窗 `hello-world.rs`；`--features hot-reload` 两级开发态热重载（`xtask audit` 5 合 1 零残留守卫）+ `is new` 三模板脚手架；`ViewportClass`/`AdaptiveScaffold`/`AdaptiveSheet`、`SelectionModel` + `PinnedVirtualTable`、可插拔 `SyntaxHighlighter`、`StreamingMarkdownView`、`DockWorkspace`/`WindowRegistry` 与可选第 4 层纯 Rust `ironside-render-pdf` 矢量 PDF/打印；交互式 `ironside-gallery`（5 板块零 WCAG 违规 + 跨后端黄金验证）与 `docs/STABILITY.md` 三档 1.0 SemVer 契约；
  - **2026-12-26 – 2026-12-27 基于 Remote `RenderScene` 的移动端扫码本地真机预览（Live Preview，ADR-0042 定稿）与六端按平台裁剪及运行期懒加载（ADR-0043 定稿）沉淀**：
    - **已落地底层积木（待端到端接线验证）**：`ironside-core` 已补齐 `RenderScene`/`DrawCall`/`SceneTextStyle`/`SceneCursor` `serde` 契约；`crates/devtools/src/preview/` 已落地帧协议、128-bit Token 握手、服务端/参考客户端与回环单测；`crates/cli/src/commands/dev/qr/` 已落地零外部依赖纯 Rust ISO/IEC 18004 二维码终端渲染；`platform-shells/ios/` 已落地 `#if DEBUG` 的 `IronsidePreviewHost.swift`（`NWConnection` TCP + `AVFoundation` 扫码）与 `App/Info-Debug.plist` 权限隔离；`crates/xtask/src/release/preview_guard.rs` 已接入 `xtask audit` 生产零残留门禁；
    - **当前端到端缺口与已采纳定稿设计（ADR-0042）**：`is dev --qr` 尚未形成文件监听重编循环与本机回环 TCP 全双工 IPC（目前仅单次执行并推空场景即退出），iOS 端尚未将远端 `RenderScene` 经 `preview-client` 特性 C-FFI 接入本地 `GpuRenderer` 与 `.native()` 控件同步，Android/HarmonyOS 预览端尚未落地；已正式定稿 **Live Preview / Preview Relay / Preview Client** 术语（同步 `GLOSSARY.md`）、共享 `KernelHandle` + 按设备无头 `AppController` + 运行时 `TargetPlatform` 拓扑、统一 `DiscoveryRegistry`（聚合 `DebugModeGuard::live_buffer()` + `Agent Kernel` MCP）、统一 `.native()` DTO、矢量真剥离去重、网卡严格绑定/心跳断连/`debug_span!` 宏修复以及 `--usb` 自动转发托管；
    - **多端编译期零串台裁剪与纯原生运行期懒加载（ADR-0043）**：已正式定稿 **Platform Slice**（`ironside-ui` 按能力全量 feature 化、`ironside-platform`/`ironside-render-gpu`/`mobile_bridge` 严格 `#[cfg(target_os = "...")]` 隔离、`is new --template six-platform` 单包目标切片结构与 `xtask audit` 六端零串台 CI 门禁）以及纯原生 AOT 三大运行期懒加载原语（**Lazy Route** + `Scope`/`UnmountPolicy`、`LazyAsset` 视口异步解码与 LRU/`on_memory_warning` 回收、`Plugin` `activation_events` 懒激活）。
  - **2026-12-27 跨端对标与生态 18 项能力全链路落地沉淀（ADR-0035 – ADR-0040）**：
    - **字形排版与高刷动效（ADR-0036）**：落地 `TextLayoutEngine`/`ShapedParagraph` 彻底清退全仓 `CHAR_ADVANCE_RATIO`（比例/CJK/Emoji/BiDi 点击命中误差 `<= 1.0 lp`）；GPU & Software 落地物理分离 `R8`/`RGBA8` 双通道彩色 Emoji 图集与 `< 2.0×` 1/4px 水平子像素缓存；彻底移除 `FRAME_STEP = 16ms` 硬编码，落地 60–240Hz 外部纳秒时钟 `MotionEngine`、速度继承解析弹簧、合成层跳重排与全局 `prefers-reduced-motion` 自动降级；
    - **六端 OS 能力与移动 `Native View Island`（ADR-0035）**：落地 8 大 OS 能力纯协议 + `OsCapabilitiesApp` Default-Deny/`Approval`/`Action Log` 治理 + 桌面三端零子进程实现 + 57 符号声明式三端单源绑定（零新增手写 JNI/N-API 胶水）+ 移动/鸿蒙双模式 `MobileNativeIslandCoordinator`（OverlayHost 遮挡避让 + TextureBacked + `EditLease` 释放与切后台销毁）；
    - **无头测试、跨后端黄金、4 域模糊与 6 项预算（ADR-0037）**：新建生产隔离 `crates/testing`（`publish = false`），交付语义定位 `TestHarness` + JSON 轨迹录播、内嵌开源字体跨 GPU/Software/Terminal 视觉黄金（`Exact` + `CIE76 ΔE`/SSIM + 三联热力图）、4 域固定种子 `proptest` 属性模糊测试以及 `xtask budget --json` 6 项性能/体积门禁并接入 CI；
    - **高可读 DX、两级热重载、组件陈列馆与 1.0 SemVer（ADR-0038）**：落地零宏链式 `StyledNode`（累积 `merge_style`）+ `Signal::{updater,setter,toggler}` + 紧凑 `ui!` 简写与 21 行可弹窗 `hello-world.rs`；落地 Level 1 `<= 50ms` 资产/令牌热载与默认关闭 `--features hot-reload` Level 2 `< 500ms` 视图跳表热补丁（ABI 变更安全退回 + `xtask audit` Release 零残留守卫）；交付 `is new`（3 模板）、`is dev --hotpatch`、官方交互式 `ironside-gallery`（全 5 分区 0 WCAG 违规 + 跨后端黄金）及 `docs/STABILITY.md` 覆盖全部 15 个可发布 crate 的 Tier 1–3 SemVer 稳定度契约；
    - **自适应多形态、企业重组件、多窗口与矢量 PDF 打印（ADR-0039）**：落地 4 档 `ViewportClass` + `InputModality`、`AdaptiveScaffold`/`AdaptiveSheet`（触控 `>= 44×44 lp`）、统一多选 `SelectionModel` + `PinnedVirtualTable` 双轴固定列虚拟表、可插拔 `SyntaxHighlighter`、增量 O(N) `StreamingMarkdownView`（含内联 `Approval` 卡片）、可序列化与 `AgentKernel` 可控的 `DockLayout`/`DockWorkspace`、5 角色多窗口协同与 Wayland 撕离降级，以及可选 Layer-4 纯 Rust 矢量 PDF 1.4 后端 `crates/render/pdf`（零默认依赖渗透）；
    - **全六端 RTL 镜像、动态字号、ICU4X 与 WCAG 2.2 AA 合规（ADR-0040）**：落地逻辑方向 `start`/`end` 布局/图标/焦点/滑块/手势 RTL 镜像、`AccessibilityPreferences`（`0.8×–2.0×` 动态字号零裁切、高对比度/`forced-colors` `>= 2 lp` 焦点框、减弱透明毛玻璃降级，且同步将默认亮/暗主题升级至全套符合 WCAG 2.2 AA 对比度）、轻量默认 + 可选 `--features icu4x` `LocaleFormatter`（默认零 ICU4X 依赖）、读屏器门控增量无障碍补丁、全六端 `SemanticKey` 原生 ID 与 `LiveRegion` 播报、以及内置于 `TreeDoctor` 与 `TestHarness` 的离线 `WcagAuditor`。
  - **剩余升级 `Verified` 条件**：在物理 iPhone 17 Pro 上完成现场手动触控、中文拼音软键盘输入、VoiceOver 音频遍历、锁屏切后台 30 秒恢复，以及按 ADR-0042 完成 **Live Preview** 端到端接线后的 `is dev --qr` 实机扫码预览复核。
  - **2026-12-27 嵌入式 MCU 第七原生生产目标与免烧录硬件实时预览（ADR-0044）落地沉淀**：
    - **Layer 2 & 4 权威标准契约**：`ironside-core::hardware` 新增 `DisplayTarget`、`PixelFormat`、`DisplayRotation`、`HardwareInputEvent`、`HardwareDeviceDescriptor`、`HardwareBridgeStatus` 及 `Event::HardwareInput`；`ironside-protocol` 注册全部 4 项新契约（核心 Draft 2020-12 Schema 增至 22 个）；新建 Layer 4 纯 Rust `#![no_std]` crate `crates/render/embedded`（`--no-default-features` 零堆分配零外部依赖），严格遵循 COBS（IEEE/ACM 1999）、IEEE Std 802.3-2022 / ISO/IEC 13239 / ITU-T V.42 CRC-32（`0xCBF43926`）、IETF STD 5 / RFC 791 大端、MIPI DBI-2 / DCS v2.1 (2024)（`Rgb565Be`/`Rgb565Le`）、SSD1306 垂直页（`Mono1VerticalPage`）、ITU-R BT.709-6 / IEC 61966-2-1:1999/COR1:2014 亮度、USB HID Usage Tables 1.7、O(1) 像素 RLE、`BridgeStateMachine` 与可选 `scene` 本地光栅器；
    - **宿主机免烧录实时预览与零新增依赖串口**：`ironside-devtools::preview` 扩展 `PreviewEncoding::BinaryV1`（预留 `SceneBinaryV1`）与 `preview::hardware/`（`HardwarePreviewRelay` + `FrameAck` 背压 + 零新增外部 crate 的 IEEE Std 1003.1-2024 (POSIX.1-2024) `termios`/macOS 64-bit `IOSSIOSPEED = 0x80085402`/Win32 `\\.\COM<N>` 串口 + Wi-Fi TCP + `SimulatedHardwareBridge` 闭环测试）；
    - **ESP32 双轨参考模板、`is` CLI / MCP 与 Skills 升级**：落地 `platform-shells/embedded/esp32/{bridge-esp-hal,standalone-esp-idf}` 双轨模板并接入 `xtask audit` 6 合 1 零残留守卫；按 `cli-creator` 扩展 `is hardware {list,resolve,inspect,init-bridge,flash-bridge,send-input,frame}`、`is doctor/dev/run/package --target esp32|embedded` 与 3 个新硬件 MCP 工具（总计 14 个 `ironside_*` 工具），安装至 `PATH` 并完成 `/tmp` 跨目录实跑冒烟；按 `skill-creator` 新建双语 `skills/ironside-hardware/` 并同步升级 `ironside`/`ironside-cli`/`ironside-protocol` 与 `skills_manifest_contract` 测试；矩阵 `Embedded MCU (ESP32)` 诚实标注为 `Partial`（待物理开发板真机烧录实测晋升 `Verified`）。
  - **2026-12-28 架构巩固收口（停新坑、挤水分、打穿闭环、放大护城河）落地沉淀**：
    - **止血与红线硬门禁**：修复 Android (`ironside_jni.c`) 与 HarmonyOS (`ironside_napi.c`) 内部 helper 双前缀链接错误；`check-mobile-env.sh` 升级为真实 C11 `-Wall -Wextra -Werror` 编译+链接验证（覆盖 `ironside_{jni,napi}.c + ironside_control_{jni,napi}_gen.c`）；修复 `xtask package` 移动端漏拷贝/漏编译生成 C 文件与内部头文件；拆分超线文件 `mobile_fonts.rs` 为 `mobile_fonts/{mod,android,harmonyos,tests}.rs`；将 `<= 500` 行、零 `module_inception`、零 `#[path]` 检查接入 `.github/workflows/ci.yml`；诚实更新 `FEATURE_MATRIX.md` 标明 Android / HarmonyOS / ESP32 板端固件当前为实验性/待真机验证及明确晋升门禁。
    - **渲染修复、孤岛接线与 Live Preview 闭环**：修复 `scene_builder` 漏采样声明式 `transform` 过渡、GPU 后端水平/垂直 RTL 镜像变换（`flip_uv`/`flip_radii` + 负缩放保留）及 Software 后端 `line_height` 倍率误用像素 Bug；将 `GestureArena` + `resolve_nested_scroll_delta` + 非线性 `AxisScrollPhysics`、`MotionDirtyState` 合成层跳过 Taffy 重排、`DesktopOsCapabilityHost`、`NativeIslandManager::sync_controls()` 及 `RenderThreadHost` 接入真实宿主循环；打通 `is dev --qr` 非阻塞监听/中继循环、`crates/ui` `--features debug` `PreviewIpcBridge` 实时推帧与远程输入回传，以及 iOS `IronsideViewController` `onFrameReady`/`onAssetReceived` → `ironside_preview_*` 接线（通过 Release & `-D DEBUG` 双模式 `iphoneos` SDK `swiftc -typecheck`）。
    - **挤水分（持久化黄金、Release 性能预算、重组件与真 HTTPS 自动更新）**：提交仓库持久化视觉黄金基线并新增负向像素退化拦截测试；将 `xtask budget` 升级为默认 `--release` 运行真实 10k 变高虚拟列表、千节点全管线（重建+布局+构场景）与多图元 GPU 帧预算并严格检查 arm64 静态库体积；修复 `PinnedVirtualTable` 双轴滚轮与四向 spacer、`StreamingMarkdownView` 行内富文本（粗体/斜体/代码/删除线）、`DockWorkspace` 可拖拽分割条；落地基于 `rustls` + `webpki-roots` 的真 TLS 1.3 `HttpsUpdateTransport`（`--features updater-https`，含本地真实 TLS 服务器回环测试）。
    - **放大护城河（`Copy` Signal + Fluent 统一 + `Daypulse` Agent-First 单一真源 + `rsx!` 过程宏）**：`ironside-reactivity` 升级为零外部依赖线程本地 `Copy` 世代竞技场句柄（自动 `Scope` 清理，清退全仓 `Signal::clone()`）；大幅扩展 `StyledNode` 流畅样式 API；`ironside-widget-macros` 新增基于 `rstml 0.13`（`syn 3.0`）的 XML/JSX 风格 `rsx!` 过程宏（零运行时开销直编译至 `WidgetNode`/`StyledNode`/`Interactive`/`Component`，配套 `IntoRsxChildren`、Fragment 扁平化、自定义结构体组件，并将 `crates/ui/examples/` 全部 UI 示例迁移至 `rsx!`）；将 `DaypulseApp` 与 `DaypulseKernelApp` 统一为 `AgentKernel` 单一状态真源（人类 UI 与 MCP/Agent 共享同一 `Revision` 与审批治理），`History` 接入真 10k 变高虚拟化滚动与搜索，`WeeklyRecap` 真实消费 `AnimatedReorderState` FLIP 动画偏移，并将 `Daypulse` 与 `Gallery` 迁移至统一 Fluent 样式。
  - **2026-12-29 行业顶流全面对标破局闭环（底座升级、零水分接线、Platform Slice 瘦身、单包分发与 Agent-First 旗舰样板）落地沉淀**：
    - **`RenderScene` O(1) 紧凑化 + 原生 `DrawCall::RichText` + 任意 2D 仿射文本变换**：清退 9 张平行稀疏旁表，重构为 `draw_meta_index: Vec<u32>` + 惰性回收 `draw_meta: Vec<DrawMeta>`；新增原生 `DrawCall::RichText` 并在 GPU / Software / Terminal / Embedded / PDF 全 5 套渲染后端落地单段落多样式行内排版与跨 span 折行；GPU (`vs_glyph` + `vs_rect` Mode 5) 与 Software 落地完整 2D 仿射文本旋转/缩放/斜切/镜像并经像素回读实证；
    - **移动端真原生 OS 能力闭环 + 桌面三端 `.native()` 平权 + ESP32 真实板端固件**：`ironside-platform::os_capabilities::CallbackOsCapabilityHost` 替代 `AppController` 默认 `MemoryOsCapabilities` 内存替身（未注册宿主回调严格返回 `Unsupported`），扩展 Layer A C-FFI `ironside_app_set_os_capability_handler`（58 符号零漂移）；iOS `IronsideOsCapabilities.swift` 实装全部 8 大框架真原生调用（Keychain / `LAContext` / `UNUserNotificationCenter` / `UIPasteboard` / `UIActivityViewController` / `UIDocumentPickerViewController` / `NWPathMonitor`）并在 `IronsideViewController` 完成注册与 `iphoneos` SDK `swiftc -typecheck -warnings-as-errors` 双模式验过；Android/HarmonyOS 补齐 8 大能力与 6 类原生控件接线；Windows (Win32) 与 Linux (X11 + Wayland 显式降级) 完成 6 类 `.native()` 控件桌面三端平权；ESP32 `bridge-esp-hal` 移除空占位落地真 MIPI DCS (`0x2A`/`0x2B`/`0x2C`) + SSD1306 页寻址 + GPIO 消抖/正交旋钮，`standalone-esp-idf` 落地仅 `2 KB` tile SRAM 的端侧流式分块光栅器 `StreamingTileRenderer` 并逐像素验证；
    - **macOS/iOS 真实 `wgpu-hal` Metal 零拷贝 `IOSurface` 硬件媒体 + 生产级矢量 PDF 1.4**：`ironside-render-gpu` 通过 `wgpu-hal` Metal + `IOSurface.framework` 实机跑通单平面 `BGRA8`/`RGBA8` 与双平面 `NV12`/`P010` 零拷贝导入（`fallback = None`、返回 `ZeroCopyHardware`、Metal 真 GPU 采样回读像素命中、exact-once 释放计数严格为 `1`）；`ironside-render-pdf` 升级为完整矢量 PDF 1.4（中文 Type0 UTF-16BE、四角独立三次贝塞尔、SVG `d` 路径解析、Type2/Type3 Shading、`ExtGState` 透明度、FlateDecode + SMask 图像、原生 `RichText` 与零 Shell 注入 CUPS/Win32 `SystemPrintBridge`）；
    - **ADR-0043 全量闭环（编译期 `Platform Slice` 瘦身 + 运行期懒加载三大原语）**：`ironside-platform` 严格按目标隔离桌面模块并修复 HarmonyOS `x11rb` 泄漏，`xtask audit` 6/6 六端零串台硬门禁全过，iOS 最小切片传递依赖从 238 降至 **134（-43.7%）**；`is new --template six-platform` 升级为 `src/app/` + `src/platform/{ios,android,harmonyos,desktop}.rs` 标准切片模板；落地 `LazyRoute`（`DestroyOnPop`/`KeepAlive` + `Scope` 清理）、`LazyAssetManager`（视口按需解码、LRU 预算、`on_memory_warning` 回收、`OnDemandAssetPackProvider`）与 `PluginRuntime` `activation_events` 懒激活 + `OnceLock<WasmPluginEngine>`；
    - **60 秒开箱单包、公开可复现基准与 Agent-First 旗舰样板**：新建可发布 Layer 5 顶层单包 `crates/ironside`（`ironside::prelude::*`、`run_window`、`AppBuilder`、`HeadlessSession`、22 行 `rsx!` Counter 示例），配套 `scripts/install.sh` 与 `packaging/homebrew/ironside.rb`；新增 `crates/testing/tests/public_benchmarks.rs` 与实测报告 `docs/BENCHMARKS.md`；升级 `Daypulse` 与 `workspace-pilot`（`--gpu`/`--terminal`/`--mcp-stdio`/`--replay` 四模式、`StreamingMarkdownView` 原生 `RichText` 内联审批、`DockWorkspace` 与 NDJSON 时间旅行校验）并产出 `docs/AGENT_FIRST_SHOWCASE.md`；
    - **2026-12-29 物理 iPhone 17 Pro (`iPhone18,1`, iOS 27.2.1) 真机复验与实机剖析驱动优化**：补齐 `platform-shells/ios/`（`Package.swift`、`project.yml`、`IronsideDemoApp.xcodeproj`、`IronsideAppDelegate.swift`）接入 `IronsideOsCapabilities.swift`、`IronsideNativeIslandHost.swift`、Deep Link 及 `IOSurface`/`Security`/`LocalAuthentication`/`UserNotifications`/`AVFoundation`/`Photos`/`Network` 框架，Release `.app` 实测 **`13 MB`**、`otool -L` 零 `WebKit`/`JavaScriptCore`、`nm` 零跨端符号泄漏；通过真机亮/暗模式截图目测定位并治本修复了 `WidgetKind::RichText` 在 Taffy 测量阶段未按逐 span `bold`/`italic`/`monospace`/`font_size` 塑形导致的窄屏折行重叠 Bug（新增 `TextMeasurer::measure_rich_text` + `CosmicTextMeasurer::measure_rich_text`）；根据真机 `xctrace` 火焰图落地两项实机性能优化：① `GlyphAtlas` 帧级单次脏行带批量上传（`crates/render/gpu/src/text/atlas/page.rs`，消除逐字形 `IOGPUResourceCreate` 内核 syscall），② `IronsideViewController` 单 VSync 合并标记 `scheduleRender()`（消除触摸/Tab 回调与 `CADisplayLink` 同帧双倍提交）；优化后物理 iPhone 17 Pro `xctrace Metal System Trace` 实证：冷启动首帧 `1.28 s`（Frame 1 Blit 从 `15.29 ms` 降至 `10.46 ms`，`-31.6%`）、稳态 `ironside-scene-pass` GPU 仅 **`61.17 µs`**、帧步调 `7.83 ms`（120Hz ProMotion）、静止 4.7s 严格 `0` 空转帧；亮/暗双模式实机截图目测零重叠、零溢出。
    - **2026-12-29 四主线全面补短板（GPU 原生矢量直绘、多端零拷贝 HAL、嵌入式触摸与中文字体、移动 Live Preview、发包就绪与 iOS 真机加固）**：
      - **GPU 原生矢量 MSAA 4x 直绘 + 多端零拷贝 HAL**：`crates/render/gpu/src/vector/tessellate/` 落地零外部依赖纯 Rust 矢量三角化（二次/三次贝塞尔与椭圆弧细分、Earcut 多边形三角化、折线描边扩张）与 `shader.wgsl` `vs_vector`/`fs_vector` 硬件直绘合批管线（复合孔洞自动无损回退 `tiny-skia`，含无头 Metal MSAA 4x 像素回读测试 `gpu_vector_tessellation.rs`）；新增 `#[cfg(target_os = "...")]` 隔离的 `linux_dmabuf.rs`、`windows_dxgi.rs`、`android_ahb.rs` 零拷贝 HAL 接缝与 exact-once 释放守卫，通过 Linux/Windows 交叉 Clippy 零警告；
      - **嵌入式 `#![no_std]` 实战与移动 Live Preview 补齐**：`crates/render/embedded` 新增零堆分配触摸驱动解码（`Ft6336u`/`Gt911`/`Xpt2046` + 校准与去抖状态机）与 1-bit RLE 紧凑位图字体子集（含 17 个中文/图标字形仅占 562 B Flash）并接入 ESP32 双参考模板；Android 补齐 `gradle-wrapper.properties` 与 `src/debug/.../IronsidePreviewHost.kt`（`BuildConfig.DEBUG` 双重门控），HarmonyOS 补齐 `entry/src/debug/ets/IronsidePreviewHost.ets`，均通过 `xtask audit` 6/6 与 `check-mobile-env.sh` 零失败；
      - **crates.io v0.6.0 发包就绪与 60 秒 Agent-First 演示**：补齐全部 17 个可发布 crate 的 `keywords`/`categories` 元数据并通过全工作区 17 包 `cargo package` 离线校验；中英文 `README` 同步至七端 / 58 符号；新增可执行脚本 `scripts/demo-agent-first.sh`（17/17 `[PASS]` 全绿，串联 headless 观测 + MCP `2026-07-28` + Default-Deny 审批拦截 + NDJSON 时间旅行回放）；
      - **iOS 真机宿主加固与物理 iPhone 17 Pro 复测**：补齐 `IronsideAccessibility.swift` `voiceOverStatusDidChangeNotification` 动态监听、`IronsideTextInputBridge.swift` 中文拼音 `selectedRange` UTF-16→UTF-8 光标映射 / 上屏清 preedit / 切后台清 preedit / `cut` & `selectAll`、以及 `IronsideViewController.swift` 前后台恢复管线，经 `iphoneos` SDK Release & `-D DEBUG` 双模式 `swiftc -typecheck -warnings-as-errors` 验过；重编 Release `IronsideCore.xcframework` 并签名部署启动至物理 **iPhone 17 Pro (`00008150-001870C80CA1401C`)**（`14 MB`、零 WebKit，`xctrace Animation Hitches` 4s 实测 **`0` Potential Hangs**，冷启动单帧 8.33 ms 后稳态 `0` Hitches）；新增 `#if DEBUG` 隔离的 `IronsideDeviceSelfTest.swift` 并在物理 iPhone 17 Pro 实跑 **6/6 全绿**（Metal 首帧 + 灵动岛 `62.0 pt` 安全区、120Hz 弹簧展开 Sheet 后 `.native()` UIKit 控件真实挂载 `json_len=1515`、中文拼音 IME 预编辑/上屏/切后台清理、VoiceOver 17 节点语义树导出、真实 Keychain + `NWPathMonitor`/电量 OS 能力往返、切后台 3s→前台恢复 `3 -> 2`）；
      - **GPU 渐变矢量 + 5 档混合 + Impeller 式 PSO 预热 & 全局 F12 Inspector / 鸿蒙真机实机点亮闭环**：`crates/render/gpu` 落地 David Eberly / Mapbox Earcut 孔洞桥接（`holes.rs`，带单/多孔洞复合 SVG 100% GPU MSAA 4x 直绘、`cpu_fallback_hits == 0`）、GPU 原生线性/径向多段渐变（`gradient.rs` + `fs_vector` 192B 动态偏移缓冲）、5 档完整混合模式（`Alpha`/`Multiply`/`Screen`/`Darken`/`Lighten`）与幂等落盘 `GpuRenderer::warm_up_pipelines()`，真实 Metal GPU `gpu_vector_tessellation` **7/7 全绿**；`crates/ui/src/inspector_overlay/` 接入桌面全局 **F12** 快捷键与 `[Bounds]` 全树线框透视 / `[Theme]` / `[Snapshot]` 工具条；`is dev --usb` 补齐 HarmonyOS `hdc rport` 反向端口转发与退出清理；**物理鸿蒙真机 HUAWEI nova 16 (`EMA-AL00U`, OpenHarmony `7.0.0.130`, API 26, `arm64-v8a`, `88Z9K26525025969`) 首次端到端真机点亮实证**：补齐 `main_pages.json`/`EntryAbility.ets`/`pages/Index.ets` 与 `hvigor` 配置、清零全部 44 条真实 ArkTS 编译器错误、根治 `libironside_napi.so` `DT_NEEDED` 宿主机绝对路径泄漏（改为标准 `[libironside_ui.so]` + `-Wl,-soname,libironside_ui.so`）、挂载 `daypulse` 旗舰应用，成功编签 `12 MB` `entry-default-signed.hap`（零 ArkWeb/DOM）并安装运行于物理 nova 16，`1152×2520` 实机截屏与触摸交互验证通过，`FEATURE_MATRIX.md` 鸿蒙正式从 `Scaffold` 晋升为 `Partial`。
- **Android 真机闭环（2026-12-29）**：HONOR 90 GT（MagicOS 10 / Android 16）实机验证 Todo Demo 与 Daypulse 全链路（冷启动、滚动、Recap/shelf/10k 搜索、软键盘输入与 Log session、返回键/旋转/HOME 恢复、无障碍树 20 节点关键控件），修复 Android 默认特性、CMake `IMPORTED_NO_SONAME`、Emoji 字体抢占 `↗` 与 Gradle 8.9/Kotlin 编译问题；Android 保持 `Scaffold`（完整 TalkBack、`.native()` 控件与 QR 预览签收待补）。
- **Android（Scaffold，待真机）、HarmonyOS（Partial，已有真机渲染与触摸记录）、ESP32（Partial，待实板）**：
  - **2026-12-25 下一代架构闭环落地沉淀（ADR-0028 – ADR-0031）**：
    - **ADR-0029（渲染架构代差升级）**：落地 `Arc<RenderScene>` 1-slot 合并邮箱独立渲染线程与后台同步屏障、版本化磁盘 `PipelineCache`（冷/热/损坏自愈）、帧间 `dirty_diff`（≤ 8 合并脏矩形）、独立第 4 层纯 Rust `tiny-skia` **`ironside-render-software`**（脏区局部重绘逐字节一致 + `AppController` 无 GPU/`DeviceLost` 自动降级 + 跨后端 GPU/CPU 像素黄金基线）；
    - **ADR-0030（声明式跨语言 ABI 自动化）**：`IronsideBridge.h` 层 A 热路径补齐 header-only C11 `__counted_by` 注解；`abi_schema.rs` + `cargo run -p ironside-xtask -- bindgen [--check]` 自动生成 Swift / Kotlin-JNI / ArkTS-N-API 层 B 绑定，已清退 33 个重复手写 JNI/N-API 胶水函数并通过 47 原型 + 181 调用点 + `iphoneos` SDK `swiftc -typecheck` 零漂移校验；
    - **ADR-0031（零拷贝硬件媒体与桌面自动更新）**：`ironside-render-gpu` 落地 `ExternalTextureHandle` 提交完成释放守卫与双平面 `NV12`/`P010` YUV → 线性 sRGB 片元着色器及 RGBA8 回退；`ironside-platform::updater` + `ironside-ui::updater` + `xtask update-manifest` 落地纯 Rust RFC 8032 Ed25519 + SHA-256 + HTTPS + 原子替换回滚 + `Agent Kernel` Capability/Approval/EditLease 治理与桌面三端适配器；
    - **ADR-0028（Android & HarmonyOS 工程闭环）**：落地 Android（`NotoSansCJK`/`Roboto`/`fonts.xml`）与 HarmonyOS（`HarmonyOS_Sans_SC`）内存映射 CJK 字体发现、Android 多模块 Gradle（`:app` APK + `:ironside-shell` AAR + CI `android-check` 作业）、HarmonyOS 完整 DevEco HAP/HAR 模板与 `build-harmonyos.sh`；因本机未安装 Android NDK/Emulator 与 DevEco/OHOS NDK，真机/模拟器 6 项运行验收诚实保留待办，矩阵维持 `Scaffold`。
- **后续下一代核心演进路线（ADR-0028 – ADR-0043，已立项决策）**：
  1. **ADR-0028（Android & HarmonyOS 真实上机闭环）**：按物理 iPhone 17 Pro 实机踩坑经验，补齐 Android（Vulkan/GLES + NDK/Gradle APK&AAR + `NotoSansCJK` 内存映射）与 HarmonyOS（`OHNativeWindow` + `HarmonyOS_Sans_SC` + DevEco HAP/HAR）真机/模拟器 6 项验收门禁；
  2. **ADR-0029（独立渲染线程 + 管线缓存 + 局部脏区 + CPU `SoftwareRenderer`）**：不可变 `Arc<RenderScene>` 1-slot 邮箱解耦渲染提交线程、持久化 `wgpu::PipelineCache`、内置纯 Rust `tiny-skia` 生产级软件光栅回退与帧间局部脏区差分；
  3. **ADR-0030（声明式跨语言 ABI 代码生成）**：分层双轨 ABI——保留 10–15 个 120Hz 热路径极薄 C-ABI（加 header-only `__counted_by` 边界注解），将控制面/IME/A11y/Approval/硬件接口迁入 Rust 单一真源自动生成（`uniffi` + `ohos-rs`/N-API），彻底清退 1300+ 行手工 JNI/N-API 胶水；
  4. **ADR-0031（六端零拷贝硬件媒体 + 桌面安全自动更新）**：通过 `wgpu-hal` 零拷贝导入 `IOSurface`/`DXGI`/`DMA-BUF`/`AHardwareBuffer`/`OH_NativeBuffer` + NV12/P010 片元着色器采样，并建立桌面三端 Ed25519 签名、HTTPS、Approval 协同与自动回滚更新闭环；
  5. **ADR-0032（移动端系统级交互保真度与手势仲裁器）**：独立 `UIView` responder + 三端原生编辑菜单（`UIEditMenuInteraction` / `ActionMode` / 鸿蒙文本菜单）与选区放大镜、分平台触控惯性/橡皮筋物理与轴向锁死、以及确定性 **Gesture Arena**（嵌套滚动/边缘侧滑返回/下拉刷新/长按仲裁）；
  6. **ADR-0033（多行文本编辑引擎与虚拟化万级列表）**：基于分段缓冲/Rope + Unicode UAX #29 字素簇 + UAX #9 BiDi + IME 预编辑隔离层 + Undo/Redo 撤销栈的 `TextEditorModel`，以及定/变高 + 滚动锚定 + 120Hz 常数级开销的 `VirtualList`/`VirtualGrid` 与窗口化无障碍/语义树；
  7. **ADR-0034（旗舰业务吃狗粮门禁与一体化 `is dev` DX 工具链）**：以多页面 + 万级列表 + 多行 IME + 异步任务 + Approval 的旗舰业务 App 取代玩具 Demo 作为六端晋升 `Verified` 硬门禁，并收口 `is doctor` / `is run` / `is dev`（基于 `Action Log` 的无脚本状态保活重启）/ `is package` 六端一体化 CLI；
  8. **ADR-0035（六端统一 OS 系统能力与移动/鸿蒙 `Native View Island`）**：通过 `Capability`/`Approval`/`Action Log` 治理融合安全存储、动态权限、生物识别、通知、分享/文件选择、深链接、多模态剪贴板与设备状态 8 大原生能力，并将 **Native View Island**（Overlay Host + 外部硬件纹理双模式）推广至 iOS/Android/HarmonyOS；
  9. **ADR-0036（字形级排版几何、彩色 Emoji 与高刷物理动画）**：升级 `TextLayoutProvider`/`ShapedParagraph` 彻底清退 `CHAR_ADVANCE_RATIO = 0.6` 等宽估算、落地 `R8`+`RGBA8` 双格式字形图集与彩色 Emoji、移除 `16ms` 帧步进硬编码并接入自适应 60/90/120/240Hz 速度继承弹簧物理与 `prefers-reduced-motion` 自动降级；
  10. **ADR-0037（无头 UI 端到端测试、视觉黄金基线与性能预算门禁）**：构建语义优先 `TestHarness` 无头驱动框架、覆盖 GPU/Software/Terminal 的多主题/DPI/RTL 视觉像素黄金矩阵（SSIM+ΔE）、随机 UI 树与并发内核属性模糊测试以及量化 CI 性能预算红线；
  11. **ADR-0038（高可读声明式 API、亚秒级热重载、组件陈列馆与 1.0 SemVer）**：确立零宏链式 Builder + 紧凑 `ui!` 双轨高可读语法（25 行可弹窗 Hello World 标尺）、Level 1 令牌热载+状态保活重启与 Level 2 开发态 `dylib` 组件热补丁（生产零残留）、官方 `ironside-gallery` + `is new` 脚手架及分层 1.0 稳定度契约；
  12. **ADR-0039（六端自适应多形态导航、企业级重组件与多窗口/矢量打印）**：引入 `ViewportClass` 四档断点 + `InputModality` 驱动 `AdaptiveScaffold`/`AdaptiveSheet`，补齐多选表格/树、`DockLayout` 可序列化停靠工作台、可插拔 `SyntaxHighlighter`、AI 原生 `StreamingMarkdownView`、桌面多窗口协同与基于 `RenderScene` 的矢量 PDF/打印接缝；
  13. **ADR-0040（全六端 RTL 逻辑镜像布局、动态字号/无障碍合规与 ICU4X 格式化）**：落地逻辑方向 `start`/`end` 全链路 RTL 自动镜像、`0.8×–2.0×` 动态字号与高对比度偏好响应、轻量核心 + 可选裁剪版 ICU4X 本地化格式化，以及移动端增量 `A11yTreePatch`、`SemanticKey` 原生 ID 透传、Live Region 与 WCAG 2.2 AA 自动化审计；
  14. **ADR-0041（统一跨端 `.native()` 原生控件规范与 6+1 模块化 iOS `Platform Embedder`）**：6 类标准表单控件（`TextInput`/`NumberInput`/`TextArea`/`DatePicker`/`Select`/`Switch`）支持显式 `.native()` 切至真实操作系统原生控件（未声明时默认走 GPU 自绘），Rust 保持布局与状态单一真源 + 浮层遮挡保护，本阶段实机打穿 iOS（UIKit）与 macOS（AppKit）；彻底拆分 `platform-shells/ios/` 为 6+1 工业级模块并全面收口至声明式控制面绑定（ADR-0030）；
  15. **ADR-0042（基于 Remote `RenderScene` 流式传输的移动端扫码本地真机预览 / `Live Preview`）**：长驻 **Preview Relay**（`is dev --qr`）聚合局域网/USB 会话、`DiscoveryRegistry`（`DebugModeGuard` + `Agent Kernel` MCP）与防抖文件监听重编循环，业务进程按连接设备运行无头 `AppController`（共享 `KernelHandle` + 运行时 `TargetPlatform`）并经 `Action Log` + 瞬态 UI 双层保活重启，移动端通用 **Preview Client** 通过默认关闭的 `preview-client` 特性 C-FFI 调用本地 Metal/Vulkan `GPU Renderer` 与统一 `.native()` 控件 1:1 渲染，按 iOS → Android → HarmonyOS 分阶段落地；
  16. **ADR-0043（六端编译期按平台与按能力裁剪 `Platform Slice` 及纯原生运行期按需懒加载）**：将 `ironside-ui` 后端与子系统全面可选 feature 化、在 `ironside-platform`/`ironside-render-gpu`/`mobile_bridge` 严守 `#[cfg(target_os = "...")]` 单端切片隔离、扩展 `xtask audit` 六端零串台硬门禁与 `is new --template six-platform` / `is package` 目标独占打包，并落地纯原生 AOT 三大运行期懒加载原语（**Lazy Route** + `Scope`/`UnmountPolicy`、`LazyAsset` 视口异步解码与 LRU/`on_memory_warning` 回收、`Plugin` `activation_events` 懒激活）；
  17. 可选的编译期前端（ADR-0026）：类 Web DOM 声明式语法 → AOT 编译降低为各平台 **Native Atom**。

---

## 4. 关键目录与文档导航（按需下钻）

| 路径 | 用途 | 何时读取 |
| :--- | :--- | :--- |
| `.agents/rules/ironside-architecture.md` | Rust 20-crate 分层、500 行红线、测试与 CI 门禁 | 修改 `crates/` 前必读 |
| `.agents/rules/web-architecture.md` | 官网 `apps/web/` 规范（官网文档站，非框架运行时） | 修改 `apps/web/` 前必读 |
| `skills/`（软链至 `.agents/skills` & `.claude/skills`） | `ironside`、`ironside-cli`、`ironside-hardware`、`ironside-protocol` 四个项目专属双语 Skill | 涉及框架开发/CLI/ESP32 硬件/MCP 时按需读取 |
| `GLOSSARY.md` | 全仓唯一领域术语真源（含 **Native Atom**、**Agent Kernel**、**SemanticKey**、**EditLease** 等） | 设计 API、写 ADR/文档时核对 |
| `FEATURE_MATRIX.md` | 全平台与子系统实证能力矩阵（`Verified`/`Partial`/`Scaffold`/`Unsupported`） | 评估或更新平台支持状态时必核对 |
| `docs/STABILITY.md` | 全部 15 个可发布 crate 的 Tier 1–3 1.0 SemVer 稳定度契约与弃用政策 | 评估公共 API 兼容性与发版时核对 |
| `docs/adr/` | 架构决策记录（`001`–`0054`） | 重点看 `0013`（Agent Kernel）、`0021`–`0023`（GPU/响应式/解耦）、`0024`–`0027`（纯原生六端、iOS 120Hz、零 WebView/Native Atom、OS 原生集成）、`0028`–`0034`（Android/OHOS 真机、独立渲染线程/软件回退、声明式 ABI、零拷贝媒体与自动更新、移动交互保真与手势仲裁、多行文本与虚拟化列表、旗舰吃狗粮与 `is dev` CLI）、`0035`–`0043`（六端 OS 能力与移动 `Native View Island`、字形级排版与高刷动画、无头测试与视觉/性能门禁、高可读 API 与亚秒热重载、自适应导航与企业重组件/多窗打印、全六端 RTL 镜像与动态字号/ICU4X/无障碍合规、统一 `.native()` 原生控件规范与 6+1 模块化 iOS `Platform Embedder`、基于 Remote `RenderScene` 的移动端扫码真机预览 `Live Preview`、六端编译期 `Platform Slice` 裁剪与纯原生运行期按需懒加载、嵌入式 MCU 第七原生生产目标与免烧录硬件实时预览、渲染后端 crate 按 `crates/render/*` 分组）、`0046`–`0048`（版本验收证据、安装后应用与实板验收、鸿蒙 ArkUI 节点嵌入与跨端差异化定位）、`0049`–`0051`（仓外交付、Unicode 编辑与增量渲染）、`0052`–`0054`（七端分级承诺与单一公开入口、热重载/Live Preview/零拷贝边界与默认桌面无障碍、Platform Embedder 治理与生成 ABI 完整性） |
| `docs/avoiding-pitfalls-guide/` | 历史踩坑与避坑指南（CI、依赖、Agent 工作流、内核契约） | 遇到构建/发布/契约坑时先查 |
| `docs/agents/` & `.scratch/<feature>/` | 本地 Markdown Issue Tracker、Spec、Triage 标签与 Xcode 工具链适配清单（`docs/agents/xcode-tooling.md`） | 拆解多步骤需求或进行 iOS/macOS Xcode 调试与验收时查阅 |
| `platform-shells/` | iOS / Android / HarmonyOS 原生薄壳、47 符号 C-FFI 头文件与检查/构建脚本 | 移动端/鸿蒙开发必读 |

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
