# 0032: 移动端系统级交互保真度、原生编辑菜单与手势仲裁器

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0016（输入事件模型）、ADR-0024（纯原生六端边界）、ADR-0025（iOS 原生宿主）与 ADR-0028（Android / HarmonyOS 真机闭环），针对我们在物理 iPhone 17 Pro 实机联调中暴露的系统级交互短板，确立对标 SDL3、Ghostty 与 KuiklyUI 的移动端原生交互保真规范。术语遵循 `GLOSSARY.md`。

## 背景

在物理 **iPhone 17 Pro (`iPhone18,1`)** 真机实测中，Ironside 的 GPU 帧渲染已达到极高水准（`62.17 µs` 单帧、0 Hitches），但实际上手交互暴露出一系列自绘跨端框架最容易踩的系统级体验坑：

1. 点击非文本控件（如普通列表项或按钮）误弹软键盘；
2. 不可横向滚动的页面在触控拖拽时整屏被横向拖走；
3. 中文拼音输入法缺少下划线预编辑显示、点候选词无法上屏（`unmarkText()` 语义缺失）；
4. `UIViewController` 直接充当 `UITextInput` 第一响应者且未同步键盘外观，导致 iOS 底部地球键与背景融合不可见。

这些问题说明：**“能点亮、能打字”与“用起来像系统原生 App”之间隔着整套移动端系统级交互工程**。若只靠零散热修，后续进入复杂表单、嵌套滚动、长按选区与多指操作时将不断反复。必须以架构决策的方式固化三端（iOS / Android / HarmonyOS）的统一交互契约。

## 决策

### 1. 移动端软键盘、IME 与系统编辑菜单完整契约

- **独立宿主视图充当输入响应者（禁止 Controller 直挂 IME）**：
  - **iOS**：必须由挂载在窗口视图层级中的独立 `UIView`（`IronsideTextInputView: UIView, UITextInput`，透明且穿透触摸事件）担任 `firstResponder`，显式返回 `textInputView = self`，确保 UIKit 键盘宿主、Liquid Glass 底部栏（地球键/听写键）、光标坐标系转换与 `traitCollection` 采样全部绑定到真实 `UIView`。
  - **Android**：由 `IronsideSurfaceView` 提供完整 `InputConnection` 实现（严格 UTF-8 ↔ UTF-16 编解码，禁用 `NewStringUTF`），实时上报 `InputMethodManager.updateSelection` 与 `updateCursorAnchorInfo`。
  - **HarmonyOS**：由 `XComponent` 宿主绑定 `@kit.IMEKit`，将 UTF-16 偏移无损换算为 UTF-8 字节偏移并实时上报 `updateCursor`。
- **严格焦点白名单与输入法生命周期**：
  - 仅当命中节点或其语义祖先属于可编辑语义角色（`TextInput` / `TextArea`）时才允许拉起软键盘；点击非编辑区域立即收起并释放文本编辑焦点；
  - 完整实现预编辑（`Preedit`）生命周期：`setMarkedText` 实时渲染带下划线的组合态文本，`unmarkText` 先将未提交预编辑内容提交为正式文本再清空组合态，`insertText` 拦截空串并清理组合态；
  - 键盘外观（`UIKeyboardAppearance` / Android IME 主题 / HarmonyOS 键盘主题）必须随系统深浅色实时同步并在活跃时刷新输入视图。
- **系统原生编辑菜单与选区放大镜桥接**：
  - 长按或双击文本选区时，通过宿主桥接唤起平台原生上下文编辑菜单（iOS `UIEditMenuInteraction`、Android `ActionMode`、HarmonyOS 系统文本菜单），提供原生定位、本地化文案与标准动作（复制 / 剪切 / 粘贴 / 全选 / 撤销），所有动作统一回流至 Rust 引擎执行，**不自绘仿冒系统气泡**；
  - 拖拽选区手柄或长按移动光标时，依托引擎上报的精确 `caret_rect` / `selection_rects` 驱动光标放大镜与触觉反馈（`UISelectionFeedbackGenerator` / Android `HapticFeedbackConstants.TEXT_HANDLE_MOVE`）。

### 2. 平台对齐的触控物理与轴向锁死规范

- **分轴滚动锁定（Axis Locking）**：
  - 滚动容器仅对声明为 `Overflow::Auto` / `Overflow::Scroll` 的轴向消费位移与触发橡皮筋回弹；`Overflow::Clip` / `Overflow::Hidden` 轴向严格锁死，禁止将垂直页面的微斜拖拽泄漏为整屏水平偏移。
- **分平台原生阻尼与越界物理**：
  - **iOS**：对齐 `UIScrollView` 指数惯性减速（`decelerationRate = 0.998` 每毫秒）与非线性橡皮筋阻尼（`rubber_band(offset, dim)`）及临界阻尼弹簧回弹，全程以 120Hz `CADisplayLink` 步调驱动并在静止瞬间暂停帧循环；
  - **Android**：对齐 `SplineOverScroller` 惯性曲线与 Stretch Overscroll 视觉反馈；
  - **HarmonyOS**：对齐 ArkUI 弹性阻尼回弹曲线；
  - 所有物理参数收口于 `ironside-engine` 的 `ScrollPhysicsProfile`（按平台配置），保持确定性时间步进（输入 `now_ms`），可 100% 离线单元测试回放。

### 3. 统一手势仲裁器（Gesture Arena）

- 在 `ironside-engine`（第 3 层）引入显式、确定性的 **Gesture Arena（手势仲裁器）**，替代零散的 `pointer_down` / `pointer_move` 即时判断：
  - **识别器集合**：支持 `Tap`、`DoubleTap`、`LongPress`、`VerticalDrag`、`HorizontalDrag`、`PinchScale` 与 `EdgeBackSwipe`（系统边缘返回避让）；
  - **竞争与胜出协议**：每次新指针序列（`pointer_down`）开启一轮 Arena；命中路径上所有候选识别器（由内到外）加入竞争；一旦某个识别器跨越平台标准阈值（如拖拽超过 Touch Slop 或长按满 500ms）即声明 `Accept`，其余竞争者自动收到 `Reject` 并取消高亮态；
  - **嵌套滚动协调**：内层可滚容器优先消费当前方向滚动，触顶/触底后将剩余位移（Remaining Delta）无缝移交给外层同轴滚动容器或下拉刷新识别器；正交方向（如横向轮播嵌套在纵向列表中）通过首段位移主导角自动锁定单一胜出者；
  - **系统边缘手势避让**：屏幕左右边缘安全带（默认 20pt）内的水平起始滑动默认让渡给操作系统侧滑返回手势，不与系统导航抢占。

## Considered Options

- **继续在各控件与各平台壳中散落手写 `if/else` 触摸与键盘判断**：短期改动小。放弃原因：嵌套滚动、长按选区、点击高亮取消与系统侧滑返回之间存在组合爆炸，散落逻辑已多次导致误弹键盘与整屏拖走等回归。
- **在 Rust 侧自绘 iOS/Android 风格复制粘贴悬浮气泡**：三端完全统一无需桥接。放弃原因：无法自动跟随系统语言、系统剪贴板权限提示（如 iOS 粘贴横幅）与辅助功能焦点，体验明显“假原生”。
- **把所有交互控件退回平台原生 `UITextField` / `EditText` 覆盖层**：可省去部分 IME 细节。放弃原因：破坏自绘引擎的统一图层合成、毛玻璃裁剪、圆角阴影与 `AgentKernel` 确定性状态同步，仅作为极端富媒体的 `Native View Island` 逃生舱保留，不作为通用文本输入默认路径。

## 后果

- **好处**：从架构层根治移动端软键盘、中文 IME、选区菜单、误拖与手势冲突问题；三端物理手感与系统行为高度贴近原生 App；手势仲裁器全程无 I/O、可单元测试回放。
- **代价**：需要在 `ironside-engine` 新增 `GestureArena` 状态机与 `ScrollPhysicsProfile`，并在三端薄壳补齐原生编辑菜单与光标选区反馈桥接。
- **风险**：不同输入法（系统拼音、搜狗、Gboard、小艺）在 `setMarkedText` / `unmarkText` 调用顺序上存在细微差异，需在三端真机验收清单中纳入多输入法回归矩阵。
