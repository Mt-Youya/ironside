# Ironside 跨平台成熟度对标

2026-12-29 UTC · v0.6.0 工作区 `9b28cc6` · macOS 27.0.1 arm64 · Apple M3 Pro · Rust 1.100.1

**选型结论**　适合在仓库内做桌面、无头自动化和人机协作应用试点。若团队要求用公开依赖新建项目、让同一业务稳定运行在手机和桌面，或直接烧录 ESP32，当前建议暂缓承诺。最先会遇到的是依赖解析、应用入口和宿主接线。已有的共享内核、渲染后端和测试值得保留。

按[能力矩阵](../FEATURE_MATRIX.md#L11)统计，七个目标中桌面三端为 Verified，iOS、HarmonyOS、MCU 为 Partial，Android 为 Scaffold。[版本验收规则](adr/0046-native-platform-release-evidence.md)另要求同一候选、配置和场景的实测记录。本次在仓库里没有找到满足全部条件的完整配置，**七端均待验**。历史能力记录保留，本次未修改支持等级。

## 先看五个能复现的差距

| 用户要做的事 | 本次结果 | 建议的通过条件 |
|---|---|---|
| 在仓库外新建项目 | 三个模板都生成成功，原样构建 **0/3**。临时切到本地源码后 **3/3** 能运行，但都只输出控制台信息 | 公开依赖可解析。图形模板能出现窗口、收到输入、更新一次。无头模板明确说明能观察什么 |
| 从 Android 图标进入业务 | 缺 NDK 时诊断仍报就绪。按宿主工厂顺序在 macOS 无头复现，回退后只有窗口根节点。编入并点名 Daypulse 才有 15 个节点 | 缺工具报出具体项。候选 APK 安装后普通启动可见 Today，读屏和触摸都能单次提交 |
| 在不同语言下移动光标和删除字符 | Unicode 18 的 853 条默认字素测试中，正反两个方向同时符合 **588 条**。对照库符合 **853 条** | 固定 Unicode 版本，默认边界全量回归。单列有意定制规则，再验原生输入法 |
| 重新生成三端绑定 | 原型与调用点检查通过，`bindgen --check` 失败。重新生成会删去鸿蒙原生控件导出前的一次同步 | 从同一份源生成无差异，控件首次出现及更新时均能取到最新状态 |
| 从模板得到实板固件 | 主机回环和内存渲染可运行，两个固件特性都触发显式 `compile_error!` | 原样交叉构建出可烧录产物，再在声明的板屏组合上验收 |

### 第一天的开发体验

[Flutter](https://docs.flutter.dev/platform-integration/android/setup#validate-your-setup)将检查工具链与发现设备列为上机前的步骤。[Expo](https://docs.expo.dev/develop/tools/)区分生成原生工程和本地运行。[Slint](https://docs.slint.dev/latest/docs/slint/guide/getting-started/)把语言诊断、预览与业务代码连接写进首次使用指南。建议把 Ironside 的新手验收定为从空目录到可交互窗口，再到一次可查的业务状态变更。

- **仓库内已修复。** [快速开始检查](../scripts/check-quickstart.py)和 `cargo build --locked -p ironside-ui --example hello-rsx` 均通过。Cargo 元数据为 20 个成员、16 个允许发布。旧报告里的入口失败已过时。本轮未复点窗口。
- **仓库外仍受阻。** 用当前提交编译的 CLI，在独立临时目录分别生成 [minimal、desktop-agent](../crates/cli/src/commands/scaffold/templates.rs) 与 [six-platform](../crates/cli/src/commands/scaffold/six_platform.rs)。三个 `cargo check` 都退出 101，要求 `ironside-core ^0.6.0`，查询时 [crates.io 索引](https://index.crates.io/ir/on/ironside-core)仅列 0.3.1、0.4.0、0.5.0。此结论针对仓库开发版生成的工程。发版前可用临时本地源做预检，发版后再从公开索引验一次。
- **排除依赖版本后的结果。** 在临时工作区用 `[patch.crates-io]` 指向本次源码，三个 `cargo run --offline` 分别输出 5 条绘制指令、2 个语义节点、3 个语义节点。[六端入口](../crates/cli/src/commands/scaffold/six_platform.rs#L369-L397)构造了视图，随后打印并退出。[脚手架测试](../crates/cli/tests/new_scaffold.rs#L8-L80)检查文件和源码结构，无法发现上述两类问题。
- **可读性。** [hello-rsx](../crates/ui/examples/hello-rsx.rs)把局部计数展示得很清楚。下一份示例建议对照 [Iced 编辑器](https://github.com/iced-rs/iced/blob/3997291f318a8bc06fa522f5579836fb3feb94df/examples/editor/src/main.rs#L22-L166)写一次异步保存。新人应能直接找到谁拥有草稿、何时禁用按钮、失败后怎样重试、哪次 Action 真正提交。当前 [Android Activity](../platform-shells/android/IronsideActivity.kt) 904 行，[鸿蒙 HostView](../platform-shells/harmonyos/ironside/src/main/ets/IronsideHostView.ets) 1,067 行。先用行为测试固定输入和生命周期，再按职责拆出平台桥接。两者不适用 Rust 源文件的行数限制。

## 成熟框架怎样界定跨端支持

[Flutter](https://docs.flutter.dev/reference/supported-platforms)区分支持范围、逐提交测试和不支持范围。[Qt](https://doc.qt.io/qt-6/supported-platforms.html)细化到操作系统、CPU 和编译器。[Avalonia](https://docs.avaloniaui.net/docs/supported-platforms)把每版必测与问题修复承诺写进平台分级。Ironside 已有[候选清单和证据工具](../scripts/native_validation/README.md)，还需要逐项填入真实产物和结果。[发布工作流](../.github/workflows/release.yml)目前以 Rust 包为主，未看到基于该工具验证原生支持声明的步骤。

| 目标 | 已有基础和这次检查 | 发布前最有区分度的一关 |
|---|---|---|
| macOS | 旗舰流程、桌面适配测试、示例构建通过。AccessKit 为[可选特性](../crates/ui/Cargo.toml#L16-L30) | 对实际分发包做多屏缩放、拼音、VoiceOver 激活、保留数据升级 |
| Windows | [原生 runner](../.github/workflows/ci.yml#L111-L144)覆盖 Windows，仓内有 Win32 集成。本轮未在 Windows 运行 | 安装包首启、跨 DPI 移窗后的命中和选区、讲述人、升级与卸载 |
| Linux | [Wayland 宿主](../crates/platform/src/native_island/linux/wayland.rs#L1-L18)明确拒绝外部子窗口嵌入并回退。X11 有独立实现 | X11 与 Wayland 分别验证焦点、输入法和缩放，回退后完整提交一次 |
| iOS | [已有 iPhone 历史记录](../FEATURE_MATRIX.md#L22)。本轮含旗舰特性的 Rust 目标检查和 Swift 类型检查通过 | 分测自绘输入桥和 UIKit 控件。替换中间范围、读屏、锁屏恢复后保留草稿 |
| Android | 宿主、JNI 和原生控件已有代码。当前缺 NDK，本轮未生成 APK | ARM64 物理机普通启动后，触摸和 TalkBack 各独立完成一次业务录入，再验重建 |
| HarmonyOS | [矩阵](../FEATURE_MATRIX.md#L24)记录真机渲染和触摸。本次 OHOS Rust 目标检查通过，生成文件有漂移。[英文首页](../README.md#L42)与[中文首页](../README.zh-CN.md#L42)仍标 Scaffold | 用同一签名 HAP 复测原生浮层、系统读屏逐项操作、IME 和恢复。用矩阵生成首页摘要 |
| ESP32 | 渲染器 15 项测试通过，两个示例在主机运行。板端入口受阻 | 分开验 S3、C3 与实际屏幕和总线。记录峰值 RAM、Flash、局刷边界、断连恢复和传输完成 |

### Android 安装路径的已知问题（后续处理）

1. 本机 `is --json doctor --target android` 给出 `ready=true`，检查列表只有 `rust_cargo`。[诊断实现](../crates/cli/src/commands/dev/adapter.rs#L157-L242)对 iOS 增加检查，Android 未增加。实际执行 [Android 构建脚本](../platform-shells/scripts/build-android.sh#L82-L108)报 NDK 缺失。[Android 运行计划](../crates/cli/src/commands/dev/adapter.rs#L369-L394)固定传入 `--sim`，没有在这条路径安排真机安装和启动。
2. [CI](../.github/workflows/ci.yml#L147-L174)默认未传 `--flagship`。[脚本](../platform-shells/scripts/build-android.sh#L137-L164)默认只编入 `bitmap,mobile-bridge`。[Activity](../platform-shells/android/IronsideActivity.kt#L221-L246)从 Intent 读取应用名，缺省查默认工厂，然后回退 Todo。[Rust 工厂](../crates/ui/src/mobile_bridge/lifecycle.rs#L60-L151)在未启用 `todo-app` 时挂载空组件。显式名称和编译特性必须同时满足。[iOS](../platform-shells/ios/App/IronsideAppDelegate.swift#L39)和[鸿蒙](../platform-shells/harmonyos/entry/src/main/ets/pages/Index.ets#L11)在源码中点名 Daypulse，也要确认打包时保留它。
3. 本轮在 macOS 以两组特性构建动态库，调用[公开 C 接口](../platform-shells/ios/IronsideBridge.h)，挂载 390 × 844、比例 1 的无头表面后同步并读取无障碍快照。两组的默认工厂均返回空指针，Todo 回退都仅有 Window 一个节点。按名称创建 daypulse 在精简版返回空指针，在旗舰版返回含 Today、My shelf 的 15 个节点。**这是工厂层的复现，尚无 Android 屏幕观测。**
4. [AppController](../crates/ui/src/app_controller/mod.rs#L126-L135)缺少回调时返回 Unsupported。[iOS](../platform-shells/ios/IronsideViewController.swift#L146-L166)注册了系统能力处理器。Android 和鸿蒙能找到 [Kotlin](../platform-shells/android/IronsideActivity.kt#L296) 和 [ArkTS](../platform-shells/harmonyos/ironside/src/main/ets/IronsideHostView.ets#L470) 执行入口，本轮未在两端宿主找到对应的 C 回调注册调用。[现有测试](../crates/ui/tests/mobile_os_capabilities_e2e.rs#L22)使用替身。建议先让一条设备状态查询通过真实宿主往返，分别验证成功、拒绝和未注册。

## 标准符合性和用户能看到的错误

### 文字编辑

选择与锁定的 `unicode-segmentation 1.14.0` 一致的 Unicode 18.0.0。对[仓内公开的前后字素边界函数](../crates/core/src/text/boundaries.rs#L48-L156)直接调用，使用[同一批官方测试行](https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakTest.txt)和 UTF-8 字节偏移。每行必须完整匹配所有边界才能算通过。

| 检查项 | 通过 | 未通过 | 能说明什么 |
|---|---:|---:|---|
| Ironside 从头向后扫描 | 588 / 853 | 265 | [UAX #29](https://www.unicode.org/reports/tr29/#Testing) 默认扩展字素边界 |
| Ironside 从尾向前扫描 | 588 / 853 | 265 | 与正向通过的行完全相同 |
| [unicode-segmentation 1.14.0](https://docs.rs/unicode-segmentation/1.14.0/unicode_segmentation/) 的 `grapheme_indices(true)` | 853 / 853 | 0 | 同语料、同偏移的可用参照 |
| Ironside [自动段落方向](../crates/core/src/text/bidi.rs#L22-L51) | 20 / 28 | 8 | [BidiCharacterTest](https://www.unicode.org/Public/18.0.0/ucd/BidiCharacterTest.txt) 里仅筛选方向字段为 2，比较段落级别。没有跑完整 [UAX #9](https://www.unicode.org/reports/tr9/#Bidi_Conformance_Testing) 重排 |

实际调用 [TextEditor::delete_backward](../crates/core/src/text/editor.rs#L155-L175)，分解韩文 `가` 留下 `ᄀ`，天城文 `कि` 留下 `क`，阿拉伯文 `شَ` 留下 `ش`。反例还有 `a + U+200D + b`，一次退格误删了整串。国旗 🇨🇳 和 👩🏽‍💻 的单次退格正确。轻量方向判断将阿拉伯数字视作强 RTL，导致 `+١(٢)` 的自动段落方向与官方样例相反。测试集刻意覆盖边界条件，这些比例不能估算真实用户出错率，也不能外推到系统原生文本框。

建议先统一编辑、删除、光标和选区的字素规则，评估复用上述 Rust 库的依赖和包体成本。对段落方向和光标几何，再与实际塑形后端逐行对照。引擎已有[独立预编辑状态和撤销](../crates/core/src/text/model.rs#L116-L153)。参照 [Qt 输入法事件](https://doc.qt.io/qt-6/qinputmethodevent.html#details)，一次提交后立即进入下一段组词，取消后一段再撤销，应只撤销先前的已提交文本。

### 原生交互、无障碍与兼容性

| 上游可借鉴的做法 | Ironside 中要补的验证 |
|---|---|
| [UIKit 文本接口](https://developer.apple.com/documentation/uikit/uitextinput)按范围替换、按位置查询。[React Native 输入控件](https://github.com/facebook/react-native/blob/06c4c425d7a01effc8dac4e1ac98743de0768cf6/packages/react-native/React/Fabric/Mounting/ComponentViews/TextInput/RCTTextInputComponentView.mm#L510-L591)用事件计数约束旧回写 | [iOS 自绘桥](../platform-shells/ios/IronsideTextInputBridge.swift#L281-L346)的 replace 忽略范围，最近位置固定返回末尾，字符范围返回 nil。让光标位于末尾，替换“甲乙丙”中的“乙”，期望“甲中丙”。再测点击行中、选区拖动及乱序回写。原生 UITextField 另验 |
| [Compose AndroidView](https://github.com/androidx/androidx/blob/ab45b1d150b1316bb3cbd61d6be25ae263cca965/compose/ui/ui/src/androidMain/kotlin/androidx/compose/ui/viewinterop/AndroidView.android.kt#L128-L165)区分重置和释放，[Avalonia](https://github.com/AvaloniaUI/Avalonia/blob/d6edb46ce04f983892a61d3abf906014d3f5ec8d/src/Avalonia.Controls/NativeControlHost.cs#L82-L135)区分暂时脱离与销毁 | 在[已有回写抑制测试](../crates/ui/tests/native_controls_adr0041.rs)上增加滚出、移窗、重挂载、关闭和旧回调迟到。检查新行不继承旧选区，句柄最终只释放一次 |
| [Compose iOS](https://kotlinlang.org/docs/multiplatform/compose-ios-accessibility.html)连接自动化定位与系统语义，[AccessKit](https://docs.rs/accesskit/0.25.0/accesskit/struct.TreeUpdate.html)明确更新节点、父子关系和键盘焦点 | [iOS 桥](../platform-shells/ios/IronsideAccessibility.swift#L164-L240)关闭 VoiceOver 时清空自绘元素，更新后重建元素对象。[鸿蒙自绘表面](../platform-shells/harmonyos/ironside/src/main/ets/IronsideHostView.ets#L960-L979)暴露摘要和焦点描述。分测自动化定位、读屏逐项浏览、更新后焦点保持、双击只提交一次 |
| [Kotlin 兼容性指南](https://kotlinlang.org/docs/api-guidelines-backward-compatibility.html)分别检查源码、二进制和行为 | 用上版 Rust 客户代码、旧宿主 C 接口和旧 Action 轨迹各测一次。[稳定度表](STABILITY.md#L31)还列出当前工作区不存在的 `ironside` 包，需以 Cargo 元数据校对 |

**鸿蒙有一处可定位的生成文件差异。** 本轮 `check-mobile-env.sh --skip-cargo` 通过 10 项、跳过 6 项、失败 0 项，核对了 58 个原型和 210 个调用点。另跑 [CI 中的生成校验](../.github/workflows/ci.yml#L103-L105)却退出 1。在临时干净归档重新生成后对比，唯一区别是[导出原生控件前](../platform-shells/harmonyos/ironside/src/main/cpp/ironside_control_napi_gen.c#L419)少了 `ironside_app_sync_if_dirty(app)`。这能证明生成物不一致，不能证明发生了二进制不兼容。建议用首次打开表单和编辑后的最新值保护此行为，把同步约定放回[生成器](../crates/xtask/src/bindgen/napi.rs)或稳定的非生成调用层。

鸿蒙嵌入还可以对照 [Kuikly 鸿蒙接入指南](https://github.com/Tencent-TDS/KuiklyUI/blob/main/docs/QuickStart/harmony.md)与[挂载源码](https://github.com/Tencent-TDS/KuiklyUI/blob/main/core-render-ohos/src/main/ets/KRNativeRender.ets#L91-L150)。它通过 NodeContent、createNativeRoot 和 ContentSlot 将内容嵌入 ArkUI。[ArkUI-X](https://github.com/arkui-x/docs/blob/master/en/ArkUI-X-Overview.md)则提供跨移动端共享 ArkUI 应用的参照。建议用同一表单分别跑全屏和局部嵌入，逐项核对焦点、父容器裁剪、键盘避让和读屏动作。仅挂载根节点还无法证明控件级行为正确。

## 性能和架构

### 工作区微基准

同机连续启动 10 个独立 Release 测试进程，6 个测试每轮全部通过。表中每列单独取 10 轮统计量的中位数，单位毫秒。保留所有轮次，包含慢轮。分位数沿用[程序下取整算法](../crates/testing/tests/public_benchmarks.rs#L53-L68)，没有合并不同轮次的原始样本。

| 路径 | 每轮样本 | P50 中位 | P95 中位 | 各轮 P50 范围 |
|---|---:|---:|---:|---:|
| [万行变高虚拟列表](../crates/testing/tests/public_benchmarks.rs#L155-L241)，最高挂载 47 节点 | 60 | 0.183 | 0.222 | 0.176–0.198 |
| [千节点修改一个信号](../crates/testing/tests/public_benchmarks.rs#L272-L321) | 100 | 0.268 | 0.296 | 0.251–0.519 |
| [千张卡片单处脏区差分](../crates/testing/tests/public_benchmarks.rs#L379-L474) | 100 | 0.104 | 0.116 | 0.101–0.108 |
| [24 段富文本离屏提交](../crates/testing/tests/public_benchmarks.rs#L568-L629) | 30 | 1.939 | 2.045 | 1.810–2.033 |
| 同场景完整回读 | 15 | 3.493 | 4.719 | 3.285–3.872 |
| [51 个语义节点的动作分发与投影](../crates/testing/tests/public_benchmarks.rs#L717-L771) | 1,000 | 0.038 | 0.044 | 0.036–0.039 |

从构造离屏 GPU 到首次 RGBA 回读的 10 个值依次为 136.98、94.07、121.55、102.90、330.90、98.38、76.47、56.96、73.98、58.76 ms。中位数 96.23 ms，缓存与温度未控制。这个计时不含应用启动和系统呈现。15 个样本的 P95、P99 会取同一项，故不解释回读 P99。[静息测试](../crates/testing/tests/public_benchmarks.rs#L776)每轮逻辑时钟走 5 秒触发 0 帧，功耗尚未测量。

### 单点更新究竟节省了什么

在临时归档内扩展[公开测试 2](../crates/testing/tests/public_benchmarks.rs#L247-L321)。构建 N−1 个静态文本和一个响应式叶节点，宽 600、高 24×N，让整棵树可见。各规模循环轮换 5 轮，每轮预热 5 次、测量 100 次。用同一时钟在运行时更新并取树后、同步及计算布局后、生成场景后打点。取各轮 P50 的中位数，单位 ms，各列独立取中位。

| 可见节点 | 重建节点 | 场景绘制指令 | 更新和取树 | 布局同步与计算 | 场景构建 | 总耗时 |
|---:|---:|---:|---:|---:|---:|---:|
| 100 | 1 | 100 | 0.004 | 0.013 | 0.012 | 0.030 |
| 1,000 | 1 | 1,000 | 0.026 | 0.112 | 0.119 | 0.260 |
| 5,000 | 1 | 5,000 | 0.141 | 0.661 | 0.653 | 1.466 |
| 10,000 | 1 | 10,000 | 0.346 | 2.546 | 2.198 | 5.142 |

**局部重建生效，后续工作仍随可见规模增长。** 从 1,000 到 10,000 个可见节点，此路径耗时约为原来的 19.8 倍。该实验刻意扩大视口，和只挂载 47 节点的万行列表用途不同。场景指令数量也不等于 GPU 提交次数。下一步先在真实 Daypulse 滚动和文本编辑中统计布局访问节点、重复测量、场景重发及批次，再决定缓存范围。

- [Xilem](https://github.com/linebender/xilem/blob/main/xilem/ARCHITECTURE.md)把短生命周期视图与持久元素分开。[React Native](https://reactnative.dev/architecture/render-pipeline)明确渲染、提交和原生挂载的时序。建议在现有 Signal、布局、RenderScene、原生岛和实际呈现之间传递同一帧标识，单独记录耗时。
- [FlashList v2](https://shopify.engineering/flashlist-v2)提供变高列表参照，[Reanimated](https://docs.swmansion.com/react-native-reanimated/docs/guides/performance/)区分触发布局的属性和变换。现有基准预先给定两档高度。再测异步图片撑高、头部插入、快速反向滚动，观察空白、锚点偏移、复用串值和动画中的点击命中。
- [Impeller](https://docs.flutter.dev/perf/impeller)在引擎构建期处理着色器并预建管线。Ironside [核心管线在初始化时创建](../crates/render/gpu/src/renderer/pipeline/warmup.rs#L5-L45)，仓内对扩展混合预热的显式调用只找到[测试](../crates/render/gpu/tests/gpu_vector_tessellation.rs#L645-L653)。先测首用卡顿、缓存命中与启动代价，再决定是否在宿主预热。

### 如何做可信的横向性能比较

首轮选 Flutter 和 Slint，另用原生控件做平台参照。[Flutter 的复杂滚动任务](https://github.com/flutter/flutter/blob/master/dev/devicelab/bin/tasks/complex_layout_scroll_perf__timeline_summary.dart)配合[真机性能指南](https://docs.flutter.dev/perf/ui-performance)适合建立可重复负载。[JetBrains 的 LazyGridImageView](https://github.com/JetBrains/compose-multiplatform/tree/master/benchmarks/showcases/LazyGridImageView)让 Compose Multiplatform、Jetpack Compose 和 SwiftUI 用三列网格展示同一组 999 张本地图片，可以借鉴其控制变量方法。

遵循 [ADR-0047](adr/0047-installed-app-and-board-validation.md)，冻结字体、数据、视口、行高、设备、优化模式、温度和刷新率，轮换运行顺序。每方每种缓存条件至少 10 次独立启动，每个可比配置累计至少 1,000 个实际呈现帧。记录首帧、首次可交互、输入到呈现、超期帧占比、P95/P99、最大值、峰值内存和安装体积。小样本启动列出逐次值。缺测项保留为空。

- [Android Macrobenchmark](https://developer.android.com/topic/performance/benchmarking/macrobenchmark-metrics)区分初次显示与完整显示，API 31 起可观察帧超期。Ironside 使用独立 SurfaceView，要先核实实际 GPU 内容所在图层的时间戳，避免只量到宿主视图。
- [Apple XCTest](https://developer.apple.com/videos/play/wwdc2020/10077/)用每秒累积的卡顿毫秒数衡量体验。Apple 给出的良好体验参考为低于 5 ms/s，适合作为 iOS 起始参考。120 Hz 的名义间隔约 8.33 ms，单个 GPU pass 用时无法证明整帧按期显示。
- [Slint MCU](https://docs.slint.dev/latest/docs/rust/slint/docs/mcu/)示范逐行输出和双行缓冲 DMA，[LVGL](https://docs.lvgl.io/8.3/_downloads/39cea4971f327964c804e4e6bc96bfb4/LVGL.pdf#page=262)要求传输完成后通知刷新就绪。仓内[主机回环](../platform-shells/embedded/esp32/bridge-esp-hal/src/bin/esp32_bridge.rs#L8-L40)收到 1 个 ACK，[独立渲染示例](../platform-shells/embedded/esp32/standalone-esp-idf/src/bin/standalone_demo.rs#L8-L30)以 2,048 B 分块缓冲向内存写入 80 块、153,600 B。该缓冲大小不代表整板峰值 RAM。在两份示例各自的目录内对主机目标执行 `cargo check --features esp32-firmware` 和 `cargo check --features esp-idf-firmware`，均触发入口的显式编译错误。需要先实现板端主循环、总线与输入，再量传输完成时间，亮屏延迟需独立光学测量。

## 建议的交付顺序

1. **优先验证 iOS。** 从仓内构建并安装 Daypulse，按[共享业务场景](../crates/ui/src/flagship/tests.rs#L338-L455)取消一次拼音预编辑，录入“阅读📚”和 55 分钟，切后台恢复后提交一次。核对 10,001 条记录、570 分钟和重开草稿为空。重置后用 VoiceOver 复跑。
2. **补齐 iOS 交互与性能证据。** 分测自绘和 UIKit 控件的字素删除、范围替换、跨行选区与焦点。显式开启 `mobile-bridge` 运行[相关测试](../crates/ui/Cargo.toml#L138-L163)，再采集真机的启动、滚动、编辑与静息数据。
3. **保留延期项。** 按 [ADR-0049](adr/0049-distributable-starters-and-native-entrypoints.md) 记录三个脚手架、Android 和 ESP32 的恢复条件。这些事项均不影响 iOS 验收。

## 40 个开源仓库的星数与阅读重点

星数取自 2026-12-29 22:25–22:26 UTC 的 [GitHub 仓库 API](https://docs.github.com/en/rest/repos/repos#get-a-repository) 返回值 `stargazers_count`，其中 25 个超过一万星。下表是筛选清单，正文重点核查了与本仓库直接相关的实现。Kuikly 与 ArkUI-X 作为额外的鸿蒙参考，未计入这 40 个仓库。Zed 的数字属于整个编辑器仓库，Qt 和 OpenHarmony 的数字只代表所列镜像或模块。Electron、Tauri 等只参考开发工具与分发，保留 Ironside 生产零 Web 运行时的约束。

**口碑单独看。** [Stack Overflow 2024 同题调查](https://survey.stackoverflow.co/2024/technology/#2-other-frameworks-and-libraries)有 45,166 份该题回复。用过某项技术的人中，愿意继续使用的比例为 Tauri 73.8%、Flutter 60.6%、React Native 56.5%、.NET MAUI 53.1%、Qt 46.5%、Electron 41.4%。分母随技术不同。选用这个年份是因为同表覆盖这六项。这是历史续用意愿，无法代表今天所有项目的满意度或性能。

| 分组 | 项目与 Stars | 最值得阅读或实测的内容 |
|---|---|---|
| 移动和桌面 | [Flutter](https://github.com/flutter/flutter) · 181,906 | 复杂滚动、设备实验室、声明支持与实际测试的差异 |
| 移动和桌面 | [React Native](https://github.com/react/react-native) · 127,264 | Fabric 提交与原生挂载、输入事件序号 |
| 移动和桌面 | [Avalonia](https://github.com/AvaloniaUI/Avalonia) · 32,010 | 平台维护分级与 NativeControlHost |
| 移动和桌面 | [.NET MAUI](https://github.com/dotnet/maui) · 23,327 | Handler 属性映射、断开与清理 |
| 移动和桌面 | [Compose Multiplatform](https://github.com/JetBrains/compose-multiplatform) · 19,551 | 语义映射和同负载原生对照 |
| 移动和桌面 | [Kivy](https://github.com/kivy/kivy) · 19,035 | 多点触摸、手势和事件传播 |
| 移动和桌面 | [React Native Windows](https://github.com/microsoft/react-native-windows) · 17,398 | Windows 输入、辅助技术和原生组件 |
| 移动和桌面 | [wxWidgets](https://github.com/wxWidgets/wxWidgets) · 7,353 | 跨桌面原生控件的公共接口 |
| 移动和桌面 | [Qt Base](https://github.com/qt/qtbase) · 3,139 | 输入法、工具链与支持配置 |
| Rust UI | [Zed / GPUI](https://github.com/zed-industries/zed) · 97,833 | 复杂编辑器、窗口和工作区交互 |
| Rust UI | [Dioxus](https://github.com/DioxusLabs/dioxus) · 40,286 | 声明式入口、信号和开发循环 |
| Rust UI | [egui](https://github.com/emilk/egui) · 33,130 | 即时模式工具面板与重绘请求 |
| Rust UI | [Iced](https://github.com/iced-rs/iced) · 32,409 | 可读的消息、状态、视图和异步任务 |
| Rust UI | [Slint](https://github.com/slint-ui/slint) · 25,171 | 声明式预览与小内存设备渲染 |
| Rust UI | [Makepad](https://github.com/makepad/makepad) · 7,677 | 实时样式和自绘组件 |
| Rust UI | [Xilem](https://github.com/linebender/xilem) · 5,658 | 短期 View 和持久 Element 的增量更新 |
| 工具与分发 | [Electron](https://github.com/electron/electron) · 124,703 | 桌面进程生命周期和发布渠道 |
| 工具与分发 | [Tauri](https://github.com/tauri-apps/tauri) · 114,358 | 安装包、签名与更新体验 |
| 工具与分发 | [Expo](https://github.com/expo/expo) · 54,346 | 一条命令从应用配置生成原生工程 |
| 工具与分发 | [Appium](https://github.com/appium/appium) · 22,394 | 独立的系统自动化驱动 |
| 工具与分发 | [Maestro](https://github.com/mobile-dev-inc/Maestro) · 16,899 | 用可读步骤表达端到端业务 |
| 图形与窗口 | [Godot](https://github.com/godotengine/godot) · 123,170 | 场景生命周期、资源导入、目标导出 |
| 图形与窗口 | [Dear ImGui](https://github.com/ocornut/imgui) · 77,680 | 渲染后端和平台输入后端分离 |
| 图形与窗口 | [wgpu](https://github.com/gfx-rs/wgpu) · 18,966 | 适配器选择、表面丢失和恢复 |
| 图形与窗口 | [SDL](https://github.com/libsdl-org/SDL) · 17,317 | 输入、显示器、窗口事件 |
| 图形与窗口 | [GLFW](https://github.com/glfw/glfw) · 15,521 | 高 DPI 窗口尺寸与帧缓冲尺寸 |
| 图形与窗口 | [Skia](https://github.com/google/skia) · 11,128 | 图元、裁剪、字形和图层基准 |
| 图形与窗口 | [React Native Skia](https://github.com/wcandillon/react-native-skia) · 8,828 | 自绘画布与宿主组合 |
| 图形与窗口 | [winit](https://github.com/rust-windowing/winit) · 6,364 | 暂停恢复、重复事件和窗口销毁 |
| 图形与窗口 | [Vello](https://github.com/linebender/vello) · 4,617 | 矢量场景编码和 GPU 计算管线 |
| 交互与文本 | [Reanimated](https://github.com/software-mansion/react-native-reanimated) · 11,177 | 变换、布局代价与命中同步 |
| 交互与文本 | [FlashList](https://github.com/Shopify/flash-list) · 7,268 | 变高、复用和高速滚动时的空白 |
| 交互与文本 | [Taffy](https://github.com/DioxusLabs/taffy) · 3,909 | 布局缓存与失效传播 |
| 交互与文本 | [cosmic-text](https://github.com/pop-os/cosmic-text) · 2,219 | 塑形、字形定位和光标几何 |
| 交互与文本 | [ICU4X](https://github.com/unicode-org/icu4x) · 1,901 | 本地化数据裁剪和格式化 |
| 交互与文本 | [AccessKit](https://github.com/AccessKit/accesskit) · 1,600 | 焦点、增量语义树与动作回传 |
| 嵌入式与鸿蒙 | [LVGL](https://github.com/lvgl/lvgl) · 25,511 | 刷新完成、内存和总线效率 |
| 嵌入式与鸿蒙 | [embedded-graphics](https://github.com/embedded-graphics/embedded-graphics) · 1,362 | DrawTarget 和连续像素写入 |
| 嵌入式与鸿蒙 | [ohos-rs](https://github.com/ohos-rs/ohos-rs) · 258 | Rust 到 ArkTS 的绑定和打包 |
| 嵌入式与鸿蒙 | [ArkUI Ace Engine](https://github.com/openharmony/arkui_ace_engine) · 17 | 平台事件和无障碍语义，需按实际 SDK 复核 |

## 复核记录

本轮通过 65 个定向 Rust 测试，包括移动桥及 Daypulse 等 9 个测试目标共 32 项、旗舰应用单测 5 项、桌面集成 9 项、渲染器主机测试 15 项、视觉黄金 4 项。另有候选验收工具的 14 个 Python 测试及前述微基准。未运行完整工作区门禁，未安装、签名、烧录或在新真机上采样。Cargo 另提示工作区 `ironside-render-pdf` 依赖声明未使用，以及 `block 0.1.6` 未来 Rust 兼容性警告。

<details>
<summary>复现构建、测试、仓外模板与失败的生成校验</summary>

在仓库根目录执行。最后的模板解析取决于运行当日公开索引。生成校验只读。

```sh
python3 -B scripts/check-quickstart.py
python3 -B -m unittest discover -s scripts/native_validation
cargo build --locked -p ironside-ui --example hello-rsx
cargo test --locked -p ironside-ui --features mobile-bridge \
  --test daypulse_unified_human_agent --test mobile_os_and_a11y_bridge \
  --test mobile_input_gaps --test mobile_native_island --test native_controls_adr0041 \
  --test incremental_a11y_and_wcag --test mobile_os_capabilities_e2e \
  --test mobile_safe_area_and_ffi --test app_controller_mobile
cargo test --locked -p ironside-ui --lib flagship::tests
cargo test --locked -p ironside-ui --features a11y-accesskit,desktop-services --test desktop_native_integrations
cargo test --locked -p ironside-render-embedded --all-features
cargo test --locked -p ironside-testing --test visual_goldens
for target in aarch64-apple-ios aarch64-unknown-linux-ohos; do
  cargo check --locked -p ironside-ui --target "$target" --no-default-features --features bitmap,mobile-bridge,flagship
done
bash platform-shells/scripts/check-mobile-env.sh --skip-cargo
for run in 1 2 3 4 5 6 7 8 9 10; do
  cargo test --release --locked -p ironside-testing --test public_benchmarks -- --nocapture --test-threads=1
done
cargo build --locked -p ironside-cli --bin is
target/debug/is --json doctor --target android
out=$(mktemp -d)
for t in minimal desktop-agent six-platform; do
  target/debug/is --json new "audit-$t" --template "$t" --dir "$out"
  (cd "$out/audit-$t" && cargo check)
done
cargo run --locked -p ironside-xtask -- bindgen --check
```

</details>

<details>
<summary>复现 Unicode 18 的字素和段落方向检查</summary>

以下脚本在仓库外建临时项目，通过路径引用本次 `ironside-core`。两个测试文件来自 Unicode 官方公开数据，脚本使用与本轮相同的字节边界比较方法。

```sh
root="$PWD"
out=$(mktemp -d)
(
  set -eu
  cd "$out"
  mkdir src
  cat > Cargo.toml <<TOML
[package]
name = "unicode-probe"
version = "0.1.0"
edition = "2024"
[dependencies]
ironside-core = { path = "$root/crates/core" }
unicode-segmentation = "=1.14.0"
TOML
  curl -fsSLO https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakTest.txt
  curl -fsSLO https://www.unicode.org/Public/18.0.0/ucd/BidiCharacterTest.txt
  cat > src/main.rs <<'RS'
use ironside_core::text::{base_direction, TextDirection, next_grapheme_boundary as next,
                          prev_grapheme_boundary as prev};
use unicode_segmentation::UnicodeSegmentation;
fn cp(v: &str) -> char { char::from_u32(u32::from_str_radix(v, 16).unwrap()).unwrap() }
fn main() {
    let mut counts = [0usize; 5];
    for row in std::fs::read_to_string("GraphemeBreakTest.txt").unwrap().lines() {
        let (mut s, mut expected) = (String::new(), vec![]);
        for w in row.split('#').next().unwrap().split_whitespace() {
            match w { "÷" => expected.push(s.len()), "×" => (), v => s.push(cp(v)) }
        }
        if s.is_empty() { continue }
        let f = expected.windows(2).all(|p| next(&s, p[0]) == p[1]);
        let r = expected.windows(2).rev().all(|p| prev(&s, p[1]) == p[0]);
        let u = s.grapheme_indices(true).map(|(i, _)| i).chain([s.len()]).eq(expected);
        for (n, ok) in counts.iter_mut().zip([true, f, r, f && r, u]) { *n += ok as usize; }
    }
    println!("总数、正向、反向、双向、对照 {counts:?}");
    let (mut n, mut passed) = (0, 0);
    for row in std::fs::read_to_string("BidiCharacterTest.txt").unwrap().lines() {
        let w: Vec<_> = row.split('#').next().unwrap().trim().split(';').collect();
        if w.len() != 5 || w[1] != "2" { continue }
        let s: String = w[0].split_whitespace().map(cp).collect();
        let actual = match base_direction(&s) { TextDirection::Ltr => "0", TextDirection::Rtl => "1" };
        n += 1;
        if actual == w[2] { passed += 1; }
    }
    println!("自动段落方向 {passed}/{n}");
}
RS
  cargo run --quiet
)
```

</details>

---

<details>
<summary>历史评估 · b7daf2f · 保留 ADR-0046 引用时的观察，当前状态见上文</summary>

2026-12-29 · 工作区基线 `b7daf2f` · Apple M3 Pro · 评估范围为七个原生目标，另看无头与终端。本文是一份评估，不改变官方支持等级。

**判断**　Ironside 已具备可测的共享 UI 引擎、桌面工程链和独立语义内核。要让团队放心把同一个产品交付到多个系统，当前最缺的是可复现的首次运行、按系统版本界定的承诺，以及端到端的交互和性能记录。现有证据不足以比较框架速度排名。

## 先看开发者拿到仓库的第一天

- [README 快速开始](../README.md#L80) 指向 `crates/ironside/examples/counter.rs`。实际执行 `cargo run -p ironside --example counter --locked` 返回 `package(s) ironside not found in workspace`。[性能报告](BENCHMARKS.md#L35) 的包体复现也引用它。当前 Cargo 元数据为 20 个成员，[上下文](../CONTEXT.md) 写了 21 个。建议从干净检出运行文档第一条命令，包体测试绑定同一个示例。
- 现有 [hello-rsx](../crates/ui/examples/hello-rsx.rs) 已通过 `cargo check -p ironside-ui --example hello-rsx --locked`。只验证了编译检查，未启动窗口。对照 [Iced 计数器](https://github.com/iced-rs/iced/blob/master/examples/counter/src/main.rs)，Ironside 的局部状态写法简短，Iced 则把消息、更新、视图和测试放在同一处。建议保留简短入口，再配一份可测的输入、异步操作和错误恢复示例，让用户看到何时需要 KernelApp。
- [鸿蒙宿主](../platform-shells/harmonyos/ironside/src/main/ets/IronsideHostView.ets) 本次检查为 1,039 行，同时包含控件、宿主协调、无障碍同步。建议先隔离控件映射和无障碍动作回传，用同一交互测试保护拆分。Rust 的 500 行规则不适用于此 ETS 文件。

## 七个目标分别能承诺什么

以下依据[根目录矩阵](../FEATURE_MATRIX.md#L10)、[持续集成配置](../.github/workflows/ci.yml)和[历史记录](../CONTEXT.md#L106)。Verified 的仓库定义允许自动测试或交叉构建作为依据。本次没有重跑其他系统或真机。

| 目标 | 已有证据 | 下一个验收点 |
|---|---|---|
| macOS | Verified，macOS runner、Metal、AppKit | 中日韩输入法、VoiceOver、多屏缩放、签名安装后升级 |
| Windows | Verified，Windows runner、Win32、DX12 | 跨 DPI 拖窗、讲述人、中文组合输入、安装升级 |
| Linux | Verified，Ubuntu 测试、X11，Wayland 原生岛有降级 | X11 与 Wayland 分列，验证焦点、输入法及降级路径 |
| iOS | Partial，历史 iPhone 真机记录，CI 编译模拟器目标 | 触摸、VoiceOver 操作、软键盘避让、切后台恢复 |
| Android | Scaffold，CI 有 NDK、JNI、Gradle 与 AAR 构建步骤 | 实机安装、冷启动、滑动、TalkBack、旋转和进程重建 |
| HarmonyOS | Partial，矩阵记录 nova 16 渲染与触摸，CONTEXT 第 106、107 行互相冲突 | 核实输入法、系统读屏、后台恢复，归档设备和 HAP 版本 |
| MCU | Partial，主机侧驱动、协议、2 KB 分块渲染 | ESP32 实板烧录，测总线传输完成、峰值 RAM、输入到亮屏、断连恢复 |

无头与终端有独立价值。用同一 Action 脚本断言界面和无头运行后的语义状态一致，再用系统读屏操作验证焦点与动作回传。两项测试各自能发现另一项看不到的问题。

## 20 个开源项目如何取舍

星数来自当天 [GitHub 仓库 API](https://docs.github.com/en/rest/repos/repos#get-a-repository) 的 stargazers_count 快照。前两列用于筛选和定位源码。右列是建议借鉴的部分。不同生态、镜像和组件库的星数不能直接比较。未取得全组可比的开发者满意度样本，也没有同机竞品跑分。

| 仓库 | Stars | 推荐先读或实测 |
|---|---:|---|
| [Flutter](https://github.com/flutter/flutter/blob/master/dev/devicelab/bin/tasks/complex_layout_scroll_perf__timeline_summary.dart) | 181,910 | [真机实验室](https://github.com/flutter/flutter/blob/master/dev/devicelab/README.md)把复杂滚动做成重复任务，[支持表](https://docs.flutter.dev/reference/supported-platforms)单列 CI 覆盖 |
| [React Native](https://reactnative.dev/architecture/render-pipeline) | 127,268 | 用 Render、Commit、Mount 的分段方法定位原生控件何时生效 |
| [Tauri](https://github.com/tauri-apps/tauri) | 114,355 | 借鉴安装包、权限与工具链体验，保留本项目零 Web 约束 |
| [Dioxus](https://github.com/DioxusLabs/dioxus/blob/main/packages/desktop/README.md) | 40,285 | 关注声明式入口和开发循环，区分 WebView 桌面后端 |
| [egui](https://github.com/emilk/egui) | 33,126 | 比较即时模式写工具面板的代码量和重绘成本 |
| [Iced](https://github.com/iced-rs/iced/blob/master/examples/counter/src/main.rs) | 32,409 | 读更新函数、消息类型和交互测试 |
| [Avalonia](https://docs.avaloniaui.net/docs/supported-platforms) | 32,008 | 每个大版本重新评估三级平台支持 |
| [LVGL](https://github.com/lvgl/lvgl/blob/master/demos/benchmark/lv_demo_benchmark.c) | 25,509 | 用相同显示器、像素格式和总线跑图元场景 |
| [Slint](https://docs.slint.dev/latest/docs/rust/slint/docs/mcu/) | 25,170 | Rust 与 MCU 最贴近的参照，核对事件循环、输入、缓冲策略 |
| [.NET MAUI](https://github.com/dotnet/maui) | 23,327 | 追踪一个原生输入控件的属性、事件与销毁 |
| [Compose Multiplatform](https://kotlinlang.org/docs/multiplatform/compose-ios-accessibility.html) | 19,550 | 从共享语义追到 iOS 读屏与自动化定位 |
| [wgpu](https://github.com/gfx-rs/wgpu) | 18,964 | 区分后端适配器、驱动和表面恢复，记录实际使用的 GPU |
| [Reanimated](https://github.com/software-mansion/react-native-reanimated) | 11,177 | 在业务更新繁忙时测手势和动画 |
| [Skia](https://github.com/google/skia) | 11,127 | 分离图元基准与整屏场景，比较文字、裁剪和图层成本 |
| [Makepad](https://github.com/makepad/makepad) | 7,678 | 比较改样式到看到结果的耗时与状态保留 |
| [winit](https://github.com/rust-windowing/winit) | 6,365 | 检查窗口生命周期、唤醒和事件循环 |
| [Xilem](https://github.com/linebender/xilem/blob/main/xilem/ARCHITECTURE.md) | 5,657 | 对照轻量视图树与持久元素，说明状态归属与增量更新 |
| [Qt Base](https://github.com/qt/qtbase) | 3,139 | [Qt 配置表](https://doc.qt.io/qt-6/supported-platforms.html)细到 OS、架构、工具链，参考设备可定位 |
| [AccessKit](https://github.com/AccessKit/accesskit) | 1,600 | 检验增量语义树和辅助技术动作回传 |
| [OpenHarmony ArkUI](https://github.com/openharmony/arkui_ace_engine) | 17 | 作为平台实现参考，单独核对目标 HarmonyOS SDK 行为 |

## 本次复测及其边界

执行 `cargo test --release -p ironside-testing --test public_benchmarks --locked -- --nocapture --test-threads=1`，6 项均通过。下表按[测试程序](../crates/testing/tests/public_benchmarks.rs)输出换算为毫秒，四舍五入。

| 场景 | 样本 | P50 | P95 | P99 |
|---|---:|---:|---:|---:|
| 万行变高列表，峰值挂载 47 节点 | 60 | 0.189 | 0.220 | 0.568 |
| 千节点单信号更新，1 个脏节点，1,000 条绘制指令 | 100 | 0.271 | 0.297 | 0.306 |
| 千节点单处变化的脏区差分 | 100 | 0.105 | 0.109 | 0.112 |
| 24 段富文本离屏提交 | 30 | 1.846 | 2.077 | 2.138 |
| 富文本离屏完整回读 | 15 | 3.442 | 4.761 | 4.761 |
| 51 个语义节点的动作分发与投影 | 1,000 | 0.036 | 0.039 | 0.041 |

- [列表计时](../crates/testing/tests/public_benchmarks.rs#L220)从信号写入后到场景构建结束。未包含平台输入、GPU、合成和呈现。千节点结果也说明局部重建仍会产生整棵树的绘制指令，值得先量化场景构建成本。
- [离屏首轮](../crates/testing/tests/public_benchmarks.rs#L568)为 942.12 ms，与已有报告的 80.84 ms 差异明显。缓存状态未控制，不能据此判定回退。应分冷缓存和热缓存各跑多次，另测进程启动到首次可交互。
- [分位数实现](../crates/testing/tests/public_benchmarks.rs#L54)使用向下取整的数组下标，15 次回读的 P95 和 P99 都取第 14 个值。建议扩大样本并同时保留最大值和超时次数。[静息项](../crates/testing/tests/public_benchmarks.rs#L776)推进逻辑时钟 5 秒触发 0 帧，功耗仍需系统工具测量。
- [CI](../.github/workflows/ci.yml#L130) 调用预算检查；[GPU 预算](../crates/testing/tests/perf_budgets.rs#L667)能抓明显回退，仍需独立验证 60 Hz 和 120 Hz 的实际呈现期限。

## 建议按这个顺序验收

1. **先让新用户跑通。** 从干净检出验证 README、包体命令、成员数和平台声明。每个目标记录系统版本、架构、构建模式、设备、提交号、最近成功日期及已知降级。
2. **同一业务流跨端回归。** 用 Daypulse 启动、滚动、编辑中文与 Emoji、读屏激活、切后台恢复。核对选区、焦点、内容、滚动锚点和语义状态。先覆盖 Android 真机，再补 iOS 与鸿蒙缺项。桌面增加键鼠、窗口缩放和安装升级。MCU 另跑适配板卡的输入与刷屏任务。
3. **再做可比性能实验。** 先选 Flutter 与 Slint，实现相同数据、字体、行高、视口与动画，固定设备、刷新率、温度和构建模式。每组至少 10 次独立启动，滚动累计至少 1,000 个呈现帧，记录启动至可交互、帧超期占比、P95/P99、峰值内存和安装体积。保留原始轨迹和异常轮次。参照 [Flutter 性能分析](https://docs.flutter.dev/perf/ui-performance)、[Android Macrobenchmark](https://developer.android.com/topic/performance/benchmarking/macrobenchmark-metrics) 和 [Apple XCTest 卡顿测量](https://developer.apple.com/videos/play/wwdc2020/10077/)。

</details>
