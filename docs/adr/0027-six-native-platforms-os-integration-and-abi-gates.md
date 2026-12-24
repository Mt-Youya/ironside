# 0027: 六大原生平台系统集成去子进程化、三端 ABI 单源门禁与分发打包标准

## 状态

已批准 - 2026-12-25（桌面三端零子进程 OS 集成、46 符号三端 ABI 单源校验、双向 IME 与六端打包门禁已落地；移动与鸿蒙真机验收按门禁推进）。本 ADR 承接 ADR-0024（纯原生六端边界）、ADR-0025（iOS 原生宿主）与 ADR-0026（生产零 WebView/DOM 与 Native Atom 架构），并修订 ADR-0011、ADR-0016 与 ADR-0023 中暴露的六大原生平台工程缺口。术语遵循 `GLOSSARY.md`。

## 背景

对照全球一线原生跨端开源项目（Flutter、Zed GPUI、Avalonia UI、Iced、Tauri、Makepad、Linebender Xilem/Parley、Compose Multiplatform、KuiklyUI）对 Ironside 全部 16 个 Crate（10.9 万行 Rust 源码）及 `platform-shells/` 进行逐行源码审计后，确认 Ironside 在纯原生六大目标平台（Windows / macOS / Linux / Android / iOS / HarmonyOS）上存在六处必须通过明确架构决策消除的生产级硬伤：

1. **桌面端异步文件对话框存在 macOS 主线程崩溃隐患**：`crates/platform/src/desktop_services/mod.rs` 的 `pick_file_async` / `save_file_async` 在新建的后台 `std::thread` 中直接调用同步 `rfd::FileDialog`，违背 macOS AppKit 主线程红线（会触发 `NSInternalInconsistencyException` 或死锁）。
2. **桌面通知与系统偏好探测依赖子进程拼凑且三端失衡**：`notify.rs` 在三端分别启动 `osascript`、`notify-send` 与 `powershell` 子进程（macOS App Sandbox 下直接拦截、Windows 启动缓慢且易触发安全告警、无点击回调）；`preferences.rs` 在 macOS 每次 fork 3 次 `defaults read`、在 Windows 硬编码 `NoPreference` / `high_contrast = false`、在 Linux 未接 FreeDesktop XDG Desktop Portal；同时 Linux 缺少系统托盘与原生菜单，三端剪贴板仅支持纯文本。
3. **移动/鸿蒙三端离线符号检查无法防住 ABI 签名漂移**：`.github/workflows/ci.yml` 仅通过 `check-mobile-env.sh --skip-cargo` 做静态字符串符号名核对，未编译 Swift/Kotlin/C 或 Rust 移动目标，已经导致 `platform-shells/ios/IronsideViewController.swift` 出现零参调用 `ironside_app_create_registered()` 与 C-FFI 两参声明 `ironside_app_create_registered(const uint8_t*, size_t)` 签名不匹配的编译错误漏网；Android 与 HarmonyOS 壳亦仍硬编码演示 Todo 工厂。
4. **移动/鸿蒙三端 IME 双向同步停留在最小占位**：iOS `IronsideViewController` 的 `caretRect` / `firstRect` 硬编码为 `(0, 0, 2, 20)` 且 `selectionRects` 为空数组，导致候选框锚点与拖选失效；Android `IronsideInputConnection` 缺失 `getTextBeforeCursor` / `getTextAfterCursor` / `getSelectedText` 上下文回读，主流中文输入法联想与编辑异常。
5. **`NativeViewIsland`、GPU 跨驱动验证与国际化深度不足**：`MacOsNativeViewHost` 仅支持轮询单一 `NSTextField`、`create_custom_view` 三端缺失、Wayland 为空回退；CI 的 `native-desktop`（macOS / Windows）未运行 `ironside-render-gpu` 真实 Metal/DX12 像素回归测试；`i18n.rs` 仅硬编码英文三档复数（缺失 CLDR 6 档复数规则）。
6. **`xtask package` 停留在目录清单模板生成**：桌面三端仅写入基础 `Info.plist`/`AppRun`/最小 `.wxs`，缺少真实图标转换、代码签名/公证与可分发安装包产出；移动/鸿蒙三端仅生成目录与 `BUILD_STEPS.txt`。

## 决策

### 1. 桌面三端 OS 原生服务：主线程合规、零子进程化与 Linux 对等

- **文件对话框主线程安全**：
  - 废止后台 `std::thread` 调用同步 `rfd::FileDialog` 的实现；桌面异步文件对话框统一迁移至平台原生主线程异步调度（`rfd::AsyncFileDialog` 经由主事件循环 / `dispatch_async(main_queue)` 与父窗口 Sheet 模态挂载），确保 macOS / Windows / Linux 均零阻塞且严格满足 AppKit 主线程契约。
- **通知服务全面原生化（零子进程）**：
  - 淘汰 `osascript`、`powershell` 与 `notify-send` 子进程拼接路径；统一演进至各平台原生系统接口：
    - macOS：`UNUserNotificationCenter`（兼容 App Sandbox 与点击动作回调）；
    - Windows：WinRT `ToastNotificationManager` 原生绑定（支持应用 AUMID、自定义图标与激活回调）；
    - Linux：纯 Rust D-Bus 客户端（`zbus`）直连 `org.freedesktop.Notifications`。
- **系统视觉与无障碍偏好原生探测与动态订阅**：
  - macOS 改用 AppKit / `NSWorkspace` 原生属性及通知监听（`accessibilityDisplayShouldReduceMotion`、`accessibilityDisplayShouldIncreaseContrast`、`effectiveAppearance`），彻底移除 `defaults read` 子进程；
  - Windows 实装 `SPI_GETHIGHCONTRAST` 与注册表/`UISettings` 主题探测及 `WM_SETTINGCHANGE` 实时推送；
  - Linux 接入 FreeDesktop XDG Desktop Portal（`org.freedesktop.portal.Settings`）读取并监听 `color-scheme`、`contrast` 与 `reduced-motion`。
- **补齐 Linux 桌面一等集成与多模态剪贴板/拖放**：
  - 为 Linux 补齐托盘（StatusNotifierItem / D-Bus）与原生菜单支持，消除与 macOS/Windows 的功能断层；
  - 扩展 `Clipboard` 契约以支持可选图片（RGBA8/PNG）、HTML 与文件列表读写，并在桌面三端补齐浏览器 URL/文本拖入及应用向外发起原生拖拽源（Drag Source）。

### 2. 移动与鸿蒙三端（iOS / Android / HarmonyOS）：ABI 单源契约与真实编译门禁

- **ABI 单一真相源与编译期强校验**：
  - `crates/ui/src/mobile_bridge/` 的 Rust `extern "C"` 导出函数为三端唯一 ABI 真源，头文件 `IronsideBridge.h`（及 JNI/N-API 声明）必须与 Rust 导出函数在**函数名、参数数量与精确 C 类型**上保持 100% 一致（采用自动生成或编译期静态断言 + 真实 C/Swift/Kotlin 编译器检查，废止仅靠函数名字符串正则匹配放行的弱检查）。
  - 立即确立通用业务工厂统一签名契约：默认无名工厂与命名工厂明确区分（例如显式提供 `ironside_app_create_default_registered()` 或三端统一传入显式 UTF-8 名称与长度给 `ironside_app_create_registered(name_utf8, name_len)`），并在 iOS、Android、HarmonyOS 三端壳中统一优先调用通用业务注册入口，清退写死的 `TodoKernel` 唯一入口。
- **三端真实工具链编译接入 CI**：
  - iOS：在 GitHub `macos-latest` Runner 上启用 `aarch64-apple-ios-sim` 交叉编译与 Swift 原生壳 `xcodebuild` / `swift build` 编译验证，从根源阻断 Swift ↔ C-FFI 参数漂移；
  - Android：在 Linux CI Runner 中逐步接入 Android NDK 静态链接与 Gradle Kotlin 编译检查；
  - HarmonyOS：提供标准化的 OHOS NDK + ArkTS 契约构建脚本，并在目标工具链环境就绪后接入真机/模拟器门禁。
- **移动端生产级双向 IME 同步协议**：
  - 在 `AppController` 与 C-FFI 层补充只读查询接口，按当前聚焦文本控件的 **Computed Geometry** 与选区状态实时导出：光标屏幕逻辑矩形（`caret_rect`）、选区矩形列表、光标前后上下文文本切片（`text_before_cursor` / `text_after_cursor` / `selected_text`）。
  - iOS `IronsideViewController` 的 `caretRect(for:)`、`firstRect(for:)` 与 `selectionRects(for:)` 必须接入真实查询数据，移除 `(0, 0, 2, 20)` 占位返回值；同时全面改用 `windowScene.screen.scale` 替代 `UIScreen.main.scale`。
  - Android `IronsideInputConnection` 必须实现 `getTextBeforeCursor`、`getTextAfterCursor`、`getSelectedText` 与 `getExtractedText`，确保 Gboard、搜狗等主流中文键盘具备完整候选联想、滑行输入与选区替换体验。
  - HarmonyOS `IronsidePage` 接入 `@kit.IMEKit` 光标矩形上报与 `XComponent` 重建恢复契约。

### 3. 原生渲染质量验证、`NativeViewIsland` 扩展与 CLDR 国际化

- **三端原生 GPU 驱动测试纳入 CI**：
  - 在 `.github/workflows/ci.yml` 的 `native-desktop`（`macos-latest` Metal 与 `windows-latest` DX12）Job 中强制执行 `cargo test -p ironside-render-gpu --locked`，将真实硬件/系统图形驱动像素验证与 Linux Mesa lavapipe 纳入同等门禁，并逐步建立跨平台像素黄金基线测试（Golden Visual Regression）。
- **原生渲染与文本演进门槛**：
  - 文本渲染在保持 `cosmic-text` 跨端一致性的基础上，确立向原生字体塑形/亚像素抗锯齿（macOS CoreText / Windows DirectWrite）或 Linebender `parley` 富文本 BiDi 引擎演进的评估接口，保证高分屏与非高分屏下的字体锐度与完整双向文本支持。
  - 保留 ADR-0021 与 ADR-0024 的帧步调演进路线：当高刷复杂场景单帧编码耗时突破预算时，将 `RenderScene` 演进为写时复制快照并拆分独立合成线程与局部脏矩形。
- **`NativeViewIsland` 脱离单一文本框局限**：
  - 为 `NativeViewHost` 在 macOS / Windows / Linux X11 及移动三端补齐受控自定义原生原子视图挂载（`create_custom_view`），将 macOS 文本事件同步从每帧 `drain_events` 轮询升级为事件驱动 Delegate 回调；明确 Wayland 下基于协议能力的降级与外部原生视图边界。
- **国际化遵循 Unicode CLDR 标准**：
  - 将 `crates/core/src/i18n.rs` 中的 `PluralCategory` 从英文三档（`Zero`/`One`/`Other`）升级为完整的 CLDR 6 档复数分类（`Zero`/`One`/`Two`/`Few`/`Many`/`Other`）并按语言标签分派规则；通过可选 feature 规划接入纯 Rust `icu4x` 覆盖本地化数字、货币与日期时间格式化。

### 4. 六大原生平台真实可分发打包与签名流水线

- `crates/xtask` 打包子命令（及后续收敛至 `is package`）不再以“输出目录骨架 + 文本说明步骤”作为完成标准，确立各平台可分发产物的最低验收基线：
  - **macOS**：完整 `.app` Bundle（含自动生成的 `.icns` 图标与隐私权限声明）、Universal Binary（`arm64` + `x86_64` 可选合并）、`codesign` 代码签名、`notarytool` 公证挂接与 `.dmg` 镜像生成；
  - **Windows**：完整 `.msi`（WiX v4，含图标、开始菜单快捷方式与卸载注册）或 NSIS / MSIX 安装包与 Authenticode 签名挂接；
  - **Linux**：自包含依赖收集的 `.AppImage` 与标准 `.deb` 包（含图标主题与 `.desktop` MIME/Deep-Link 注册）；
  - **iOS / Android / HarmonyOS**：一键输出经编译校验的 `XCFramework`、`AAR` / `APK` 与 `HAR` / `HAP` 产物，并作为 `FEATURE_MATRIX.md` 晋升 `Verified` 的硬性交付件之一。
- 桌面打包环节优先评估直接复用 Rust 生态成熟无 WebView 依赖的底层打包库，避免手工维护脆弱的 XML / 脚本拼接。

## Considered Options

- **继续保留 `osascript`/`powershell`/`notify-send`/`defaults read` 子进程方案以节省原生绑定代码量**：短期实现简单。放弃原因：违反 macOS App Sandbox 商店审核规则、在 Windows 上触发慢冷启动与终端/安全告警、无法接收通知点击事件与主题实时变更，无法满足真实桌面生产应用要求。
- **维持离线正则表达式做三端 C-FFI 符号核对，推迟 CI 编译校验**：不消耗 macOS/NDK CI 时长。放弃原因：已实际发生 `IronsideViewController.swift` 参数个数与 C 头文件漂移且门禁全绿的事故，证明无编译器参与的脚本对账无法保证跨语言 ABI 正确性。
- **自研完整桌面安装器生成器取代生态成熟打包工具**：可控性强但工程量庞大。放弃原因：WiX/NSIS/DMG/DEB/公证涉及大量操作系统边缘细节，应将核心精力留在渲染、内核与跨端平台抽象，打包环节复用成熟底层库与标准 SDK 工具链。

## 后果

- **好处**：根除 macOS 文件对话框崩溃隐患与子进程沙盒违规；建立经编译器守卫的六大原生平台 ABI 与真机 IME 体验闭环；让 macOS Metal 与 Windows DX12 像素正确性进入日常 CI；补齐桌面与移动端可分发安装包最后一公里。
- **代价**：`crates/platform` 需要在各目标操作系统条件编译下引入原生系统框架绑定（如 `objc2-user-notifications` / `windows-sys` / `zbus`）；CI 增加 macOS Simulator Swift 编译与原生 GPU 测试执行耗时；`AppController` 与三端壳需扩展 IME 上下文查询 FFI 符号。
- **风险**：不同 OS 版本与桌面环境（尤其是 Linux X11/Wayland 多发行版与沙盒化 Flatpak 环境）对 Portal、托盘与通知的支持存在差异，所有原生服务必须保留结构化 `Unsupported` 错误或安全无崩溃降级路径，并在 `FEATURE_MATRIX.md` 中如实分级披露。
