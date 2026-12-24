# ironside-cli（`is`）

[English](README.md) | **简体中文**

面向人类与 AI Agent 双主体的 [Ironside](https://github.com/yundu-ai/ironside) 统一纯 Rust CLI（二进制名 `is`）与 MCP `2026-07-28` 开发者服务端（ADR-0020）。

## 安装

```bash
cargo install --path crates/cli --locked
command -v is
```

> 提示：若个人 Shell 配置中存在同名 `is` 别名，可通过 `type -a is` 排查。

## 命令面（遵循 `clig.dev`）

- `is doctor [--json]` — 离线自检工具链、协议版本、核心 Schema 与本地发现目录
- `is apps list [--prune] [--json]` / `is apps resolve <query> [--json]` — 发现与解析运行中的 Debug Mode 应用
- `is observe [--pid <id> | --endpoint <path>] [--key <k>] [--offset N] [--limit N] [--full] [--json]` — 观测语义树
- `is actions [--pid <id> | --endpoint <path>] [--json]` — 列出已授权动作与 Draft 2020-12 参数契约
- `is invoke <action> [--params <json>] [--target <key>] [--expected-revision <n>] [--dry-run] [--json]` — 调用类型化动作
- `is schema list|export|validate [--json]` — 离线列出、导出与校验全部核心 JSON Schema Draft 2020-12 契约
- `is trace summary|export|replay [--json]` — `.ironside-trace` 汇总、Perfetto 导出与只读 Action Log 回放
- `is rpc <method> [--params <json>] [--pid <id> | --endpoint <path>] [--json]` — 原始 JSON-RPC 2.0 / MCP 逃生舱
- `is mcp [--transport stdio|http] [--bind 127.0.0.1:7788]` — 启动无状态 MCP `2026-07-28` 开发者服务端
- `is completions <bash|zsh|fish|powershell>` — 生成 Shell 自动补全脚本

## 许可证

Apache License 2.0
