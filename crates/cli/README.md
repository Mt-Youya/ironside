# ironside-cli (`is`)

[English](README.md) | [简体中文](README.zh-CN.md)

Unified human- and AI-Agent-first CLI (`is`) and MCP `2026-07-28` developer server for [Ironside](https://github.com/yundu-ai/ironside) (ADR-0020).

## Install

```bash
cargo install --path crates/cli --locked
command -v is
```

> Note: Check `type -a is` if your shell defines a personal alias named `is`.

## Command Surface (`clig.dev`)

- `is doctor [--json]` — Offline environment, protocol version, schema count, and discovery check
- `is apps list [--prune] [--json]` / `is apps resolve <query> [--json]` — Discover and resolve live Debug Mode apps
- `is observe [--pid <id> | --endpoint <path>] [--key <k>] [--offset N] [--limit N] [--full] [--json]` — Observe the Semantic Tree
- `is actions [--pid <id> | --endpoint <path>] [--json]` — List authorized Actions and Draft 2020-12 schemas
- `is invoke <action> [--params <json>] [--target <key>] [--expected-revision <n>] [--dry-run] [--json]` — Invoke typed Actions
- `is schema list|export|validate [--json]` — Offline JSON Schema Draft 2020-12 utilities
- `is trace summary|export|replay [--json]` — `.ironside-trace` summaries, Perfetto export, and read-only Action Log replay
- `is rpc <method> [--params <json>] [--pid <id> | --endpoint <path>] [--json]` — Raw JSON-RPC 2.0 escape hatch
- `is mcp [--transport stdio|http] [--bind 127.0.0.1:7788]` — Start the stateless MCP `2026-07-28` developer server
- `is completions <bash|zsh|fish|powershell>` — Generate shell completions

## JSON Policy & Exit Codes

Under `--json`, `stdout` emits a single JSON Schema Draft 2020-12 `CliJsonEnvelope` (`ok`, `exit_code`, `command`, `data`/`error`) while diagnostics and hints go to `stderr`.

| Exit Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | Internal or transport error |
| `2` | Usage or JSON Schema contract error |
| `3` | Permission denied (`CapabilityPolicy`) |
| `4` | Optimistic concurrency (`Revision` / `EditLease`) conflict |
| `5` | Action queued for `Approval` |

## License

Apache License 2.0
