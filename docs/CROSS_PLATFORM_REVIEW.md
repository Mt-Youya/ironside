# Ironside 跨平台成熟度对标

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
