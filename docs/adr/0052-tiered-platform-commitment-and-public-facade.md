# 0052  七端分级维护承诺、战略冻结红线与单一公开入口

## 状态

已采纳，2026-12-30，待实施。补充 ADR-0024、0038、0044、0046、0048、0049；修订 ADR-0038 第 4 节关于对外交付入口与稳定度范围的约定。

## 背景

2026-12-30 对 40 余个高星开源跨端项目及本仓库 30.6 万行源码的对照核查表明，头部跨端框架（Flutter 的 Supported / CI-tested 分层、Avalonia 的 Tier 1–3 修复承诺、Qt 6.12 回归阻断矩阵）均以明确分级边界控制战线；Rust 原生 UI 赛道已分化出 `zed-industries/gpui`（独立拆仓，近 90 天 104 万下载）、`longbridge/gpui-kit`（单包 75+ 组件）、`anomalyco/rune`（GPU + 无头 Agent 驱动）、`Dioxus` 与 `Slint` 等垂直标杆。

Ironside 已建成五层零越界 Rust 底座与稀缺的 **Agent Kernel** / MCP 治理护城河，但七端同步推进造成交付断层：`0.6.0` 全系尚未发布至 `crates.io`（6 个可发布包返回 404），`is new` 三个模板在仓外无法解析依赖且均不弹出窗口，按 ADR-0046 要求的七端发布验收证据仍为 0 份，多份文档在工作区成员数、可发布包清单、历史 `crates/ironside` 门面与 C-FFI 符号数上反复漂移。

## 决策

1. **确立三级平台维护与发布阻断承诺（叠加于 ADR-0046 四档能力等级之上）**：
   - **Tier 1（核心必测，重大回归阻断发版）**：Headless / CLI / MCP、Terminal（**Terminal Renderer**）、桌面三端（macOS / Windows / Linux）与 iOS。每次正式发版前，Tier 1 全部配置必须具备符合 ADR-0046 / ADR-0047 规则的同候选实测证据。
   - **Tier 2（主干演进，单端独立达标升级，不阻断 Tier 1 发布）**：HarmonyOS（按 ADR-0048 迁移至 ArkUI C-API 节点挂载与 ohpm HAR 分发）与 Android（在完成 ARM64 物理真机安装、Daypulse 首屏、IME、TalkBack 与 8 大 OS 能力真实回调验收前维持 Tier 2）。
   - **Tier 3（协议独立稳定，板端逐板认证）**：Embedded MCU。将 `#![no_std]` `ironside-render-embedded` 的协议与像素编码 crate 独立稳定发布；板端固件按声明的「MCU 型号 + **Display Target** + 总线 + 固件模板」逐组通过实板验收，取消笼统的平台就绪宣称。
2. **确立战略收敛与空壳零容忍红线（No-Stub Policy）**：
   - 研发重心聚焦不可替代的核心壁垒：Sans-I/O **Agent Kernel**（**Semantic Tree**、`Revision`、**EditLease**、Default-Deny **Capability**、**Approval**、**Action Log** 确定性回放）、JSON Schema Draft 2020-12 / MCP `2026-07-28` 协议层与纯原生渲染。
   - 在 `v0.6.0` 完成 `crates.io` 公开可复现发布且全部 Tier 1 平台通过 ADR-0046 / ADR-0047 发布验收前，冻结一切新目标平台、新渲染后端、新重型业务组件与新开发态特效立项。
   - 禁止任何公开模块以硬编码返回 `None`、`compile_error!` 入口、丢弃输入参数或缺失宿主回调注册的静默 `Unsupported` 充当已交付能力；尚未达到真实现的路径必须通过编译期特性门控隔离，或在能力矩阵中显式标注为 `Unsupported` / `Experimental`。
3. **恢复轻量的单一公开入口并实施文档单源机器校验**：
   - 在严守五层单向依赖、零 `publish = false` 传递依赖与 **Platform Slice**（ADR-0043）按平台裁剪红线的前提下，提供可发布的轻量单一入口 crate，覆盖桌面默认窗口启动与无头 `KernelApp` 接入，使外部用户在 `<= 25` 行代码内即可弹出带默认无障碍的原生交互窗口；`ironside-ui` 保持仓内展示与狗粮应用定位。
   - 清理根 `Cargo.toml` 中未使用的工作区依赖声明（当前触发告警的 `ironside-render-pdf`），并将 `docs/STABILITY.md`、工作区成员数、可发布 crate 清单、C-FFI 符号数与 ADR 范围统一纳入 `xtask` 与 `scripts/check-quickstart.py` 自动化校验，消除手工同步漂移。

## 权衡与验证

主动将 Android、HarmonyOS 与 MCU 移出发版阻断集，并冻结新特性扩张，会放慢功能清单增长速度，换取 Tier 1 的真实交付质量与外部开发者首日可用性；恢复轻量单包入口会新增一层薄重导出维护成本，但能显著缩短外部上手路径并消除多包版本号心智负担。放弃维持“七端齐头并进且无阻断分级”的做法，避免继续扩大仓内原型与仓外交付之间的落差。

- **正向验收**：在仓库外空目录仅通过公开索引引入单一入口包并执行 `cargo run`，弹出原生窗口且交互更新一次状态；Tier 1 全部目标在 `scripts/native_validation/` 留存同版本候选证据；根工作区编译零未使用依赖告警；文档一致性脚本对 `Cargo.toml`、`STABILITY.md`、`FEATURE_MATRIX.md`、`README*`、`CONTEXT.md` 全量零漂移通过。
- **反向拦截**：在 `0.6.0` 公开索引可解析与 Tier 1 候选证据齐备之前合并新平台或新重型组件 PR；存在 `compile_error!` 或硬编码返回 `None` 却在矩阵或文档中宣称已落地。
