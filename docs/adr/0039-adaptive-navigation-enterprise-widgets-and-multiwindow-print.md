# 0039: 六端自适应多形态导航、企业级重组件体系与多窗口/矢量打印接缝

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0015（控件归属）、ADR-0017（覆盖层栈与锚定定位）、ADR-0024（纯原生六端边界）与 ADR-0033（多行文本与万级虚拟列表），对标 **Longbridge `gpui-kit` v1.1**（75+ 商用组件、多选表格/树、Dock 分栏停靠）、**Avalonia UI**、**Compose Multiplatform** 与 **Flutter Material/Cupertino 自适应规范**，补齐 Ironside 在一码适配手机/平板/桌面多形态布局、高频桌面生产力重组件以及多窗口/打印导出方面的体系化设计。术语遵循 `GLOSSARY.md`。

## 背景

当前 `crates/widget` 已提供约 45 个基础控件与简单路由，但在承接真实跨端生产力应用时存在三项明显落差：

1. **桌面页面硬塞进手机屏幕，缺少系统化的自适应多形态框架**：iOS 真机实测已暴露出桌面横排 `Nav`/`TabList` 在窄屏手机上直接溢出裁切的问题。真实六端跨平台应用需要“**同一业务模型，按视口规格与输入模态自动切换导航与交互形态**”（手机底部导航栏 + 堆栈转场 + 底部抽屉 `BottomSheet`、平板侧边 `NavigationRail` + 主从双栏、桌面侧边栏 + 多窗格工作台），而不是简单把桌面 UI 缩放塞进小屏；
2. **缺少复杂生产力应用的核心重组件深度**：
   - `DataTable` / `TreeView` / `VirtualList` 尚缺生产级多选（`Shift` 连续区间选、`Cmd/Ctrl` 离散多选、框选与全选）及列固定（Pinned Columns）能力；
   - 缺少 IDE / 终端 / 金融交易台标配的 **Dock 工作台分栏停靠系统**（可嵌套水平/垂直分割、可拖拽重排 Tab、可拖出拆分为独立面板或浮动窗口、布局树持久化序列化）；
   - `CodeEditor` 与 `CodeView` 目前硬编码仅支持 `Rust`/`Json`/`Plain` 简单高亮，缺少可插拔语法高亮接缝；
   - `MarkdownView` 尚未针对 AI Agent 时代高频的**增量流式 Markdown（Streaming Markdown）**、代码块一键复制、表格与交互内联卡片做一等优化；
3. **缺少多窗口协同契约与企业级文档打印 / 矢量 PDF 导出能力**：桌面多窗口之间的焦点、跨窗拖拽 Tab、共享 `AgentKernel` 订阅同步与独立窗口生命周期需形成统一协议；办公与商业软件高频需要的报表打印和矢量 PDF 导出目前无标准渲染出口。

## 决策

### 1. 一码六端自适应多形态体系（`ViewportClass` + `InputModality`）

- 在 `ironside-core` / `ironside-engine` 引入只读响应式环境上下文（随窗口缩放、分屏、横竖屏旋转与外接键鼠热插拔实时更新）：
  - **`ViewportClass`（四档标准断点）**：
    - `Compact`（宽 `< 600 lp`，典型竖屏手机与极窄小窗）；
    - `Medium`（`600 lp <= 宽 < 840 lp`，典型平板竖屏、折叠屏展开与桌面半屏分栏）；
    - `Expanded`（`840 lp <= 宽 < 1280 lp`，典型平板横屏与常规桌面窗口）；
    - `Large`（宽 `>= 1280 lp`，典型宽屏工作站多栏工作台）。
  - **`InputModality`（主输入模态感知）**：`Touch` / `Pointer` / `Keyboard`，驱动组件自动调整交互密度——在 `Touch` 模态下强制保障交互控件最小命中热区 `>= 44 × 44 lp`（iOS HIG）/`48 × 48 dp`（Material / 鸿蒙规范）且不依赖 Hover 隐藏关键操作按钮；在 `Pointer` 模态下提供精密 Hover 态、右键上下文菜单与紧凑密度。
- **自适应高层导航与弹窗组件（`ironside-widget`）**：
  - **`AdaptiveScaffold`**：声明同一套导航目的地列表与主/辅内容槽位，在 `Compact` 下自动呈现底部导航栏（`BottomBar`）+ 堆栈页面切换（配合系统边缘侧滑返回），在 `Medium` 下切换为紧凑侧边轨（`NavigationRail`），在 `Expanded`/`Large` 下展开完整侧边导航与多栏布局；
  - **`AdaptiveSheet`**：同一声明在桌面显示居中模态 `Dialog` 或锚定 `Popover`，在移动端自动切换为带手势拖拽关闭（接入 ADR-0032 Gesture Arena）与安全区避让的原生手感 `BottomSheet`。

### 2. 企业级生产力重组件升级清单（对标 `gpui-kit` / Avalonia）

在严格维持第 4 层零横向依赖与单文件 `<= 500` 行红线的前提下，将 `ironside-widget` 核心重组件补齐至商用深度：

1. **统一多选与键盘模型（`SelectionModel`）**：
   - 为 `VirtualList`、`DataTable` 与 `TreeView` 提供统一的 `Single` / `Multi` 选区模型，支持 `Click`、`Cmd/Ctrl+Click`、`Shift+Click`、`Cmd/Ctrl+A`、方向键扩选、拖拽重排（Drag Reorder）以及 `DataTable` 左右固定列与水平/垂直双轴虚拟化；
2. **工作台分栏停靠系统（`DockLayout` / `DockWorkspace`）**：
   - 提供声明式可序列化树形布局（`SplitPane` 嵌套 + `TabGroup` 面板组），支持拖拽分割条调整比例、拖拽 Tab 页签在同组内重排或停靠至任意面板的上/下/左/右/中心区、折叠/最大化单个面板，并支持将整个工作台布局导出为 JSON 持久化恢复，同时暴露完整语义 **Action** 供 AI Agent 编排工作区；
3. **可插拔语法高亮接缝（`SyntaxHighlighter` trait）**：
   - 在 `ironside-core` / `ironside-widget` 抽象轻量同步/增量 `SyntaxHighlighter` trait（输出行级 `HighlightSpan`），默认保持零重依赖的内置轻量高亮器；支持业务侧按需在第 4/5 层可选扩展 crate 中无痛接入 `tree-sitter` 或 `syntect` 实现数十种语言的高精度语法着色与代码折叠，不污染核心包体积；
4. **AI 原生流式富文本组件（`StreamingMarkdownView`）**：
   - 面向 Human + AI Agent 协作场景，内置增量词法/块级解析器（追加 token 仅重解析末尾活跃块而非全文 O(N²) 重排）、完整支持 GFM 表格/任务列表/引用/嵌套列表/高亮代码块（一键复制按钮）、内联自定义 `Component` 卡片插槽（如内嵌 **Approval** 审批卡、数据图表与可交互工具调用摘要），全部复用 ADR-0036 的 `ShapedParagraph` 与虚拟化渲染。

### 3. 桌面多窗口协同与文档打印 / 矢量 PDF 导出接缝

- **多窗口一等公民模型（`WindowManager` / `WindowRole`）**：
  - 完善桌面三端多窗口生命周期管理，区分 `Main`、`Document`、`UtilityPanel`（辅助工具浮窗）、`ModalChild` 与 `Popup` 窗口角色；
  - 所有窗口共享同一 **Agent Kernel** 与响应式主题/语言信号，单一窗口的 **Action** 提交自动驱动关联窗口增量重绘；支持将 `DockLayout` 中的面板撕离（Tear-off）为独立原生操作系统窗口或反向拖回合并；每个窗口独立维护焦点链与无障碍树根节点，互不干扰。
- **矢量 PDF 导出与原生打印接缝（`PrintDocument` / `PdfRenderer`）**：
  - 复用 `RenderScene` 后端无关设计，定义可选第 4 层导出后端（如 `ironside-render-pdf` 扩展，基于纯 Rust 矢量 PDF 生成器），直接将任意分页 **RenderScene**（文本嵌入字体子集、矢量路径、图片、表格）输出为高清可检索矢量 PDF，并经 `ironside-platform` 桥接调用各操作系统原生打印对话框（macOS `NSPrintOperation` / Windows Print API / Linux CUPS Portal / 移动端系统打印分享），不把重打印库引入默认依赖。

## Considered Options

- **桌面端与移动端分别维护两套完全不同的控件 API 和页面代码**：各端定制最灵活。放弃原因：直接摧毁跨平台“一套业务代码交付六端”的研发效率优势；通过 `ViewportClass` + `InputModality` + `AdaptiveScaffold`/`AdaptiveSheet` 让 85% 业务界面自动自适应，同时保留针对特定端覆盖自定义视图的自由度。
- **将 `tree-sitter` 与数十套语言文法直接硬编码进 `ironside-widget` 默认依赖**：开箱即支持全语言高亮。放弃原因：引入 C 编译工具链依赖并使移动端静态库暴涨数十 MB；抽离为 `SyntaxHighlighter` trait + 可选扩展 crate 兼顾专业能力与核心极简纯净。
- **用屏幕位图截图拼接替代矢量 PDF/打印**：实现简单。放弃原因：位图打印文字发虚、不可选中检索且文件体积巨大，无法满足商业发票、报告与企业办公刚需；基于统一 `RenderScene` 的矢量输出是 Ironside 分层架构的天然红利。

## 后果

- **好处**：让 Ironside 的同一套代码在手机、平板、笔记本、超宽屏工作站与终端下均具备“原生得体”的布局与交互形态；补齐 IDE/协作台/金融与企业软件刚需的多选数据组件、Dock 工作台、流式 AI Markdown、多窗口与矢量打印能力。
- **代价**：需要在 `ironside-widget` 扩充约 20–30 个高质量自适应与重交互控件（需严控每个模块单文件 `<= 500` 行并同步补齐 `ironside-gallery` 示例与 ADR-0037 视觉黄金测试）。
- **风险**：跨窗口拖拽 `DockLayout` 撕离合并在 Linux Wayland 协议下受限于 Wayland 禁止客户端直接读取全局屏幕坐标的安全模型，需在 Wayland 上显式走 `xdg_toplevel` 拖拽协议与降级策略并在 `FEATURE_MATRIX.md` 如实标注。
