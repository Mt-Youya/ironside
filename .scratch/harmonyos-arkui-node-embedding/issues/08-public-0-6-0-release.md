# 08: 0.6.0 公开分发：crates.io 发布与可安装验证

**What to build:** 让外部开发者不再只能从本仓编译：全部可发布 crate 以 `0.6.0` 发布到 crates.io，干净环境按 README / 安装脚本可拉取并运行最小示例，并说明与既有 `0.5.0` 的差异；文档中的版本与命令与实际发布状态一致。

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

关联 ADR-0048 决策 6④，遵循 ADR-0046 的公开状态一致性要求。当前 crates.io 仅存在旧版 `0.5.0`，由 01 的文档一致性检查联动收口。

- [ ] 全部可发布 crate 以 `0.6.0` 发布到 crates.io（若有未发布项，明确列出并说明原因），元数据与依赖不引用本地路径。
- [ ] 干净环境按 README / 安装脚本可 `cargo add` / `cargo install` 拉取 `0.6.0` 并运行最小示例；`0.5.0` 与 `0.6.0` 差异说明更新。
- [ ] 发布后文档中的版本号、成员数与命令与实际 crates.io 状态一致，并由 01 的检查持续守卫。（当前一致性检查已通过；尚未发布，发布后需复核版本号与 crates.io 状态。）

## Comments

- 2026-12-30 预检完成，**未执行实际 `cargo publish`**（代码冻结前发布会让并行/后续改动无法进入 0.6.0，当前工作树还有并行重构未提交；当前工作区已演进为 21 成员 / 17 可发布 crate，含顶层 `ironside`，`scripts/publish-crates.sh` 需按最新 `cargo metadata` 的 17 包清单发布）：
  - 元数据预检：可发布 crate 元数据齐全，`cargo package --workspace --locked --allow-dirty --no-verify` 生成全部候选 `.crate`，清单无 path/workspace 残留；单包完整 verify 对无未发布依赖的 crate 通过。
  - crates.io 只读探测：`~/.cargo/credentials.toml` token 认证通过但 scope 未只读确认（`publish-new`/`publish-update` 需首包发布验证）；现有 10 个包在 0.5.0、多个新包名 404。
  - 候选包本地目录源验证：16/16 候选 `.crate` 离线可解析，仓外干净工程与 `minimal`/`desktop-agent` 模板可离线编译运行，`is 0.6.0` 候选包可离线安装；新增 `scripts/publish-crates.sh`（默认 `--check`，显式 `--publish` 才发布）。
  - 发布顺序（拓扑）：debug → core → widget-macros → reactivity → kernel → engine → platform → protocol → render-embedded → render-pdf → render-gpu → render-software → render-terminal → widget → devtools → cli。
  - 后续待办：等并发改动冻结并提交后，按上述顺序 `bash scripts/publish-crates.sh --publish`，再用公开索引复查 `cargo install ironside-cli --version 0.6.0 --locked` / `cargo add ironside-core@0.6.0` 与文档版本一致。注：当前工作区已扩展到 17 个可发布 crate，发布清单需按最新 `cargo metadata` 刷新。
