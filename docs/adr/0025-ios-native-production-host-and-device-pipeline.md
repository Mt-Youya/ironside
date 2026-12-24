# 0025: iOS 原生生产宿主、ProMotion 120Hz 与真机交付流水线

## 状态

已批准 - 2026-12-25（iOS 46 符号 C-FFI、ProMotion 120Hz 配置、`UITextInput` 双向 IME 与 `build-ios.sh` 软件门禁已落地；iOS 真机 6 项端到端验收按门禁推进）。本 ADR 落实 ADR-0024 决策 2（iOS 真机优先闭环），并细化 ADR-0011、ADR-0021 与 ADR-0023 在 iOS 平台的工程落地规范。

## 背景

目前 `platform-shells/ios/` 已具备 `IronsideBridge.h`（43 个 C-FFI 符号，100% 与 `crates/ui/src/mobile_bridge/` 对齐）、`IronsideViewController.swift`、`IronsideAccessibility.swift` 与 `Package.swift`，但在真实 iPhone（尤其是 **iPhone 17 Pro** 等 ProMotion 120Hz + 灵动岛 + 3x Retina 设备）上还无法做到“一键编译装上真机并发挥原生硬件能力”，存在五处具体缺口：

1. **只有 SwiftPM 库包，没有可安装真机的 iOS App 工程**：`Package.swift` 仅导出 `IronsideShell` 库，开发者无法直接用 Xcode 签名并部署到真机运行。
2. **未解锁 ProMotion 120Hz 高刷**：`CADisplayLink` 未配置 `CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)`，且缺少 `Info.plist` 中的 `CADisableMinimumFrameDurationOnPhone = true`（iPhone Pro 机型缺少该键会被系统强制锁死 60Hz）。
3. **Metal 表面色彩空间与现代屏幕缩放未对齐**：`CAMetalLayer` 未显式配置 `.bgra8Unorm_srgb`（ADR-0021 已确立线性 sRGB 混合管线）与 `framebufferOnly = false`（兼容 ROI 毛玻璃背景拷贝）；且仍直接使用已废弃的 `UIScreen.main.scale`。
4. **应用装配仍硬编码演示工厂**：`IronsideViewController` 直接调用 `ironside_app_create_todo_kernel()`，未优先尝试 ADR-0023 新增的通用业务注册入口 `ironside_app_create_registered()`。
5. **缺少一键编译静态库并打包 `XCFramework` 的构建脚本**：交叉编译 `aarch64-apple-ios`（真机）与 `aarch64-apple-ios-sim`（模拟器）静态库并封装给 Xcode 使用仍靠手工执行散落命令。

## 决策

### 1. 纯 Metal 原生渲染链路（零 WebView / 零 DOM）

- iOS 宿主严格采用 **UIKit `UIViewController` + `CAMetalLayer` + `wgpu` Metal 后端**，全链路零 `WKWebView`、零 HTML/CSS/DOM。
- `CAMetalLayer` 显式配置：
  - `pixelFormat = .bgra8Unorm_srgb`，与 `ironside-render-gpu` 线性 sRGB 管线严格匹配；
  - `framebufferOnly = false`，保证 ROI Dual-Kawase `backdrop_blur` 表面拷贝与调试帧回读可用；
  - 缩放因子优先从 `view.window?.windowScene?.screen.scale` 获取（3x Retina 精确对齐），回退至 `UIScreen.main.scale`。

### 2. iPhone 17 Pro / ProMotion 120Hz 帧步调与安全生命周期

- **解锁 120Hz ProMotion**：
  - 在 `IronsideViewController` 创建 `CADisplayLink` 时配置 `preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)`；
  - 在 App 宿主 `Info.plist` 强制声明 `<key>CADisableMinimumFrameDurationOnPhone</key><true/>`。
- **防止 iOS 后台 GPU 崩溃（`0xdead10cc` / Background Metal Execution）**：
  - 监听 `UIApplication.willResignActiveNotification` 与 `UIApplication.didEnterBackgroundNotification`，第一时间暂停 `CADisplayLink` 并调用 `ironside_app_on_background` 释放人类 `EditLease` 与 GPU `Surface`；
  - 在 `UIApplication.willEnterForegroundNotification` / `didBecomeActiveNotification` 恢复原生 `CAMetalLayer` 表面、追平 **Agent Kernel** 最新 **Revision** 并重启 `CADisplayLink`。
- **灵动岛与软键盘四向安全区不变量**：
  - 每次 `viewDidLayoutSubviews` 与横竖屏旋转时，通过 `ironside_app_set_safe_area_insets(top, right, bottom, left)` 注入完整四向安全区；结合 ADR-0023 的 `viewport_offset` 逆变换保证触摸热区与渲染像素 1:1 对齐。

### 3. 通用业务装配入口优先策略

- `IronsideViewController` 启动时优先调用 `ironside_app_create_registered()`，使外部 Rust 业务应用可通过 `register_mobile_app_factory` 注入自身 `KernelApp` 与根组件；若宿主未注册自定义工厂，则自动回退到内置 `ironside_app_create_todo_kernel()` 演示应用，保证开箱即跑。

### 4. 可直接部署真机的独立 App 工程与 `XCFramework` 构建流水线

- 在 `platform-shells/ios/` 新增轻量真机 App 入口与工程声明：
  - `platform-shells/ios/App/IronsideAppDelegate.swift`：纯 UIKit 生命周期（`AppDelegate` + `SceneDelegate`），全屏挂载 `IronsideViewController`；
  - `platform-shells/ios/App/Info.plist`：包含 ProMotion 120Hz 开关、Scene 清单、Edge-to-Edge 状态栏与方向配置；
  - `platform-shells/ios/project.yml`：XcodeGen 工程模板，声明 `IronsideDemoApp` target（iOS 16.0+，链接 `IronsideCore.xcframework`、`Metal`、`QuartzCore`、`UIKit`、`CoreGraphics`、`Foundation`）。
- 新增一键构建脚本 `platform-shells/scripts/build-ios.sh`：
  - 支持 `--device`（仅编译 `aarch64-apple-ios` 供真机快速迭代）、`--sim`（仅编译 `aarch64-apple-ios-sim`）与默认双架构打包；
  - 自动以 `cargo build -p ironside-ui --no-default-features --features bitmap` 编译零 `winit` 依赖的静态库 `libironside_ui.a`；
  - 自动调用 `xcodebuild -create-xcframework` 产出 `platform-shells/ios/build/IronsideCore.xcframework`（内嵌 `IronsideBridge.h` 与 `module.modulemap`）；
  - 若检测到 `xcodegen`，自动生成 `platform-shells/ios/IronsideDemoApp.xcodeproj`，开发者在 Xcode 选择自己的 Team 签名并选中已连接的 iPhone 17 Pro 即可直接 `Run`。

### 5. iOS 从 `Scaffold` 升级为 `Verified` 的真机验收门禁

仅当以下 6 项在真实设备（如 iPhone 17 Pro）或完整 Xcode 工具链上全部验证通过后，方可将 `FEATURE_MATRIX.md` 中 iOS 状态由 `Scaffold` 升级为 `Verified`：

1. `bash platform-shells/scripts/build-ios.sh --device` 零错误产出 `aarch64-apple-ios` 静态库与 `IronsideCore.xcframework`；
2. 真机安装启动后，`CAMetalLayer` 正常渲染首帧，无 sRGB 暗边、无 3x 模糊、无灵动岛/底部指示条遮挡；
3. Xcode Metal Frame Capture / Instruments 确认滚动与动画触发 120Hz ProMotion 帧率，静态界面无无意义满载重绘；
4. 单指/多指触摸、惯性滚动、软键盘弹起避让、中文拼音 IME 预编辑与提交、点击命中坐标 1:1 精确对齐；
5. 开启 iOS VoiceOver 后可遍历 `Semantic Tree` 映射出的可访问性节点并触发点击动作；
6. 锁屏、切后台 30 秒再切回前台、横竖屏旋转均零崩溃（无 Metal 后台调用异常），后台 **Agent Kernel** 异步更新正常唤醒主线程重绘。

## Considered Options

- **使用 `winit` 的 iOS 后端统一桌面与移动事件循环**：减少 Swift 薄壳代码量。放弃原因：ADR-0023 已决定移动端解耦 `winit`，且 `winit` 对 iOS `UITextInput` 完整 IME 组合、`UIAccessibility` 自定义桥接、UIKit Haptics、ProMotion `CAFrameRateRange` 与后台 `EditLease` 释放的控制粒度远不如原生薄壳直接可控。
- **使用 SwiftUI `App` + `UIViewControllerRepresentable` 包装入口**：写法更短，但会多一层 SwiftUI 布局宿主，容易在灵动岛安全区与软键盘避让上引入额外重排冲突。采用纯 UIKit `SceneDelegate` 直接挂 `IronsideViewController` 更薄、更确定。

## 后果

- **好处**：让 Ironside 首次具备“插上 iPhone 17 Pro 即可一键编库、生成工程、签名真机运行 120Hz Metal 渲染”的完整落地路径；同时零改动兼容后续自定义业务 `KernelApp` 挂载。
- **代价**：真机签名与最终构建仍依赖开发者本机安装完整版 Xcode 与 Apple Developer Team（免费个人 Apple ID 即可支持 7 天真机调试）；需要维护 `project.yml` 与 `build-ios.sh`。
- **风险**：本机未安装完整 Xcode（仅有 CommandLineTools）时无法在离线环境执行 `xcodebuild -create-xcframework` 与真机链接，因此本阶段脚本需对缺失 Xcode / Rust iOS target 给出清晰自检提示，且在真机实测前 `FEATURE_MATRIX.md` 仍诚实保持 `Scaffold`。
