# 0042: 基于 Remote `RenderScene` 流式传输的移动端扫码本地真机预览（Live Preview）

## 状态

已采纳 - 2026-12-27（2026-12-26 初稿提议，经三轮架构收敛正式定稿；当前底层协议、QR 编码器、iOS 扫码连接壳与生产零残留门禁已落地，端到端主链路接线按第 5 节里程碑推进）。本 ADR 延续 ADR-0019（`ironside-debug` / `ironside-devtools` 与 **Debug Mode**）、ADR-0024（纯原生六端边界）、ADR-0026（零 WebView / **Native Atom**）、ADR-0034（`is dev` 状态保活重载）、ADR-0038（亚秒级开发态热重载）、ADR-0041（统一 `.native()` **Native Control Binding** 与模块化 iOS **Platform Embedder**）并与 ADR-0043（按平台编译裁剪与运行期按需懒加载）协同演进。术语严格遵循 `GLOSSARY.md`。

## 背景

开发者在物理 iOS / Android / HarmonyOS 真机上迭代 Ironside UI 时，即使通过 `is run --target ios` 收口了编签部署，每次修改 Rust 代码仍需重新交叉编译移动端静态库、重打包原生壳、重签名并安装重启，单次反馈环通常在 10–30 秒量级。

业界跨端框架中，Expo Go（React Native）提供了「终端打印二维码 → 手机扫码直连本地开发机实时预览与热重载」的标杆开发体验。Ironside 受限于三项硬边界，需建立自研纯原生路径：

1. **零 Web / 零脚本运行时红线（ADR-0024 / ADR-0026）**：官方核心与渲染器严格保持纯原生，禁止引入 JS 运行时、HTML/CSS/DOM 或 WebView 主渲染；
2. **移动端系统安全边界（W^X）**：iOS 禁止从网络动态下载并执行未签名的 ARM64 原生机器码（`.dylib`/`.so`）；
3. **五层单向依赖与零残留门禁**：`ironside-debug`（Layer 1）必须维持严格零外部依赖；第 4 层各 crate 彼此零横向依赖；生产 Release 构建严禁残留任何局域网监听、调试代码或相机/本地网络权限声明。

## 决策

### 1. 架构范式与核心术语：Live Preview = Preview Relay + Preview Client

确立 **Live Preview** 为开发态客户端-服务端分离模式（Thin Native Client），彻底消解此前「Preview Host」的双重命名冲突：

- **Preview Relay（运行在开发机 `is dev --qr` 中的长驻代理）**：
  - 独占本机开发会话、局域网/USB 预览端口与配对二维码（扫一次用一天，支持多台真机/模拟器同时连接）；
  - 当源码变更触发业务进程增量重编重启时，**Preview Relay** 保持移动端 TCP 长连接不断并广播 `Rebuilding...` 状态胶囊；新业务进程启动并通过 `Action Log` 恢复状态后立即推送新首帧；
  - 由长驻的 **Preview Relay** 持有稳定的 `DiscoveryRegistry` 本地发现端点，在同一端点聚合两类能力：① `DebugModeGuard`（向 `ironside-inspector` 暴露 `ironside://debug/*` 并汇聚手机回传的 `Debug Event`）；② 透传至当前活跃业务进程的 `Agent Kernel` MCP 能力（`ironside://semantic/*`、`tools/list`、`tools/call`），使现有 `is observe` / `is actions` / `is invoke` / `is mcp` 与 `ironside-inspector` 在业务进程热重启前后无需重新解析 PID 即可持续观测与操控真机预览会话。
- **开发机业务进程拓扑（共享 `KernelHandle` + 按设备独立无头 `AppController`）**：
  - 业务进程通过 `127.0.0.1:<随机端口>` 全双工回环 TCP + 一次性本机 IPC Secret（环境变量 `IRONSIDE_PREVIEW_IPC`）接入 **Preview Relay**，复用 `preview::protocol` 长度前缀帧，在 macOS / Linux / Windows 三端保持一致的异步双向语义；
  - 多台设备（如 iPhone、iPad 与可选本机桌面窗口）共享同一份 `Agent Kernel` 状态与 `Revision`（单个 `KernelHandle`），每个连接的 **Preview Client** 按自身上报的真实 `ViewportMetrics`（逻辑宽高、DPI、安全区、系统亮/暗模式、Dynamic Type `font_scale`、Reduce Motion 与运行时 `TargetPlatform`）驱动独立的无头 `AppController` 完成 Taffy 布局与 `RenderScene` 构建；
  - 纯 UI 布局差异（如 `DaypulseApp` 在 iOS 让位给原生底部栏）读取运行时 `TargetPlatform` 上下文（使 macOS/Linux/Windows 宿主机在 **Live Preview** 下 1:1 渲染目标端布局），而底层平台 SDK / FFI / 系统能力实现按 ADR-0043 使用编译期 **Platform Slice** 彻底隔离；
  - 移除 `crates/cli/src/commands/dev/adapter.rs` 中不存在的 `desktop_todo` 硬编码，为 `is dev --qr` 提供显式 `--package` / `--bin` / `--example` 目标选择（并补齐可运行的 `daypulse` 示例作为默认演示）。
- **Preview Client（安装在移动端的纯原生通用预览终端）**：
  - 主推独立轻量的通用 **Preview Client** 构建形态（一次安装即可复用所有纯 Rust 业务项目，仅内置 `ironside-render-gpu`、`Platform Embedder`、6 类 `.native()` 原生控件挂载器、文本/IME 桥接与扫码器），同时允许含自定义原生桥接的业务开发壳在 `#if DEBUG` 下可选复用同一套 **Preview Client** 模块；
  - 收到开发机推送的 `RenderScene` 与统一 `.native()` 原生控件快照后，直接由手机本地 Metal / Vulkan **GPU Renderer** 与真实 UIKit / Android View / ArkUI 控件 1:1 原生渲染，并将触控/手势、软键盘 IME 预编辑与提交、键盘高度、滚轮/滚动增量、`.native()` 控件事件及端侧帧性能指标回传开发机；
  - 检测到业务工程包含自定义 `.swift` / `.kt` / `.ets` 桥接代码时，明确提示并回退至 `is run --target <ios|android|harmonyos>` 生成自定义开发构建。

### 2. 五层单向架构职责边界

| 层级与 Crate | 职责边界与约束 |
| :--- | :--- |
| **Layer 1：`ironside-debug`** | **严守零外部依赖红线**。禁止引入网络、QR 或 `RenderScene` 依赖；`crates/devtools/src/preview/` 必须统一使用零残留宏 `debug_span!` / `debug_counter!`（禁止直接调用运行时函数 `enter_span`/`push_counter`），覆盖序列化耗时、帧大小、下行帧率与上行输入 RTT。 |
| **Layer 2：`ironside-core`** | 承载 `RenderScene`、`DrawCall`、`SceneTextStyle`、`SceneCursor` 的 `serde` 契约，以及合并 `PreviewNativeControlItem` 与 `NativeControlSnapshotDto` 后的单一 `.native()` 原生控件快照 DTO（含 `clip_*`、`accent_color`、`is_dark`、`sync_revision`）。 |
| **Layer 4：`ironside-protocol`** | 保持纯 JSON-RPC 2.0 / MCP `2026-07-28` 语义协议边界，不引入局域网二进制帧流依赖；通过 **Preview Relay** 的统一 `DiscoveryRegistry` 端点复用全部既有 CLI 与 `is mcp` 工具链。 |
| **Layer 5：`ironside-devtools`** | 承载 `crates/devtools/src/preview/`（帧协议、128-bit Token 握手、资产去重缓存、客户端状态机）与 `DebugModeGuard::live_buffer()` 外部共享入口，将真机上报的 `PreviewClientDebugEvent` 实时汇入 `Inspector`。 |
| **Layer 5：`ironside-cli` (`is`)** | 承载 `is dev --qr [--host <ip>] [--port <u16>] [--usb] [--package/--bin/--example]` 长驻 **Preview Relay**、零外部依赖纯 Rust 终端二维码渲染、150ms 防抖文件监听热重载循环、`Action Log` + 瞬态 UI 状态保活与 `--usb` 自动托管 `iproxy`/`adb reverse`。 |
| **Layer 5：`ironside-ui`** | 开发机侧在 `debug` 特性下支持接入 `IRONSIDE_PREVIEW_IPC` 与无头多视口 `AppController` 驱动；移动端侧新增默认关闭的 `preview-client` 可选特性（零 `ironside-devtools`/`ironside-debug` 依赖），提供独立于 57 符号生产 `abi_schema.rs` 之外的极简远端 `RenderScene` 解码与纹理/矢量资产上传 C-FFI（Release 构建彻底不编译）。 |
| **原生底座：`platform-shells/`** | 按 **iOS（一期真机验收） → Android（二期） → HarmonyOS（三期）** 分阶段落地 **Preview Client**，复用共享 Rust `preview-client` 渲染接缝；所有预览代码与相机/本地网络权限严格隔离在 Debug 构建配置（如 iOS `#if DEBUG` + `App/Info-Debug.plist`），由 `xtask audit` 守卫 Release 零残留。 |

### 3. 帧协议、带宽去重、安全与高频交互契约

- **协议与资产真正去重**：
  - 采用版本号 + 长度前缀 TCP 帧（`"IP"` 魔数 + version + `encoding` 协商字节 + 大端 `u32` 长度，上限 16 MiB）；Phase 1 使用 JSON 编码便于抓包排障，保留 `encoding` 字段供真机实测带宽瓶颈后平滑扩展紧凑二进制编码；
  - 下行 `RenderScene` 携带单调 `frame_seq` 与 `kernel_revision`，**Preview Client** 丢弃乱序旧帧并采用 1-slot 合并语义（对齐 ADR-0029）；
  - 位图（`ImageId`）与 `DrawCall::VectorGraphic` 均执行真正的内容去重：服务端发送帧前将 `DrawCall::VectorGraphic` 的完整 `VectorGraphicData` 剥离为内容哈希引用，**Preview Client** 仅在本地 LRU 缓存未命中时通过 `RequestAsset` 异步拉取并在送入 `GpuRenderer` 前水合还原，彻底避免 60fps 下重复传输矢量与位图数据；同时与 ADR-0043 的 `LazyAsset` 内存预算回收协同工作。
- **高频输入合并与 `.native()` 光标防回跳**：
  - **Preview Client** 对指针移动、滚动增量与键盘动画插值高度按帧合并上报，避免 120Hz 回调造成 Wi-Fi 队列积压；
  - 所有 6 类 `.native()` 控件共享统一 DTO 并强制执行 `sync_revision` 守卫：处于本地编辑态的控件忽略早于本地最新输入的回环更新，仅在收到更高 `Revision` 的远端变更（如 AI Agent 经 MCP 修改值）时覆写，消除打字光标跳动。
- **局域网安全与连接健康**：
  - 每次 `is dev --qr` 会话生成至少 128-bit 熵的一次性系统级 CSPRNG Token（Unix 读取 `/dev/urandom`，Windows 使用 `BCryptGenRandom`），服务端启动时强制校验 Token 非空与最小长度，握手未通过立即断连；
  - 局域网模式严格绑定探测到或 `--host` 指定的具体网卡 IP，`--usb` 模式强制绑定 `127.0.0.1`（仅显式允许全网卡参数时才绑定 `0.0.0.0`）；
  - 服务端与 **Preview Client** 建立周期性 `Ping`/`Pong` 心跳与读超时闲置断连（默认 5s 心跳、15s 剔除半开连接），`Hello` 握手超时以 `Instant` 截止时间严格判定。
- **USB 有线自动转发体验**：
  - `is dev --qr --usb` 在检测到本机已安装 `iproxy`（iOS）或 `adb`（Android）时自动拉起并托管本地端口转发子进程，会话退出（含 `Ctrl+C`）自动清理；未安装对应工具时优雅退化为打印安装指引与手工命令。

### 4. 热重载循环与 `Action Log` 状态保活

- **监听与双级热更新**：`is dev --qr` 内置 150ms 防抖文件监听器（自动忽略 `target/`、`.git/`、`.scratch/`）；资产与主题令牌变更走 Level 1 `<= 50ms` 无重启热载；显式传 `--hotpatch` 时尝试 Level 2 `< 500ms` 视图热补丁；代码结构或 ABI 变化时自动增量重编并重启业务进程，**Preview Relay** 全程不断连。
- **语义 + 瞬态双层状态保活与安全降级**：
  - 重启前原子保存 `Agent Kernel` 的 `Action Log` 尾部与轻量 UI 瞬态（当前 `NavigationStack` 路由、主滚动偏移、输入框草稿）至 `IRONSIDE_DEV_RELOAD_STATE`；
  - 新业务进程启动后先重放 `Action Log` 恢复至最新 `Revision`，再还原路由/滚动/草稿并立即向全部已连 **Preview Client** 推送首帧；
  - 当业务修改 `Action` 参数 Schema 导致历史 `Action Log` 无法重放时，终端打印清晰诊断告警并自动安全回退到干净初始状态启动，同时支持终端按 `r` 键或 **Preview Client** 悬浮菜单一键「冷重置状态」。

### 5. 分阶段实施与验收里程碑

1. **Milestone 1（契约统一与协议加固）**：在 `ironside-core` 统一 `.native()` 快照 DTO；修复 `crates/devtools/src/preview/` 矢量真正剥离去重、网卡严格绑定、Windows CSPRNG、心跳超时断连与 `debug_span!`/`debug_counter!` 宏替换；开放 `DebugModeGuard::live_buffer()`。
2. **Milestone 2（开发机端到端接线与热重载闭环）**：实现 `is dev --qr` 文件监听重启循环、回环 TCP 全双工 IPC、**Preview Relay** 统一托管 `DiscoveryRegistry`（聚合 Debug + Kernel MCP）、`AppController` 多视口无头驱动、`Daypulse` 示例、`IRONSIDE_DEV_RELOAD_STATE` 消费与 `--usb` 自动转发托管。
3. **Milestone 3（iOS 通用 `Preview Client` 真机闭环）**：在 `crates/ui` 落地默认关闭的 `preview-client` 特性与远端场景/资产 C-FFI；在 `platform-shells/ios/` 完成 `IronsidePreviewClient`（重命名自 `IronsidePreviewHost`）与 `GpuRenderer`、`IronsidePlatformViewHost`、IME/键盘/滚动/原生控件事件及 `sync_revision` 守卫的端到端接线，并在物理 iPhone 17 Pro 上实测扫码实时预览 `Daypulse`、保存不断连热刷新与 `is mcp` 联动验收。
4. **Milestone 4（Android 与 HarmonyOS 预览端对齐）**：复用同一套协议与 Rust `preview-client` 接缝，依次补齐 `platform-shells/android/` 与 `platform-shells/harmonyos/` 的 Debug-only 通用 **Preview Client** 并通过 `xtask audit` 生产零残留门禁。

## Considered Options

- **在移动端内置 JS/Lua 脚本引擎下发界面代码（仿 Expo Go）**：端侧本地执行零网络延迟。放弃原因：直接违背 ADR-0024 / ADR-0026 的纯原生零脚本红线，且割裂 Rust 类型系统与单一真源。
- **将 `KernelApp` 编译为 `wasm32-wasip2` 组件下发到手机端 `wasmtime` 沙箱执行**：支持离线本地执行。放弃原因：iOS 禁止 JIT 导致复杂业务与 120Hz 交互性能不足，且宿主机生态 crate 兼容性弱于原生编译。
- **开发机端离屏渲染像素并推送 H.264/WebRTC 视频流**：无需序列化 `RenderScene`。放弃原因：视频编码延迟与压缩伪影破坏视网膜字体与配色验收，且无法在手机端真实挂载 `.native()` 系统原生控件。
- **将预览帧协议提升进 `ironside-protocol`（Layer 4）或放入 `ironside-debug`（Layer 1）**：减少跨 crate 组织。放弃原因：破坏 `ironside-debug` 零依赖红线，也会让纯语义协议层 `ironside-protocol` 耦合开发态局域网流式传输细节。
- **镜像开发机桌面窗口或单视口等比缩放**：省去多视口无头运行器。放弃原因：桌面窗口尺寸与移动端安全区、DPI、Dynamic Type 和横竖屏状态天然冲突，无法多设备原生验收。

## 后果

- **好处**：开发者获得与 Expo Go 同等的「扫码即连、保存即看、不断连、保活状态」移动端纯原生迭代体验；人类真机预览与 AI Agent 的 `is observe` / `is mcp` / `Inspector` 共享同一条永不掉线的开发会话；100% 纯原生零 Web/JS，且受 `xtask audit` 门禁保证 Release 零残留。
- **代价**：需在 `ironside-core` 维护场景与统一 `.native()` 快照的序列化兼容性，在 `ironside-devtools` / `ironside-cli` 维护全双工 IPC 与资产去重水合逻辑，并在移动端维护一套 Debug-only 的 **Preview Client**。
- **风险**：弱 Wi-Fi 环境下高频跟手拖拽或 120Hz 惯性滚动可能存在轻微 RTT 体感，通过 `is dev --qr --usb` 自动有线转发（`< 1ms`）作为高精度手感验收路径，同时明确像素级端侧字形终验以 `is run` 真机 AOT 构建为准。
