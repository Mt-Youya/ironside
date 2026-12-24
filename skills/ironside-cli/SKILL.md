---
name: ironside-cli
description: Use when running the unified Ironside CLI (`is` / `ironside-cli`) to diagnose the local environment, list/export/validate JSON Schema Draft 2020-12 contracts, inspect `.ironside-trace` or Action Logs, discover and attach to live Debug Mode apps, invoke typed Actions, call raw JSON-RPC escape hatches, or start the MCP `2026-07-28` developer server.
license: Apache-2.0
compatibility: Requires the `is` binary on PATH (`cargo install --path crates/cli --locked`). Offline commands require no network or auth; live commands attach to local Debug Mode IPC endpoints.
metadata:
  author: yundu-ai
  version: "0.6.0"
  spec: "https://agentskills.io/specification"
---

**English** | [简体中文](SKILL.zh-CN.md)

# `is` (Ironside CLI) Companion Skill

`is` is Ironside's human- and AI-Agent-first CLI. When invoking from an AI Agent, **always pass `--json`** to receive a machine-readable JSON Schema Draft 2020-12 envelope on `stdout` (diagnostics and actionable hints always go to `stderr`).

Deterministic exit codes: `0` OK, `1` internal/transport error, `2` usage or JSON Schema contract error, `3` permission denied (`Capability`), `4` optimistic concurrency or lease conflict (`Revision`/`EditLease`), `5` queued for `Approval`.

## 1. Verify Installation and Check Shell Aliases

Before running any command, confirm `is` is on `PATH` and not shadowed by a personal shell alias:

```bash
command -v is
type -a is
```

- If `type -a is` reports an alias, invoke `command is --version` or the absolute binary path.
- If not installed yet, install from the Ironside repo root with `cargo install --path crates/cli --locked`.

## 2. Run `doctor` First (Offline-Safe, No Auth)

Always start with `doctor` to inspect versions, MCP `2026-07-28` support, core schema count, and the local discovery directory:

```bash
is --json doctor
```

Override the discovery directory via `--discovery-dir <path>` or `IRONSIDE_DISCOVERY_DIR`.

## 3. Discover and Resolve Live Debug Mode Apps

Before attaching to a running app, list active processes and resolve a stable PID/endpoint:

```bash
is --json apps list --prune
is --json apps resolve <pid-or-name>
```

## 4. Safe Read-Only Commands (Prefer First)

None of the commands below mutate state or advance `Revision`:

```bash
# Offline JSON Schema Draft 2020-12 utilities
is --json schema list
is --json schema export <SchemaName> [--out <file>]
is --json schema validate <SchemaName> <file-or-stdin->

# Offline trace & read-only Action Log replay
is --json trace summary <file.ironside-trace>
is --json trace export <file.ironside-trace> --out <perfetto.json>
is --json trace replay <action-log.ndjson> [--revision <n>]

# Live observation & authorized action discovery
is --json observe [--pid <pid> | --endpoint <path>] [--key <semantic-key>] [--offset <n>] [--limit <n>] [--full]
is --json actions [--pid <pid> | --endpoint <path>]
```

## 5. Controlled Write Path (`--dry-run` + `--expected-revision`)

Before invoking a mutating `Action`, inspect its schema via `is --json actions` and current `Revision` via `is --json observe`:

```bash
# 1) Dry-run parameter schema check (zero state mutation)
is --json invoke <action> --params '<json>' [--target <semantic-key>] [--expected-revision <n>] --dry-run

# 2) Execute with optimistic concurrency guard
is --json invoke <action> --params '<json>' [--target <semantic-key>] [--expected-revision <n>]
```

If exit code `5` (`Approval` pending) is returned, stop and report the pending approval ID to the user instead of retrying blindly.

## 6. Developer MCP `2026-07-28` Server

Expose Ironside's 11 `ironside_*` tools to MCP clients:

```bash
# Default stdio transport (JSON-RPC frames only on stdout; logs on stderr)
is mcp

# Stateless Streamable HTTP endpoint (/mcp)
is mcp --transport http --bind 127.0.0.1:7788
```

## 7. Raw Escape Hatch (`rpc`)

Send raw JSON-RPC 2.0 / MCP calls to a live endpoint while keeping the unified `--json` envelope:

```bash
is --json rpc <method> [--params '<json>'] [--pid <pid> | --endpoint <path>]
```

## 8. Safety Rules (Do Not Violate)

- **Never run destructive `invoke` calls** (e.g. `ActionRisk::Destructive`) or **state-mutating `rpc` calls** without explicit user confirmation.
- Always run `--dry-run` before mutating `invoke` calls and pass `--expected-revision`.
- Always use `--json` for machine parsing; never scrape human-formatted output.
- Never redirect extra text onto `stdout` while running `is mcp` in `stdio` mode.

## 9. Copy-Pasteable Examples

### Example 1: Offline doctor + export `SemanticTree` schema

```bash
is --json doctor && is --json schema export SemanticTree --out /tmp/semantic-tree.schema.json
```

### Example 2: Prune stale apps, observe a subtree, and list actions

```bash
is --json apps list --prune
is --json observe --key todo/list --offset 0 --limit 20
is --json actions
```

### Example 3: Dry-run an action and replay an Action Log read-only

```bash
is --json invoke todo.add --params '{"title":"Review PR #42"}' --expected-revision 3 --dry-run
is --json trace replay ./session.action-log.ndjson --revision 3
```
