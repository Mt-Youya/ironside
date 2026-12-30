# 0053  开发热重载与 Live Preview 务实收口、零拷贝硬件媒体边界与默认桌面无障碍

## 状态

已采纳，2026-12-30，待实施。**修订 ADR-0031、ADR-0038 第 2 节、ADR-0040 与 ADR-0042**；协同 ADR-0029、0050、0051。

## 背景

2026-12-30 源码审计与主流开源框架对标揭示了四处既往 ADR 预期与当前实现之间的实质落差：

1. **热重载（ADR-0038 第 2 节）**：`crates/ui/src/hot_reload/patch.rs` 仅维护进程内函数指针表，全仓并无 `dlopen` / `cdylib` 动态加载；`is dev` 监听到 `Level2HotPatch` 时执行 `kill_and_wait` 后重新 `cargo run`。相比之下，Dioxus 投入独立链接与符号重定位设施 `subsecond`（近 90 天 225 万下载）仍仅覆盖主入口 crate，说明在主仓自研 `dylib` 热补丁投入产出比失衡且内存安全风险高。
2. **扫码预览（ADR-0042）**：开发机中继已通，但 iOS 工程与构建脚本从未定义 `IRONSIDE_PREVIEW_CLIENT` 宏，默认 Debug 构建走空分支吞掉远端帧仍上报帧耗；Android 与 HarmonyOS 宿主直接丢弃 `wrappedSceneJson`；开发机 `PreviewIpcBridge` 直接覆写单一桌面窗口视口。
3. **零拷贝硬件媒体（ADR-0031）**：仅 macOS / iOS 的 `metal_iosurface.rs` 完成了真实 `wgpu-hal` Metal + `IOSurface` 零拷贝导入；`linux_dmabuf.rs`、`windows_dxgi.rs`、`android_ahb.rs` 均在校验参数后硬编码返回 `None`，HarmonyOS 尚无对应模块。
4. **桌面无障碍与渲染栈演进（ADR-0029 / 0040）**：`a11y-accesskit` 当前位于桌面可选特性中，默认命令启动的应用无 AccessKit 接入（落后于 GPUI / Iced / Slint / Avalonia 的默认无障碍基线）；`compute_overlays` 遗漏 `measure_rich_text` 测量分支；`warm_up_pipelines()` 仅在单测中被调用。同时 Linebender 生态已演进至 `parley` 与 `vello` Sparse Strips，需明确本框架渲染与排版主干的稳定窗口。

## 决策

1. **修订 ADR-0038 第 2 节 — 收回自研 `dylib` Level 2 热补丁，确立诚实的保活开发循环**：
   - 正式撤回自研 `dlopen` / `cdylib` Level 2 进程内代码热补丁承诺，移除 CLI 将全进程重启呈现为亚秒热补丁的误导分支。
   - 官方开发态迭代循环收口为两项实打实能力：**Level 1 外部资产 / 主题令牌 / i18n 即时热载（`<= 50ms`）**，以及 **基于 `Action Log` 与 UI 瞬态快照的增量重编状态保活重启**。
   - 未来若确需 Rust 函数级亚秒热补丁，须另立 ADR 评估以可选开发特性接入成熟社区跳转表方案（如 `subsecond`），严禁在主仓维护高 UB 风险的手工 ABI 动态替换。
2. **修订 ADR-0042 — Live Preview 实行 Fail-Loud 契约与 iOS 一期独占闭环**：
   - 确立 **Fail-Loud** 原则：任何未编入真实 `preview-client` 渲染接缝的移动端 **Preview Client**，严禁静默吞帧、丢弃 `wrappedSceneJson` 或回传虚假 GPU 帧耗，必须在握手阶段显式拒绝并在界面展示原因。
   - 一期仅聚焦 **iOS（优先 `is dev --qr --usb` 有线低延迟路径）** 完成真机端到端验收：在 iOS Debug 配置显式启用 `IRONSIDE_PREVIEW_CLIENT` 与 Rust `preview-client` 特性；开发机侧改为按连接设备驱动独立无头 `AppController`（共享单一 `KernelHandle`），停止覆写开发机本地桌面窗口视口。
   - 在 iOS 真机扫码渲染、热重启不断连与 `.native()` 双向同步验收通过前，Android 与 HarmonyOS 预览端维持 `Unsupported` / `Experimental` 门控并清退伪接线。
3. **修订 ADR-0031 — 零拷贝硬件媒体按平台实证分级**：
   - 明确将硬件媒体导入能力划分为 **Verified Zero-Copy**（当前仅 macOS / iOS Metal `IOSurface`）与 **Explicit Upload Fallback**（Linux / Windows / Android / HarmonyOS）。
   - 清除将硬编码 `return None` 函数宣称为“零拷贝 HAL 已落地”的文档与测试表述；任一新平台晋升 **Verified Zero-Copy** 必须同时交付真实原生句柄导入、目标平台像素回读测试与 exact-once 释放验证。
4. **确立桌面默认无障碍与 `v0.6.x`–`v0.7.x` 渲染主干稳态（补充 ADR-0029、0040）**：
   - 将 `a11y-accesskit` 纳入桌面默认启用特性（无头环境与移动最小 **Platform Slice** 仍通过 `--no-default-features` 彻底隔离）。
   - 修复 `crates/engine/src/layout/tree/compute.rs` 中 `compute_overlays` 遗漏 `measure_rich_text` 的测量缺陷，并按 ADR-0051 实测启动与首用卡顿后再决定宿主是否调用扩展混合 `warm_up_pipelines()`。
   - 在 `v0.6.x`–`v0.7.x` 稳定维持 `wgpu` + `cosmic-text` + 纯 Rust 矢量三角化主干（优先落实 ADR-0050 标准 Unicode/BiDi 与 ADR-0051 增量测量），将 `parley` 与 `vello` Sparse Strips 留作 `v0.8+` 独立架构评估项，避免在收口期中途重写渲染器。

## 权衡与验证

收缩热补丁、多端扫码预览与跨端零拷贝硬件媒体的短期承诺，会减少表面特性覆盖率，但彻底消除了假成功、静默丢帧与维护高危自定义动态加载器的工程风险；桌面默认启用 `a11y-accesskit` 会增加少量桌面默认依赖，但确保外部开箱桌面应用具备与主流框架一致的系统无障碍基线，且不向移动端或嵌入式渗透。

- **正向验收**：桌面默认构建自动向系统暴露 AccessKit 树并响应辅助技术激活；iOS Debug 真机扫码实测真实渲染远端 `RenderScene` 且开发机本地桌面窗口尺寸不受影响；浮层内多样式 `RichText` 测量与主树一致；硬件媒体接口在非 Apple 平台显式报告上传回退。
- **反向拦截**：未启用 `preview-client` 的移动端连接 **Preview Relay** 时静默返回成功；`is dev` 借全进程重启宣称达成 `< 500ms` 代码热补丁；仅返回 `None` 的零拷贝函数被标为已落地。
