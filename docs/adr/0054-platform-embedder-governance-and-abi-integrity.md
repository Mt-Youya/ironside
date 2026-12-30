# 0054  移动与鸿蒙 Platform Embedder 治理、强制回调契约与生成 ABI 完整性

## 状态

已采纳，2026-12-30，待实施。补充 ADR-0030、0035、0041、0048、0049、0050。

## 背景

2026-12-30 仓库门禁实跑与三端宿主代码审计暴露了四类结构性治理缺陷：

1. **宿主能力回调缺失**：Rust 侧 `AppController` 已将 8 大 OS 能力收口为回调分发（未注册必返 `Unsupported`），仅 iOS 在 `IronsideViewController.swift` 完成 `ironside_app_set_os_capability_handler` 注册；Android（`IronsideActivity.kt`）与 HarmonyOS（`IronsideHostView.ets`）均未注册该 C 回调，仓内测试仅凭内存替身通过。
2. **生成 ABI 漂移与离线检查破坏**：`cargo run -p ironside-xtask --locked -- bindgen --check` 实测以退出码 1 失败，根因在于手工向生成文件 `ironside_control_napi_gen.c` 插入了 `ironside_app_sync_if_dirty(app)`；同时 `ironside_napi.c` 直接引入 `<arkui/native_interface.h>` 导致无鸿蒙 SDK 环境下的 `check-mobile-env.sh --skip-cargo` 报 `FAIL=1`。
3. **通用宿主业务耦合与单体膨胀**：`IronsideHostView.ets` 硬编码了 `daypulse` 业务专属的 `IronsideGlassTabBar`；`IronsideOsCapabilities.swift`（1,153 行）、`ironside_napi.c`（1,151 行）、`IronsideActivity.kt`（904 行）持续膨胀为难以维护的单体；iOS 自绘 `IronsideTextInputBridge.swift` 存在 `replace` 忽略范围、`closestPosition` 恒返文末、`selectAll` 未通知 Rust 等占位，且 `IronsideAccessibility.swift` 在关闭 VoiceOver 时清空元素影响自动化定位。
4. **工具链诊断失真**：`is --json doctor --target android` 在本机缺失 Android NDK 时仍输出 `ready: true`，且运行计划固定传入 `--sim`，与真实构建脚本脱节。

## 决策

1. **强制启动期 OS 能力回调注册契约**：
   - iOS、Android、HarmonyOS 三个 **Platform Embedder** 在初始化 `AppController` 阶段必须在首帧呈现前完成 `ironside_app_set_os_capability_handler` 注册。
   - 每个宿主必须提供覆盖「真实宿主成功返回、系统拒绝授权、未注册显式诊断」三条路径的集成验收用例；内存替身测试仅用于证明 **Agent Kernel** 治理协议正确性，不得充当平台宿主的通过证据。
2. **确立生成 ABI 只读铁律与双模式（离线 / SDK）C11 校验门禁**：
   - 严禁手工修改任何 `xtask bindgen` 生成的 `*_gen.{c,swift,kt,ets}` 文件；凡需在导出快照或控制面调用前触发的状态同步，必须沉淀回 `crates/xtask/src/bindgen/` 模板或非生成的受控包装函数；`cargo run -p ironside-xtask --locked -- bindgen --check` 设为所有涉及 ABI 与宿主变更的必阻断 CI 门禁。
   - 参照腾讯 KuiklyUI 鸿蒙 C-API 双门控实践，原生 C 桥接代码（`ironside_jni.c`、`ironside_napi.c`）引用高阶平台 SDK 头文件（如 `<arkui/native_interface.h>`）时，必须实施**编译期显式能力宏（`0`/`1`）+ 离线编译桩头或独立 SDK 编译单元 + 运行时系统 API 版本探测**，保障无移动/鸿蒙 SDK 宿主机上的 `check-mobile-env.sh` 离线 C11 `-Wall -Wextra -Werror` 编译与装有完整 SDK 的目标构建同时零错误。
3. **通用 Platform Embedder 解耦、输入防竞态与非 Rust 文件模块化上限**：
   - 严禁在通用 **Platform Embedder** 中硬编码任何示例或旗舰应用专属组件（将 `daypulse` 的 `IronsideGlassTabBar` 从 `IronsideHostView.ets` 剥离至业务壳或通用组件扩展接口）。
   - 借鉴 React Native Fabric 的单调事件序号（`mostRecentEventCount`）设计，将自绘输入桥与 6 类 `.native()` **Native Control Binding** 的受控回写统一加固为「挂载实例句柄 + 单调修订/事件序号」双校验，拦截跨线程滞后覆盖；配合 ADR-0050 补齐 iOS 自绘输入桥按范围替换、命中坐标反查与 `selectAll` 双向同步，并在 VoiceOver 关闭时保留面向系统自动化测试的可查询无障碍语义。
   - 将 `platform-shells/` 下的非 Rust 手写宿主源码（`.swift` / `.kt` / `.ets` / `.c`）纳入模块化治理：推荐 `<= 500` 行，硬性上限 `<= 600` 行（自动生成的 `*_gen.*` / `Generated/*` 文件除外），分阶段拆解现有超限单体文件。
4. **工具链诊断单一真源化**：
   - `is doctor --target <desktop|ios|android|harmonyos|esp32>` 必须复用真实构建脚本的依赖探测逻辑，分别明示「可编译 / 可打包 / 有可部署设备」三项就绪状态；修复 Android 缺失 NDK / SDK / `gradlew` 仍报 `ready: true` 以及运行命令写死 `--sim` 的缺陷。

## 权衡与验证

引入离线桩头与非 Rust 宿主行数上限会在短期内带来一次结构拆分工作量，但能从根源杜绝生成代码漂移、防止无 SDK 环境下门禁失效，并避免移动与鸿蒙宿主退化为千行不可测大单体。放弃在生成 C 文件上直接打补丁或在通用宿主内特判业务应用名的快捷方式，维持单源生成与平台宿主复用的长期边界。

- **正向验收**：`cargo run -p ironside-xtask --locked -- bindgen --check` 退出码 `0`；`bash platform-shells/scripts/check-mobile-env.sh --skip-cargo` 报 `FAIL=0`；无 NDK 环境下 `is --json doctor --target android` 输出 `ready: false` 并指明缺项；三端宿主均注册真实 `ironside_app_set_os_capability_handler` 并通过真实往返测试；通用宿主目录零 `daypulse` 专属组件硬编码；全部手写非生成宿主文件满足 `<= 600` 行约束。
- **反向拦截**：手工修改 `*_gen.*` 生成文件绕过 `bindgen`；通用 **Platform Embedder** 出现业务应用硬编码；仅靠内存替身宣告某移动端 OS 能力验证通过；关闭 VoiceOver 后系统自动化无法定位节点。
