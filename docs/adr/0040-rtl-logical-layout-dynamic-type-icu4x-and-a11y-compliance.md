# 0040: 全六端 RTL 逻辑镜像布局、动态字号/无障碍合规与 ICU4X 本地化格式体系

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0013（统一语义树与无障碍投影）、ADR-0027（Unicode CLDR 6 档复数 i18n）与 ADR-0036（字形级排版几何与 BiDi），对标 **Apple HIG Accessibility**、**Android Material Accessibility**、**Flutter Directionality / MediaQuery**、**Longbridge `gpui-kit` v1.1** 与 **WCAG 2.2 AA** 行业合规基线，打通 Ironside 面向全球多语种市场、无障碍硬性审计与政企/应用商店上架门槛的最后一环。术语遵循 `GLOSSARY.md`。

## 背景

`ironside-core::i18n` 已落地 BCP-47 回退链、单遍安全插值与完整 Unicode CLDR 6 档复数规则，桌面端接入了 AccessKit、移动端接入了基础无障碍快照。但对照一流全球化跨端框架（Flutter、Compose、Avalonia、Qt、Slint、`gpui-kit`），仍存在四项阻碍国际化与无障碍真正落地的结构性空白：

1. **有 RTL 语言探测，但无布局与交互级 RTL 自动镜像**：当前 `Style` 边距、定位、边框与 Flex 对齐主要围绕物理方向 `left` / `right` 建模，阿拉伯语、希伯来语、波斯语等 RTL 语言切换后，界面结构、列表图标、导航返回箭头与侧滑手势无法自动水平镜像；
2. **缺少系统动态字号缩放（Dynamic Type / Font Scale）与强对比度主题联动**：iOS / Android / HarmonyOS / Windows / macOS 用户在系统设置中调大字体（最高 200%+）或开启高对比度（Windows `forced-colors` / macOS Increase Contrast）时，当前界面字号与控件高度未全局按比例自适应重排，易出现文字裁切与低对比度不可读；
3. **缺少全球化数据本地化格式化（数字/货币/日期/时区/列表）接缝**：全球商业应用高频依赖按区域格式化金额、千分位、百分比、本地日历日期与相对时间（如 `3 分钟前`），当前仅提供字符串翻译与复数选择，缺少统一本地化格式协议；
4. **移动端与鸿蒙无障碍树仍为全量 JSON 快照传输，且缺少自动化合规审计门禁**：复杂界面高频刷新时每帧导出整棵 A11y JSON 快照带来显著 FFI 与 GC 开销；各控件尚未全覆盖稳定原生测试/辅助标识（`SemanticKey` 透传），亦缺少自动检测对比度不足、触控热区过小与缺失无障碍标签的离线审计器。

## 决策

### 1. 逻辑方向优先（Logical Directional Layout）与全链路 RTL 自动镜像

- **布局与样式层引入逻辑方向原语（`ironside-core::style` + `ironside-engine::layout`）**：
  - 在 `Style` 与 `Insets` 中一等支持逻辑方向属性：`padding_start` / `padding_end`、`margin_start` / `margin_end`、`inset_start` / `inset_end`、`border_start` / `border_end`、`TextAlign::Start` / `TextAlign::End` 与 `LayoutDirection::{Ltr, Rtl, Inherit}`；
  - 保留物理 `left` / `right` 供明确不随语言镜像的场景（如代码编辑器行号槽、数学坐标系、媒体进度条）显式选用；
  - Taffy 布局同步层根据节点继承的解析后 `Direction` 自动将 `start`/`end` 映射至对应物理侧并镜像 `FlexDirection::Row` 排列顺序；
- **组件、图标与手势的 RTL 协同**：
  - 为方向性图标（返回箭头、前进、缩进、列表项指示器）标记 `mirror_in_rtl: true` 元数据，RTL 模式下由渲染器自动水平翻转；非方向性图标（时钟、对勾、播放按钮、品牌标识）保持原向；
  - 键盘左右方向键移动焦点、滑块增量方向与边缘侧滑返回手势（ADR-0032）自动跟随当前 `LayoutDirection` 镜像。

### 2. 系统动态字号、对比度与无障碍偏好全链路响应

- 扩展六端统一的 `AccessibilityPreferences`（归属 `ironside-core`，由六端宿主通过零子进程原生 API 实时注入并触发响应式更新）：
  - `font_scale: f32`（默认 `1.0`，支持读取 iOS `UIContentSizeCategory`、Android `Configuration.fontScale`、HarmonyOS `fontSizeScale`、Windows 文本缩放比例与 Linux `text-scaling-factor`，支持至少 **`0.8× – 2.0×`** 安全缩放，并允许业务按需配置组件级上限防极端溢出）；
  - `high_contrast: bool` / `forced_colors: Option<ForcedColorPalette>`（自动切换高对比度 `ThemeTokens` 变体，强制清晰焦点外框 `>= 2 lp` 与高可见边框，禁止仅用微弱色彩变化表达选中或错误态）；
  - `reduced_motion: bool`（直连 ADR-0036 动画引擎自动降级）；
  - `reduced_transparency: bool`（开启后自动将毛玻璃 `backdrop_blur` 降级为高对比度不透明实色底，兼顾可读性与省电）；
  - `screen_reader_active: bool`（仅当屏幕朗读器真实开启时才激活实时无障碍增量树维护与推送，未开启时零额外开销）。

### 3. 轻量核心抽象 + 可选 ICU4X 全球化格式化体系

- **保持第 2 层 `ironside-core` 零重数据依赖红线**：
  - 在 `ironside-core::i18n` 定义平台无关的本地化格式化协议（`LocaleFormatter` trait：覆盖十进制数、货币、百分比、日期/时间、相对时间与列表拼接），默认提供零外部依赖的轻量内置回退实现；
  - 新增可选扩展特性/crate（基于纯 Rust Unicode 官方标准库 **ICU4X**，支持按应用声明的目标语种集合编译期裁剪数据体积），供需要严格 CLDR 全球本地化格式的商业应用按需启用，严禁默认将数十 MB 全语种 ICU 数据塞入基础二进制。

### 4. 六端增量无障碍树、Live Region 与自动化 A11y 合规门禁

- **增量无障碍树补丁（取代移动端全量 JSON 推送）**：
  - 桌面三端持续复用 `AccessKit` 的 `TreeUpdate` 增量补丁模型；
  - 移动端与鸿蒙（iOS `UIAccessibilityElement` / Android `AccessibilityNodeProvider` / HarmonyOS 无障碍扩展）结合 ADR-0030 声明式绑定与 ADR-0033 窗口化协议，升级为按节点脏标记下发增量 `A11yTreePatch`（仅传新增/变更/移除节点），消除大界面下的全量 JSON 序列化卡顿；
- **全六端稳定标识符透传与实时播报（Live Region）**：
  - 所有带 **SemanticKey** 的交互与标签节点自动将其稳定语义路径透传至各端原生无障碍与自动化标识符（iOS `accessibilityIdentifier`、Android `viewIdResourceName` / `contentDescription`、HarmonyOS `id`、桌面 AccessKit ID），支撑跨端 UI 自动化测试与屏幕阅读器稳定聚焦；
  - 为 `ToastHost`、表单校验错误、加载状态与 **Approval** 新到达通知提供 `LiveRegion::{Polite, Assertive}` 语义属性，在六端触发系统原生语音播报（iOS `UIAccessibility.post(.announcement)`、Android `announceForAccessibility`、HarmonyOS 无障碍播报、桌面 AccessKit LiveRegion）；
- **自动化无障碍合规审计器（纳入 `TreeDoctor` 与 ADR-0037 `TestHarness`）**：
  - 在无头测试与 Debug Mode 的 `TreeDoctor` 中内置离线合规规则检查（可配置为 CI 门禁）：
    1. **WCAG 2.2 AA 文本与控件对比度校验**（正文 `>= 4.5:1`，大字与非文本 UI 控件 `>= 3.0:1`）；
    2. **可聚焦交互控件无障碍命名完备性校验**（严禁出现无标签的纯图标按钮）；
    3. **触控热区最小尺寸校验**（`Touch` 模态下可点击节点 `>= 44×44 lp`）；
    4. **模态弹窗焦点陷阱与关闭恢复校验**（打开 `Dialog` 后键盘 Tab 仅在弹窗内循环，关闭后焦点自动归还触发按钮）。

## Considered Options

- **继续仅保留 `left`/`right` 物理样式，由业务自己在 RTL 语言下手动写 `if is_rtl` 分支**：引擎最简单。放弃原因：业务代码将充满脆弱的条件判断且极易遗漏标准控件内部边距与图标方向，工业界（CSS Logical Properties、Flutter `EdgeInsetsDirectional`、Android `start`/`end`、SwiftUI `leading`/`trailing`）早已证明逻辑方向是一等基础原语。
- **直接将系统原生 `NSFormatter` / `java.text` / ICU C 动态库强绑为唯一格式化方案**：包体略小。放弃原因：各操作系统对少数语种、货币符号与边缘日期行为存在差异，且在无头 Linux 容器、WASI 测试与 Terminal TUI 环境下难以保持六端 100% 确定性输出；采用「零依赖轻量抽象 + 可选裁剪版纯 Rust ICU4X」既确保跨端确定性又守住包体预算。

## 后果

- **好处**：使 Ironside 真正具备服务全球多语种（含阿拉伯语/希伯来语等 RTL 市场）与通过欧美/国内无障碍硬性审计（Apple App Store、Google Play、WCAG 2.2 AA、适老化大字模式）的工程能力；同时借助增量无障碍补丁与 `screen_reader_active` 门控保证 120Hz 零性能拖累。
- **代价**：需要在 `Style` 与全部标准控件中将物理左右边距逐步迁移为逻辑 `start`/`end`，并在 `ironside-gallery` 与视觉黄金测试矩阵中新增 RTL 与 `2.0×` 动态字号测试用例。
- **风险**：部分既有第三方或自定义控件在 `2.0×` 动态字号下若硬编码固定像素高度（`height(32.0)`）会出现文字纵向截断；需通过文档、Lint 建议与 `TestHarness` `font_scale(2.0)` 回归测试引导所有控件优先使用 `min_height` + 内边距自适应撑开。
