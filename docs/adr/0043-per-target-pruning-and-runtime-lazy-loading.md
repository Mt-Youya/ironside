# 0043: 六端编译期按平台与按能力裁剪（Platform Slice）及纯原生运行期按需懒加载

## 状态

已采纳 - 2026-12-27。本 ADR 与 ADR-0024（纯原生六端边界）、ADR-0026（零 WebView 门禁）、ADR-0038（高可读 API 与 `is new` 脚手架）、ADR-0041（模块化 `Platform Embedder`）及 ADR-0042（**Live Preview**）配套实施，确立 Ironside 的单端构建零跨平台代码泄漏规则与纯原生 AOT 运行期懒加载原语。术语严格遵循 `GLOSSARY.md`。

## 背景

Ironside 同时覆盖六大原生生产平台（Windows / macOS / Linux / Android / iOS / HarmonyOS）以及 Terminal TUI 和 Headless CLI/MCP。应用最终上架时总是按单一平台独立编译与打包（例如单独构建 iOS `.xcframework`/`.ipa` 或单独构建 Android `.so`/`.apk`），开发者明确要求：**构建 iOS 产物时绝不编译、链接或打包任何 Android、HarmonyOS、桌面端或终端相关的代码、依赖与资源**，同时在应用运行期也能按路由和视口按需初始化页面状态、资产与插件以控制冷启动耗时与内存占用。

核查当前仓库实现存在两类缺口：

1. **框架层编译期存在跨平台代码与依赖泄漏**：在 `aarch64-apple-ios` 仅开 `--no-default-features --features bitmap` 编译 `ironside-ui` 时，仍无条件拉入 `ironside-render-terminal`（含 `crossterm`、`unicode-width`）、`ironside-render-software`、`ironside-plugins`、`ironside-protocol` 及桌面 `updater`、`window_registry`、内置示例模块；`ironside-platform` 无条件编译 `desktop_services`、`os_capabilities` 桌面实现与 `native_island/{linux,macos,windows}` 状态机；`ironside-render-gpu` 无条件编译 Android `fonts.xml` 与 HarmonyOS 字体发现；`mobile_bridge` 无条件编入 Android 与 HarmonyOS 触控映射函数。
2. **业务脚手架与运行期按需初始化底座缺失**：`is new --template six-platform` 尚未提供按平台隔离的源码与依赖模板；`RouterView` 尚未提供惰性挂载与 `Scope` 回收策略；位图/矢量资产与插件尚未形成受内存预算约束的按需激活闭环。

## 决策

### 1. 框架层编译期按平台与按能力裁剪（Target Pruning & Capability Features）

1. **`ironside-ui` 按能力全面 Feature 化**：
   - 将 `ironside-render-terminal`、`ironside-render-software`、`ironside-plugins`、`ironside-protocol`、`updater`、`mobile-bridge`、`app-controller` 以及内置演示模块（`flagship`、`gallery`、`todo-app`）全部改为可选 Cargo feature；
   - 桌面默认 feature 集合保留常用桌面开发组合；移动端构建脚本（`build-ios.sh` / `build-android.sh` / `build-harmonyos.sh`）在 `--release` 下仅启用 `mobile-bridge` + `bitmap` + `render-gpu`，将 `render-software`、`protocol`、`plugins` 作为按需显式开启的可选能力，最大限度缩减单端静态库/动态库体积。
2. **平台专属代码严格按 `#[cfg(target_os = "...")]` 隔离为 **Platform Slice****：
   - `crates/platform`：`desktop_services`、`updater`、`drop`、`window_control`、`os_capabilities` 桌面实现及 `native_island/{desktop,linux,macos,windows}` 严格限定在对应桌面 `target_os` 编译（跨平台测试用 `fake` 桩仅在 `#[cfg(test)]` 下编译），移动端构建零桌面模块；
   - `crates/render-gpu/src/text/`：`mobile_fonts.rs` 中的 Android 字体发现与 `fonts.xml` 解析以 `#[cfg(target_os = "android")]` 门控，HarmonyOS 字体发现以 `#[cfg(target_os = "harmonyos")]` 门控，与已使用 `#[cfg(target_os = "ios")]` 的 `apple_raster.rs` 对齐（跨端单元测试按 `#[cfg(any(target_os = "...", test))]` 覆盖）；
   - `crates/ui/src/mobile_bridge/`：`map_android_motion_action` 与 `map_harmony_touch_type` 分别按 `target_os = "android"` 与 `target_os = "harmonyos"`（及 `test`）隔离；桌面端非移动端构建不编入 `mobile_bridge`。
3. **`xtask audit` 新增六端零串台 CI 硬门禁**：
   - 扩展 `crates/xtask` 审计流水线，对各平台 Release 特性组合执行 `cargo tree --target <triple> --edges normal --locked` 与静态库/产物符号检查，强制守卫：
     - iOS 产物零 Android / HarmonyOS / Desktop（`winit`、`arboard`、`rfd`、`muda`、`tray-icon`、`x11rb`、`windows-sys`）/ Terminal（`crossterm`）依赖与符号；
     - Android 产物零 Apple（`objc2*`、`CoreText`）/ HarmonyOS / Desktop / Terminal 依赖与符号；
     - HarmonyOS 产物零 Apple / Android / Desktop / Terminal 依赖与符号；
     - 桌面三端彼此零他端原生绑定（macOS 零 `windows-sys`/`x11rb`，Windows 零 `objc2*`/`x11rb`，Linux 零 `objc2*`/`windows-sys`）。

### 2. 业务工程标准 **Platform Slice** 组织与隔离打包

确立 `is new --template six-platform` 与 `is package` 的多端零串台标准结构：

- **默认单包目标切片结构**：
  - 共享核心目录 `src/app/` 仅承载 `KernelApp`、跨端页面与主题，零平台 SDK 依赖；
  - 平台专属代码目录 `src/platform/{ios,android,harmonyos,desktop}.rs` 在 `src/platform/mod.rs` 中严格通过 `#[cfg(target_os = "...")]` 分发为彼此隔离的 **Platform Slice**，对应三方原生依赖在 `Cargo.toml` 中通过 `[target.'cfg(target_os = "ios")'.dependencies]`、`[target.'cfg(target_os = "android")'.dependencies]` 等独立声明；
  - 涉及大型团队或多应用矩阵时，允许无缝升级为多 crate Workspace（`crates/app-core` + `crates/app-ios` + `crates/app-android` 等），复用同一裁剪与审计契约。
- **区分编译期原生边界与运行期布局上下文（与 ADR-0042 协同）**：
  - 底层平台 SDK、权限、支付、推送、原生桥接代码严格放在对应 `#[cfg(target_os = "...")]` **Platform Slice** 中，保证打包阶段彻底不编译无关平台代码；
  - 纯 UI 视觉与导航形态差异（如底部原生栏避让、断点自适应）读取运行时 `TargetPlatform` 上下文，保证开发机在 **Live Preview**（ADR-0042）中无需切换操作系统即可 1:1 渲染目标移动端布局。
- **目标独占打包（`is package --target <target>`）**：
  - 打包指定目标平台时，仅编译该平台的 Rust target triple，仅打包对应的 `platform-shells/<target>/` 与该平台声明的资源目录，绝不将其他平台源码、壳工程或专属资源打入最终安装包。

### 3. 纯原生 AOT 下的运行期按需懒加载三大原语

在严守零 JS/WebView 与 iOS W^X 禁动态下发原生机器码的前提下，将运行期懒加载收敛为三类正交的纯原生原语（分别归属 Layer 4 `widget`、Layer 3 `engine` 与 Layer 4 `plugins`，保持第 4 层零横向依赖）：

1. **路由与页面级惰性挂载（**Lazy Route**，`ironside-widget`）**：
   - 扩展 `crates/widget/src/controls/navigation/router.rs`，为 `RouterView` 引入按路由路径注册轻量工厂闭包的 **Lazy Route** 机制；
   - 未进入的路由零页面状态分配、零 `Signal`/`Memo`/`Effect` 创建、零 **Widget Tree** 构建；
   - 离开路由时默认按 `UnmountPolicy::DestroyOnPop` 立即释放对应 **Scope** 与页面局部状态；对高频切换的主导航 Tab 页允许显式声明 `UnmountPolicy::KeepAlive` 以保留实例。
2. **位图、矢量与字体资产按需解码及内存预算回收（`LazyAsset`，`ironside-engine` + `ironside-render-gpu`）**：
   - 图像与重型 `VectorGraphic` 支持按需句柄声明，仅在组件首次进入视口或目标 **Lazy Route** 挂载时在后台异步解码并经 `UiProxy` 回到 UI 线程上传至 `BitmapTextureRegistry` / GPU 纹理；
   - 为解码后的纹理建立可配置 LRU 内存预算，在超预算或收到移动端 `on_memory_warning` 回调时自动回收不可见页面纹理（保留句柄并在重新可见时按需重建）；
   - 在 **Live Preview** 模式下，`LazyAsset` 与 `Preview Client` 的 `RequestAsset` 按需拉取自然衔接；同时预留只读只载资产包的系统原生按需资源接缝（iOS On-Demand Resources / Android Play Asset Delivery），用于超大媒体与离线包分发。
3. **插件按需激活（`Plugin` Lazy Activation，`ironside-plugins`）**：
   - 在 `Plugin Manifest` 中增加声明式 `activation_events`（如某 `Extension Point` 首次渲染、某 `Action` 首次派发或某命令首次触发）；
   - 应用冷启动阶段仅解析轻量清单元数据，待首个激活条件命中时再实例化 Wasmtime 插件沙箱或宿主扩展，避免冷启动阶段加载全量插件。

## Considered Options

- **仅依赖链接器死代码消除（LTO / `--gc-sections`），不做显式 Feature 与 `#[cfg(target_os)]` 隔离**：减少代码门控改动。放弃原因：无关平台的依赖 crate 与源码仍会在 `cargo build` 阶段被拉取、下载和编译，拖慢单端 CI/本地构建，且链接器无法剥离带全局初始化或导出符号的跨平台代码，无法在 `cargo tree` 层面提供可审计的零串台保证。
- **默认脚手架直接生成 5 个以上 crate 的多包 Workspace**：边界最彻底。放弃原因：显著抬高中小项目与 `is dev --qr` 单入口预览的初始心智与配置成本；单包 **Platform Slice** 已能在 Cargo 依赖解析与编译期实现完全隔离，大型项目再按需演进至多 crate Workspace 更为平滑。
- **在移动端引入动态下发 `.so`/`.dylib` 或 JS 分包实现运行期代码懒加载**：形式上最接近 Web Code Splitting。放弃原因：iOS 强制 W^X 禁止运行期加载未签名机器码，JS 分包直接违背 ADR-0024 / ADR-0026 的纯原生零脚本红线；采用编译期 **Platform Slice** 瘦身 + 运行期 **Lazy Route** / `LazyAsset` / `Plugin` 懒激活 + 平台原生 ODR/PAD 资源包，是在六端原生生态下合规且性能最优的方案。
- **移动端继续默认开启 `ironside-render-software`**：保留无 GPU 自动回退。放弃原因：现代 iOS/Android/HarmonyOS 生产真机均具备 Metal/Vulkan 硬件管线，默认编入 `tiny-skia` 软件光栅化会无谓增加包体；将其转为可选 feature 既满足常规移动端极简包体诉求，也保留需要 CPU 兜底场景的显式开启路径。

## 后果

- **好处**：单端编译速度与最终安装包体积显著优化；开发者在打包 iOS / Android / HarmonyOS 或任意桌面端时可获得经 `xtask audit` 自动验证的零他端代码与依赖保证；应用冷启动内存与首帧时间因 **Lazy Route**、`LazyAsset` 与 `Plugin` 懒激活而大幅收敛，且与 **Live Preview** 的运行时 `TargetPlatform` 预览能力零冲突。
- **代价**：需要在 `crates/ui`、`crates/platform`、`crates/render-gpu` 中系统梳理 feature 组合与 `#[cfg]` 门控，并在 CI 中覆盖多目标裁剪特性矩阵的编译与测试。
- **风险**：Feature 组合增多后易出现仅在特定组合下才暴露的条件编译遗漏，需在 `xtask audit` 与 CI 门禁中固定校验六端最小 Release 特性集与桌面全量特性集，防止特征漂移。
