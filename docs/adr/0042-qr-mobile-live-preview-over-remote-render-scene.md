# 0042: 基于 Remote `RenderScene` 流式传输的移动端扫码本地真机预览（Ironside Preview）

## 状态

提议 - 2026-12-26。本 ADR 延续 ADR-0019（`ironside-debug` / `ironside-devtools` 与 `Debug Mode`）、ADR-0024（纯原生六端边界）、ADR-0026（零 WebView / `Native Atom`）、ADR-0034（`is dev` 状态保活重载）、ADR-0038（亚秒级开发态热重载）与 ADR-0041（统一 `.native()` 原生控件与模块化 iOS `Platform Embedder`），确立 Ironside 面向移动端的免重编扫码真机预览架构。术语遵循 `GLOSSARY.md`。

## 背景

目前开发者在物理 iOS / Android 真机上迭代 Ironside UI 时，即使通过 `is run --target ios` 收口了编签部署，每次修改 Rust 代码仍需重新交叉编译 `aarch64-apple-ios` / `aarch64-linux-android` 静态库、重打包原生壳、重新签名并通过 USB/无线调试安装重启，单次反馈环通常在 10–30 秒量级。

业界跨端框架中，Expo Go（React Native）提供了“终端打印二维码 → 手机扫码即连本地开发机实时预览与热重载”的标杆体验。但 Ironside 不能照搬 Expo 的实现方式：

1. **零 Web / 零脚本运行时红线（ADR-0024 / ADR-0026）**：官方核心与渲染器严禁引入 JS 运行时、HTML/CSS/DOM 或 WebView 渲染容器；
2. **移动端系统安全边界**：iOS 强制执行 W^X，不允许从网络动态下载并执行未签名的 ARM64 原生机器码（`.dylib`/`.so`）；
3. **五层单向依赖与零残留门禁**：`ironside-debug`（Layer 1）必须保持零外部依赖；`ironside-devtools`（Layer 5）当前 `attach/transport.rs` 仅支持本机 Unix Domain Socket / Win32 Named Pipe 且偏只读调试；生产构建严禁残留任何局域网监听或预览代码。

我们需要一种 **100% 纯原生、合法绕过 iOS W^X 限制、复用现有 GPU 渲染与 `.native()` 原生控件底座** 的本地扫码真机预览架构。

## 决策

### 1. 架构范式：开发机运行 Rust 逻辑 + 手机端原生 GPU 渲染（Remote `RenderScene` 流式预览）

确立 **Ironside Preview** 为开发态客户端-服务端分离模式（Thin Native Client），而非下发脚本或机器码：

- **两段式长驻代理架构（扫一次用一天，重编不断连）**：
  - 由长驻的 **`is dev --qr` CLI 进程**独占局域网 TCP 端口并持有与移动端的长连接（会话二维码在整个开发期间持续有效，并允许多个真机/模拟客户端同时连接预览）；
  - 被文件监听器增量重编重启的业务 App 进程仅通过本机极速 IPC（Unix Domain Socket / Win32 Named Pipe）接入 `is dev` 代理；
  - 源码重编期间移动端不断开 TCP，仅在顶部展示轻量 `Rebuilding...` 状态胶囊；新进程启动并回放 `Action Log` 恢复状态后立即推送新首帧。
- **开发机端（Preview Host，运行于 macOS / Linux / Windows）**：
  - 开发者业务代码（`KernelApp` + `Runtime` + Taffy 布局 + `SceneBuilder`）在宿主机本地原生编译与运行，配合 `is dev`（ADR-0034）与增量编译 + `Action Log` 状态保活重启实现秒级迭代；
  - 宿主机接收移动端上报的真实视口指标（逻辑宽高、Scale/DPI、SafeArea、系统亮/暗主题、平台标识、Dynamic Type `font_scale` 与 Reduce Motion），以真实移动端尺寸完成布局与场景构建，并始终为可折行文本下发显式 `SceneTextStyle::box_width`。
- **手机端（Ironside Preview 预览壳，优先复用 `platform-shells/ios/`，同步预留 `platform-shells/android/`）**：
  - 开发者只需**安装一次**轻量通用预览壳 App（内置 `ironside-render-gpu`、`IronsidePlatformViewHost` 6 类 `.native()` 控件挂载器、文本/IME 桥接与二维码扫描器）；
  - 扫码建立局域网连接后，手机端接收开发机推送的结构化 **`RenderScene`** 与 `.native()` 原生控件描述符，**直接由手机本地 Metal / Vulkan GPU 与真实 UIKit / Android View 原生渲染**（绝不传输大体积像素视频流），确保真机字体（`PingFang` / `NotoSansCJK`）、视网膜锐度、灵动岛安全区与系统原生表单手感 1:1 真实呈现；
  - 手机端将触控/手势事件、软键盘 IME 预编辑与提交、`NativeControlEvent` 及设备状态变更实时回传开发机，由开发机 `Runtime` 与 `Agent Kernel` 统一裁决并推送下一帧 `RenderScene`。

### 2. 严格遵循五层架构的模块职责划分

| 层级与 Crate | 职责边界与约束 |
| :--- | :--- |
| **Layer 1：`ironside-debug`** | **严守零外部依赖红线**。禁止引入网络、二维码或 `RenderScene` 依赖；仅通过现有 `debug_span!` / `debug_counter!` 埋点观测场景序列化耗时、帧载荷大小、下行帧率与上行输入 RTT，生产构建继续零残留。 |
| **Layer 2：`ironside-core`** | 为 `RenderScene`、`DrawCall`、`SceneTextStyle`、`SceneCursor` 等纯数据结构补齐 `serde::{Serialize, Deserialize}` 能力（复用已自带 `serde` 的 `NativeControlKind` / `NativeControlEvent`），作为宿主机与预览壳之间的唯一强类型场景契约。 |
| **Layer 5：`ironside-devtools`** | **核心落地位置**。新增 `crates/devtools/src/preview/` 子目录（严守每文件 `<= 500` 行）：<br>1. `protocol.rs`：定义版本化长度前缀帧协议（`PreviewHostMsg` / `PreviewClientMsg`，含 `encoding` 协商字段支持 Phase 1 JSON 调试与 Phase 2 紧凑二进制平滑升级）；<br>2. `server.rs`：局域网 TCP 帧流服务端与多客户端广播/路由代理（绑定 LAN IP + 一次性 CSPRNG 会话 Token 校验 + 心跳超时断开）；<br>3. `asset_cache.rs`：按 `ImageId` 与 `VectorGraphic` 内容哈希双重去重的资产按需下发与缓存协商，避免 60fps 下重复传输矢量图标与位图；<br>4. 与 `attach` / `inspector` 联动：支持手机端回传端侧 `DebugEvent` 与帧指标，使本机 `ironside-inspector` 与 MCP `2026-07-28` 可同时观测真机状态。 |
| **Layer 5：`ironside-cli` (`is`)** | 扩展 `is dev --qr`（及 `is preview`）：作为长驻 Preview Relay 持有局域网端口，默认优先探测活跃 Wi-Fi 网卡 IP 并提供 `--host <ip>` 覆盖与 `--usb` 有线转发提示；在终端以零重依赖纯 Rust Unicode 半块字符渲染二维码（载荷 `ironside-dev://<lan-ip>:<port>?token=<ephemeral-token>&v=1`），并在业务进程重编重载时保持手机连接不断并平滑切帧。 |
| **原生薄壳：`platform-shells/`** | 在 iOS 6+1 模块化 Embedder（ADR-0041，首期优先）与 Android 壳（二期对齐）中增加开发态 `PreviewHost` 入口：扫码解析连接串 → 建立 TCP 连接并完成 Token 握手 → 上报 `ViewportMetrics` → 消费 `RenderScene` 驱动本地 `ironside-render-gpu` 与 `.native()` 控件同步 → 转发合并后的原生输入事件。iOS Debug/Preview 配置的 `Info.plist` 声明 `NSLocalNetworkUsageDescription` 与 `NSCameraUsageDescription`（严禁污染 Release 产物）。 |

### 3. 帧协议、安全与高频交互边界

- **协议设计（极简、低开销）**：
  - 传输层采用局域网 TCP 长度前缀帧，握手阶段携带 `encoding` 能力协商（Phase 1 支持 JSON 便于抓包定位，Phase 2 无缝切紧凑二进制 + 可选 `zstd`/`lz4` 压缩），并原生兼容 **USB 有线端口转发**（iOS `iproxy` / Android `adb reverse`，将延迟从 Wi-Fi 的 2–8ms 降至 `< 1ms`，用于 120Hz 跟手滚动与弹簧动效精细调优）；
  - 下行 `RenderScene` 携带单调 `frame_seq` 与 `kernel_revision`；手机端丢弃乱序旧帧并采用 1-slot 合并语义（对齐 ADR-0029）防止弱网积压；
  - 图片与矢量图标资源不随每帧重复发送：首帧仅携带 `ImageId` 或 `VectorGraphic` 内容哈希引用，手机端缺失时通过 `RequestAsset` 异步拉取并本地 LRU 缓存。
- **高频输入合并与 `.native()` 光标防回跳**：
  - 手机端对高频连续上行事件（指针移动、滚动增量、`IronsideKeyboardInsetAnimator` 键盘插值高度）按帧合并（coalescing）上报，防止 120Hz 回调造成 Wi-Fi 队列积压；
  - 强化 `.native()` 控件的 `sync_revision` 守卫：处于本地编辑态的控件忽略早于本地最新输入的回环更新，仅在收到更高 `Revision` 的远端状态变更（如 AI Agent 经 MCP 修改值）时覆写，彻底消除网络 RTT 导致的打字光标跳动。
- **跨端字体度量边界**：
  - 宿主机根据移动端上报的 `platform` 与 `font_scale` 执行 Taffy 布局并下发显式 `box_width`；同时明确声明：Remote Preview 面向 95% 日常布局、交互、主题与状态快速迭代，像素级端侧字形度量终验仍以 `is run` 真机编译为准。
- **局域网安全约束**：
  - 每次 `is dev --qr` 启动生成一次性随机 `token`（至少 128-bit 熵），握手未通过立即断连；
  - 仅在开发态显式启用，默认不暴露 `0.0.0.0` 无鉴权端口，且会话退出后立即释放监听。
- **明确能力边界与回退路径**：
  - 通用预览壳完整覆盖 Ironside 标准组件、GPU 自绘、6 类 `.native()` 原生控件与内置 `os_capabilities`；
  - 当业务工程包含**自定义 Swift / Kotlin / ArkTS 原生桥接代码**时，与 Expo Go 一致，自动提示并回退至 `is run --target <ios|android>` 生成自定义 Development Build。
- **生产零残留守卫**：
  - `preview` 服务端与二维码输出严格收敛于 `ironside-devtools` / `ironside-cli`（及移动端 Debug 配置），严禁进入生产 Release 包；继续受 `ironside-xtask` 的零 Web DOM 与零 Debug 残留 CI 门禁校验。

### 4. 分阶段实施路线

1. **Phase 1（契约层）**：在 `ironside-core` 为 `RenderScene` 及关联类型补齐 `serde` 支持与往返测试；在 `crates/devtools/src/preview/` 定义并单测 `PreviewHostMsg` / `PreviewClientMsg` 帧编解码。
2. **Phase 2（宿主机服务端与 CLI）**：实现 `crates/devtools/src/preview/server.rs`（LAN TCP + Token 握手 + 资产缓存 + `ironside-debug` 埋点）与 `is dev --qr` 终端二维码输出，并用桌面端模拟 Preview Client 跑通端到端集成测试。
3. **Phase 3（移动端真机预览壳）**：在 `platform-shells/ios/`（优先，基于 6+1 Embedder）与 `platform-shells/android/` 接入扫码与 Preview 连接模式，在物理 iPhone 17 Pro 上完成扫码实时预览 `Daypulse` 与保存热刷新验收。

## Considered Options

- **在移动端内置 JS/Lua 脚本引擎下发界面代码（仿 Expo Go）**：端侧本地执行零网络延迟。放弃原因：直接违背 ADR-0024 / ADR-0026 的纯原生零脚本红线，且割裂 Rust 类型系统与单一真源。
- **将 `KernelApp` 编译为 `wasm32-wasip2` 组件下发到手机端 `wasmtime` 沙箱执行**：支持离线本地执行。放弃原因：iOS 禁止 JIT 导致解释执行难以满足复杂业务与 120Hz 交互性能要求，且宿主机调试与生态 crate 兼容性远不如原生编译；可作为未来低频离线原型的补充路线，但不作为主力开发预览方案。
- **开发机端渲染像素画面并流式推 H.264/WebRTC 视频流到手机**：无需序列化 `RenderScene`。放弃原因：视频编码延迟高、压缩伪影破坏视网膜字体与配色验收、无法在手机端真实挂载 `.native()` UIKit/Android 表单控件，且背离 Ironside 矢量场景架构优势。
- **将网络预览服务端直接放入 `crates/debug`**：减少跨 crate 组织。放弃原因：破坏 Layer 1 `ironside-debug` 零外部依赖铁律，并污染所有依赖 `ironside-debug` 的底层 crate。

## 后果

- **好处**：开发者获得与 Expo Go 媲美的“扫码即连、保存即看、状态保活”移动端真机迭代体验；无需反复编签安装即可在真机上验收真实字体、安全区、亮暗模式与 `.native()` 原生控件；100% 纯原生零 Web/JS，且天然合法合规（可分发 TestFlight/内部预览壳）。
- **代价**：需在 `ironside-core` 为场景类型维护 `serde` 兼容性，在 `ironside-devtools` 维护局域网预览协议与资产缓存，并在 `platform-shells/` 维护一份开发态 Preview Host 入口。
- **风险**：Wi-Fi 抖动下高频跟手拖拽/惯性滚动可能出现轻微延迟感，需通过 USB 有线转发（`iproxy` / `adb reverse`）作为高精度手感验收路径，并在后续视需求补充端侧局部滚动预测。
