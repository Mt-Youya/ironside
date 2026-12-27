# 0045: 渲染后端 crate 分组（`crates/render/*`）

## 状态

已采纳 - 2026-12-27。本 ADR 修订 ADR-0012 与 ADR-0014 中的 Workspace 扁平布局约定，仅调整渲染后端 crate 的目录归属。术语遵循 `GLOSSARY.md`。

## 背景

Ironside Workspace 已增长至 20 个 crate，其中 5 个渲染后端（`ironside-render-gpu`、`ironside-render-pdf`、`ironside-render-embedded`、`ironside-render-software`、`ironside-render-terminal`）平铺在 `crates/` 顶层。它们共享 `ironside-render-*` 包名前缀与 Renderer 抽象，却分散在多个同级目录中，新成员难以一眼识别渲染后端家族，也放大了根目录的平铺规模。

本次调整只解决目录归组问题，不拆分、不合并任何 crate，也不触碰公开 API、feature、发布名或五层依赖方向。

## 决策

1. **目录归属**：5 个渲染后端迁入 `crates/render/`，目录名去掉冗余的 `render-` 前缀：
   - `crates/render/gpu`（`ironside-render-gpu`）
   - `crates/render/pdf`（`ironside-render-pdf`）
   - `crates/render/embedded`（`ironside-render-embedded`）
   - `crates/render/software`（`ironside-render-software`）
   - `crates/render/terminal`（`ironside-render-terminal`）
2. **包边界不变**：包名、库名、公开 API、Cargo features、发布配置与依赖方向保持原样；Workspace 仍为 20 个 crate。非渲染 crate 保留在 `crates/<crate>` 顶层。
3. **Workspace 成员声明**：根 `Cargo.toml` 显式列出其余 15 个顶层成员，并增加 `"crates/render/*"`；`exclude = ["crates-publish/*"]` 不变。
4. **路径与门禁同步**：`[workspace.dependencies]`、`crates/xtask/src/release/layering.rs` 的目录映射、CLI 工具链路径、ESP32 模板路径依赖以及 500 行/结构检查 glob 同步更新为嵌套路径。
5. **后续边界**：新增渲染后端统一放入 `crates/render/<backend>`；其他功能域如继续增长，另行以 ADR 决定分组。

## Considered Options

- **采用 `crates/renders/*`**：复数命名与 `ironside-render-*` 包名前缀及现有 `render` 术语不一致，放弃。
- **维持扁平 `crates/render-*`**：改动最小，但渲染后端家族持续分散在根目录，无法达到归组目的，放弃。
- **同时写 `members = ["crates/*", "crates/render/*"]` 或排除 `crates/render`**：实测前者会让 Cargo 把 `crates/render` 当作成员而加载清单失败，后者会连带排除子 crate；改为显式列出顶层成员加 `crates/render/*`。
- **合并为单个 `render` crate**：会改变包边界、依赖与发布策略，超出本次目录整理范围，放弃。

## 后果

- **好处**：渲染后端统一归属 `crates/render/`，目录角色自解释；包名与发布路径不变，下游按包名引用的配置无需迁移。
- **代价**：源文件路径更深，硬编码路径与文档需一次性同步；根 `Cargo.toml` 显式成员列表在新增非渲染 crate 时必须手动维护。
- **历史文档**：既有 ADR 保留当时决策的原始路径；本 ADR 为目录布局的当前真源。
