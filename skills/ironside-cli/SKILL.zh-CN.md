[English](SKILL.md) | **简体中文**

# `is`（Ironside CLI）AI Agent 操作指南

`is` 是 Ironside 的人类与 AI Agent 优先 CLI。AI Agent 调用时**始终传入全局标志 `--json`**，以获得符合 JSON Schema Draft 2020-12 契约的机器可读 `stdout` 信封（所有诊断与错误提示均严格输出至 `stderr`）。

确定性退出码契约：`0` 成功、`1` 内部或传输错误、`2` 用法或 Schema 契约错误、`3` 权限拒绝（`Capability`）、`4` 乐观并发或租约冲突（`Revision`/`EditLease`）、`5` 等待人工审批（`Approval` 挂起）。

## 1. 验证安装与 Shell 别名冲突检查

```bash
command -v is
type -a is
```

- 若 `type -a is` 显示个人别名，请使用 `command is --version` 或绝对路径调用。
- 尚未安装时，在仓库根目录执行 `cargo install --path crates/cli --locked`。

## 2. 首条诊断命令（离线可用、无鉴权）

```bash
is --json doctor
```

可通过 `--discovery-dir <path>` 或 `IRONSIDE_DISCOVERY_DIR` 覆盖默认发现目录。

## 3. 发现与解析运行中的 Debug Mode 应用

```bash
is --json apps list --prune
is --json apps resolve <pid-or-name>
```

## 4. 安全只读路径（优先使用）

```bash
# 离线 JSON Schema Draft 2020-12 契约工具
is --json schema list
is --json schema export <SchemaName> [--out <file>]
is --json schema validate <SchemaName> <file-or-stdin->

# 离线 Trace 与只读 Action Log 回放
is --json trace summary <file.ironside-trace>
is --json trace export <file.ironside-trace> --out <perfetto.json>
is --json trace replay <action-log.ndjson> [--revision <n>]

# 在线观测 Semantic Tree 与列出授权 Action
is --json observe [--pid <pid> | --endpoint <path>] [--key <semantic-key>] [--offset <n>] [--limit <n>] [--full]
is --json actions [--pid <pid> | --endpoint <path>]
```

## 5. 受控写路径（先 `--dry-run`，再附带 `--expected-revision`）

```bash
is --json invoke <action> --params '<json>' [--target <semantic-key>] [--expected-revision <n>] --dry-run
is --json invoke <action> --params '<json>' [--target <semantic-key>] [--expected-revision <n>]
```

若返回退出码 `5`（`Approval` 挂起），不要盲目重试，向用户汇报审批单 ID 等待裁决。

## 6. 开发者 MCP `2026-07-28` 服务端

```bash
is mcp
is mcp --transport http --bind 127.0.0.1:7788
```

## 7. 原始逃生舱（Raw JSON-RPC 2.0）

```bash
is --json rpc <method> [--params '<json>'] [--pid <pid> | --endpoint <path>]
```

## 8. 禁做红线

- **未经用户明确确认，严禁执行破坏性 `invoke`** 或任何**具有写入副作用的 `rpc`** 调用。
- 状态修改前**必须先执行 `--dry-run`** 并携带 `--expected-revision`。
- 程序解析必须使用 `--json`；`is mcp`（`stdio`）模式严禁向 `stdout` 写入额外输出。

## 9. 可直接复制运行的命令示例

```bash
# 示例 1：离线体检并导出 SemanticTree Schema
is --json doctor && is --json schema export SemanticTree --out /tmp/semantic-tree.schema.json

# 示例 2：清理失效应用、分页观测子树并列出授权 Action
is --json apps list --prune
is --json observe --key todo/list --offset 0 --limit 20
is --json actions

# 示例 3：安全预演 Action 与只读时间旅行回放
is --json invoke todo.add --params '{"title":"Review PR #42"}' --expected-revision 3 --dry-run
is --json trace replay ./session.action-log.ndjson --revision 3
```
