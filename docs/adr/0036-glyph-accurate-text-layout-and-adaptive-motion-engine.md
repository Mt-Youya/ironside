# 0036: 字形级排版几何协议、富文本/彩色 Emoji 渲染与自适应高刷物理动画引擎

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0009（自包含带样式 Widget Tree 与共享 SceneBuilder）、ADR-0021（GPU 字形图集与色彩管线）、ADR-0032（移动端触控物理）与 ADR-0033（多行文本编辑引擎），彻底根除当前控件层的等宽估算命中与固定 16ms 帧步进硬编码，确立对标 **Linebender Parley + Fontique**、**Zed GPUI TextSystem/Spring**、**Flutter Ticker** 与 **React Native Reanimated** 的排版几何与动画调度架构。术语遵循 `GLOSSARY.md`。

## 背景

源码审计暴露出两项影响日常视觉精度与 120Hz 手感的基础架构短板：

1. **文本几何协议信息过窄，迫使交互控件硬编码等宽估算**：
   - 当前第 2/3 层的 **TextMeasurer** 协议仅暴露文本整体包围盒 `Size`（宽 × 高），不返回行盒、字形偏移、命中查询与选区矩形。结果 `crates/widget/src/controls/text_input/render.rs` 与 `code_editor/render.rs` 被迫使用 `const CHAR_ADVANCE_RATIO: f32 = 0.6;` 估算指针点击对应的字节偏移与水平滚动窗口；
   - 在比例字体、中英混排、Emoji、粗斜体与多字号富文本场景下，点击文本时的光标落点、拖拽选区范围与实际字形位置必然出现肉眼可见的偏移；同时缺少对多 `TextSpan` 段落混排基线对齐、彩色 Emoji 位图/矢量字形（COLR/SBIX/CBDT）独立纹理通道、以及复杂脚本（阿拉伯语连字、南亚文字、RTL 双向混排）的统一排版几何支持。
2. **动画与过渡系统写死 60Hz 步进，缺乏可中断物理与刷新率自适应**：
   - 当前 `crates/engine/src/runtime/transition.rs` 硬编码 `const FRAME_STEP: Duration = Duration::from_millis(16);`，既无法充分利用 iOS ProMotion / 桌面高刷屏的 90/120/144/240Hz 细腻度，也缺少多动画时间线编排、状态突变时的速度继承（Velocity Preservation）弹簧物理、布局变更过渡动画以及对操作系统 `prefers-reduced-motion`（减弱动态效果）的全局自动降级。

## 决策

### 1. 升级文本排版协议：`TextLayoutProvider` 与不可变 `ShapedParagraph`

- 在第 2 层 `ironside-core`（纯数据结构与 trait，零重依赖）扩展文本排版协议，保留旧 **TextMeasurer** 作为轻量兼容子集，新增面向完整排版与交互的一等协议 **`TextLayoutProvider`** 及不可变排版结果 **`ShapedParagraph`**（`Arc` 共享，可在布局、交互命中测试、**IME** 几何采集与渲染之间零重复 shaping 复用）：
  - **富文本段落输入（`ParagraphSpec`）**：支持多个带独立样式的 `TextSpan`（字号、字重、斜体、字体族链、颜色、下划线/删除线、字距、行高、基线偏移与内联占位盒 `InlineBox`）、对齐方式（含逻辑 `Start`/`End`）、最大宽度、折行策略（`Word`/`Character`/`None`）、截断省略与基础排版方向（LTR / RTL / Auto UAX #9 BiDi）；
  - **必须提供的 6 项精确几何查询接口**：
    1. `size() -> Size<f32>` 与 `first_baseline() -> f32`（支撑行内基线对齐与精确布局）；
    2. `line_metrics() -> &[LineMetrics]`（每行的逻辑字节区间、`y` 顶底、`baseline`、`width`、方向与软/硬换行标志）；
    3. `hit_test_point(point: Point<f32>) -> TextHitResult`（精确返回最近扩展字素簇边界字节偏移、前后亲和性 `Affinity::{Upstream, Downstream}` 及是否落于文本盒内）；
    4. `caret_rect(byte_offset: usize, affinity: Affinity) -> Rect<f32>`（返回精确视觉光标矩形，直接服务屏幕光标绘制与三端 **IME** 候选窗定位）；
    5. `selection_rects(range: Range<usize>) -> Vec<Rect<f32>>`（在 BiDi 双向混排与多行跨段选区下返回全部精确视觉高亮矩形）；
    6. `move_vertically(byte_offset: usize, delta_lines: i32, preferred_x: f32) -> usize`（上下方向键移动时按真实视觉 `preferred_x` 对齐目标行字形，彻底取代字符索引换算）。
- **彻底清退 `CHAR_ADVANCE_RATIO` 硬编码**：
  - 所有标准文本类控件（`TextInput`、`CodeEditor`、`SelectableText`、`MarkdownView`、`ImeCollector`）必须切换至 `ShapedParagraph` 几何查询；在 CI 测试中新增「比例字体 + 中英混排 + Emoji 点击命中误差 `<= 1.0 logical px`」的硬断言，并彻底移除 `CHAR_ADVANCE_RATIO` 常量。
- **双后端协同与排版栈演进路径**：
  - **GPU / Software 后端**：首期基于现有 `cosmic-text`（搭配 `SharedFontRegistry` 与 iOS `apple_raster` CoreText 回退）落地完整 `TextLayoutProvider`；同时保持第 2 层协议与底层库解耦，预留平滑评估或切换至 Linebender **`parley` + `fontique` + `harfrust` / `skrifa`** 栈的能力，确保富文本混排、BiDi、OpenType 特性（连字、等宽数字 `tnum`）与系统字体回退持续达到行业标准；
  - **Terminal 后端（`ironside-render-terminal`）**：提供基于 Unicode 扩展字素簇与东亚字符宽度的确定性单元格级 `TerminalTextLayoutProvider`，保证 TUI 与无头单元测试零字体引擎依赖且行为 100% 确定。

### 2. 彩色 Emoji、子像素定位与双格式字形图集（`GlyphAtlas`）

- 在 `crates/render-gpu/src/text/atlas.rs` 与 ADR-0029 的 **Software Renderer** 中确立完整字形渲染规范：
  - **双通道分离图集**：将单通道灰度抗锯齿字形（`R8Unorm` 遮罩，乘以文字前景色）与彩色字形（`Rgba8UnormSrgb`，覆盖 Apple SBIX、Google CBDT/CBLC、OpenType COLR/CPAL 彩色 Emoji 与符号）物理分离至两个独立的 Skyline LRU 图集纹理与采样分支，禁止将彩色 Emoji 退化为单色灰度块或被前景色染色；
  - **子像素量化缓存**：在 1× / 1.25× / 1.5× 低 DPI 桌面屏上对水平子像素偏移按 1/4 px（4 档）量化缓存字形光栅结果，高 DPI（`>= 2.0`）自动退化为整像素缓存以节省图集空间；
  - **跨六端字体发现统一**：整合桌面系统字体扫描、iOS CoreText `hvgl` 光栅回退（已验证）、Android `/system/etc/fonts.xml` + `mmap` 与 HarmonyOS `HarmonyOS_Sans_SC` + `mmap`（ADR-0028），保证中英日韩、阿拉伯文、常用技术符号与彩色 Emoji 全六端零豆腐块。

### 3. 自适应高刷物理动画引擎（`AnimationClock` & `Animator`）

- 在 `crates/engine/src/runtime/` 升级现有 `transition.rs` 为统一、Sans-I/O 的物理动画与时间编排内核：
  - **解除固定 16ms 步进，驱动自适应高刷 VSync**：
    - 移除 `FRAME_STEP = 16ms` 硬编码；所有动画与过渡消费宿主传入的真实单调时间戳 `now_ns: u64`（来自 macOS/iOS `CADisplayLink`、Android `Choreographer`、HarmonyOS `DisplaySync`、桌面 VSync 或测试虚拟时钟），原生按屏幕实时刷新率（60 / 90 / 120 / 144 / 240Hz，含 ProMotion 动态变频）采样，静止无活跃动画时 `next_deadline_ms()` 返回 `None` 做到 0 帧空转；
  - **可中断物理弹簧（Velocity-Preserving Spring）与曲线库**：
    - 支持解析解弹簧物理（`stiffness`、`damping`、`mass` 或更易用的 `response` + `damping_ratio` 参数化，自动继承中断瞬间的当前位置与瞬时速度，实现手势松手→弹簧接管无跳变）、标准贝塞尔缓动曲线、关键帧（Keyframes）与交错序列（Stagger / Sequence）；
  - **属性级与布局级平滑过渡**：
    - 区分**低开销合成层动画**（`opacity`、`transform` 平移/缩放/旋转、`background_color`，跳过 Taffy 重排直出 `RenderScene`）与**布局过渡动画**（尺寸、间距变化），支持类似 SwiftUI `matchedGeometry` / Compose `SharedTransition` 的跨布局位置插值；
  - **减弱动态效果合规（`prefers-reduced-motion`）**：
    - 当操作系统开启减弱动效（通过 `SystemVisualPreferences` 实时注入）时，动画引擎自动将位移动画与弹簧震荡降级为极短淡入淡出或零时长瞬时切换，无需每个业务组件单独写判断分支。

## Considered Options

- **继续保留 `CHAR_ADVANCE_RATIO = 0.6` 并在中文字体上加一个 `1.8` 的经验系数修补**：改动几行代码。放弃原因：任何字符级经验系数都无法处理比例英文字体（`i` 与 `W` 宽度差 3 倍）、字偶距（Kerning）、连字、BiDi 反向排版与多字号混排，只能从 `ShapedParagraph` 真实字形坐标彻底解决。
- **直接将 `cosmic-text` 或 `parley` 类型暴露在 `ironside-core` 公共 API 中**：少写一层 DTO 转换。放弃原因：破坏第 2 层“极简纯数据、零重依赖”与第 4 层零横向依赖的架构铁律，且会污染 `Terminal Renderer`、WASI 无头构建与未来排版引擎替换自由度。
- **在桌面/移动端直接依赖平台原生动画框架（CoreAnimation / Android Animator）驱动 UI 属性**：贴近平台。放弃原因：原生动画框架无法驱动纯 GPU `RenderScene` 内部节点、无法在六端保持一致声明式状态语义，且破坏 Sans-I/O 离线确定性测试与时间旅行回放能力。

## 后果

- **好处**：彻底消灭文本点击错位与选区偏移，达到与 Zed / Flutter / 原生编辑框一致的排版与光标手感；全面支持彩色 Emoji 与富文本混排；让动画在 120Hz/240Hz 高刷设备上真正丝滑且可随时手势打断，同时静态零空转、无头测试可按任意帧率精确回放。
- **代价**：需要在 `ironside-core`、`ironside-engine`、`ironside-render-gpu` 与 `ironside-widget` 中完成 `TextLayoutProvider` 接缝落地与既有控件迁移，并维护 `R8` / `RGBA8` 双图集缓存淘汰策略。
- **风险**：高频输入时若对长文档每键入一字都整段重做 shaping 会带来性能抖动，因此必须结合 `ShapingCache` 按段落/行粒度增量缓存，并配合 ADR-0033 的分段文本存储和虚拟化渲染，仅对视口可见行执行 shaping。
