# 0023: 跨平台宿主解耦、移动端坐标不变量、协议传输持久化与实证能力矩阵

## 状态

提议 - 2026-12-24。本 ADR 修订 ADR-0011（**Native View Island** 与 **AppController** 边界）、ADR-0014（Workspace 拓扑与分层红线）、ADR-0019（**Debug Mode** 与 **Inspector** 传输）与 ADR-0020（MCP `2026-07-28` 传输与治理）。

## 背景

对照 SDL3、Godot、Snapchat Valdi、WezTerm 与 `cargo-packager` 等一线跨端工程的实证审计，发现 Ironside 在平台解耦、移动端坐标、传输层持久化与治理真实性上存在五处结构性问题：

1. **移动端与鸿蒙链接被 `winit` 硬阻塞**：`ironside-ui` 无条件依赖 `ironside-platform`，而 `ironside-platform` 无条件强依赖 `winit`，导致 HarmonyOS 交叉链接无法完成，移动端产物也被拖入冗余桌面窗口依赖。
2. **移动端安全区与软键盘命中错位**：**AppController** 将 Safe Area 与软键盘避让以 `viewport_offset` 仅作用于 **SceneBuilder** 渲染平移，而触摸输入的 **Hit Test** 未扣除该偏移（且忽略右边缘安全区），导致刘海屏与软键盘弹起场景下视觉位置与触摸热区整体错位。
3. **分层红线漂移与文档四版本分裂**：根 `Cargo.toml` 将 `ironside-devtools` 标注在第 4 层（零横向依赖），但其实际依赖了 `ironside-protocol`、`ironside-render-terminal` 与 `ironside-widget` 三个第 4 层 crate；同时仓库 README、架构规则与官网文档在 Crate 数量（10/12/13 vs 16）、版本号、MCP 版本与未实现特性宣传上严重分裂。
4. **MCP HTTP 传输与 Windows 调试附着存在失真实现**：Streamable HTTP `POST /mcp` 每次请求新建临时 `McpServerAdapter` 导致订阅立即丢失并重复编译全部 JSON Schema，且缺少 `GET /mcp` SSE 推送流；`ironside-devtools` 在 Windows 上广播 Named Pipe 端点名却没有真实 Named Pipe 实现；**Debug Mode** 启用时无论是否附着 **Inspector** 或打开 F12 叠层都会每帧同步运行全树 `TreeDoctor` 诊断，直接污染帧率。
5. **脚手架与真实可用能力边界不清**：三端全局快捷键仅注册无回调、`NativeViewIsland` 三端未实现 `create_custom_view`、`xtask package` 仅生成目录骨架与 `BUILD_STEPS.txt`、三端移动薄壳未经历 CI 编译验证、且 `i18n` 仅支持英文三档复数，缺乏客观的能力实证分级。

## 决策

### 1. 将 `winit` 从 `ironside-platform` 拆入可选桌面 Feature

- `ironside-platform` 将 `winit` 及桌面事件循环绑定置于默认开启的 `winit-host` feature 之后；移动端（iOS/Android）、HarmonyOS 与无头目标关闭该 feature 即可编译出零桌面窗口依赖的平台公共契约与原生服务子集。
- `ironside-ui` 面向移动端的 `staticlib`/`cdylib` 构建组合（`--no-default-features --features bitmap` 或移动端专用组合）不再强制引入 `winit`、终端 TTY 或桌面剪贴板依赖，解除 HarmonyOS 与移动端的交叉链接阻塞，并补充通用业务 `KernelApp`/组件工厂 C-FFI 装配入口（取代仅暴露演示 Todo 工厂的限制）。

### 2. 移动端 Safe Area 与视口偏移单一坐标不变量（修订 ADR-0011）

- 确立严格不变量：**任一帧中任意像素的渲染位置与 **Hit Test** 逻辑坐标必须 1:1 对齐**。
- **AppController** 收到的四向 Safe Area Insets（`top`/`right`/`bottom`/`left`）统一作为根视口安全区约束注入 **Layout Engine**（而非仅平移画面并丢弃右边缘）；当软键盘避让或弹性过滚产生瞬时 `viewport_offset` 时，触摸指针注入链路必须在进入 **Hit Test** 前施加精确的逆平移变换。

### 3. 修正 Workspace 五层归属与文档单一真相源（修订 ADR-0014 / ADR-0019 / ADR-0020）

- `ironside-devtools` 正式归入**第 5 层（应用门面与工程工具层）**，与 `ironside-cli`、`ironside-ui`、`ironside-xtask` 并列，不再挂在第 4 层名下，从而严格恢复并守卫「第 4 层彼此零横向依赖」红线。
- `ironside-ui` 与 `ironside-plugins` 在跨端公开 ABI 与插件 UI 视图协议定型前维持 `publish = false`，明确外部开发者与 AI Agent 的已发布依赖边界（13 个可发布 crate）。
- 同步对齐根 `Cargo.toml`、`.agents/rules/ironside-architecture.md`、`README.md`、`README.zh-CN.md` 与 `apps/web/` 官网文档的 Crate 拓扑、版本号、MCP `2026-07-28` 口径，彻底移除官网中仓库不存在的 Slang / Ray Tracing 虚假描述，并由自动化测试守卫核心元数据一致性。

### 4. MCP `2026-07-28` 持久化传输与跨平台 Debug 附着对等（修订 ADR-0019 / ADR-0020）

- **Streamable HTTP 持久化**：HTTP 网关不再在每次 `POST /mcp` 时临时创建 `McpServerAdapter`，改为持有持久的共享适配器/会话表（复用已编译的 JSON Schema 缓存与资源订阅集），并补齐 `GET /mcp` SSE 服务端推送流与 `DELETE /mcp` 会话注销；同时修复 Stdio 传输层在静默等待期间无法主动 flush 资源更新通知的阻塞问题。
- **Windows Named Pipe 实装**：在 `ironside-devtools` 与 `ironside-protocol` 实现真实的 Windows Named Pipe 本地附着服务端与客户端，匹配发现文件广播的 `\\.\pipe\ironside-<pid>`，消除非 Unix 平台直接报错的缺口；同时将本地 Socket 会话升级为支持多请求/流式订阅连接。
- **按需诊断守卫性能**：**Debug Mode** 中 `TreeDoctor` 与全树快照发布改为仅在 F12 叠层可见或至少存在一个活跃 **Inspector** 附着会话时触发，避免仅开启 `debug` feature 就在正常运行时每帧同步克隆整棵树。
- **Inspector 能力补齐**：在只读 **Actor** 边界内新增受控帧像素截图捕获工具（复用无头渲染回读）供 AI Agent 执行视觉验证，并将 `--features debug` 与 macOS/Windows 全目标测试纳入 CI 门禁。

### 5. 实证驱动的跨平台能力矩阵（`FEATURE_MATRIX.md`）

- 借鉴 Snapchat Valdi 的工程治理模式，在仓库根目录维护唯一权威的 `FEATURE_MATRIX.md`，按平台（macOS / Windows / Linux X11 / Linux Wayland / Terminal / iOS / Android / HarmonyOS / WASM）与能力域逐项标注四档状态：`Verified`（CI 实测或真实构建通过）、`Partial`（有明确限制）、`Scaffold`（仅脚手架/模板，未经目标链编译）与 `Unsupported`。
- 建立诚实交付铁律：
  - 未接入事件回调的全局快捷键、未实现 `create_custom_view` 的自定义原生视图、仅生成清单目录的 `xtask package`、仅支持英文三档的 `i18n` 与彩条模拟媒体，在矩阵与文档中必须如实标明真实级别；
  - 桌面宿主优先把托盘/菜单事件循环、三端全局快捷键事件回调、桌面文件对话框异步化及基础桌面偏好（减弱动态效果/高对比度）闭环为 `Verified`；
  - 移动端/鸿蒙及安装包分发须以真实工具链构建闭环为唯一升级 `Verified` 条件，拒绝以空操作降级伪装支持。

## Considered Options

- **继续把 `winit` 留在 `ironside-platform` 默认必选依赖中，另建一套移动端专用 `ironside-platform-mobile` crate**：短期避免条件编译。放弃原因：会导致窗口、输入、无障碍、剪贴板等平台抽象类型在桌面与移动之间分裂成两套不兼容 trait，违背单一 `Platform Host` 抽象原则；采用 feature 门控能保持单一类型契约同时零成本剔除桌面依赖。
- **将 `ironside-devtools` 拆掉对 `ironside-widget` / `ironside-render-terminal` 的依赖以强行留在第 4 层**：可维持第 4 层身份，但 `ironside-inspector` 本身按 ADR-0019 决策 8 就是用 Ironside 控件与终端渲染器自举实现的工具，归入第 5 层更真实、更简单且不破坏第 4 层零横向依赖规则。
- **在缺乏本地 iOS/Android/HarmonyOS SDK 环境下继续扩写三端原生特性代码**：没有真机与 CI 编译验证只会累积更多无法链接的模板债；通过 `FEATURE_MATRIX.md` 诚实分级并先攻克 `winit` 解耦、坐标不变量与可运行桌面闭环，投入产出比更高。

## 后果

- **好处**：解除鸿蒙与移动端交叉链接的结构性阻塞；根除移动端安全区/软键盘点偏 Bug；恢复五层零横向依赖架构纯洁性；让 MCP HTTP 订阅与 Windows 调试附着真正可用；建立防漂移的跨平台真实能力账本。
- **代价**：`ironside-platform` 与 `ironside-ui` 需要细化 `cfg(feature = "winit-host")` 条件编译并在 CI 增加 `--no-default-features` 交叉校验；Windows Named Pipe 需要新增平台条件编译代码并通过 `x86_64-pc-windows-msvc` 交叉 clippy；HTTP MCP 网关需要引入会话超时与内存上限防止订阅泄漏。
- **风险**：从 `ironside-platform` 拆分 `winit-host` feature 时，若上游 crate 或外部示例使用了 `--no-default-features` 可能导致编译条件遗漏，需在 CI 矩阵显式覆盖桌面默认特性与无 `winit-host` 最小特性两种构建组合。
