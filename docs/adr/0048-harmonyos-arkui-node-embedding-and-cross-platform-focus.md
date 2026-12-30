# 0048  鸿蒙 ArkUI 节点嵌入与跨端差异化收口

## 状态

已采纳，2026-12-30。补充 ADR-0028、0035、0041、0042、0043、0046、0047；保留 ADR-0024 与 ADR-0026 的零 Web 运行时与零 WebView 约束。

## 背景

2026-12-30 对高星开源跨端框架的源码与文档核对显示，鸿蒙上的主流结合方式是「ArkTS 薄壳 + C-API 挂载自绘引擎 + NAPI 桥 + ohpm 分发 + DevEco/hvigor/hdc 工具链」：

- 腾讯 [Kuikly](https://github.com/Tencent-TDS/KuiklyUI)（3,680 stars，QQ 等 20+ 应用、5 亿 DAU 验证）在鸿蒙侧由 `@kuikly-open/render` 通过 ArkUI C-API `NodeContent` + `ContentSlot` 将自绘原生节点挂入 ArkUI 节点树（`core-render-ohos/src/main/ets/KRNativeRender.ets` → `render.createNativeRoot(nodeContent, instanceId)`，`libkuikly.so` 承载引擎），AOT 包体约 Android 300 KB / iOS 1.2 MB；
- 华为官方 [ArkUI-X](https://github.com/arkui-x/docs) 以 ArkTS + 方舟编译器扩展到 HarmonyOS/Android/iOS，不含桌面、MCU 或 Agent 面；
- [Lynx](https://github.com/lynx-family/lynx)（15,333 stars）以自有渲染引擎与多线程引擎追求瞬启与流畅；
- [Flutter](https://github.com/flutter/flutter)（181,906 stars）Impeller 以构建期预编译 shader、离线 PSO、可插拔后端和 devicelab 真机实验室建立可预测性能；
- OpenHarmony-SIG 的 `flutter_flutter`（Gitee 1.3K stars，3.7.12-ohos-1.0.4，API 12+，`flutter build hap`）与 `ohos_react_native` 分别代表 Dart/TS 生态经由 C-API/NAPI 接入鸿蒙的路径。

对照本项目实测（2026-12-29/30 核验）：鸿蒙已通过 `XComponent` + `OHNativeWindow` + N-API 在物理 HUAWEI nova 16（API 26）完成 GPU 渲染与触摸点亮（`FEATURE_MATRIX.md` 标 `Partial`，12 MB 签名 HAP，零 ArkWeb/DOM，58 符号生成 ABI），但存在四类缺口：

1. `XComponent` 仅给出 Surface 纹理，不进入 ArkUI 节点树，焦点、无障碍、输入法、裁剪须自建桥（`IronsideAccessibilityBridge.ets`、`IronsideHostView.ets` 1,067 行）；
2. HAR 仅在工程内以本地 `@ironside/shell` 引用，未发布到 ohpm；
3. 文档状态漂移：`README.md` 平台表仍标 HarmonyOS `Scaffold`，与 `FEATURE_MATRIX.md` 的 `Partial` 不一致；`crates/ironside` 单包已不在 20 成员工作区；crates.io 最高仅 `0.5.0`（core 86 次下载、kernel 55、gpu 7）；
4. 证据链缺口：Android 仍为 `Scaffold`，ESP32 待实板，鸿蒙中文 IME/屏幕朗读/后台恢复待签收，缺少同机竞品实验。

结论：跨端竞争的核心已从「渲染底座」转为「渲染架构 + 真机证据 + 工具链 + 生态」四件套；本项目底座（20-crate 五层架构、自绘 GPU/软件/终端/PDF/嵌入式渲染器、Agent Kernel/MCP、语义树、无头测试与预算门禁）已具备，短板在鸿蒙嵌入深度、分发、证据与公开性。

## 决策

1. **鸿蒙主嵌入路径改为 ArkUI C-API 节点挂载**：以 `NodeContent` + `ContentSlot`（`@kit.ArkUI`）将 Ironside 宿主渲染节点挂入 ArkUI 节点树——经 ArkUI NDK 创建原生 XComponent 节点并挂到 `NodeContent`，由 ArkUI 节点树承接布局/裁剪/焦点属性（`NODE_CLIP`/`NODE_FOCUSABLE`/`NODE_FOCUS_ON_TOUCH`），Surface 通过 `OH_ArkUI_SurfaceHolder` 回调的 `OHNativeWindow` 交给现有 GPU 渲染；输入法与读屏语义仍由宿主 `IronsideHostImeBridge`/`IronsideHostA11yRelay` 桥接 ArkUI TextInput/无障碍属性，不宣称由 ArkUI 全包。该节点路径使用 API 19+ 的 `OH_ArkUI_SurfaceHolder`，API 12–18 自动回退到声明式 `XComponent`；整体最低基线仍为 HarmonyOS NEXT 5.0.0（API 12）+，在设备/物理设备（API 26）按 ADR-0047 验收。仍严禁 ArkWeb/DOM/WebView。
2. **鸿蒙宿主瘦身与职责分层**：ArkTS 壳只保留生命周期、节点挂载、权限与 8 大 OS 能力适配；将 1,067 行 `IronsideHostView.ets` 拆分为「原生控件映射 / 宿主协调 / 无障碍回传」独立模块（`IronsideNativeIslandHost.ets` 514 行与 `IronsideOsCapabilities.ets` 825 行同理拆分），所有 `.ets` 变更须过 `devecocli check arkts` 与 `hvigorw assembleHap` 零错误。
3. **分发与工具链收口**：鸿蒙宿主以可发布 HAR 经 ohpm 分发（先收口 `@ironside/shell`，引擎渲染包可后续拆为独立 ohpm 包），取代工程内本地拷贝；保留 `hvigor` / `hdc` / `is dev --usb` 的 `hdc rport` 反向端口与调试门控，并将鸿蒙构建、签名、安装、运行统一收口到 `is` CLI（对齐 iOS 的 `is run --target ios` 体验与 `build-harmonyos.sh`）。
4. **差异化定位，不与 ArkUI-X 正面竞争 ArkTS 移动三端**：Ironside 明确为「Rust 单一代码 + Agent-First + 自绘 GPU + 七端（Windows/macOS/Linux/Android/iOS/HarmonyOS/Embedded MCU）+ Terminal + Headless CLI/MCP」。鸿蒙是「一等原生目标」而非移植适配层；支持双向混合——ArkUI 页面/组件可作为 Ironside 的 Native Island 嵌入，Ironside HAR 亦可嵌入任意 ArkUI 应用；鸿蒙侧可参考 Kuikly 但不得引入 ArkUI-X 作为渲染底座。
5. **生产态动态代码下发保持不支持**：沿用 ADR-0038 的「生产零残留」与 ADR-0042 的「开发态 Live Preview」，不引入 Kuikly 式生产动态包下发/热更新；若未来需要，必须另立 ADR 定义签名、`Capability`/`Approval` 治理、回滚与零 Web 守卫，不得静默放行。
6. **证据、文档与公开性优先于新特性**：按 ADR-0046/0047 的顺序收口——① 修复 `README.md` 与 `FEATURE_MATRIX.md` 状态不一致（统一链接矩阵）、工作区成员数与 `crates/ironside` 状态以 Cargo 元数据为准并同步检查；② 鸿蒙补齐中文 IME、屏幕朗读动作回传、30 秒后台恢复后由 `Partial` 晋升 `Verified`；③ Android 真机与 ESP32 实板验收；④ 发布 `0.6.0` 至 crates.io 并发布 ohpm HAR；⑤ 同机竞品实验在 Flutter/Slint 之外，鸿蒙参考组加入 Kuikly 与 Flutter-OHOS（按 ADR-0047 条件执行，不阻断平台交付）。

## 权衡与验证

- 节点挂载路径把渲染 Surface 纳入 ArkUI 节点树，能继承 ArkUI 的布局/裁剪/焦点属性，但节点路径依赖 API 19+ 的 `OH_ArkUI_SurfaceHolder` 与厂商 ROM 行为（API 12–18 自动回退声明式 XComponent），且输入法/读屏语义仍需宿主桥接，需在 API 26 nova 16 之外补设备样本；保留 `XComponent` 通道可避免单点风险，失败时按回退验收而不计入新路径通过。
- 不追求生产动态化会放弃鸿蒙业务常见的热更新诉求，换取零 Web 守卫与治理模型的一致性；开发态由 Live Preview 覆盖。
- 验收以可观测证据为准：ArkTS 静态检查零错误、`hvigorw assembleHap` 成功、物理设备截图与 IME/读屏/后台实测记录、ohpm 包在干净工程 `ohpm install` 可拉取、`README`/`FEATURE_MATRIX`/Cargo 元数据一致、crates.io `0.6.0` 可拉取、竞品基准按 ADR-0047 原始轨迹归档。反例：仅 `XComponent` 首帧可见但节点树无焦点/读屏；文档两处状态互相矛盾；用 GPU 提交时间代替实际呈现。
