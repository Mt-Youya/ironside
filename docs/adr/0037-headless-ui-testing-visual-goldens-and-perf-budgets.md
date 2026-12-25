# 0037: 无头 UI 端到端测试框架、跨后端视觉像素回归与全链路性能预算门禁

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0013（确定性无头内核）、ADR-0019（Debug Mode 与 Inspector）、ADR-0021（跨驱动像素黄金基线）、ADR-0029（`SoftwareRenderer`）与 ADR-0034（旗舰吃狗粮门禁），对标 **Iced 0.14**（一等端到端测试）、**Zed GPUI**（`gpui_visual_tests` + `bench_metrics` + `randomized_element_tree`）、**Linebender Masonry**（`masonry_testing`）、**Longbridge `gpui-kit`**（无头 UI 集成测试）与 **Flutter**（`flutter_test` + Golden 视觉测试），确立 Ironside 面向框架自身与全部业务应用的一等测试与性能回归体系。术语遵循 `GLOSSARY.md`。

## 背景

Ironside 当前已积累 4.2 万行集成测试、6 组 Criterion `benches/` 与 `render-gpu/tests/cross_driver_golden.rs`，但距离世界一流跨端框架的工程可信度仍存在四项体系化缺口：

1. **缺少面向应用开发者的统一无头 UI 驱动测试套件（`TestHarness`）**：应用开发者与控件作者目前需要手工组装 `Runtime`、`LayoutTree`、虚拟时钟与模拟指针事件来测一个页面，缺少像 `flutter_test` / `masonry_testing` / `iced_tester` 那样“按 **SemanticKey** 或无障碍标签查找节点 → 模拟点击/输入/拖拽/快捷键 → 推进虚拟时钟 → 断言状态与像素”的一等端到端测试工具；
2. **视觉回归范围窄且缺少多端/多状态矩阵**：现有像素黄金基线仅覆盖少量 GPU 基础图元，未覆盖标准控件库（亮/暗主题、焦点态、悬停态、RTL 镜像、不同 DPI、中文/Emoji 排版）及即将落地的 **Software Renderer** 与 **Terminal Renderer** 文本快照；
3. **缺少随机化树结构与手势模糊测试（Fuzz / Property Testing）**：复杂动态增删节点、嵌套滚动、并发 **Action** 与 **EditLease** 冲突、极端边界尺寸（0px / NaN / 超大视口）最容易在真实业务中触发 panic 或布局死循环，仅靠手工样例难以覆盖；
4. **性能基准未与 CI 回归红线绑定**：现有 6 组 `benches/` 属于人工运行，缺少覆盖布局、构建、shaping、虚拟列表滚动、GPU 帧耗时、冷启动首帧与包体积的量化性能预算与自动劣化告警。

## 决策

### 1. 一等无头 UI 端到端测试工具箱（`ironside-testing` / `TestHarness`）

- 提供面向框架与外部业务开发者的专用无头测试工具集（可位于第 4/5 层可选 crate `ironside-testing` 或 `dev-dependencies` 入口，严格不污染生产二进制依赖树）：
  - **零窗口、全确定性驱动**：内置可精确控制的虚拟单调时钟（`advance(Duration)` / `run_until_idle()`）、虚拟剪贴板、内存态 OS 能力替身（ADR-0035）与虚拟 **IME** 驱动器（可脚本化回放 `Preedit` → `Commit` / `Cancel`）；
  - **语义优先定位器（消除脆弱像素坐标耦合）**：天然复用 Ironside 独有的 **Semantic Tree** 与 **SemanticKey**，支持 `harness.find_by_key("todo.add_btn")`、`harness.find_by_role(SemanticRole::TextInput)` 与 `harness.find_by_label(...)`，一键触发 `click()`、`double_click()`、`type_text(...)`、`ime_compose(...)`、`press_key(...)`、`drag(...)`、`scroll(...)`、`pinch(...)`；
  - **双轨验证能力**：同一测试用例既可断言 **Agent Kernel** 的 **Revision** / **Action Log** / **Semantic Tree** / **Approval** 状态，也可断言布局 **Computed Geometry**、焦点链、无障碍树投影以及离线渲染出的像素帧缓冲；
  - **支持端到端脚本录播（对齐 Iced 0.14 `tester`）**：结合 **Debug Mode**（ADR-0019），支持将人工在桌面或真机上复现 Bug 的交互序列导出为确定性输入轨迹，直接在无头 CI 中一键重放作为永久回归测试。

### 2. 跨后端视觉像素黄金回归体系（Visual Golden Suite）

- 建立统一的跨后端视觉回归框架，覆盖 **GPU Renderer**（Metal / DX12 / Vulkan / Mesa lavapipe）、**Software Renderer**（ADR-0029）与 **Terminal Renderer**（ANSI CellBuffer 快照）：
  - **分层差异容差策略**：
    - 确定性无抗锯齿/软件后端与 TUI CellBuffer：严格 **零差异（Exact Match）**；
    - 跨 GPU 驱动（Apple Metal vs Windows DX12 vs Linux Vulkan/lavapipe）：采用 **感知色彩差（ΔE / 每通道受控容差）+ 差异像素占比阈值 + 结构相似度（SSIM）** 双重校验，避免因不同显卡亚像素光栅微差造成无意义误报，同时精准拦截圆角、阴影、毛玻璃、sRGB 色彩与字体缺字回归；
  - **标准视觉覆盖矩阵**：强制为所有核心标准控件与关键交互状态生成黄金基线，覆盖 `Light` / `Dark`、`1×` / `2×` DPI、`LTR` / `RTL`、中文/Emoji 文本、禁用/聚焦/选中态、以及安全区避让场景；
  - **清晰审阅工作流**：测试失败时在临时目录自动输出 `expected.png` / `actual.png` / `diff_heatmap.png` 三联图与差异统计摘要；新增或更新黄金基线须经显式环境变量（如 `IRONSIDE_UPDATE_GOLDENS=1`）触发并随 PR 视觉审阅合入。

### 3. 随机化 UI 树与并发内核属性测试（Property & Fuzz Testing）

- 借鉴 Zed GPUI 的 `randomized_element_tree` 与 `proptest` / `cargo-fuzz` 实践，为四大高危子系统建立属性与模糊测试门禁：
  1. **组件树差分与 Taffy 布局**：随机生成深层嵌套 Flex/Grid 树、随机增删重排带 `Key` 子节点、注入极端约束（`0.0`、`f32::INFINITY`、极窄高分屏），断言零 panic、零内存泄漏、布局坐标无 `NaN` 且前后增量重建与全量重建等价；
  2. **文本编辑与 IME 状态机**：随机注入任意 UTF-8、多码点 Emoji ZWJ、组合音标、RTL 混合串与乱序 `Preedit`/`Commit`/Undo/Redo 序列，断言绝不在非字素边界切分且撤销栈可无损还原；
  3. **Gesture Arena 与虚拟化滚动**：随机多指并发按下/移动/取消与动态增删变高项，断言 Arena 必收敛、滚动偏移有界、锚定项视觉位置稳定；
  4. **Agent Kernel 并发与权限治理**：随机交错人类输入、**EditLease** 持有、AI Agent 并发 **Action**（含过期 **Revision** 与越权请求）及 **Approval** 批准/拒绝，断言状态机确定性回放结果与实时执行 100% 一致且零越权穿透。

### 4. 全链路性能预算与 CI 回归门禁

- 确立 Ironside 六端核心性能预算红线（基线数据由自动化 `benches/` 与真实硬件采集脚本产出，持续归档对比）：

| 性能指标 | 目标预算 | 采集方式 |
| :--- | :--- | :--- |
| 10,000 项变高 `VirtualList` 单帧更新 + 布局 + SceneBuilder（CPU） | p99 `<= 4.0 ms`（留足 120Hz 8.33ms 余量） | `crates/engine` & `crates/widget` Criterion bench |
| 典型业务屏 GPU 渲染耗时（Metal / DX12 / Vulkan） | p99 `<= 2.0 ms`（轻量屏 `< 0.5 ms`） | `xctrace` / `dumpsys gfxinfo` / GPU timestamp query |
| 静态无动画界面 5 秒后台/前台帧提交数 | `0` 帧（严格零空转） | 桌面/移动端真机与无头时钟测试 |
| 冷启动至首帧可见（Release，开启 `PipelineCache`） | 桌面 `<= 300 ms`；中高端移动端 `<= 500 ms` | 真机/CI 冷启动计时探针 |
| 单个 `Signal` 变更驱动单节点局部重算（1,000 节点树中） | `<= 50 µs`（不触发无关子树重建） | `crates/reactivity` & `crates/engine` bench |
| 移动端最小原生核心静态库（Release + LTO + strip，零 `winit`/零 Web DOM） | 单架构 `arm64` 增量体积严格受控并按版本追踪（目标 `<= 8 MB`） | `xtask` 打包审计报告 |

- 在 CI 中运行核心确定性微基准与尺寸门禁（避免在共享虚拟机构建机上因噪声直接误杀 PR 时，采用“硬预算阈值 + 相对基准偏差告警 + 专用真机夜间完整回归”的双层策略）。

## Considered Options

- **继续仅依赖单元测试和人工打开示例目测**：零测试设施投入。放弃原因：跨六端、多渲染后端（Metal/DX12/Vulkan/Software/Terminal）与 45+ 控件的组合空间极大，任何一次样式、布局或字体改动都可能在其他平台引入隐蔽视觉或交互回归，人工目测完全不可持续。
- **使用外部 GUI 自动化工具（如 Appium / WebDriver / OS 辅助功能点击器）作为主力测试**：贴近真实窗口。放弃原因：极慢、强依赖桌面显示服务、极易因焦点抢占与异步动画产生偶发 Flaky，无法作为每个 PR 秒级运行的开发护城河；应以无头确定性 `TestHarness` 覆盖 95% 逻辑与像素回归，真机/真实窗口端到端测试仅承担最后 5% 宿主集成验收（ADR-0028 / ADR-0034）。

## 后果

- **好处**：为 Ironside 框架本身和所有基于 Ironside 构建的应用提供媲美 Flutter / Zed GPUI / Iced 的一等测试体验；利用 **SemanticKey** 实现比坐标点击稳定一个数量级的 UI 端到端测试；用客观可量化的像素与性能基线守住“高性能、高质量”的长期承诺。
- **代价**：需要维护视觉黄金图资产（建议使用独立轻量目录或 Git LFS 避免主仓体积膨胀）、无头测试工具箱与随机属性测试种子复现机制。
- **风险**：GPU 驱动或字体版本升级（如 macOS/Ubuntu CI Runner 系统更新）可能导致黄金图片微幅像素漂移，必须在测试框架中固化内嵌测试专用开源字体（仅用于 `tests/`）并结合 SSIM/ΔE 容差，避免环境变动引发大面积误报。
