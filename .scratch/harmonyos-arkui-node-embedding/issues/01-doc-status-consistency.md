# 01: 文档状态与能力矩阵一致

**What to build:** 让首次接触者看到一份自洽的公开状态：README 平台表、能力矩阵与 Cargo 元数据对 HarmonyOS 等级、工作区成员数、示例入口及历史单包状态口径一致，并以能力矩阵为单一来源链接。

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Completion:** resolved

关联 ADR-0048 决策 6①，遵循 ADR-0046 的唯一公开能力表约定，与 `.scratch/native-release-validation` 的快速开始验收互补。

- [x] README 平台表、FEATURE_MATRIX 与 Cargo 元数据对 HarmonyOS 等级、工作区成员数、示例入口和 `crates/ironside` 历史状态的口径一致，能力等级仅在矩阵维护、README 仅摘要并链接。
- [x] 自动检查在 README 状态与矩阵状态不一致、成员数或示例入口失配时失败并指出差异；真实文档通过。
- [x] 干净检出按文档第一条命令仍可构建并启动示例。

## 验证记录

- `python3 scripts/check-quickstart.py`：通过（平台状态与维护分级 11 项一致、稳定度契约与 Cargo 元数据一致、ADR 范围一致、快速开始与包体入口一致）。
- `python3 -B scripts/test_check_quickstart.py`：14 项自测全部通过，覆盖 README/矩阵状态不一致、成员数/可发布数失配与入口失效反例。
- CI `.github/workflows/ci.yml` 已执行上述检查。
