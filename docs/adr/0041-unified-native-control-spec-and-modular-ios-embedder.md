# 0041: 统一跨端原生控件规范（显式 `.native()` 双轨）与工业级模块化 iOS Platform Embedder

## 状态

已批准 - 2026-12-25。本 ADR 延续 ADR-0011（`Native View Island`）、ADR-0024（纯原生六端边界）、ADR-0026（`Native Atom`）、ADR-0030（声明式跨语言 ABI 代码生成）与 ADR-0035（六端 OS 能力与移动 `Native View Island`），确立桌面端与移动端统一的 **Native Control Binding** 规范以及工业级模块化 iOS **Platform Embedder** 架构。术语遵循 `GLOSSARY.md`。

## 背景

在物理 **iPhone 17 Pro** 真机打磨自绘表单、中文输入法与复杂布局期间，我们暴露了两类深层次架构债务：

1. **高 OS 耦合表单控件缺少统一原生控件映射规范**：在纯 GPU 自绘路径下，`TextInput`、`NumberInput`、`TextArea`、`DatePicker`、`Select`、`Switch` 需要跨端自行模拟各操作系统的键盘类型、地球键、选区放大镜、密码自动填充、系统粘贴提示与原生日期滚轮，工程代价极高且极易偏离宿主 OS 人机交互规范（HIG）。与此同时，业务开发者既需要能随时选用 100% 真原生系统控件，也需要能在高度定制视觉场景下保留纯 GPU 自绘能力。
2. **iOS 平台宿主停留在单文件原型阶段**：当前 `platform-shells/ios/IronsideViewController.swift` 已膨胀至 1100+ 行，将 Metal 表面管理、软键盘避让、自绘 `UITextInput`、长按编辑菜单、系统主题、触觉反馈与生命周期全部耦合在单一控制器中，且缺少键盘弹出动画曲线同步、全套键盘类型（数字/密码/邮箱/URL）、iOS **Native View Island** 宿主、Dynamic Type、Reduce Motion、低内存警告回收与动态状态栏样式控制，与 Flutter / Godot / SDL3 的工业级 **Platform Embedder** 存在明显代差。

## 决策

### 1. 显式 `.native()` 双轨策略与浮层遮挡保护契约

- **显式双轨，零隐式魔法**：
  - 6 类标准表单与选择控件（`TextInput`、`NumberInput`、`TextArea`、`DatePicker`、`Select`、`Switch`）提供统一的 **Native Control Binding** 修饰接口（`.native()`）；
  - **显式声明 `.native()`**：控件在运行期经由 **Native View Island** 挂载为目标操作系统的真实原生控件（如 iOS `UITextField` / `UIDatePicker` / `UISwitch`，macOS `NSTextField` / `NSDatePicker` / `NSSwitch`），天然获得系统级键盘、地球键、放大镜、粘贴横幅、密码填充与无障碍能力；
  - **未声明 `.native()`**：控件默认走 **GPU Renderer** 自绘路径，保证跨端像素一致与自由自定义视觉动效。
- **浮层遮挡保护（Overlay Occlusion Guard）**：
  - 覆盖层模式（Overlay Host Mode）下，当上层自绘浮层（`Dialog`、`DropdownMenu`、**Approval** 确认弹窗）覆盖任意 `.native()` 控件所在几何区域时，引擎自动下发遮挡通知，宿主将受遮挡的原生控件切换为临时隐藏或冻结快照占位，彻底消除原生视图穿透遮挡弹窗。

### 2. 单一状态真源与双规范外观策略（桌面端规范 + 移动端规范）

- **布局与状态唯一真源位于 Rust**：
  - 所有 `.native()` 控件的几何尺寸由 Rust Taffy 布局引擎统一计算，每帧将精确 `Rect`、圆角半径与裁剪区同步给宿主原生控件；
  - 控件值与禁用/只读状态以 Rust `Signal` / **Agent Kernel** 为唯一真源：用户输入实时回流至 Rust 状态与 **Action**；外部代码或 AI Agent 经由 MCP 修改状态时，同步下发更新至原生控件，保证 **EditLease** 与人机协同一致。
- **统一语义属性，外观遵循宿主 OS HIG**：
  - 桌面端与移动端共享统一语义契约，外观默认遵循各自操作系统原生 HIG（Apple HIG / Material 3 / Fluent / GNOME HIG），仅同步品牌主色（`accent_color`）、字体缩放倍率与系统亮/暗主题，不强行抹平各平台原生形态差异。

### 3. 六类标准跨端原生控件规范矩阵

| 统一控件 | 统一语义属性最小集合 | macOS (AppKit) | iOS (UIKit) | Windows (Win32/WinUI) | Linux (X11/GTK) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`TextInput`** | `value`, `placeholder`, `disabled`, `read_only`, `keyboard_kind` (`Default`/`Email`/`Url`/`Phone`/`Search`/`Password`), `return_key` (`Done`/`Search`/`Send`/`Next`/`Go`), `autocapitalize`, `autocorrect`, `max_length` | `NSTextField` / `NSSecureTextField` | `UITextField` | `Edit` / `TextBox` | `GtkEntry` |
| **`NumberInput`** | `value: f64`, `min`, `max`, `step`, `decimal_places`, `placeholder`, `disabled` | `NSTextField` + `NSStepper` | `UITextField(.decimalPad/.numberPad)` | `Edit` + UpDown / `NumberBox` | `GtkSpinButton` |
| **`TextArea`** | `value`, `placeholder`, `disabled`, `read_only`, `min_lines`, `max_lines` | `NSTextView` | `UITextView` | Multiline `Edit` / `RichEditBox` | `GtkTextView` |
| **`DatePicker`** | `value: SimpleDate`, `min_date`, `max_date`, `presentation` (`Compact`/`Inline`/`Wheel`) | `NSDatePicker` | `UIDatePicker` | `SysDateTimePick32` / `DatePicker` | `GtkCalendar` |
| **`Select`** | `options: Vec<(value, label)>`, `selected`, `placeholder`, `disabled` | `NSPopUpButton` | `UIButton` + `UIMenu` | `ComboBox` | `GtkDropDown` |
| **`Switch`** | `checked: bool`, `disabled`, `accent_color` | `NSSwitch` | `UISwitch` | `ToggleSwitch` / CheckButton | `GtkSwitch` |

- 密码输入统一收敛至 `TextInput` 的 `keyboard_kind(Password)`，对齐 W3C `<input type="password">` 语义，避免冗余控件类型。
- **阶段落地深度**：跨端协议与 DTO 在 `ironside-core` / `ironside-platform` 一次统一；本阶段优先在物理 **iOS（UIKit）** 与 **macOS（AppKit）** 完整落地全部 6 类真原生控件并真机实测验收；Windows 与 Linux 同步对齐协议与交叉编译全绿，待对应宿主机真机验证后晋升。

### 4. 工业级 6+1 模块化 iOS `Platform Embedder` 架构与双轨 ABI

- **保留模块化 Swift 作为框架内部黑盒底座**：iOS **Platform Embedder** 保持以 Swift 实现（对上层业务开发者完全黑盒，业务侧 100% 纯 Rust，由 `is run --target ios` 自动编签打包），将原 1100 行单体 `IronsideViewController.swift` 按工业标准拆分为 6+1 个独立职责模块（每文件严格 `<= 350` 行）：
  1. `IronsideMetalView`：独占 `CAMetalLayer`、3x Retina `drawableSize`、sRGB、低内存警告（`didReceiveMemoryWarning`）缓存回收通知与后台排空；
  2. `IronsideKeyboardInsetAnimator`：解析 `UIKeyboardAnimationCurve` 与 `Duration`，通过 `CADisplayLink` 逐帧平滑插值上报 `soft_keyboard_height`，消除键盘弹起瞬移；
  3. `IronsidePlatformViewHost`：iOS **Native View Island** 宿主管理器，按 `IslandId` 创建/复用/同步 `Rect` 与圆角裁剪/销毁 6 类真原生 `UIView` 控件，处理浮层遮挡自动隐藏与双向焦点移交；
  4. `IronsideTextInputBridge`：服务于未声明 `.native()` 的 GPU 自绘输入框的独立 `UIView` 响应者、`UITextInput`、多键盘类型（数字/密码/邮箱/URL）与原生 `UIEditMenuInteraction`；
  5. `IronsideAccessibility`：VoiceOver 窗口化语义树投影与动作回流；
  6. `IronsideSystemCapabilities`：Dynamic Type 动态字号缩放倍率、Reduce Motion 减弱动效监听、亮/暗主题同步、动态状态栏样式控制与触觉反馈引擎；
  7. `IronsideViewController`：瘦身为 `< 180` 行的薄生命周期协调器。
- **严格双轨跨语言 ABI（对齐 ADR-0030）**：
  - 仅 120Hz 渲染、多指触控、安全区与生命周期热路径保留极薄 C-ABI；
  - 本次新增的 6 类原生控件挂载/属性更新/事件回流、键盘类型与动画曲线参数、Dynamic Type、Reduce Motion、内存警告与状态栏样式等全部控制面接口，**100% 定义在 Rust 单一真源并经 `xtask bindgen` 自动生成 `Generated/IronsideControlPlane.swift`**，严禁再向 `IronsideBridge.h` 手工堆砌新的 C 函数。

## Considered Options

- **让全部 6 类控件无条件强制走原生控件，不提供 GPU 自绘路径**：省去双轨开关。放弃原因：遇到高定制杂志风格或复杂透明/变形动效（如 Coverflow 卡片内嵌输入）时，强制原生控件会限制视觉表现力；显式 `.native()` 让业务按需精确掌控。
- **使用 Rust `objc2-ui-kit` 替代 Swift 重写整个 iOS Embedder**：连框架底座都零 Swift。放弃原因：iOS 16–27 新 UIKit API（`UIEditMenuInteraction`、`UIMenu`、Liquid Glass、键盘曲线动画）在第三方 Rust 绑定中滞后严重且 `unsafe` 维护成本极高；对标 Ghostty / Flutter 将模块化 Swift 封装为框架黑盒底座是工程性价比最高的选择。
- **继续在 `IronsideBridge.h` 手工追加几十个 `extern "C"` 函数支持 6 类原生控件**：短期无需碰代码生成器。放弃原因：会立即把手工胶水推高至 80+ 符号，违背 ADR-0030 声明式单一真源原则。

## 后果

- **好处**：业务开发者拥有清晰可控的 `.native()` 开关，需要极致系统原生表单体验时一行代码直达真 `UITextField` / `UIDatePicker` / `UISwitch` / `NSTextField`，需要极致动效时默认走 120Hz GPU 自绘；iOS **Platform Embedder** 正式迈入与 Flutter / Godot 对齐的模块化工业水准。
- **代价**：需要在 `ironside-core` / `ironside-platform` / `xtask bindgen` 中定义统一的 6 类控件控制面契约，并重构 `platform-shells/ios/` 的目录与 Xcode 工程引用。
- **风险**：原生控件的双向值同步需做好回环去重（echo suppression），避免“用户输入 → 回流 Rust → Rust 下发更新 → 原生控件重置光标位置”的抖动；须以版本号/修订号守卫写入回环。
