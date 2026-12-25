# 0034: 真实复杂业务吃狗粮门禁与一体化六端 `is dev` 开发者体验工具链

## 状态

提议 - 2026-12-25。本 ADR 延续 ADR-0020（统一 `is` CLI 与 MCP）、ADR-0024 决策 6（统一构建 CLI 与吃狗粮门禁）、ADR-0025（iOS 流水线）与 ADR-0028（Android / HarmonyOS 真机闭环），确立 Ironside 的真实业务验收标准与对标 Ghostty / Fyne / Godot 的极简跨端开发工作流。术语遵循 `GLOSSARY.md`。

## 背景

回顾业界真正站稳脚跟的纯原生跨端引擎，无一不是靠两个轮子共同拉动：

1. **真实复杂日用产品吃狗粮**：GPUI 有 Zed 编辑器、Makepad 有 Robrix Matrix 客户端、Ghostty 本身就是高频日用终端。反观 Ironside，目前六端真机/桌面验收主要依赖轻量级 Todo Demo，无法暴露多页面导航、万级虚拟化列表、多行文本编辑、异步长任务流式进度、复杂弹窗/审批流与长驻后台内存泄漏等真实业务问题；
2. **一条命令跑通的开发者体验（DX）**：当前在物理 iPhone 17 Pro 上改一行代码需要手工拼接 `build-ios.sh`、`DEVELOPER_DIR=... xcodebuild`、`xcrun devicectl install` 与 `devicectl launch` 四段命令，门槛高且难以复制到 Android（NDK + Gradle + `adb`）与 HarmonyOS（`hvigorw` + `hdc`）。

必须将“真实复杂业务吃狗粮”升级为不可绕过的平台晋升门禁，并把六端开发闭环统一收口进 `is` CLI。

## 决策

### 1. 确立旗舰级“吃狗粮”复杂业务应用验收门禁

- **废止仅凭玩具 Demo 宣布平台 `Verified` 的标准**：
  - 在 `examples/`（或独立吃狗粮工作区应用）中维护一个**统一旗舰吃狗粮应用**（以真实生产力场景为核心，例如全功能任务/下载与 Agent 协作工作台），同时覆盖六大原生平台与 Terminal TUI，**100% 共享同一套 `KernelApp` 与业务视图代码**。
- **旗舰吃狗粮应用必须同时压测以下 7 项核心能力**：
  1. **多视图与响应式自适应布局**：桌面侧边栏/分栏布局与移动端底部导航/安全区自适应无缝切换；
  2. **万级虚拟化列表（ADR-0033）**：内置 10,000+ 变高条目（支持搜索过滤、排序、动态插入与滚动锚定），实测 120Hz 零掉帧；
  3. **多行文本编辑与多语言 IME（ADR-0032 / ADR-0033）**：中英混排 + Emoji + 预编辑候选词上屏 + 复制粘贴菜单 + Undo/Redo；
  4. **异步长任务与后台 `AgentKernel` 唤醒**：真实异步状态流式刷新、进度条、切后台恢复与断线重连；
  5. **人机协同审批与 MCP 远程调试**：运行中直接通过 `is attach` / MCP `2026-07-28` 检查 **Semantic Tree**、触发受控 `Action`、拦截并裁决 **Approval**；
  6. **亮/暗系统主题实时切换与多语言复数（i18n）**：运行期动态切换主题与语言零闪烁、零截断；
  7. **长驻稳定性与零 Web DOM 审计**：连续交互 + 切后台 30 秒回前台 + 旋转屏幕零崩溃、内存无持续增长，且 Release 产物通过 `xtask` 零 WebView/零 Web DOM/零 Debug 残留校验。
- **晋升硬门槛**：自本 ADR 批准起，任一原生平台在 `FEATURE_MATRIX.md` 中升级或维持 `Verified`，必须通过该旗舰吃狗粮应用在该平台真实硬件/宿主上的端到端验收。

### 2. 一体化六端开发者 CLI（`is dev` / `is run` / `is doctor` / `is package`）

- 在现有 `crates/cli`（`is`）中收敛六端原生开发与调试入口，屏蔽各平台 SDK 碎片命令：
  - **`is doctor --target <desktop|ios|android|harmonyos|all>`**：
    - 自动探测并诊断 Rust target、Xcode/iOS SDK/`devicectl`、Android NDK/Gradle/`adb`、HarmonyOS NDK/`hvigorw`/`hdc`、本地签名配置（如 `LocalSigning.xcconfig`）及已连接真机/模拟器列表，给出精确可执行修复命令。
  - **`is run --target <macos|linux|windows|ios|android|harmonyos> [--device <id>] [--release]`**：
    - 一条命令串联：增量编译零 `winit`/零 Web DOM Rust 核心 → 增量更新对应原生产物（`XCFramework` / `.so` / `.har`）→ 自动读取本地未跟踪签名配置（严禁向 Git 写入个人 Team ID / Keystore 密码）→ 自动签名、安装并拉起目标真机/模拟器 → 接管实时日志流（`devicectl` / `adb logcat` / `hdc hilog`）。
  - **`is dev --target <...>`（开发态快速迭代闭环）**：
    - 监听 `crates/` 与宿主壳文件变更，自动触发最小增量重编与重启；
    - 结合 **Agent Kernel** 的确定性 `Action Log` 与 `Revision` 快照能力，支持 **状态保活重启（State-Preserving Dev Reload）**：开发态重载前自动将当前内核状态快照持久化到临时目录，新二进制拉起后自动重放恢复页面路由、表单草稿与列表位置，无需引入破坏纯原生边界的 JS/Web 热更新运行时；
    - 开发态自动开启本地 Debug Mode 端点，一键联动 `is attach` / `is inspect` 实时查看树结构、帧耗时与截图。
  - **`is package --target <...>`**：
    - 统一委托 `ironside-xtask` 生成各平台可分发安装包（`.dmg` / WiX `.msi` / `.AppImage` / `.deb` / `.ipa` / `.apk` / `.aab` / `.hap`），并强制执行零 Web DOM / 零 Debug 残留双门禁。

### 3. 严格守卫生产纯净度红线

- `is dev` 的状态保活重载、实时日志注入与 Debug Mode 自动附着**严格限定于开发构建（Debug / `dev-reload` 特性）**，绝不引入任何动态脚本解释器、WebSocket 前端注入或 WebView 调试容器；
- 生产 `--release` 构建自动剥离全部开发态钩子，由 `xtask` 发布审计硬门禁保证零残留。

## Considered Options

- **继续使用散落的 `platform-shells/scripts/build-*.sh` Shell 脚本拼接真机流程**：无需扩展 `crates/cli`。放弃原因：三端脚本参数不统一、无法自动探测设备与增量跳过未改动的 Rust 编译，也无法串联 `AgentKernel` 状态保活重载与 `is attach` 日志流。
- **为实现 UI 热重载引入动态脚本引擎（Lua / JS / Rhai）重写界面层**：改 UI 无需重新编译 Rust。放弃原因：割裂 Rust 类型系统与 `KernelApp` 单一真源，显著增加包体积与维护成本；利用 Ironside 独有的确定性 `Action Log` 实现“增量重编 + 状态保活重启”既零运行时污染又能在数秒内恢复现场。
- **只维护桌面端吃狗粮应用，移动端继续用最小 Todo Demo**：降低移动端适配工作量。放弃原因：移动端独有的内存限制、软键盘遮挡、安全区、变高列表滚动与切后台销毁 Surface 等问题，在简单 Todo Demo 中根本暴露不出来。

## 后果

- **好处**：用真实复杂业务倒逼六端质量达到工业可用水准；将开发者在 macOS / Windows / Linux / iOS / Android / HarmonyOS 之间的日常联调成本压低到单条 `is dev` / `is run` 命令；最大化复用 Ironside 独有的 `AgentKernel` 确定性回放能力来做状态保活开发体验。
- **代价**：需要在 `crates/cli` 新增多平台设备探测与构建编排子模块，并投入工程精力维护旗舰吃狗粮应用。
- **风险**：各平台 SDK 升级（如 Xcode、Android AGP、HarmonyOS DevEco）可能导致底层构建参数变化，需将底层调用封装在可独立测试的适配层并由 `is doctor` 提前暴露版本不匹配。
