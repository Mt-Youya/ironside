# 0020: Agent Skills、统一 `is` CLI 与 MCP `2026-07-28` 协议升级

## 状态

已接受 - 2026-12-24。已完成 7 个垂直切片工单实施与全量协议/跨平台/WASM 门禁验证。

## 背景

Ironside 是面向人类与 AI Agent 双主体的 Rust-first 跨平台框架。截至 ADR-0019，仓库已在运行期具备 `AgentKernel`、`Semantic Tree`、JSON Schema Draft 2020-12 契约校验、无头 CLI 适配器、MCP 适配器与 `ironside-inspector`，但在外部开发者与 AI Agent 接入体验上存在三处明显断层：

1. **缺少开放标准的 Agent Skills**：仓库仅在 `.agents/rules/` 放置了仓库内部规则，缺少遵循 [Agent Skills Specification](https://agentskills.io/specification) 的公开 `skills/` 目录，外部开发者与 Agent 无法通过 `npx skills add` 一键获取 Ironside 开发、CLI 使用与协议调试技能。
2. **CLI 入口分散且缺少统一工具链命令**：当前存在 `ironside-protocol` 无头库适配器（无独立二进制）、`ironside-inspector`（仅调试）和 `xtask`（仅仓库发版/打包）三套入口，缺少一个短命令名、全面遵循 [clig.dev](https://clig.dev/) 规范的统一可安装 CLI。
3. **MCP 协议停留在旧版 `2025-03-26`**：`crates/protocol/src/mcp` 仍依赖有状态 `initialize` 握手，尚未升级至无状态核心的 [MCP `2026-07-28`](https://modelcontextprotocol.io/specification/2026-07-28)（`server/discover`、per-request `_meta` 版本声明、`-32022` 版本错误、Streamable HTTP 路由头与工具 `annotations`/`structuredContent`），也缺少面向框架开发者的开箱即用 MCP Server。

约束条件：

- 严格遵守 ADR-0014 / ADR-0019 确立的五层单向依赖与单文件 ≤ 500 行红线。
- 保持 Rust-first 零 Web/Node/Python 运行时依赖原则，CLI 与 MCP Server 统一由纯 Rust 二进制交付。
- 新增可发布 crate 只能依赖已发布 crate，严禁反向依赖 `ironside-ui`（`publish = false`）。
- 对旧版 MCP `2025-03-26` 客户端保持平滑向后兼容，避免破坏既有接入方。

## 决策

### 1. 升级 `ironside-protocol` 的 MCP 适配器至 `2026-07-28`（双时代兼容）

在 `crates/protocol/src/mcp/` 中将默认规范基线升级至 **`2026-07-28`**，同时兼容 **`2025-03-26`**：

- **版本常量与协商**：
  - `MCP_PROTOCOL_VERSION = "2026-07-28"`（主版本）。
  - `MCP_LEGACY_PROTOCOL_VERSION = "2025-03-26"` 与 `MCP_SUPPORTED_PROTOCOL_VERSIONS = ["2026-07-28", "2025-03-26"]`。
  - 每个请求可从 `params._meta["io.modelcontextprotocol/protocolVersion"]`（或 HTTP `MCP-Protocol-Version` header）声明版本；遇到不支持版本时返回标准 JSON-RPC 错误码 **`-32022`**（`UnsupportedProtocolVersionError`）及 `data.supportedVersions`。
- **无状态核心 + `server/discover`**：
  - 移除「必须先完成 `initialize` 握手」的状态前置约束，允许客户端直接发起自描述的 `tools/list`、`tools/call`、`resources/list`、`resources/read` 等请求。
  - 新增 `server/discover` RPC 方法，返回 `resultType: "complete"`、`supportedVersions`、`capabilities`（含 `tools`、`resources`、`extensions`）、`_meta["io.modelcontextprotocol/serverInfo"]`、`instructions`、`ttlMs` 与 `cacheScope`。
  - 保留 `initialize` 方法用于向后兼容 `2025-03-26` 客户端。
- **工具契约增强**：
  - 所有工具声明补齐 `annotations`（`readOnlyHint`、`destructiveHint`、`idempotentHint`、`openWorldHint`）与 `outputSchema`，工具返回同时提供文本内容与 `structuredContent`。
- **Streamable HTTP 传输（挂载于 `http` feature）**：
  - 新增无状态 `/mcp` POST 端点，支持 `MCP-Protocol-Version`、`Mcp-Method`、`Mcp-Name` 路由与版本头；对可缓存的 `server/discover`、`tools/list`、`resources/list` 输出标准缓存响应头。

### 2. 按 `clig.dev` 补齐 `ironside-protocol` 无头 CLI 契约

- 在 `crates/protocol/src/cli` 新增 `doctor` 子命令（输出内核/协议版本、支持模式、Schema 校验可用性，无外部依赖也能返回成功状态）。
- 统一尊重 `NO_COLOR`、`CLICOLOR` 与 TTY 检测；保持 `stdout` 仅输出数据、`stderr` 输出诊断/进度；错误消息附带可执行的下一步建议命令。
- 保持 `CliJsonEnvelope` 受 JSON Schema Draft 2020-12 约束与确定性退出码 `0..=5`。

### 3. 新增第 5 层可发布 crate `crates/cli`（包名 `ironside-cli`，二进制名 `is`）

为降低人类与 AI Agent 的日常调用成本，主二进制命名为 **`is`**（经检查在标准 POSIX / macOS / Linux PATH 中无内置命令冲突；若个别用户 Shell 存在自定义 alias，可在文档中提供 `alias` 或全名封装建议）：

- **定位与依赖**：位于第 5 层，`publish = true`（可通过 `cargo install ironside-cli` 安装），仅依赖已发布的 `ironside-core`、`ironside-kernel`、`ironside-protocol`、`ironside-devtools` 及 `clap`/`serde_json`。不依赖 `ironside-ui`。
- **统一命令面（遵循 `clig.dev` 与可组合 Agent CLI 模式）**：
  - `is doctor [--json]`：检查环境、Rust/WASM 工具链、协议版本、本机已发现的 Debug Mode 应用与发现目录状态。
  - `is apps list [--prune] [--json]` / `is apps resolve <query> [--json]`：发现与解析运行中的 Ironside 应用（返回稳定 PID 与端点）。
  - `is observe [--pid <id> | --endpoint <path>] [--key <k>] [--offset N] [--limit N] [--full] [--json]`：附着并观测语义树。
  - `is actions [--pid <id> | --endpoint <path>] [--json]`：查询已授权 Action 与 Draft 2020-12 Schema。
  - `is invoke <action> [--params <json>] [--target <key>] [--expected-revision <n>] [--dry-run] [--json]`：调用类型化 Action。
  - `is schema list|export|validate [--json]`：离线列出、导出并校验全部核心 JSON Schema Draft 2020-12 契约。
  - `is trace summary|export|replay [--json]`：复用 `ironside-devtools` 提供 `.ironside-trace` 分析、Perfetto 导出与只读 Revision 时间旅行回放。
  - `is mcp [--transport stdio|http] [--bind <addr>] [--pid <id> | --endpoint <path>]`：启动统一的 Ironside MCP `2026-07-28` 服务端。
  - `is rpc <method> [--params <json>] [--pid <id> | --endpoint <path>] [--json]`：原始 JSON-RPC 2.0 / MCP 逃生舱。
  - `is completions <shell>`：生成 Shell 自动补全脚本。
- **内置 MCP Server（`is mcp`）**：
  - 统一采用 `ironside_<action>_<resource>` 工具命名（snake_case + 服务前缀），支持 `response_format`（`json` / `markdown`）、分页（`limit` / `offset` / `has_more`）与 `annotations`。
  - 同时提供**离线工具**（Schema 查询/校验、语义族速查、Doctor、Trace 汇总）与**在线附着工具**（发现运行中 App、观测语义树、列出/调用 Action、回放 Action Log）。
  - 默认 `stdio` 传输（`stdout` 严禁混入日志，日志全走 `stderr`），可选 `--transport http` 提供无状态 Streamable HTTP。

### 4. 在仓库根目录新增符合 `agentskills.io/specification` 的公开 `skills/`

在仓库根目录建立 `skills/` 目录（供 `npx skills add yundu-ai/ironside` 直接发现与安装），首批交付 3 个独立技能，严格遵循渐进披露原则（`SKILL.md` 控制在 500 行以内，参考材料下沉至 `references/`）：

1. **`skills/ironside/`**：面向使用 Ironside 开发跨平台应用的 AI Agent（`KernelApp`、Semantic Tree、Widget/声明式宏、五层单向架构、质量门禁）。
2. **`skills/ironside-cli/`**：`is` CLI 伴生技能，按推荐执行顺序（安装检查 → `is --json doctor` → `is apps list` → 只读观测/Schema/Trace → 安全写操作 → `is rpc` 逃生舱 → 禁做红线 → 3 个可复制示例）编写。
3. **`skills/ironside-protocol/`**：协议与调试专项技能（MCP `2026-07-28` 无状态接入、`server/discover`、JSON Schema Draft 2020-12 校验、HTTP/SSE 网关、Trace/Time-Travel 调试）。

同时在 CI / 测试中增加自动化校验脚本或测试，验证每个 `skills/<name>/SKILL.md` 的 YAML frontmatter（`name` 与目录名一致、字符集与长度合规、`description` 非空且 ≤ 1024 字符、`license` 字段完整）。

### 5. 拓扑变化

Workspace 由 15 个 crate 变为 **16 个**，crates.io 发布集合由 12 个变为 **13 个**（新增第 5 层 `crates/cli` / `ironside-cli`）。本 ADR 修订 ADR-0014 与 ADR-0019 的拓扑清单，并更新 `crates/xtask` 发版清单与 `.agents/rules/ironside-architecture.md`。

## Considered Options

- **将 MCP Server 独立为 TypeScript 包（`@modelcontextprotocol/server` v2）**：生态 SDK 成熟，但会迫使纯 Rust 框架的用户额外安装 Node.js 运行时，且无法零拷贝复用 `ironside-core`、`ironside-protocol` 与 `ironside-devtools` 的强类型 Schema 与本地端点发现逻辑。因此放弃，采用纯 Rust 统一二进制。
- **继续沿用长命令名 `ironside`**：辨识度高但高频交互与 Agent 拼装命令冗长；按用户建议采用 `is` 作为主命令名，同时在 crate 名称上保留 `ironside-cli` 避免 crates.io 命名冲突。
- **直接废弃 MCP `2025-03-26` 不做兼容**：实现更简单，但会立刻破坏尚停留在旧版握手的本地 MCP 客户端与既有集成测试。因此采用双时代兼容策略，默认 `2026-07-28`，兼容 `2025-03-26`。

## 后果

- **好处**：Ironside 首次形成「开放标准 Skills + 短命令统一 CLI（`is`）+ 无状态 MCP `2026-07-28` Server」三位一体的 Agent-First 开发者生态，且保持纯 Rust 零外部运行时依赖。
- **代价**：`ironside-protocol` 需同时维护 `2026-07-28` 与 `2025-03-26` 两条协议回归测试矩阵；`crates/cli` 纳入 workspace 与发版门禁后需通过跨平台 clippy 检查。
- **风险**：命令名 `is` 较短，个别用户的个人 Shell 配置中可能已有自定义 alias，需在 README 与 `ironside-cli` Skill 中明确提示 `command -v is` 检查与覆盖方式。
