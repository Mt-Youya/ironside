# 0022: 响应式图升级、运行时托管组件局部状态与声明式人体工学

## 状态

提议 - 2026-12-24。本 ADR 修订 ADR-002（异步响应式基础设施）、ADR-0015（应用开发者组件 API 与控件状态归属）与 ADR-0016（输入事件与重绘契约）。

## 背景

对 `crates/reactivity`、`crates/engine/src/runtime`、`crates/widget` 与全仓官方示例的深度源码审计暴露出四类影响核心可用性与开发体验的架构问题：

1. **响应式图能力与性能缺口**：`ironside-reactivity` 目前仅提供同步饥饿推送的 `Signal::get()`（强制 `T: Clone`），在菱形依赖下会产生 glitch 与重复通知，缺少 `Scope`、`Memo`、`Effect`、`batch()` 以及零拷贝借用读写。像 `CodeEditor` / `TextInput` 这类持有撤销栈的控件每次按键或光标闪烁都会深拷贝整份撤销历史。
2. **父级重建清空子控件内部状态**：协调器在复用匹配到的子 **Widget** 时直接用新构造的 **Component** 覆盖已挂载实例，而大量标准控件在构造函数中临时创建内部 **Signal**（如焦点、弹层开关、高亮项、滚动位置），导致任意父组件刷新都会清空子控件局部交互状态。
3. **重绘脏位与事件主链路静默断路**：桌面端将 `flush_changes()` 等同于“需要重绘”，导致 `:hover`/`:pressed` 样式切换、滚动条拖拽与声明式过渡动画插值帧全部因不触发 **Widget Tree** 变更而被静默吞帧；覆盖层外部点击关闭、Tooltip 延迟、焦点自动滚入视野未接入真实宿主；`Key::Tab` 在派发给聚焦控件前被运行时强行截获导致 `CodeEditor` 缩进不可达；`DragDropState` 在生产代码中零调用。
4. **声明式编写样板过重**：**Style** 包含 49 个 `Option` 字段却零链式 Builder，内联容器不能直接绑定事件迫使应用为简单按钮拆写大量独立 `Component` 结构体，过程宏 `ui!` 在全仓真实示例中调用次数为 0。

## 决策

### 1. 升级 `ironside-reactivity` 为无毛刺（Glitch-Free）响应式图（修订 ADR-002）

- 维持第 1 层默认零外部依赖与 `!Send` UI 线程定位不变，保持既有 `Signal<T>` 构造与读写接口向后兼容。
- 为 **Signal** 补齐零拷贝借用读取 `with(|v| ...)`、原地可变更新 `update(|v| ...)` 与等值短路写入 `set_if_changed`（当 `T: PartialEq` 且值未变时不触发通知），彻底消除大对象（如 `TextEditor` 撤销栈）的高频深拷贝。
- 落地 `GLOSSARY.md` 中已定义的 **Scope**、**Memo** 与 **Effect** 原语，并补齐 `batch()` 事务批处理与公开 `untrack()`。
- 将通知调度升级为两阶段「推脏（push-dirty）+ 按需拉取校验（pull-validate）」拓扑模型，消除菱形依赖中的中间毛刺（glitch）与重复计算；**Scope** 释放时自动清理其名下全部订阅、**Memo** 与 **Effect**。

### 2. **Runtime** 托管的组件局部状态槽（修订 ADR-0015 决策 3）

- 保持 `Component::build(&self, ctx: &mut BuildContext)` 为纯声明式不可变借用，不将 **Component** 改为有状态 `&mut self` 对象。
- 在 **Runtime** 中为每个已挂载的 `WidgetId` 维护一份类型化局部状态槽集合（经 `BuildContext` 提供类似 `use_state` / `use_signal` 的按序/按键初始化入口）。只要协调器按位置或 Key 复用旧 `WidgetId`，其托管的局部状态槽即自动延续跨父级重建保留；**Widget** 卸载时由 **Runtime** 连同其 **Scope** 一并清理。
- 标准控件库（`TextInput`、`CodeEditor`、`DatePicker`、`ComboBox`、`DropdownMenu`、`Tooltip`、`DataTable` 等）全面迁出构造函数内临时 `Signal::new(...)`，改为使用 **Runtime** 托管局部状态槽或受控外部 **Signal**，杜绝父级刷新重置内部状态；同时禁止在 `Component::build()` 内直接写外部 **Signal** 引发级联重建。

### 3. 统一重绘脏位不变量与事件分发闭环（修订 ADR-0016 / ADR-0017）

- **单一重绘真相源**：**Runtime** 显式维护统一的 `RuntimeDirtyFlags`（记录 **Widget Tree** 变更、指针 hover/pressed 交互态切换、滚动偏移或滚动条拖拽变化、活跃过渡动画步进、覆盖层栈变化与焦点变化）。所有宿主（桌面、终端、移动 **AppController**）一律按 `RuntimeDirtyFlags` 判定 `needs_redraw`，禁止仅凭 `WidgetChanges` 非空与否漏绘视觉状态帧。
- **控件优先消费 `Key::Tab`**：键盘分发先将 `Key::Tab` 投递给当前聚焦 **Widget**，仅在控件返回继续传播时由 **Runtime** 执行焦点轮转；同时将已禁用（disabled）节点排除出可聚焦序列，并在焦点切换时按需触发 `scroll_into_view`。
- **补齐已设计但未接线的运行时闭环**：
  - 桌面与终端宿主的指针按下路径统一接入覆盖层外部点击关闭（`handle_overlay_pointer_down`），确保 `Dialog`、`Popover`、`DropdownMenu`、`ComboBox`、`DatePicker` 在真实运行期支持点击外部关闭。
  - `Tooltip` 接入运行时 `TooltipDelay` 时钟；终端宿主接入滚轮滚动与带滚动偏移/覆盖层遮挡的 **Hit Test**；指针局部坐标 `local_position` 同步扣除目标节点自身滚动偏移。
  - 组件内拖拽（列宽调整、滑块、排序）统一以 ADR-0016 的 **Pointer Capture** 为唯一正式机制；在未对控件开放跨容器载荷拖拽上下文前，不在公开文档中宣称应用内载荷 Drag-and-Drop 已就绪，或明确将其收口进统一的事件上下文能力。

### 4. 声明式人体工学与布局核心补齐

- 在 `ironside-core` 为 **Style** 补齐覆盖高频属性的零开销链式 Builder，在 `ironside-widget` 提供一等布局组合原语（`row`、`col`、`stack`、`spacer`）与内联容器事件挂接能力，使简单交互元素不再被迫拆写独立 `Component` 结构体。
- 重构 `ui!` 过程宏使其直接复用链式 **Style**、一等控件构造与正确的当前节点事件绑定语义（修正绑定到外层组件句柄的语义陷阱），并要求至少核心官方示例实际采用以持续检验人体工学。
- 在 **Layout Engine** 中补齐 Taffy `border` 盒模型占位、独立 `overflow-x`/`overflow-y`、`margin: auto`、Grid `minmax`/`auto-fit` 轨道与 `Direction::Rtl` 布局方向映射，并让 **Hit Test** 感知 2D 变换逆矩阵。

## Considered Options

- **将 `Signal<T>` 全面破坏性重写为 Leptos 0.7 风格的全局 TLS `Copy` Arena 句柄**：可进一步消灭跨闭包的 `.clone()` 样板。暂不采用的原因：会破坏全部既有 crate 与外部用户的 `Signal::new(val)` 无作用域构造签名，且容易在跨测试/多运行时实例场景引入隐式全局槽泄漏；先通过 `with`/`update` + **Scope**/**Memo**/**Effect** + `use_state` 解决核心性能与正确性痛点，后续可在 **Scope** 之上增设可选 `Copy` 句柄视图而不破坏现有 API。
- **把 `Component` 改为保留实例的 `&mut self` 对象模型（类似 Qt/Flutter `State`）**：自然保留字段状态。放弃原因：与 Ironside 声明式单向重建、构造期 panic 安全 `ReconcilePlan` 以及纯函数 `build(&self)` 契约冲突，引入隐式可变共享复杂度；**Runtime** 托管的 `WidgetId` 局部状态槽在保留声明式纯度的同时达到同等状态持续性。
- **把焦点、弹层开关、光标等视图局部状态全部上移至 **Agent Kernel****：虽可跨重建持久，但会导致每帧高频交互污染 **Revision** 与线程通信，违背 ADR-0015 决策 3。

## 后果

- **好处**：消除桌面端 `:hover`/过渡动画/滚动条不重绘、弹窗外部点击失效、父级刷新丢状态、编辑器整栈深拷贝与 `Tab` 缩进死代码等最影响真实观感的体验缺陷；大幅降低编写业务界面的代码量与阅读负担。
- **代价**：`ironside-reactivity` 内部需要维护版本号/依赖边状态机以实现无毛刺拉取校验；`Runtime` 协调器需管理 `WidgetId` 状态槽生命周期；部分标准控件需要重构局部状态初始化方式与修正渲染细节（如 `ToastHost` 迁入覆盖层栈、`DataTable` 接入 **Pointer Capture** 与数值排序）。
- **风险**：**Runtime** 托管状态槽按 `build()` 内调用顺序或显式 key 索引时，若用户在条件分支中非确定性增减无 key 状态槽会引发槽位错配，因此必须同时提供调试期类型不匹配诊断并推荐使用显式局部 key。
