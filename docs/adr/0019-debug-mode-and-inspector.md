# 0019: Debug Mode、零残留剔除与 Inspector

## 状态

提议 - 2026-12-18。来源：grilling 会话 Q1–Q20 全部按推荐方案确认，Q2 选 (a)，Q5 改为可发布。

## 背景

开发者在调试 Ironside 应用时，除 **Agent Kernel** 外的各层都看不到内部过程：**Signal** 写入触发了哪些 **Effect**、哪些 **Widget** 被差分重建、布局耗时多少、**Hit Test** 命中了谁、一帧在各阶段各花了多久。现有的 `KernelTraceObserver` 与 `ironside-protocol` 的 `otel` feature 只覆盖内核与协议边界，而且按合规要求脱敏，不适合本地排障。

约束有三条：

1. `ironside-reactivity` 位于第 1 层，不能依赖 `ironside-core`，因此诊断协议不能只放在 core。
2. 用户要求正式发布的构建产物中不残留任何调试代码。
3. 用户要求调试工具本身发布到 crates.io，让框架使用者也能用。

## 决策

### 1. 新增第 1 层零依赖 crate `ironside-debug`

承载 **Debug Event** 数据模型、层与环节标识、**Debug Sink** trait、线程本地有界环形缓冲与埋点宏。零外部依赖、零内部依赖，地位与 `ironside-reactivity` 并列。

- 其余各层对 `ironside-debug` 的依赖均为**可选**，只由各自默认关闭的 `debug` feature 引入。
- `ironside-reactivity` 的口径修订为：默认零依赖；开启 `debug` 时仅依赖 `ironside-debug`。ADR-002 的独立分发承诺不受影响。
- 不选「core 定义 + reactivity 本地钩子转接」，因为那样第 1 层会出现两套事件模型；也不选「reactivity 不埋点」，因为依赖追踪恰恰是最难调试的部分。
- 命名避开 `diagnostics`：`Diagnostic` 已专指 Trace Context 校验告警（`TraceDiagnostic`）。

### 2. 零残留剔除

所有埋点只能通过 `ironside-debug` 提供的宏书写。宏只在 `feature = "debug"` **且** `debug_assertions` 同时成立时展开，否则展开为空，不求值参数。release profile 下即使误开 feature 也会被剔除。

Cargo feature 无法随 profile 自动切换，所以「dev 开、release 关」由 `debug_assertions` 保证，而不是靠 feature 默认值。

发布到 crates.io 的源码中存在宏调用点是可接受的，承诺的范围是**用户 release 产物**：没有埋点代码、没有调试字符串、不链接 `ironside-debug`。由 xtask 门禁对 release 产物做符号与字符串扫描来守卫。

### 3. 事件模型独立于 OpenTelemetry

**Debug Event** 是独立的轻量模型，可携带未脱敏的本地细节（组件名、样式值、文本内容）。OpenTelemetry 和 `tracing` 只作为可选的 **Debug Sink** 桥接。

不把 OTel Span 当作唯一真源，原因有两个：OTel 位于第 4 层并要求脱敏，第 1–3 层无法依赖它；而本地调试需要的正是脱敏会去掉的内容。

### 4. 投递模型

埋点处只做一次线程本地、无锁的有界环形缓冲写入，不做格式化。默认容量 64K 条，写满后丢弃最旧的事件并累计丢弃计数。每帧由宿主统一排空缓冲，分发给已注册的 **Debug Sink**。

### 5. Inspector 是只读 Actor，经 MCP 附着

**Inspector** 不使用私有调试通道。它以 `Actor::Inspector` 身份，经 **Protocol Adapter** 的 MCP resources/tools 附着：

- 内核为该 Actor 固定授予只观测的 **Capability**：可读 **Semantic Tree**、**Action Log**、**Debug Event** 流，一律拒绝它发起 **Action**。
- 唯一例外是「在原应用中高亮节点」，它走 devtools 专用工具，不进入 **Action** 管线，也不推进 **Revision**。
- 这些资源与工具放在 `ironside-protocol` 默认关闭的 `devtools` feature 后面。AI Agent 与 **Inspector** 共享同一套调试能力。

### 6. 本机附着传输与发现

进入 **Debug Mode** 的桌面应用自动开启一个本机 MCP 端点，并写入一份发现文件，内容包括 pid、应用名和端点：

- macOS / Linux：Unix socket。
- Windows：新增 named pipe 传输，因为当前 MCP 只有 stdio 与 Unix socket。

不使用 TCP，也不引入 tokio。wasm 与移动端只支持本地 **Debug Sink**，不支持附着。

### 7. 时间旅行在 Inspector 侧回放

**Inspector** 把 **Action Log** 回放到自己持有的一份无头 **Agent Kernel** 副本中，按 **Revision** 拖动查看。运行中的应用完全不受影响，因为回退它会破坏 **Approval** 与 **EditLease** 语义。粒度到 **Revision** 加 **Debug Event**，不做逐像素帧回放。

### 8. 新增第 5 层可发布 crate `ironside-devtools`

同时提供库与二进制：

- **库**：终端美化 **Debug Sink**、`.ironside-trace` NDJSON 录制与读取、Chrome Trace Event JSON 导出（Perfetto 与 `chrome://tracing` 均可打开）。
- **二进制**：`ironside-inspector`，可通过 `cargo install ironside-devtools` 安装。先做 TUI 版，后做 GPU 窗口版，界面用 Ironside 自身实现。

`ironside-devtools` 要发布，因此**只能依赖已发布的 crate**，不能依赖 `ironside-ui`（`publish = false`）。

`ironside-devtools` 同时承接用户侧的 Debug Mode 装配入口：注册 **Debug Sink**、每帧排空缓冲、开启附着端点、写入发现文件，并提供 F12 叠层数据。用户只需在 dev 依赖中开启 `ironside-devtools/debug`。`ironside-ui` 保持不发布，它的 `DesktopHost` 只是这个入口的一个调用方，仓库内示例与外部用户走同一条路径。曾考虑把 `ironside-ui` 改为可发布，但这会把整个门面层的 API 稳定性承诺一并带上，代价过大，因此未采用。

### 9. F12 调试叠层

由宿主通过 ADR-0017 的 overlay stack 绘制：FPS、布局盒边框、重绘闪烁。各渲染后端不新增依赖，只上报 **Debug Event**。

### 10. 拓扑变化

Workspace 由 13 个 crate 变为 15 个，crates.io 发布集合由 10 个变为 12 个。本 ADR 修订 ADR-0014 的拓扑清单与 ADR-002 的「零依赖」措辞。

## 后果

- 好处：每层都有可观测的环节，release 产物零残留，**Inspector** 复用 agent-first 协议面，并可以被 AI Agent 直接使用。
- 代价：各 crate 都要维护一个 `debug` feature，CI 矩阵要覆盖开启 `debug` 的组合；Windows named pipe 是新增的平台代码，需要交叉 clippy。
- 风险：埋点宏如果在关闭时仍然求值参数，就会破坏零残留承诺，因此必须由 release 产物扫描门禁兜底。
