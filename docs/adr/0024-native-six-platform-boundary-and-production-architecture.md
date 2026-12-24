# 0024: 纯原生六端渲染红线与生产级跨平台演进架构

## 状态

已批准 - 2026-12-25（桌面三端、软件门禁与零 Web DOM 打包审计已落地；移动与鸿蒙真机验收按门禁推进）。本 ADR 修订 ADR-0018（WebAssembly 支持边界），并延续 ADR-0021、ADR-0022、ADR-0023 的跨平台生产加固路线。术语遵循 `GLOSSARY.md`。

## 背景

在完成 v0.6.0 的桌面三端（macOS / Linux / Windows）与终端（TUI）生产加固后，我们对 11 个行业一线跨端框架（Flutter Impeller、React Native Fabric/JSI、Tauri v2、egui、Avalonia UI、Iced、Slint、Compose Multiplatform、ByteDance Lynx、Makepad、Zed GPUI / Linebender / Qt 6）进行了横向架构对标，同时明确了 Ironside 不可动摇的产品边界：

1. **生产目标严格限定为纯原生六端**：Windows、macOS、Linux、Android、iOS、HarmonyOS（以及 Terminal TUI 与 Headless CLI/MCP）。
2. **明确拒绝生产 Web 浏览器端与 DOM 残留**：此前 ADR-0018 曾将「浏览器 `<canvas>` 宿主（B 档）」列为与六端平级的运行目标。这与项目核心定位冲突——Ironside **不支持生产环境的 Web 浏览器端**；最多只允许在开发期借助 `wasm32` 做局部调试（Debug / Inspector 辅助），**严禁生产环境打包构建上线后出现任何 Web 浏览器端 DOM、HTML/CSS 宿主或 `web-sys` 依赖**。
3. **非 Web 方向上的四项真跨端差距**：对照一线原生跨端框架，Ironside 在内核/协议/治理上已处于行业前沿，但在纯原生跨端维度仍有四项结构性缺口需要通过明确决策补齐：
   - 移动端（iOS / Android）与 HarmonyOS 仍停留在 `Scaffold`，缺少真机构建、签名、运行与 CI 闭环；
   - 图形渲染单押 `wgpu`，缺少无 GPU / 老旧虚拟机 / 远程桌面环境下的内置纯 CPU 软件光栅化兜底后端；
   - 运行时与 GPU 提交共处单 UI 线程，面对高刷设备（120Hz ProMotion）与重计算场景缺少帧步调与合成隔离设计；
   - 平台能力集中在桌面端（剪贴板/托盘/菜单/全局热键），缺少覆盖六端原生硬件与系统服务的统一能力插件契约。

## 决策

### 1. 纯原生六端宪法与生产零 Web DOM 红线（修订 ADR-0018）

- **唯一生产 GUI 渲染目标**：Ironside 仅面向 **Windows、macOS、Linux、Android、iOS、HarmonyOS** 六大原生平台提供 GPU / 原生混合渲染，面向终端提供 **Terminal Renderer**，面向服务端/自动化提供无头 **Agent Kernel**。
- **生产零 Web 浏览器端红线**：
  - 正式废止 ADR-0018 中将「浏览器 `<canvas>` 宿主」作为生产交付目标的定位；`FEATURE_MATRIX.md` 与所有官方文档统一标明「不支持 Web 浏览器端生产交付」。
  - `web-sys` / `wasm-bindgen` / 浏览器 DOM 绑定代码仅允许位于受限调试门控（`debug` / 开发期辅助调试）之下，**绝不允许进入任何生产发布构建或上线产物**。
  - `crates/xtask` 零残留发布门禁必须显式校验：所有原生六端生产目标的依赖树与打包产物中，不得出现 `web-sys`、`wasm-bindgen`、`js-sys`、`WebHost` 或任何 HTML/DOM 胶水文件。
- **保留无头 Wasm 的明确用途**：`wasm32-wasip2` 与无头 `wasm32-unknown-unknown` 仅用于两类非浏览器场景——(a) 沙箱化 Wasm 插件运行时（`ironside-plugins` / Wasmtime），(b) 无头 **Agent Kernel** 确定性测试与开发期调试。

### 2. 移动端与 HarmonyOS 真机闭环优先顺序（iOS 先行）

- 遵循「先打穿一端真机闭环，再横向复制到其余两端」的务实节奏，避免三端停留在同等脚手架深度：
  1. **第一阶段（当前优先）**：打通 **iOS** 原生真机闭环（Metal `CAMetalLayer`、ProMotion 120Hz、灵动岛安全区、软键盘 IME、VoiceOver、Xcode 真机工程与 `XCFramework` 自动化构建脚本，详见 ADR-0025），将 iOS 从 `Scaffold` 升级为 `Verified`。
  2. **第二阶段**：复用同一 `AppController` + 43 符号 C-FFI 契约打通 **Android**（`ANativeWindow` Vulkan/GLES + `Choreographer` 120Hz + Gradle/NDK 真机 APK 闭环）。
  3. **第三阶段**：打通 **HarmonyOS**（`OHNativeWindow` + ArkUI `XComponent` NAPI + DevEco `hvigor` 真机 HAP 闭环）。

### 3. 内置纯 CPU 软件光栅化回退后端（`SoftwareRenderer`）

- 借鉴 Iced（`iced_tiny_skia`）、Slint（Software Renderer）与 Vello CPU 路线，在现有 `ironside-render-gpu`（`wgpu`）之外规划内置纯 CPU 软件回退渲染器（基于 `RenderScene` 统一中间表示，复用 `tiny-skia` / `cosmic-text` 位图光栅化）。
- **适用边界**：
  - 当目标桌面/虚拟机/远程桌面/容器环境无可用硬件 GPU 或 `wgpu` 初始化失败时，宿主自动回退至软件渲染器并上报诊断事件，不再依赖外部 Mesa lavapipe 驱动或直接启动失败；
  - 保持与 **GPU Renderer** 共享同一 `RenderScene` 与 `SceneBuilder`，不侵入第 1–3 层内核。

### 4. 渲染提交解耦与高刷（120Hz）确定性帧步调

- 借鉴 Flutter（UI / Raster 线程分离）、ByteDance Lynx（双线程交互隔离）与 Qt Quick（独立渲染线程）的演进经验，确立两步走演进路径：
  - **近期（当前架构内）**：在六端宿主严格执行“按需唤醒 + 平台原生 VSync 帧步调”（iOS `CADisplayLink` 120Hz `CAFrameRateRange`、Android `Choreographer`、桌面按 `RuntimeDirtyFlags` 驱动重绘），静态画面暂停帧循环实现零空转省电，滚动/动画/触摸期间满血输出 120Hz。
  - **中期（线程隔离）**：将 `RenderScene` 演进为不可变/写时复制帧快照，使 GPU 编码与提交可在独立渲染线程执行，避免复杂业务计算或大表格重算阻塞手势响应与惯性滚动。

### 5. 六端原生能力插件体系与 Default-Deny `Capability` 融合

- 借鉴 Tauri v2 的 Capabilities + Plugins 模型，但将其原生融入 Ironside 现有的 **Agent Kernel** Default-Deny `Capability` 与 `Approval` 治理体系：
  - 统一抽象六端原生系统与硬件能力接口（文件系统、剪贴板、通知、深链、安全存储/Keychain、生物识别、相机/相册、系统分享、运行时权限申请），桌面端与移动端共享同一套 Rust Trait 与权限声明。
  - 无论是人类 UI 交互还是 AI Agent 通过 MCP 发起的 `Action`，调用任何受保护的原生硬件能力都必须经过统一的 `Capability` 校验与必要的用户 `Approval`。

### 6. 统一构建 CLI 与真实产品吃狗粮门禁

- 在 `is` CLI（`crates/cli`）与 `platform-shells/scripts/` 中逐步收敛六端原生构建、真机部署与安装包打包入口（对齐 `cargo makepad` / `tauri ios/android dev` 的开发体验），确保开发者无需手工拼接静态库与头文件。
- 任一原生平台在 `FEATURE_MATRIX.md` 中升级为 `Verified`，必须满足：**真实目标工具链编译通过 + 真机/真实宿主运行验证 + 至少一个非玩具级业务场景（如 ADM 下载管理器或核心示例）端到端跑通**。

## Considered Options

- **保留 Web 浏览器 `<canvas>` 作为第七个生产渲染端**：可提供浏览器零安装预览，但会持续拉扯异步 GPU 初始化、缺失系统字体、DOM 粘贴/拖放妥协以及 Wasm 包体积优化，严重分散纯原生六端的工程精力。按项目定位明确否决。
- **使用 WebView（如 WRY/WKWebView）作为移动端或鸿蒙临时渲染方案**：能快速出界面，但直接违背 Ironside「零 Web 运行时、零 HTML/CSS/DOM/WebView」的核心架构宪法，且无法与 `RenderScene` / Metal / Vulkan 渲染管线统一。否决。
- **三端（iOS / Android / HarmonyOS）同步铺开同时做真机**：受限于三套外部 SDK 工具链与真机测试成本，并行铺开极易导致三端长期卡在半成品。选择 iOS（iPhone 17 Pro 真机）率先打穿闭环、沉淀标准后再横向复用至 Android 与 HarmonyOS。

## 后果

- **好处**：彻底锁定纯原生六端战略边界，杜绝 Web DOM 污染生产产物；为无 GPU 环境、120Hz 高刷真机与跨端原生硬件能力确立清晰演进蓝图；集中兵力先打穿 iOS 真机闭环。
- **代价**：放弃浏览器端生产分发能力；需要在 `xtask` 中维护生产构建零 Web 依赖守卫，并逐步投入软件回退后端与六端原生插件实现。
- **风险**：历史文档或示例中若仍残留 `WebHost` 面向生产的描述，可能造成新贡献者误解，需随各阶段推进同步清理或显式标注为仅限开发调试。
