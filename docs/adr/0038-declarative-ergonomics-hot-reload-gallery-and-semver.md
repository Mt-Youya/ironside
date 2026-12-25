# 0038: 高可读声明式 API、亚秒级开发态热重载、组件陈列馆与 1.0 SemVer 稳定度契约

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0015（组件 API 与控件归属）、ADR-0022（响应式图与声明式人体工学）、ADR-0026（纯原生零 WebView 边界）与 ADR-0034（旗舰吃狗粮与 `is dev` 工具链），直面 Ironside 在代码可读性、界面迭代速度和外部开发者采用门槛上与 **Zed GPUI**、**Iced**、**Dioxus Subsecond**、**Slint 1.x**、**Flutter** 及 **Longbridge `gpui-kit`** 之间的差距，确立面向第一小时体验与长期稳定性的架构标准。术语遵循 `GLOSSARY.md`。

## 背景

跨端框架能否从优秀内核成长为高口碑、高采用的开源生态，不仅取决于底层性能，更取决于四项决定“好用与可信赖”的工程体验：

1. **声明式界面可读性与样板噪音偏高**：当前 `crates/ui/examples/hello-world.rs` 编写一个最简单计数器需要 50 行代码，每个节点反复书写 `style: Style::empty()...`，还需手动 `clone` 多个 `Signal` 句柄，且 `main()` 甚至未直接弹出原生桌面窗口。对比 **GPUI** 的流畅链式修饰符、**Iced** 的简洁视图组合、**SwiftUI** / **Compose** 的紧凑语法与 **Slint** DSL，Ironside 在“代码第一眼可读性”上明显吃亏；
2. **缺少亚秒级开发态热重载（Sub-second Hot Reload）**：ADR-0034 设计了基于 `Action Log` 的“增量重编 + 状态保活重启（秒级）”，但高频调整颜色、间距、布局结构与文案时，哪怕 3–5 秒的完整链接与窗口闪退重开依然严重打断设计心流，距离 **Flutter Stateful Hot Reload**、**Dioxus `dx serve --hotpatch`（Subsecond）**、**Slint Live Preview**、**Makepad Live DSL** 与 **GPUI `hot_reload`** 仍有体感代差；
3. **缺少统一可交互的组件陈列馆（Component Gallery / Storybook）与脚手架**：`is` CLI 尚未提供 `is new` 零配置初始化六端工程模板；仓库缺少类似 **Longbridge `gpui-kit` Story** 或 **Flutter Gallery** 的官方交互式组件总览应用，既不利于新手快速浏览 45+ 控件的正确用法，也不利于贡献者在 PR 中肉眼检视控件状态；
4. **缺少公开分层的 API 稳定度与 SemVer 承诺**：对比 **Slint** 清晰的 `1.x` 稳定 API 承诺，Ironside 13 个可发布核心 crate 处于 `0.6.x` 阶段，需要明确各层的稳定分级与弃用演进契约，建立生态与商业团队的长期信心。

## 决策

### 1. 高可读双轨声明式 API 规范（“20 行 Hello World”黄金标尺）

- **确立两条零冲突、可自由混用的高可读写法**，底层 100% 编译为零额外开销的相同 `WidgetNode` 与 **Style** 结构：
  1. **零宏流畅链式 Builder（主推，对 IDE 补全、rustfmt 与类型诊断最友好）**：
     - 在 `ironside-widget` 为高频容器与组件提供直观函数入口与统一 `Styled` / `Interactive` 链式 trait（借鉴 GPUI / Tailwind / SwiftUI 命名直觉）：如 `col().p(16).gap(12).bg(theme.surface).children([...])`、`row().items_center().gap(8)`、`button("Increment").primary().on_click(...)`、`text(format!("Count: {count}")).title_md()`；
     - 彻底消除在业务视图代码中满屏书写 `Style::empty()` 的样板，默认携带语义化主题设计令牌（`ThemeTokens`）而非裸 RGB 魔法数字；
  2. **紧凑 `ui!` 声明式过程宏（适合深层静态结构与类树状排版）**：
     - 升级 `ironside-widget-macros` 支持内联样式简写与主题令牌引用，保持 `rust-analyzer` 跳转和精准 spanned 编译报错（严禁不透明宏黑箱）。
- **Copy 句柄人体工学优化（延续 ADR-0022）**：
  - 评估并在不破坏 `!Send` 内存安全与 `Scope` 清理语义前提下，通过轻量代际句柄（Generational Handle / `Copy` 索引，借鉴 `Dioxus` / `Leptos` / `Floem`）或自动闭包捕获辅助宏，大幅减少 `let counter = self.count.clone();` 样板噪音。
- **“20 行可弹窗 Hello World”门禁**：
  - `crates/ui/examples/hello-world.rs` 必须重构为 **`<= 25` 行且执行 `cargo run --example hello-world` 直接弹出可交互原生窗口**的清晰示例（含亮暗主题自适应与按钮计数），作为全框架 API 可读性的活标尺。

### 2. 两级开发态热重载架构（生产零残留）

在严守 ADR-0024 / ADR-0026 **纯原生零 WebView / 零脚本运行时**红线的前提下，构建两级递进式开发态热重载体系（全部通过开发特性门控隔离，Release 产物经 `xtask` 强制确认零残留）：

- **Level 1 — 即时样式/主题/文案/资源热加载 + `Action Log` 状态保活增量重启（全六端默认支持）**：
  - 桌面端与开发联调设备支持监听外部设计令牌（Theme Tokens JSON/TOML）、i18n 词条文件、矢量图标与图片资产变更，在 **50 ms 内** 经由响应式 **Signal** 无重启热刷新整屏视觉；
  - Rust 代码逻辑变更时，依托 ADR-0034 的 `is dev` 触发最小增量编译并在重启瞬间通过 **Agent Kernel** 的 `Revision` 快照 + `Action Log` 自动还原路由、表单输入与滚动位置。
- **Level 2 — 亚秒级组件代码热补丁（`is dev --hotpatch`，桌面开发态优先）**：
  - 借鉴 **Dioxus Subsecond** 与 **GPUI `hot_reload`** 思路，在开发态（仅限 `--features hot-reload`，绝不进入生产二进制）将业务 UI 组件 crate 编译为可重载动态库（`cdylib` / 函数指针跳转表 `HotPatchTable`）：
  - 当业务 `Component::build` 实现、样式链或局部视图结构改动时，`is dev --hotpatch` 仅增量编译薄业务视图包并在 `< 500 ms` 内热替换渲染函数指针表、保持现有 `Runtime` 的 `LocalStateStore`、`Scope`、`Signal` 与 `AgentKernel` 状态原位存活并触发单帧重建；
  - 当检测到结构体内存布局变更或跨 ABI 签名不兼容改动时，自动安全回退至 Level 1 状态保活重启，杜绝 UB（未定义行为）或野指针崩溃。

### 3. 官方交互式组件陈列馆（`ironside-gallery`）与 `is new` 六端脚手架

- **交互式组件陈列馆（Component Gallery）**：
  - 新增官方 `ironside-gallery` 应用，完整收录 `ironside-widget` 全部标准控件与交互模式（表单、文本编辑、万级变高列表、多选表格、树视图、Dock 分栏、弹窗/抽屉/菜单、图表、Markdown、无障碍与 RTL 预览）；
  - 每个控件页同时提供：实时属性调节面板（亮/暗、RTL、字体缩放、禁用态、主题令牌切换）、代码片段展示以及直接联动的 **Semantic Tree** / **Debug Event** 检视视图；同时作为 ADR-0037 视觉黄金回归测试的统一渲染源。
- **`is new <project-name>` 统一工程脚手架**：
  - 在 `crates/cli` 新增 `is new` 命令，支持按模板（`minimal`、`desktop-agent`、`six-platform`）一键生成结构规范、预配好桌面 + iOS + Android + HarmonyOS 薄壳与 `is doctor`/`is dev` 配置的开箱即用项目，消除手动拷贝 `platform-shells/` 的高门槛。

### 4. 分层 SemVer 1.0 稳定度契约与对外多语言扩展路线

- **三档 API 稳定度分级**（对外清晰标注，杜绝“一升小版本全盘破坏”）：
  - **Tier 1（首批冲刺 1.0 稳定契约）**：`ironside-reactivity`、`ironside-debug`、`ironside-core`（协议与基础类型）、`ironside-kernel`、`ironside-protocol`；
  - **Tier 2（0.x 收敛后冻结）**：`ironside-engine`、`ironside-widget`、`ironside-widget-macros`、`ironside-render-terminal`、`ironside-cli`；
  - **Tier 3（持续演进层，明确标注 `#[doc(cfg(...))]` 或稳定度标签）**：`ironside-render-gpu`、`ironside-render-software`、`ironside-platform`、`ironside-devtools`、原生硬件扩展插件。
- **可选业务层多语言绑定远景（对齐 Slint，严格第 5 层隔离）**：
  - 依托 ADR-0030 建立的声明式单一真源绑定基础设施，在 Rust 1.0 API 稳固后，支持以独立第 5 层绑定包形式为 Swift / Kotlin / ArkTS（以及按需 C++ / Python）应用暴露 `KernelApp` 与声明式 UI 宿主接入能力，扩展非纯 Rust 团队的采用边界。

## Considered Options

- **引入独立专属 UI 领域语言（类似 `.slint` / QML / XAML）作为唯一官方写法**：工具链可控且天然容易做 Live Preview。放弃原因：要求团队长期维护独立编译器、语言服务器（LSP）、语法高亮、格式化器与 IDE 插件生态，分散纯 Rust 核心竞争力；Ironside 坚持 Rust 一等公民（零宏流畅链式 + 紧凑 `ui!` 宏），并预留 ADR-0026 编译期前端的可选扩展位。
- **为了省去热重载工程量，完全接受每次改 UI 样式等待 5–15 秒 Rust 全量链接重启**：零维护成本。放弃原因：实测表明没有亚秒级视觉反馈回路的 GUI 框架很难留住前端/客户端工程师；Level 1（资源/令牌即时热载 + `Action Log` 保活重启）投入小收益高，Level 2（开发态 `dylib` 组件热补丁）作为可选加速器分阶段交付，兼顾安全与速度。

## 后果

- **好处**：显著降低新手前 10 分钟上手阻力与日常代码阅读负担；把界面视觉调优的反馈周期从十秒级压缩到亚秒级；通过 `ironside-gallery` 和分层 1.0 稳定度路线建立清晰、专业、可信赖的开源社区品牌形象。
- **代价**：需要在 `ironside-widget` 梳理并统一链式 Builder 与主题令牌 API，维护 `ironside-gallery`、`is new` 模板工程，并在桌面开发态仔细守卫热补丁的 ABI 布局变更检测。
- **风险**：Rust `dylib` 热补丁在遇到泛型单态化、类型布局变化或全局静态变量重初始化时容易踩坑；因此 Level 2 必须严格限制仅热替换边界清晰的视图构建入口，一旦检测到类型指纹变化立即自动退回 Level 1 状态保活重启，绝不牺牲内存安全。
