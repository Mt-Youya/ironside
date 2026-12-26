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
4. **工程纪律红线（最高优先级，详见 `AGENTS.md` 与 `.agents/rules/ironside-architecture.md` 第 2 节）**：
   - 17-crate 五层单向依赖，**第 4 层零横向依赖**（仅 `ironside-widget` -> `ironside-widget-macros` 依 ADR-0015 豁免）。
   - `crates/*/src/**/*.rs` 任何手写生产源文件严格 **`<= 500` 行**；零 `A/A.rs`（`module_inception`）；禁重复父目录前缀/后缀；禁同前缀平铺（同职责多文件必须收敛进子目录）；子目录单测统一放 `<module>/tests.rs`，单文件伴生测试放 `<file>_tests.rs`，全仓零 `#[path = "..."]`。
   - 回答语言最高优先级：**全程使用简体中文**（代码注释可用英文）。

---

## 2. 十七包五层单向架构速查

| 层级 | Crate | 核心职责与约束 |
| :--- | :--- | :--- |
| **Layer 1** | `ironside-reactivity`、`ironside-debug` | 零外部依赖响应式图（`Signal`/`Scope`/`Memo`/`Effect`/`batch` 无毛刺调度，零拷贝 `with`/`update`）与零残留调试原语 |
| **Layer 2** | `ironside-core` | 纯数据结构与协议：样式、几何、多模态 `Clipboard`、Unicode CLDR 6 档复数 `i18n`、组件/Widget、8 大语义族、`Actor`/`Action`/`Revision`/`EditLease`/`Capability`/`Approval`、`RenderScene`、`Renderer` trait |
| **Layer 3** | `ironside-kernel`、`ironside-engine` | Sans-I/O 确定性 `AgentKernel`（`Action Log` NDJSON/SQLite）；UI `Runtime`（按 `WidgetId` 托管局部状态、只读双向 `ImeSnapshot`）、Taffy 增量布局、视口剔除 `SceneBuilder`、帧间局部脏区差分 `dirty_diff`、Hit Test |
| **Layer 4** | `ironside-platform`、`ironside-render-gpu`、`ironside-render-software`、`ironside-render-terminal`、`ironside-widget`、`ironside-widget-macros`、`ironside-plugins`、`ironside-protocol` | 彼此零横向依赖。`platform` 已拆分 `winit-host` 与默认关闭的 `wasm-debug-host`，具备主线程安全异步文件框、零子进程三端通知与原生视觉偏好、Linux StatusNotifierItem/DBusMenu、双向拖放、三端自定义 `Native View Island` 与 `AppUpdater`（HTTPS + 纯 Rust RFC 8032 Ed25519 + SHA-256 + 原子替换回滚）；`render-gpu` 为 `wgpu` + `cosmic-text`（独立渲染线程 1-slot 合并邮箱与屏障、持久化 `PipelineCache`、`ExternalTextureHandle` + `NV12`/`P010` YUV 着色器、iOS `hvgl` CoreText 与 Android/OHOS 内存映射 CJK 字体发现）；`render-software` 为纯 Rust `tiny-skia` + `cosmic-text` CPU 兜底后端（局部脏区逐字节等价重绘）；`protocol` 实现 MCP `2026-07-28` |
| **Layer 5** | `ironside-ui`、`ironside-devtools`、`ironside-cli` (`is`)、`ironside-xtask` | 应用门面（`DesktopHost` / `AppController` 含自动 CPU 降级 / 47 符号分层 ABI + `GovernedAppUpdater`）、Inspector/Perfetto/时间旅行回放、统一 CLI 与 `is mcp`、零外部依赖发版、打包、`bindgen`（零漂移跨语言代码生成）与 `update-manifest`（Ed25519 签名 `latest.json`） |

> 发布边界：`ironside-ui`、`ironside-plugins`、`ironside-xtask` 为 `publish = false`；其余 14 个 crate 可独立发布，且禁止依赖 `ironside-ui`。
>
> 通信边界：进程内 crate 之间保持 Rust 原生类型、trait 与内存通道（如 `KernelHandle`）直接调用；JSON-RPC 2.0（已于 `ironside-protocol` 落地，用于本机 IPC / CLI / MCP / Debug Mode）与未来的 gRPC 专用于跨进程、跨语言或远程接入边界，后续需要 gRPC 时在 `crates/protocol` 中以独立可选 Cargo feature 扩展。

---

## 3. 当前跨端真实进度与最近会话沉淀（详见 `FEATURE_MATRIX.md`）

- **已验证（`Verified`）**：
  - Headless / CLI / MCP `2026-07-28`（`is`、`ironside-protocol`）
  - Terminal TUI（`ironside-render-terminal`，双缓冲 + 字素簇测宽 + 矢量字符降级）
  - **桌面三端（macOS / Linux / Windows）**：`wgpu`（Metal/DX12/Vulkan 跨驱动像素黄金基线 + 修复 64px 桶化离屏图层视口/UV 错位）+ `cosmic-text` + `winit` + 三端自定义 `Native View Island`（macOS AppKit Delegate 事件驱动）+ AccessKit + 主线程安全 `rfd::AsyncFileDialog` + 零子进程通知与系统偏好 + Linux StatusNotifierItem/DBusMenu + 多模态 `Clipboard` + 双向拖放 + Debug Mode（Unix Socket & Win32 Named Pipe）
  - **国际化与可分发打包**：`ironside-core::i18n` 完成 Unicode CLDR 6 档复数规则；`ironside-xtask` 完成六端打包流水线（macOS `.app`/`.icns`/`.dmg`、Windows WiX v4 + `.ico`、Linux `.AppDir`/`.deb`、移动/鸿蒙 `artifact-manifest.json`）与零 Web DOM/WebView 强制审计
- **iOS 原生真机（`Partial`，iPhone 17 Pro 实机渲染与性能已实证，待手动触控/VoiceOver 终验晋升 `Verified`）**：
  - **2026-12-25 iPhone 17 Pro (`iPhone18,1`, iOS 27.2.1) 真机实测沉淀**：
    - `bash platform-shells/scripts/build-ios.sh --all --release` 产出零 `winit`、零 Web DOM 的真机 + 模拟器 `IronsideCore.xcframework`，`xcodebuild` 自动签名（`LocalSigning.xcconfig`）安装并启动至物理 iPhone 17 Pro，Release Mach-O 经 `otool -L` 确认彻底零 `WebKit`/`JavaScriptCore`/前端静态文件；
    - **攻克 iOS 18+/27 Apple `hvgl` 私有字体格式难题**：`crates/render-gpu/src/text/apple_raster.rs` 通过 CoreText 动态解析系统字体路径（零 100MB 堆拷贝，Simulator 与物理真机通用）并在 `swash` 无法解析 `PingFangUI.ttc`（`hvgl` 表）时回退 CoreText + CoreGraphics 原生光栅化，彻底根除简体中文缺字豆腐块；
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
    - **引擎滚动裁剪与局部滚动路由根治**：修复 `SceneBuilder`、`runtime::scroll` 与 `runtime::ime` 仅检查 `style.overflow` 遗漏 `effective_overflow_x`/`effective_overflow_y` 的根因，确保 `overflow-y: auto` / `overflow-x: clip` 容器严格压入几何裁剪且按轴消费局部滚动；同步修复 `render-gpu/src/renderer/encode.rs` 在有 Taffy `box_width` 时误用裁剪框剩余宽度压缩文本折行的底层 Bug（根治 Coverflow 侧边卡片文字单字母折行）；
    - **统一 6 类 `.native()` 原生控件规范（双轨）**：`ironside-core::native_control` 定义零平台依赖的 `TextInput`/`NumberInput`/`TextArea`/`DatePicker`/`Select`/`Switch` 契约与 `NativeControlEvent`；`ironside-widget` 全部 6 类标准控件暴露显式 `.native()` 链式开关（默认 GPU 自绘，显式 `.native()` 挂载 **Native View Island**）；`ironside-platform` 落地带单调 `sync_revision` 回环去重与浮层遮挡保护的 `NativeIslandManager::sync_controls`，并在 macOS AppKit（`controls.rs`）落地 6 类真原生控件，Windows/Linux 交叉 Clippy 零警告；
    - **工业级 6+1 模块化 iOS `Platform Embedder` & 声明式控制面**：扩展 `abi_schema.rs`（53 符号）并经 `xtask bindgen --check` 零漂移生成三端控制面绑定；将 1121 行单体 `IronsideViewController.swift` 拆分为 `IronsideMetalView`、`IronsideKeyboardInsetAnimator`（`CADisplayLink` 键盘动画曲线逐帧插值）、`IronsidePlatformViewHost`（6 类真实 UIKit 原生控件挂载与双向同步）、`IronsideTextInputBridge`、`IronsideAccessibility`、`IronsideSystemCapabilities`（Dynamic Type / Reduce Motion / 低内存警告 / 动态状态栏 / 触觉）+ `173` 行薄协调器；**Daypulse** `New session` 表单已实装 `.native()` 控件并与 GPU 自绘卡片/轮播同屏共存，通过真实 iPhoneOS SDK 编译与物理 iPhone 17 Pro 编签部署。
  - **2026-12-26 基于 Remote `RenderScene` 的移动端扫码本地真机预览（Ironside Preview，ADR-0042）落地沉淀**：
    - `ironside-core` 为 `RenderScene`、`DrawCall`、`SceneTextStyle`、`SceneCursor` 及关联几何/样式类型补齐 `serde` 序列化契约与往返单测（复用已支持 `serde` 的 `.native()` 控件契约）；
    - `ironside-devtools` 新增高内聚 `preview/` 子模块（`protocol` / `asset_cache` / `server` / `session` / `client` / `tests`，全部 `<= 409` 行），落地版本化长度前缀 TCP 帧协议、128-bit 一次性 Token 鉴权、多客户端 1-slot 合并与乱序丢弃、`ImageId` + `VectorGraphic` 内容哈希 LRU 去重缓存、高频输入合并、`.native()` `sync_revision` 光标防回跳以及端侧 `DebugEvent` 回流至 `Inspector`/MCP；
    - `ironside-cli`（`is`）扩展 `is dev --qr [--host <ip>] [--port <u16>] [--usb]`，内置零外部依赖 ISO/IEC 18004 QR Code（V1–V8, Byte + ECC L + RS 纠错 + 8 掩码）纯 Rust 编码器与终端 Unicode 半块字符渲染、长驻 `PreviewRelayHandle`（源码重编期间保持 TCP 不断连并广播 `Rebuilding`）以及自定义原生桥接代码检测与 `is run` 回退提示；
    - `platform-shells/ios/` 新增 `#if DEBUG` 隔离的 `IronsidePreviewHost.swift`（390 行：`NWConnection` TCP 帧流、Token 握手、`AVFoundation` 扫码器与手工兜底、顶部 `Rebuilding` 胶囊）与 Debug-only `App/Info-Debug.plist`（Release `App/Info.plist` 零权限残留），通过 `iphoneos` SDK `swiftc -typecheck`（Debug & Release 双模式）与 `check-mobile-env.sh` 零漂移自检；
    - `ironside-xtask` 新增 `preview_guard.rs` 与 `cargo run -p ironside-xtask -- audit` 4 合 1 生产零残留硬门禁（校验 `ironside-ui` 零 `ironside-devtools`、`ironside-debug` 零依赖及 Release 清单/二进制零 Preview 残留）。
  - **剩余升级 `Verified` 条件**：在物理 iPhone 17 Pro 上完成现场手动触控、中文拼音软键盘输入、VoiceOver 音频遍历、锁屏切后台 30 秒恢复以及 `is dev --qr` 实机扫码预览复核。
- **Android 与 HarmonyOS（`Scaffold`，待真实 SDK/真机实测晋升 `Verified`）**：
  - **2026-12-25 下一代架构闭环落地沉淀（ADR-0028 – ADR-0031）**：
    - **ADR-0029（渲染架构代差升级）**：落地 `Arc<RenderScene>` 1-slot 合并邮箱独立渲染线程与后台同步屏障、版本化磁盘 `PipelineCache`（冷/热/损坏自愈）、帧间 `dirty_diff`（≤ 8 合并脏矩形）、独立第 4 层纯 Rust `tiny-skia` **`ironside-render-software`**（脏区局部重绘逐字节一致 + `AppController` 无 GPU/`DeviceLost` 自动降级 + 跨后端 GPU/CPU 像素黄金基线）；
    - **ADR-0030（声明式跨语言 ABI 自动化）**：`IronsideBridge.h` 层 A 热路径补齐 header-only C11 `__counted_by` 注解；`abi_schema.rs` + `cargo run -p ironside-xtask -- bindgen [--check]` 自动生成 Swift / Kotlin-JNI / ArkTS-N-API 层 B 绑定，已清退 33 个重复手写 JNI/N-API 胶水函数并通过 47 原型 + 181 调用点 + `iphoneos` SDK `swiftc -typecheck` 零漂移校验；
    - **ADR-0031（零拷贝硬件媒体与桌面自动更新）**：`ironside-render-gpu` 落地 `ExternalTextureHandle` 提交完成释放守卫与双平面 `NV12`/`P010` YUV → 线性 sRGB 片元着色器及 RGBA8 回退；`ironside-platform::updater` + `ironside-ui::updater` + `xtask update-manifest` 落地纯 Rust RFC 8032 Ed25519 + SHA-256 + HTTPS + 原子替换回滚 + `Agent Kernel` Capability/Approval/EditLease 治理与桌面三端适配器；
    - **ADR-0028（Android & HarmonyOS 工程闭环）**：落地 Android（`NotoSansCJK`/`Roboto`/`fonts.xml`）与 HarmonyOS（`HarmonyOS_Sans_SC`）内存映射 CJK 字体发现、Android 多模块 Gradle（`:app` APK + `:ironside-shell` AAR + CI `android-check` 作业）、HarmonyOS 完整 DevEco HAP/HAR 模板与 `build-harmonyos.sh`；因本机未安装 Android NDK/Emulator 与 DevEco/OHOS NDK，真机/模拟器 6 项运行验收诚实保留待办，矩阵维持 `Scaffold`。
- **后续下一代核心演进路线（ADR-0028 – ADR-0042，已立项决策）**：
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
  15. **ADR-0042（基于 Remote `RenderScene` 流式传输的移动端扫码本地真机预览）**：开发机运行 Rust 业务并推送序列化 `RenderScene` + `.native()` 描述，手机端一次性安装纯原生预览壳扫码建连（LAN TCP + 一次性 Token / USB 转发）并以本地 Metal/Vulkan GPU 与原生控件 1:1 渲染，串联 `is dev --qr` 与 `Action Log` 状态保活，零 JS/WebView 且严格守卫 Layer 1 `ironside-debug` 零依赖与生产零残留；
  16. 可选的编译期前端（ADR-0026）：类 Web DOM 声明式语法 → AOT 编译降低为各平台 **Native Atom**。

---

## 4. 关键目录与文档导航（按需下钻）

| 路径 | 用途 | 何时读取 |
| :--- | :--- | :--- |
| `.agents/rules/ironside-architecture.md` | Rust 16-crate 分层、500 行红线、测试与 CI 门禁 | 修改 `crates/` 前必读 |
| `.agents/rules/web-architecture.md` | 官网 `apps/web/` 规范（官网文档站，非框架运行时） | 修改 `apps/web/` 前必读 |
| `skills/`（软链至 `.agents/skills` & `.claude/skills`） | `ironside`、`ironside-cli`、`ironside-protocol` 三个项目专属 Skill | 涉及框架开发/CLI/MCP 时按需读取 |
| `GLOSSARY.md` | 全仓唯一领域术语真源（含 **Native Atom**、**Agent Kernel**、**SemanticKey**、**EditLease** 等） | 设计 API、写 ADR/文档时核对 |
| `FEATURE_MATRIX.md` | 全平台与子系统实证能力矩阵（`Verified`/`Partial`/`Scaffold`/`Unsupported`） | 评估或更新平台支持状态时必核对 |
| `docs/adr/` | 架构决策记录（`001`–`0042`） | 重点看 `0013`（Agent Kernel）、`0021`–`0023`（GPU/响应式/解耦）、`0024`–`0027`（纯原生六端、iOS 120Hz、零 WebView/Native Atom、OS 原生集成）、`0028`–`0034`（Android/OHOS 真机、独立渲染线程/软件回退、声明式 ABI、零拷贝媒体与自动更新、移动交互保真与手势仲裁、多行文本与虚拟化列表、旗舰吃狗粮与 `is dev` CLI）、`0035`–`0042`（六端 OS 能力与移动 `Native View Island`、字形级排版与高刷动画、无头测试与视觉/性能门禁、高可读 API 与亚秒热重载、自适应导航与企业重组件/多窗打印、全六端 RTL 镜像与动态字号/ICU4X/无障碍合规、统一 `.native()` 原生控件规范与 6+1 模块化 iOS `Platform Embedder`、基于 Remote `RenderScene` 的移动端扫码本地真机预览） |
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
