---
name: ironside-protocol
description: Use when integrating with or debugging Ironside's external protocol layer (`ironside-protocol`, `ironside-devtools`, and `is mcp`). Covers stateless MCP `2026-07-28`, `server/discover`, Streamable HTTP `/mcp`, the 11 `ironside_*` developer tools, offline JSON Schema Draft 2020-12 validation, `.ironside-trace` / Perfetto export, read-only `Revision` time-travel replay, and local discovery.
license: Apache-2.0
compatibility: Applies to `ironside-protocol`, `ironside-devtools`, and `ironside-cli` 0.6.0+; supports MCP `2026-07-28` with `2025-03-26` fallback and offline JSON Schema Draft 2020-12 validation.
metadata:
  author: yundu-ai
  version: "0.6.0"
  spec: "https://agentskills.io/specification"
---

**English** | [简体中文](SKILL.zh-CN.md)

# Ironside Protocol & Debugging Guide

Ironside exposes deterministic, auditable read-only and governed interaction contracts via `ironside-protocol` (Layer 4 external **Protocol Adapter**) and `ironside-devtools` (Layer 5 publishable debugging infrastructure).

## Core Capabilities

1. **Stateless MCP `2026-07-28` Core**:
   - Supports stateless `server/discover` and direct `tools/*` / `resources/*` calls without a mandatory `initialize` handshake.
   - Reads per-request version from `params._meta["io.modelcontextprotocol/protocolVersion"]` (or HTTP `MCP-Protocol-Version`), returning JSON-RPC `-32022` (`ERR_UNSUPPORTED_PROTOCOL_VERSION`) with `supportedVersions` on mismatch.
   - Annotates responses with `resultType: "complete"` and `_meta["io.modelcontextprotocol/serverInfo"]`.
   - Supports `stdio`, Unix socket, and stateless Streamable HTTP `/mcp` (`MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`, cacheable list/discover headers), while preserving legacy `initialize` compatibility for `2025-03-26` clients.
   - `is mcp` exposes 11 `ironside_*` developer tools (6 offline read-only + 5 live-attach/replay).
2. **Offline JSON Schema Draft 2020-12 Validation**:
   - Exports 18 deterministic core schemas without remote `$ref` fetching, backed by meta-schema verification and thread-local compiled validator caching.
   - Automatically validates `Action` inputs/outputs and `CustomNodeData` payloads at protocol boundaries.
3. **Traces, Read-Only Time-Travel & Local Discovery**:
   - `.ironside-trace` NDJSON records per-layer `Debug Event`s and exports Chrome / Perfetto Trace Event JSON.
   - `TimeTravelReplayer` replays an `Action Log` prefix into a fresh headless `AgentKernel` copy so live apps, `EditLease`, and pending `Approval`s are never mutated.
   - `DiscoveryRegistry` publishes per-PID JSON entries pointing to local Unix sockets or Windows named pipes.

## Typical Integration & Triage Flow

1. **Protocol & Version Check**: Send `server/discover` (or `initialize` for legacy clients) to inspect `supportedVersions` and `capabilities`. On `-32022`, inspect `_meta["io.modelcontextprotocol/protocolVersion"]` or `MCP-Protocol-Version` (see `references/mcp-2026-07-28.md`).
2. **Contract & State Inspection**: Validate payloads against core Draft 2020-12 schemas offline, then inspect `.ironside-trace` summaries, Perfetto exports, or read-only `Revision` replay (see `references/schemas-and-debug.md`).
3. **Quick CLI Verification**: Use `is --json doctor`, `is --json rpc`, and `is mcp` (see `ironside-cli`).

## Progressive Disclosure References

- [MCP `2026-07-28` Specification & `is mcp` Tool Catalog](references/mcp-2026-07-28.md): Stateless core, `server/discover`, `-32022` negotiation, Streamable HTTP `/mcp` headers, backward compatibility, and all 11 `ironside_*` tools.
- [JSON Schema Draft 2020-12, Traces, Time-Travel & Local Discovery](references/schemas-and-debug.md): All 18 core schemas, `.ironside-trace` / Perfetto export, `TimeTravelReplayer`, and `DiscoveryRegistry`.
