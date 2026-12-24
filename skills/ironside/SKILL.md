---
name: ironside
description: Use when building or contributing to Ironside, the Rust-first cross-platform application and hybrid rendering framework for both humans and AI Agents. Covers the 16-crate five-layer unidirectional architecture, the 8 standard semantic families, Agent Kernel modeling, and pre-commit quality gates. Trigger when adding crates, widgets, or KernelApps, refactoring module boundaries, checking architecture red lines, or preparing CI verification.
license: Apache-2.0
compatibility: Rust 1.85+ (Edition 2024), Cargo workspace; supports native desktop (macOS/Linux/Windows), Terminal Renderer, and WebAssembly (wasm32-unknown-unknown / wasm32-wasip2).
metadata:
  author: yundu-ai
  version: "0.6.0"
  spec: "https://agentskills.io/specification"
---

**English** | [简体中文](SKILL.zh-CN.md)

# Ironside Framework & Architecture Guide

Ironside is a Rust-first, zero-Web-runtime cross-platform application and hybrid rendering framework designed for both humans and AI Agents. Its official core and renderers do not depend on HTML, CSS, DOM, or WebView; a headless deterministic **Agent Kernel** and **Semantic Tree** drive all attached **Renderer** backends (GPU, Native, Terminal) and external protocol adapters.

## Core Design Principles

1. **Semantic-First**: Define application state, JSON Schema Draft 2020-12 typed `Action` handlers, and `Semantic Tree` projection inside a UI-free `KernelApp`. Both human surface interactions and AI Agent calls converge on `Action`.
2. **Five-Layer Unidirectional Dependencies**: All 16 workspace crates follow strict top-down layering (Layer 5 -> Layer 1). Cycles are forbidden, and Layer 4 crates have zero lateral dependencies (except `ironside-widget` -> `ironside-widget-macros` per ADR-0015).
3. **Strict 500-Line & Cohesive Directory Rules**: Any handwritten production source file under `crates/*/src/**/*.rs` must remain `<= 500` lines. Split larger modules into domain subdirectories (`<module>/mod.rs` + role-named submodules) with zero `A/A.rs` module inception, zero repeated parent-directory prefixes/suffixes, and subdirectory unit tests inside `<module>/tests.rs`—never use `#[path = "..."]`.
4. **Clean Publish Boundaries**: Publishable crates must never depend on the Layer 5 facade `ironside-ui`. Layer 1 crates (`ironside-reactivity` default, `ironside-debug`) remain zero-dependency.
5. **Domain Terminology**: Follow `GLOSSARY.md` consistently (`Agent Kernel`, `Semantic Tree`, `SemanticKey`, `Action`, `Revision`, `EditLease`, `Capability`, `Approval`, `KernelApp`, `Action Log`, `Debug Mode`, `Inspector`).

## Development Workflow

1. **Locate the Layer**: Identify which crate (Layers 1–5) owns the change and verify dependency direction and Layer 4 isolation (see `references/architecture-and-layers.md`).
2. **Model Semantics First**: For new state or interactions, design `SemanticKey`, semantic family/role, typed `Action` schemas, and `Capability` rules in `KernelApp` before mapping to `ironside-widget` or concrete renderers (see `references/semantic-families.md`).
3. **Keep Modules Cohesive**: Keep every production `.rs` file `<= 500` lines and place unit tests in sibling `tests.rs` or `<file>_tests.rs`.
4. **Run Full Quality Gates**: Before committing, run `fmt`, host + Linux/Windows cross-target `clippy`, `wasm32` checks, workspace tests, and example builds (see `references/quality-gates.md`).

## Related Skills

- Using the unified `is` CLI for diagnostics, schema validation, live attach, or running the developer MCP server: see `ironside-cli`.
- Integrating or debugging MCP `2026-07-28`, JSON Schema Draft 2020-12, `.ironside-trace`, or read-only time-travel replay: see `ironside-protocol`.

## Progressive Disclosure References

Load only the reference needed for the task at hand:

- [Five-Layer 16-Crate Architecture & Red Lines](references/architecture-and-layers.md): Layer responsibilities, 500-line rule, Layer 4 isolation, and publish boundaries.
- [8 Standard Semantic Families & Agent Kernel Primitives](references/semantic-families.md): `SemanticFamily` / `SemanticRole`, `SemanticKey`, `KernelApp`, and governance primitives.
- [Full CI Quality Gate Commands](references/quality-gates.md): `fmt`, host & cross-target `clippy`, `wasm32`, tests, examples, and release dry-run commands.
