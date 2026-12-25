# 0028: Android 与 HarmonyOS 原生真机闭环、系统字体发现与上机验收门禁

## 状态

已批准 - 2026-12-25（离线 CJK 字体发现、Android 多模块 Gradle APK/AAR + CI NDK 作业、HarmonyOS DevEco HAP/HAR 模板 + `build-harmonyos.sh` 与四类移动端不变量已落地；真机/模拟器 6 项实测待具备本地 Android/OHOS SDK 环境后执行晋升）。本 ADR 延续 ADR-0024（纯原生六端边界）、ADR-0025（iOS 原生真机宿主）与 ADR-0027（三端 ABI 与双向 IME），将已在物理 iPhone 17 Pro 实机踩穿并验证的工程实践横向推广并固化至 **Android** 与 **HarmonyOS** 两端。术语遵循 `GLOSSARY.md`。

## 背景

Ironside 面向 **Windows、macOS、Linux、Android、iOS、HarmonyOS** 六大原生操作系统提供纯原生渲染（生产环境零 WebView、零浏览器 DOM）。在物理 **iPhone 17 Pro (`iPhone18,1`, iOS 27.2.1)** 上完成首轮真机 Release 部署、`xctrace` 性能录制（单帧 `ironside-scene-pass` `62.17 µs`、0 Hangs/0 Hitches、静止 5 秒 0 空转）与双模式视觉像素验收后，我们实证发现仅靠离线单元测试和符号计数脚本无法暴露四类典型移动端实机缺陷：

1. **系统私有/特定路径中文字体缺失导致大面积缺字豆腐块**（iOS 27 的 `PingFangUI.ttc` 移入私有目录且采用 `hvgl` 轮廓格式）；
2. **安全区外边距画布未铺满导致刘海/底部指示条出现视觉黑边**；
3. **系统亮/暗外观切换未联动全局主题模式，以及窄屏操作条不折行导致按钮文字溢出**；
4. **宿主视图无条件抢占第一响应者导致启动首帧自动弹出软键盘遮挡半屏**。

目前 **Android**（`platform-shells/android/`）与 **HarmonyOS**（`platform-shells/harmonyos/`）仍停留在 `Scaffold` 阶段：Android 缺少根级 `settings.gradle.kts` / `gradlew`、library/AAR 模块拆分与真实模拟器/真机验收；HarmonyOS 缺少完整可运行的 DevEco HAP 工程、一键交叉编译脚本与真机 `OHNativeWindow` 渲染实测。对照 **MapLibre Native**（覆盖含 `ohos` 的六端原生渲染）与 **Google Filament**（Android `ANativeWindow`/SwapChain 生命周期治理）的工业实践，必须为 Android 与 HarmonyOS 确立与 iOS 对等的真实上机工程规范与晋升门禁。

## 决策

### 1. 纯原生图形表面与零 WebView 渲染链路

- **Android**：
  - 宿主严格采用 `SurfaceView` / `ANativeWindow` + `wgpu`（**Vulkan 优先，老旧或模拟器 GPU 自动回退 GLES 3.0**）纯原生渲染，零 `android.webkit.WebView`、零 HTML/CSS/DOM。
  - Rust 核心静态/动态库强制以 `--no-default-features --features bitmap` 编译（覆盖 `arm64-v8a` 真机与 `x86_64` 模拟器双 ABI），构建脚本与打包流水线强制校验零 `winit` 与零 8-crate Web DOM/WebView 依赖。
  - 表面与生命周期契约：`surfaceCreated` / `surfaceChanged` 绑定或重建 `ANativeWindow` 并按真实 `density` 同步物理尺寸；`surfaceDestroyed` 与 `onPause` / `onStop` 同步执行 `ironside_app_on_background`（立即清空焦点、释放 **EditLease**、销毁 GPU **Surface** 避免 Vulkan 后台提交触发 `VK_ERROR_SURFACE_LOST_KHR` 崩溃）；`Choreographer.FrameCallback` 严格遵循 `ironside_app_next_deadline_ms` 在静态画面停止空转。
- **HarmonyOS**：
  - 宿主严格采用 ArkUI `XComponent`（`XComponentType.SURFACE`）+ `OHNativeWindow` + `wgpu`（Vulkan / GLES）纯原生渲染，零 `ArkWeb`、零 HTML/CSS/DOM。
  - Rust 核心强制以 `aarch64-unknown-linux-ohos`（及可选 `x86_64-unknown-linux-ohos` 模拟器）无 `winit`、无 Web DOM 最小特性编译；在 `XComponent` 的 `OnSurfaceCreated` / `OnSurfaceChanged` / `OnSurfaceDestroyed` 与 `UIAbility` `onBackground` / `onForeground` 回调中严格执行与 iOS/Android 一致的 `AppController` 生命周期与 **EditLease** 释放恢复顺序。

### 2. Android 与 HarmonyOS 系统字体发现与 CJK 零缺字策略

- 复盘 iOS 实机教训，严禁在 Android 与 HarmonyOS 依赖默认 `FontSystem::new()` 空字体库或硬编码单一字体名：
  - **Android**：在 `crates/render-gpu` 针对 `target_os = "android"` 落地系统字体发现，优先通过内存映射（`load_font_file`，避免将数十 MB 字体全量拷贝进堆内存）加载 `/system/fonts/Roboto-Regular.ttf`、`/system/fonts/NotoSansCJK-Regular.ttc`、`/system/fonts/NotoColorEmoji.ttf` 与 `/system/fonts/DroidSansFallback.ttf`，并按 Android `/system/etc/fonts.xml`（或 `AMatchedFont` / `ASystemFontIterator` NDK API 29+）解析 `zh-Hans` 系统回退链，确保中英文、符号与彩色 Emoji 零豆腐块。
  - **HarmonyOS**：针对 `target_env = "ohos"` 优先通过内存映射加载 `/system/fonts/HarmonyOS_Sans_SC.ttf`、`/system/fonts/HarmonyOS_Sans.ttf`、`/system/fonts/NotoSansCJK-Regular.ttc` 与 `/system/fonts/HMOSColorEmojiCompat.ttf`（辅以 OHOS Drawing/Font 路径探测），确保简繁中文与符号完整显示。

### 3. 四类移动端实机不变量强制对齐（固化 iOS 真机经验）

Android 与 HarmonyOS 宿主必须无条件满足以下四项已在 iOS 验证通过的视觉与交互不变量：

1. **四向安全区 + 根画布底色铺满**：Android 通过 `WindowInsetsCompat`（`systemBars() | displayCutout() | ime()`）开启 Edge-to-Edge 并注入四向安全区；HarmonyOS 通过 `window.getWindowAvoidArea`（`TYPE_SYSTEM` / `TYPE_CUTOUT` / `TYPE_KEYBOARD`）注入四向安全区；配合 `DesktopApp` 的全视口根背景铺底，消除挖孔屏、状态栏与手势导航条区域的黑边断层。
2. **亮/暗系统主题实时联动**：Android `onConfigurationChanged` (`UI_MODE_NIGHT_MASK`) 与 HarmonyOS `@StorageProp('currentColorMode')` 触发 `ironside_app_set_system_color_scheme` 自动切至 `ThemeMode::System`，使浅色与深色模式即时全局刷新。
3. **启动首帧禁止自动弹起软键盘**：Android `IronsideSurfaceView` 与 HarmonyOS `XComponent` 启动时默认不主动请求 IME 弹出，仅当用户触摸或无障碍聚焦命中可编辑文本控件导致 `ironside_app_soft_keyboard_visible == 1` 时才显示软键盘，失焦即收起。
4. **Emoji 安全编码与双向 IME 锚定**：Android 坚持零 `NewStringUTF`/`GetStringUTFChars`（采用标准 UTF-8 ↔ UTF-16 编解码），接入 `InputMethodManager.updateSelection` 与 `updateCursorAnchorInfo`；HarmonyOS 坚持将 `@kit.IMEKit` UTF-16 索引换算为 UTF-8 字节偏移并实时上报 `updateCursor` 逻辑矩形。

### 4. 一键可运行工程模板、CI 编译门禁与真机验收标准

- **Android 独立工程与构建闭环**：
  - 在 `platform-shells/android/` 补齐完整的根级 `settings.gradle.kts`、可运行 `app` 模块与可复用 `ironside-shell` (`com.android.library`) 模块（彻底解决 `--aar` 与 `application` 插件冲突），并完善 `platform-shells/scripts/build-android.sh` 支持一键产出可安装 `APK` 与可发布 `AAR`。
  - 在 `.github/workflows/ci.yml` 新增 Android 编译作业（安装 Android NDK + `aarch64-linux-android` / `x86_64-linux-android` 目标，执行零 `winit` 零 Web DOM Rust 交叉编译、JNI C11 `-Werror` 校验与 Gradle `:app:assembleDebug` / `:ironside-shell:assembleRelease` 编译验证）。
- **HarmonyOS 独立工程与构建闭环**：
  - 新增 `platform-shells/scripts/build-harmonyos.sh` 与标准 DevEco 工程结构（`AppScope`、`entry` HAP 与 `ironside` HAR 模块），封装 `aarch64-unknown-linux-ohos` 交叉编译、N-API C11 校验与 `hvigorw` 打包自检。
- **平台能力晋升双档门禁（对齐 ADR-0025）**：
  - 晋升 **`Partial`**（与当前 iOS 同级）：真实目标工具链编通可安装产物 + 在模拟器或真机成功渲染首帧且通过零 WebView/DOM 扫描 + 完成亮/暗双模式视觉截屏与帧耗时实测（Android 用 `adb shell dumpsys gfxinfo` / Perfetto，HarmonyOS 用 DevEco HiTrace / Profiler）。
  - 晋升 **`Verified`**：完成全部 6 项端到端验收——(1) 一键产出零 `winit`/零 Web DOM 安装包；(2) 首帧清晰无中文豆腐块、无安全区遮挡、亮暗模式正常；(3) 流畅滚动与静态 5 秒零 GPU 空转、无卡顿掉帧；(4) 触控 1:1 命中、软键盘避让与主流中文输入法（Gboard/搜狗/小艺输入法）组字联想与选区编辑正确；(5) TalkBack / 屏幕朗读可完整遍历 **Semantic Tree** 并触发 **Action**；(6) 锁屏、切后台 30 秒回前台、横竖屏旋转零崩溃且 **Agent Kernel** 后台唤醒正常。

## Considered Options

- **在 Android 上直接沿用 `winit` + `android-activity` 替代薄壳 `SurfaceView`**：可减少少量 Kotlin/JNI 代码。放弃原因：ADR-0023 已将移动端与 `winit` 解耦，`winit` 难以对 Android `InputConnection` 双向缓冲同步、`updateCursorAnchorInfo`、`AccessibilityNodeProvider` 自定义语义树以及后台 `EditLease` 精确释放顺序提供完整控制。
- **将第三方开源中文字体（数十 MB）直接打包进每个 Android APK / HarmonyOS HAP**：可绕过系统字体路径差异。放弃原因：会导致每个应用基础包体暴增 15–30 MB，违背纯原生轻量分发目标；优先内存映射系统自带 CJK 字体，仅在极端裁剪 ROM 缺失系统字体时由业务按需通过 `SharedFontRegistry` 注册自定义字体。

## 后果

- **好处**：建立与 iOS 真机实测标准完全对等的 Android 与 HarmonyOS 上机验收闭环；提前预防 CJK 字体豆腐块、挖孔屏黑边、亮暗失效、首帧抢焦与 Vulkan 后台崩溃等跨端高频坑点；推动 `FEATURE_MATRIX.md` 从桌面+iOS 真正扩展至纯原生六端全面实证。
- **代价**：需要在 `crates/render-gpu` 维护 Android / HarmonyOS 字体发现模块，并在 `platform-shells/android/` 与 `platform-shells/harmonyos/` 维护完整 Gradle / Hvigor 工程结构；CI 将增加 Android NDK 与 Gradle 构建时长。
- **风险**：Android 厂商定制 ROM（MIUI/ColorOS/OneUI）及 HarmonyOS NEXT 迭代中系统字体路径与输入法行为存在细微差异，必须在多机型/多输入法真机验收中持续验证回退链并如实记录在 `FEATURE_MATRIX.md`。
