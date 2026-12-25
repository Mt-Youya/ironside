# 0035: 六端统一原生系统能力（OS Capabilities）与移动/鸿蒙 `Native View Island` 混合合成契约

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0011（`Native View Island` 与 `AppController` 边界）、ADR-0024（纯原生六端边界与系统能力插件分层）、ADR-0027（桌面三端去子进程原生集成）与 ADR-0030（声明式单一真源跨语言 ABI 代码生成），将桌面三端已具备的原生系统能力与 **Native View Island** 正式补齐并推广至 Windows / macOS / Linux / Android / iOS / HarmonyOS 全六端。术语遵循 `GLOSSARY.md`。

## 背景

在桌面三端（macOS / Linux / Windows），Ironside 已落地主线程安全文件对话框、零子进程通知、系统视觉偏好监听、多模态 **Clipboard**、全局热键以及桌面自定义 **Native View Island**（含 macOS AppKit Delegate 事件驱动）。但对照 **Flutter**（Platform Views + 官方硬件/系统插件矩阵）、**React Native**（TurboModules + Fabric Native Components）、**Tauri v2**（基于 Capability 权限模型的跨端 OS 插件体系）、**Compose Multiplatform**（`UIKitView` / `AndroidView`）与 **Makepad**（跨端 HAL），Ironside 在移动端与鸿蒙存在两项显著短板：

1. **移动端与鸿蒙几乎停留在“裸画布”阶段**：核查 `platform-shells/ios/IronsideBridge.h` 的 47 个导出符号，移动端目前仅支持 Surface 生命周期、触控、Safe Area、软键盘/IME、亮暗主题、震动（Haptic）、基础无障碍快照与内核审批，缺少真实商用 App 必需的 8 类高频原生系统能力：安全凭据存储、动态系统权限状态机、推送与本地通知、系统文件/相册选择与分享、生物识别认证、深链接与通用链接、多模态剪贴板以及网络/电量/系统状态观测。
2. **移动与鸿蒙缺失 `Native View Island` 混合合成通道**：桌面三端支持嵌入自定义原生视图，但 iOS / Android / HarmonyOS 尚无受控原生视图宿主边界，导致应用无法按需嵌入原生地图、相机预览、原生广告/支付组件、系统日期/媒体选择器或平台合规视图。

## 决策

### 1. 六端统一原生系统能力抽象与可选 Provider 分层

- **协议层归属（第 2 层 `ironside-core` / 独立纯协议模块）**：
  - 仅定义零平台依赖、可序列化的纯数据 DTO、错误码枚举、**Capability** 标识与异步/回调契约接口，**严禁向 `ironside-core`、`ironside-kernel` 或 `ironside-engine` 引入任何平台 SDK、异步运行时或硬件驱动依赖**。
- **能力实现归属（第 4/5 层可选 crate 或 Cargo feature + 运行期 `Plugin` 扩展）**：
  - 桌面三端直接由 `ironside-platform`（及按领域拆分的可选扩展 crate）调用操作系统原生 API（零子进程）；
  - iOS / Android / HarmonyOS 三端严格遵守 ADR-0030 声明式单一真源绑定生成规范（`uniffi` / `ohos-rs`），严禁再手写 C-FFI / JNI / N-API 胶水。
- **首批必须跨六端对称落地的 8 项核心 OS 系统能力矩阵**：

| 能力域 | 默认 `Capability` 标识 | macOS / iOS | Windows | Linux | Android | HarmonyOS |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **安全存储（SecureStorage）** | `os.secure_storage.*` | Keychain Services | DPAPI / Credential Manager | Secret Service (D-Bus) | Android Keystore + EncryptedPrefs | Universal Keystore Kit (`@ohos.security.huks`) |
| **动态权限状态机（Permissions）** | `os.permission.request` | `AVAuthorizationStatus` / `UNUserNotificationCenter` / `PHPhotoLibrary` 等统一查询与申请 | WinRT / UWP Privacy API | XDG Desktop Portal 权限 | `ActivityResultContracts.RequestPermission` | `abilityAccessCtrl` (`requestPermissionsFromUser`) |
| **生物识别（Biometrics）** | `os.biometrics.authenticate` | `LocalAuthentication` (`LAContext` FaceID/TouchID) | Windows Hello (`UserConsentVerifier`) | Polkit / PAM 降级 | `BiometricPrompt` | User Authentication Kit (`@kit.UserAuthenticationKit`) |
| **本地与推送通知（Notifications）** | `os.notification.*` | `UNUserNotificationCenter` + APNs Token 回调 | WinRT Toast / WNS | D-Bus `org.freedesktop.Notifications` | `NotificationManagerCompat` + FCM/厂商通道钩子 | `@kit.NotificationKit` + Push Kit 钩子 |
| **系统分享与文件/媒体选择（Share & Picker）** | `os.picker.*` / `os.share` | `UIActivityViewController` / `UIDocumentPickerViewController` / `PHPickerViewController`；macOS `rfd` + `NSSharingService` | `rfd` + `DataTransferManager` | XDG FileChooser Portal | `Intent.ACTION_SEND` / SAF (`ACTION_OPEN_DOCUMENT`) / Photo Picker | `@kit.ShareKit` / `CoreFileKit` (`DocumentViewPicker` / `PhotoViewPicker`) |
| **深链接与通用链接（DeepLink）** | `os.deeplink.receive` | URL Scheme + Universal Links (`NSUserActivity`) | Registry Protocol + App Activation | `.desktop` MIME Handler + D-Bus | Intent Filter + Android App Links | `Want` URI + App Linking |
| **多模态剪贴板（Clipboard）** | `os.clipboard.*` | `UIPasteboard` / `NSPasteboard`（文本/图像/URI） | Win32 Clipboard | Wayland / X11 Clipboard | `ClipboardManager` (`ClipData`) | `@ohos.pasteboard` |
| **设备与连接状态（DeviceState）** | `os.device.observe` | `NWPathMonitor` / `UIDevice` / `ProcessInfo`（低电量、热节流） | Win32 Power / Network List Manager | NetworkManager / UPower D-Bus | `ConnectivityManager` / `BatteryManager` / `PowerManager` | `@kit.NetworkKit` / `batteryInfo` / `thermal` |

### 2. 系统能力与 `Agent Kernel` 治理模型原生融合

- **Default-Deny `Capability` 守卫**：所有 OS 能力调用均为显式权限受控操作；人类发起或 AI Agent 通过 **Action** 发起高敏感调用（如读取安全存储凭据、请求系统敏感权限、弹出系统分享、读取剪贴板隐私图像）时，受 **Agent Kernel** 的 **Capability** 策略校验，必要时自动挂起 **Approval** 审批单，并将调用主体（**Actor**）、目标能力与裁决结果记入 **Action Log**。
- **确定性无头 Mock 接缝**：全部 8 项 OS 能力均提供内存态确定性测试替身（`MemoryOsCapabilities`），保证无头测试、WASI 测试与 Terminal TUI 环境可完整演练权限拒绝、用户取消、生物识别失败与热节流降级等异常路径。

### 3. 移动与鸿蒙三端 `Native View Island` 混合合成契约（延续 ADR-0011）

- 将 ADR-0011 确立的 **Native View Island** 正式拓展至 iOS、Android 与 HarmonyOS，提供两档明确的合成模式，由平台能力与业务需求显式声明：
  1. **覆盖层宿主模式（Overlay Host Mode，首期默认，最低延迟）**：
     - **iOS**：在渲染宿主视图之上按受控容器层挂载原生 `UIView`（支持自定义工厂注册，如 `MKMapView`、`AVCaptureVideoPreviewLayer`），按 `SceneBuilder` 输出的逻辑 `Rect`、`scale_factor` 与四向 Safe Area 实时同步 `frame` 与 `layer.cornerRadius` / `clipsToBounds`；
     - **Android**：在 `FrameLayout` / `SurfaceControl` 协同容器中同步挂载原生 `android.view.View`（或 `SurfaceView` 子面）并对齐密度像素边界；
     - **HarmonyOS**：通过 ArkUI `Stack` + `NodeContainer`（`BuilderNode` / `FrameNode`）与底层 `XComponent` 按视口坐标同步原生组件几何。
     - 显式契约：覆盖层模式中原生视图默认位于 GPU 画布之上；当 Ironside 浮层（如 `Dialog`、`DropdownMenu`、**Approval** 确认弹窗）开启时，宿主自动下发遮挡区域通知（支持临时隐藏、切换快照占位或由外层原生模态承载），杜绝原生视图穿透遮挡弹窗。
  2. **外部纹理离屏混合模式（Texture-Backed Mode，面向需完整 Z-Order / 透明 / 圆角叠层场景）**：
     - 结合 ADR-0031 零拷贝外部硬件纹理通道（`IOSurface` / `AHardwareBuffer` / `OH_NativeBuffer`），将原生视图或相机/地图输出栅格化为外部 GPU 纹理送入 **RenderScene** 参与统一合成，允许任意 GPU 弹窗、毛玻璃与圆角裁剪自由覆盖其上；触控与焦点事件由 `Runtime` **Hit Test** 命中后按局部坐标转发回原生视图实例。
- **焦点、IME 与生命周期不变量**：
  - 当触控命中 **Native View Island** 时，Ironside 引擎自动释放当前 GPU 文本输入焦点与 **EditLease**，将键盘与焦点移交原生视图；点击岛外 GPU 区域时主动令原生视图 `resignFirstResponder` / `clearFocus()`；
  - 进入后台（`onBackground`）或组件卸载时强制销毁或挂起对应原生视图实例，禁止内存泄漏与僵尸回调。

### 4. 纯原生零 WebView 边界重申

- **Native View Island** 的核心用途是接入真实操作系统原生控件（地图、相机预览、原生支付/合规视图、系统选择器）；Ironside 核心与标准发行包坚持零 WebView、零 HTML/CSS/DOM（ADR-0024 / ADR-0026），严禁将 WebView 作为核心渲染回退或默认组件打包进框架核心。

## Considered Options

- **让每个应用开发者在 Swift / Kotlin / ArkTS 壳层各自手写平台桥接，框架不提供统一 OS 能力层**：短期框架代码最少。放弃原因：每个业务团队都要重复踩权限状态机、Keychain/Keystore 异常、Android SAF URI 权限、iOS 粘贴板提示与 DeepLink 冷启动丢失的坑，失去“一次编写、六端交付”的核心价值。
- **只支持桌面端 `Native View Island`，移动端完全纯自绘禁止原生视图嵌入**：架构最纯净。放弃原因：移动端生态中地图（MapKit/高德/华为 MapKit）、相机取景、活体检测、厂商支付 SDK 等关键能力必须依托真实原生视图，缺乏移动端 **Native View Island** 将直接封死大量真实 App 场景。
- **采用类似 Flutter 早期的单一 Virtual Display 离屏复制方案作为移动端唯一混合合成路径**：Z-Order 最省心。放弃原因：纯 Virtual Display 在 Android 高刷与低端机上存在 IME 兼容差、无障碍树断裂与纹理额外拷贝开销；提供“Overlay Host + Texture-Backed”双模式并明确弹窗遮挡契约，更贴合现代 Flutter Hybrid Composition 与 Compose Multiplatform 实战经验。

## 后果

- **好处**：让 Ironside 移动端与鸿蒙真正从“可渲染画布”升级为“可交付真实商业 App 的完整原生平台”；把高敏感 OS 权限与硬件调用无缝纳入 **Agent Kernel** 的 **Capability** / **Approval** / **Action Log** 治理闭环；实现六端一致的原生视图混排 escape hatch。
- **代价**：需要在 `crates/platform` 与三端声明式绑定层（ADR-0030）中逐项维护 8 项 OS 能力与 3 套移动 **Native View Island** 宿主适配，并补充各平台真机权限与生命周期验收清单。
- **风险**：不同操作系统版本（特别是 iOS 隐私权限弹窗策略、Android 13–16 细粒度媒体权限、HarmonyOS NEXT 权限受限白名单）变更频繁，必须通过独立适配模块与明确错误码（`Denied` / `Restricted` / `PermanentlyDenied` / `Unsupported`）隔离系统差异，禁止在权限失败时崩溃。
