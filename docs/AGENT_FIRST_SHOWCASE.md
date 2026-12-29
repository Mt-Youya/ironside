# Ironside Agent-First 原生样板指南（3 条命令快速体验）

Ironside 面向**人类**与 **AI Agent** 双主体设计：纯原生 GPU / Terminal TUI 渲染（零 HTML / DOM / WebView）与无头确定性 **Agent Kernel** 共享同一套 **Semantic Tree**、单调递增的 **Revision**、**EditLease** 软性编辑租约、Default-Deny **Capability** 权限策略、内联 **Approval** 审批流以及可离线时间旅行重放的 NDJSON **Action Log**。

本文通过两个仓内官方旗舰样板——桌面协同工作台 **`workspace-pilot`** 与跨端触感追踪应用 **`daypulse`**——用 **3 条命令**带你完整体验这套差异化架构。

> **一键 60 秒全自动终端演示（零外部依赖）**：
> 如果你想在终端里一次性自动跑通「JSON Schema Draft 2020-12 `Semantic Tree` 观测 → MCP `2026-07-28` 握手/工具发现/类型化 Action 调用 → Default-Deny `Capability` / `Approval` 高危拦截 → NDJSON `Action Log` 确定性时间旅行回放」，直接运行：
>
> ```bash
> bash scripts/demo-agent-first.sh
> ```

---

## 快速体验：3 条命令走通完整能力

### 第 1 步：启动纯原生 GPU 工作台与 Terminal TUI 同步视角

运行 `workspace-pilot` 默认（或显式 `--gpu`）即可拉起纯原生 GPU 窗口，包含可拖拽分屏 **`DockWorkspace`**、流式 **`StreamingMarkdownView`**（内置粗体/斜体/代码/删除线原生 `DrawCall::RichText` 排版与内联审批卡片）、真实源码全文检索、以及底部实时 `Revision` / `EditLease` 治理状态栏：

```bash
# 1a. 启动纯原生 GPU 桌面工作台（--gpu 为默认模式；在无显示服务的 CI/终端中可加 IRONSIDE_HEADLESS=1 做无头冒烟）
cargo run -p ironside-ui --example workspace-pilot --locked -- --gpu

# 无头冒烟验证（无需弹窗，立即输出 draw calls / RichText 数量与当前 Revision）
IRONSIDE_HEADLESS=1 cargo run -p ironside-ui --example workspace-pilot --locked -- --root crates/core --gpu

# 1b. 同一个 KernelApp 切换至 Terminal TUI 渲染面（顶部 RichText 状态条同步展示 Revision / EditLease / Pending）
cargo run -p ironside-ui --example workspace-pilot --locked -- --terminal
```

若希望同时体验移动/桌面统一内核样板 **Daypulse**（原生 `RichText` AI Co-Pilot 洞察卡、10,000+ 变高虚拟化 Archive、FLIP 重排动画与实时人机 `Action Log` 活动流）：

```bash
cargo run -p ironside-ui --example daypulse --locked
```

---

### 第 2 步：接入任意支持 MCP `2026-07-28` 的 AI 客户端

Ironside 通过 `ironside-protocol` 原生实现 **MCP `2026-07-28`**（同时向下兼容 `2025-11-25` / `2025-06-18` / `2025-03-26`）。你可以用两种方式接入 Claude Code、Cursor、Codex 等 AI 客户端：

```bash
# 2a. 直接以标准 MCP 2026-07-28 stdio 服务端暴露 workspace-pilot 的 KernelApp
cargo run -p ironside-ui --example workspace-pilot --locked -- --root crates/core --mcp-stdio

# 2b. 或启动统一的 Ironside 开发者 MCP 服务端（is mcp，提供 14 个核心工具与本地调试附着）
cargo run -p ironside-cli --locked -- mcp --transport stdio
```

#### 客户端 MCP 配置示例（`mcp.json` / Claude / Cursor / Codex）

先编译示例二进制，再指向 `target/debug/examples/workspace-pilot`（启动零延迟）：

```bash
cargo build -p ironside-ui --example workspace-pilot --locked
```

```json
{
  "mcpServers": {
    "ironside-workspace-pilot": {
      "command": "./target/debug/examples/workspace-pilot",
      "args": ["--root", ".", "--mcp-stdio"]
    },
    "ironside-dev": {
      "command": "./target/debug/is",
      "args": ["mcp", "--transport", "stdio"]
    }
  }
}
```

#### 一行命令行实测 MCP `2026-07-28` 握手、工具发现与高危拦截

```bash
printf '%s\n%s\n%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"pilot.queue_cleanup","arguments":{"path":"target"}}}' \
  '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"pilot.execute_cleanup","arguments":{"reason":"demo cleanup"}}}' \
  | ./target/debug/examples/workspace-pilot --root crates/core --mcp-stdio
```

你会看到：
- `id: 1` 返回 `"protocolVersion": "2026-07-28"`；
- `id: 2` 返回全部带 JSON Schema Draft 2020-12 契约的 `pilot.*` 工具，`pilot.execute_cleanup` 明确标注 `"destructiveHint": true`；
- `id: 3`（`ActionRisk::Write`）立即应用并返回 `"state": "applied", "revision": 1`；
- `id: 4`（`ActionRisk::Destructive`）被 Default-Deny 策略自动拦截并返回 `"_meta": { "pendingApproval": true }` 与 `"state": "pending_approval"`，绝不静默执行。

---

### 第 3 步：观察统一治理与 NDJSON 确定性时间旅行回放

#### 3.1 在工作台内完整观察人机协同治理流

在 `workspace-pilot` GPU 工作台中，你可以直接亲手验证以下核心原语：

| 机制 | 在 `workspace-pilot` 中的直观体验 | 在 `daypulse` 中的直观体验 |
| :--- | :--- | :--- |
| **统一 `Revision`** | 人类交互与 MCP Agent `tools/call` 共享同一单调 `rev #N`，实时展示在底部原生 `RichText` 状态栏与右侧计划书标题 | Today / WeeklyRecap 顶部原生 `RichText` AI Co-Pilot 洞察卡展示等宽 `rev #N` 与人机操作计数 |
| **`EditLease` 租约保护** | 点击底部「锁定 EditLease」锁定 `pilot/cleanup`，外部 AI Agent 对该目标发起写入会收到 `ERR_LEASE_CONFLICT`（`-32005`），释放后恢复提案 | 共享 `KernelHandle` 焦点编辑租约机制保证人工编辑不被并发覆盖 |
| **Default-Deny `Capability`** | 未授权 `Actor`（如未授权 `Plugin`）调用 `pilot.*` 被直接拒绝（`ERR_PERMISSION_DENIED`），`Revision` 保持不变 | 仅允许 Agent 执行白名单 `daypulse.*` 写操作，破坏性导出强制审批 |
| **内联 `Approval` 审批** | Agent 发起 `pilot.execute_cleanup` 后，右侧 `StreamingMarkdownView` 的 `[[slot:inline_approval]]` 槽位直接浮现内联「批准执行 / 拒绝」卡片，人类批准瞬间推进 `Revision` 并同步刷新 `RenderScene` 与 Terminal TUI | Agent 发起 `daypulse.export_archive` 后，Today / WeeklyRecap 实时活动流内直接浮现 `APPROVAL REQUIRED` 审批横幅与一键 `✓ Approve` |
| **原生 `DrawCall::RichText`** | 计划书行内 `**粗体**`、`*斜体*`、`` `等宽代码` ``、`~~删除线旧策略~~` 与语法高亮代码块全部直出原生 `DrawCall::RichText` | 洞察卡混合呈现彩色徽标、粗体指标、等宽 `rev #N` 与删除线旧目标对比（`~~6h~~ → **8h**`） |

#### 3.2 导出并执行 NDJSON 确定性时间旅行回放

从 `--mcp-stdio` 会话通过 MCP 资源 `ironside://action-log/ndjson` 导出审计日志，直接喂给 `--replay -`（或 `--replay <file.ndjson>` / `--replay @<file.ndjson>`）即可在全新无头内核中逐条确定性重放并重建完全一致的 `Revision` 与 `Semantic Tree`：

```bash
printf '%s\n%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"pilot.queue_cleanup","arguments":{"path":"target"}}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"pilot.execute_cleanup","arguments":{"reason":"demo cleanup"}}}' \
  '{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"ironside://action-log/ndjson"}}' \
  | ./target/debug/examples/workspace-pilot --root crates/core --mcp-stdio \
  | python3 -c 'import sys,json; lines=[json.loads(l) for l in sys.stdin if l.strip()]; print(lines[-1]["result"]["contents"][0]["text"], end="")' \
  | ./target/debug/examples/workspace-pilot --root crates/core --replay -
```

典型输出：

```text
Workspace Pilot Deterministic Time-Travel Replay (2 entries)
  #1   [r0 -> r1] Agent:mcp-workspace-pilot · pilot.queue_cleanup -> applied
  #2   [r1 -> r1] Agent:mcp-workspace-pilot · pilot.execute_cleanup -> pending_approval(#1)
Final state: rev #1 · 36 semantic nodes · pending_approvals=1 · executed_cleanups=0
```

在 `workspace-pilot` GPU 界面中，也可直接点击右侧面板或底部状态栏的「**校验 NDJSON 回放**」按钮，实时校验离线重放后的 `Revision` 与 `Semantic Tree` 与线上内核 100% 逐字段一致。

---

## 自动化端到端验证命令

以下集成测试套件覆盖本指南展示的全部链路（MCP `2026-07-28`、`EditLease`、`PendingApproval`、人类 UI 内联审批、`DrawCall::RichText` 与 NDJSON 逐字段回放一致性）：

```bash
# 运行 Daypulse 与 Workspace Pilot 双旗舰端到端集成测试
cargo test -p ironside-ui --test daypulse_unified_human_agent --test workspace_pilot_e2e --locked

# 运行 Daypulse 单元测试与 workspace-pilot 示例内测
cargo test -p ironside-ui --lib flagship --example workspace-pilot --locked
```
