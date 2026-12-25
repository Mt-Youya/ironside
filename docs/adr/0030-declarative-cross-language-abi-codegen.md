# 0030: 声明式单一真源跨语言 ABI 代码生成（取代手工 JNI / N-API / C-FFI 胶水）

## 状态

已批准 - 2026-12-25（已落地：层 A `IronsideBridge.h` header-only `__counted_by` 加固、`abi_schema.rs` 单一真源、`xtask bindgen` / `--check` 零漂移生成器自动产出 Swift/Kotlin-JNI/ArkTS-N-API 层 B 绑定并清退 33 个重复手写 JNI/N-API 胶水函数）。本 ADR 演进 ADR-0011（移动与鸿蒙统一 `AppController` 边界）、ADR-0023（通用业务装配）、ADR-0025（iOS 宿主）与 ADR-0027 决策 2（三端 ABI 门禁），旨在面向六大原生平台建立可持续演进至百级接口规模的自动化跨语言 ABI 体系。术语遵循 `GLOSSARY.md`。

## 背景

目前 Ironside 的移动端与鸿蒙桥接层（`crates/ui/src/mobile_bridge/`）已包含 47 个手工编写的 `extern "C"` 导出函数，并对应手工维护三份外部语言胶水文件：

- `platform-shells/ios/IronsideBridge.h`（C11 头文件）+ Swift 侧手工指针转换与 `Unmanaged` 生命周期管理；
- `platform-shells/android/jni/ironside_jni.c`（约 900 行手写 JNI C 代码，曾因误用 `NewStringUTF` / `GetStringUTFChars` 暴露 Emoji 引发 Android ART CheckJNI 崩溃隐患）；
- `platform-shells/harmonyos/napi/ironside_napi.c`（约 450 行手写 N-API C 代码）+ ArkTS 手工类型声明。

尽管 ADR-0027 引入了 `python3` 原型对账与编译器检查暂时兜住了 47 个符号的签名漂移，但当框架进入下一阶段——向 Android、iOS、HarmonyOS 暴露系统硬件能力插件（ADR-0024 决策 5）、双向无障碍增量树、硬件零拷贝媒体句柄（ADR-0031）以及原生原子视图（ADR-0026）时，跨语言接口数将迅速突破 100–200 个。继续纯手工同步四份代码必然导致高昂维护成本、内存释放遗漏与隐蔽编码缺陷。对照 **Mozilla `uniffi-rs`**（Rust → Swift / Kotlin 工业标准）与 **`napi-rs` / `ohos-rs`**（Rust → ArkTS N-API 工业标准）的成熟实践，必须将跨语言桥接升级为「**单一真源 + 编译期代码生成**」架构。

## 决策

### 1. 分层双轨 ABI 边界：热路径极薄 C-ABI + 业务/控制面声明式自动生成

将 Rust 核心与 iOS（Swift）、Android（Kotlin）、HarmonyOS（ArkTS）之间的全部跨语言接口明确划分为两层，各取所长：

1. **层 A — 渲染与输入高频热路径（约 10–15 个零分配核心入口，保留极薄稳定 C-ABI）**：
   - 覆盖 120Hz 每帧或每次触摸必经的极简标量/指针接口：`attach_native_surface`、`resize`、`render_frame`、`advance_time`、`next_deadline_ms`、`on_multi_touch`、`set_safe_area_insets`、`on_background`、`resume_native_surface`、`destroy`。
   - 特征：参数全为纯标量（`f32` / `u32` / `u64` / `i32`）或原生表面裸指针（`*mut c_void`），**零 JSON 序列化、零堆分配、纳秒级调用开销**。
   - 安全加固：按 Apple `adopt-c-bounds-safety` 规范，在 `IronsideBridge.h` 中为所有成对出现的 `(const uint8_t *ptr, size_t len)` 缓冲区参数以条件宏方式补齐 header-only `__counted_by(len)` 边界注解（同时 100% 兼容标准 C11 `-Wall -Wextra -Werror` 与非 Apple 编译器）。
2. **层 B — 控制面、语义树、IME 上下文、无障碍、审批、媒体与原生能力（100% 迁入单一真源自动代码生成）**：
   - 覆盖所有涉及字符串、结构体 DTO、枚举、列表、错误类型（`Result<T, E>`）与线程安全回调的接口：通用业务工厂装配、双向 **IME** 快照与文本上下文、**Accessibility** 增量树与动作回流、**Agent Kernel** **Approval** 列表与裁决、通知/剪贴板/文件/硬件能力插件桥接等。
   - 严禁再为层 B 任何新增能力手工编写新的 `ironside_jni.c` / `ironside_napi.c` C 胶水函数或手抄 Swift/Kotlin/ArkTS DTO 解析结构体。

### 2. 单一真源（Single Source of Truth）与三端绑定生成策略

- **单一真源位于 Rust**：所有层 B 跨语言类型与方法契约唯一定义在 Rust 接口 crate（例如在 `crates/ui` 或独立第 5 层 `crates/mobile-bindings` 中），由 Rust 类型系统充当唯一权威定义。
- **三端目标绑定生成方案**：
  - **iOS（Swift）与 Android（Kotlin）**：采用 **`uniffi`** 路线（Rust proc-macro 导出元数据 → 编译期自动生成内存安全的 Swift 绑定与 Kotlin/JNA 或 Kotlin-JNI 绑定）：
    - 自动生成强类型 Swift `struct` / `enum` / `throws` 与 Kotlin `data class` / `sealed class`，消除手写 `JSONDecoder` / `JSONObject` 样板；
    - 自动通过标准 UTF-8 字节缓冲跨界传递字符串，从机制上彻底消灭 Android JNI `NewStringUTF` Modified UTF-8 Emoji 崩溃与手动 `ironside_string_free` 泄漏；
    - 自动用句柄引用计数与 `Drop` / `deinit` / `AutoCloseable` 管理对象与异步回调生命周期，根除手工 `Unmanaged.passRetained` 泄漏。
  - **HarmonyOS（ArkTS / N-API）**：采用 **`ohos-rs`（基于 `napi-rs` 架构的 OpenHarmony Rust 绑定）** 或由统一代码生成子命令 `xtask bindgen` 消费同一份 Rust 接口元数据自动生成 `.d.ts`（ArkTS 类型声明）与零手写 N-API 派生桥接，保证鸿蒙侧与 iOS/Android 在接口名、字段名、错误码与 UTF-8 编解码上保持 100% 语义对称。

### 3. 平滑渐进迁移与零漂移 CI 门禁

- **双轨渐进迁移，绝不破坏已实机跑通的 iOS 链路**：
  - **阶段 1（立即可行）**：为现有 `IronsideBridge.h` 的全部指针+长度对补齐 header-only `__counted_by` 兼容宏；新增 `xtask bindgen` 统一入口承载代码生成与校验；所有新增控制面能力（如 ADR-0031 硬件媒体控制、未来硬件能力插件）强制仅通过声明式绑定新增，冻结手工 C 胶水扩张。
  - **阶段 2（逐步清退 900 行手写 C 胶水）**：将现有 30+ 个控制面 C-FFI 符号（IME DTO、A11y Snapshot/Action、Approval、Debug Snapshot、系统偏好）按模块迁移至声明式生成绑定，同步删减 `ironside_jni.c` 与 `ironside_napi.c` 中的手工重复胶水代码，最终仅保留层 A 约 10–15 个热路径原语。
- **CI 零漂移守卫**：在 CI 中执行 `xtask bindgen --check`（校验生成产物与 Rust 真源 diff 为空）及目标语言编译器类型检查，确保任何 Rust API 变更必须同步刷新三端生成绑定才能合入。

## Considered Options

- **继续手工维护 `IronsideBridge.h` + `ironside_jni.c` + `ironside_napi.c` 并扩展 Python 正则校验**：无需引入代码生成工具链。放弃原因：手工 C 胶水已膨胀至 1300+ 行且连续出现参数个数漂移、Modified UTF-8 Emoji 崩溃与 `Unmanaged` 泄漏三类高危缺陷，无法支撑向 100+ 跨端能力接口扩展。
- **将全部接口（包含 120Hz 每帧渲染与高频触控）全部放入 `uniffi`**：形式上彻底统一。放弃原因：120Hz 触控与渲染热路径需要零分配直传裸 `CAMetalLayer*` / `ANativeWindow*` / `OHNativeWindow*` 指针与原始浮点坐标，保留层 A 10 余个极薄 C-ABI 函数能兼顾极致性能与零开销互操作。
- **引入 Protobuf / FlatBuffers 替代原生语言绑定**：跨语言序列化成熟。放弃原因：仍需在 Swift / Kotlin / ArkTS 三端手写原生对象句柄生命周期、回调线程派发与 JNI/N-API 传输入口，无法消除胶水代码本身；`uniffi` + `ohos-rs`/N-API 派生直接解决句柄、回调与类型全套桥接问题。

## 后果

- **好处**：彻底终结手工维护 1300+ 行跨语言 C 胶水的泥潭；从编译器与生成机制层面杜绝参数漂移、Modified UTF-8 崩溃、字符串内存泄漏与 `Unmanaged` 引用泄漏；让 iOS / Android / HarmonyOS 三端同步获得符合各自语言习惯的强类型原生 SDK 体验。
- **代价**：需要在第 5 层（不污染第 1–4 层可发布核心 crate 依赖树！）引入绑定生成工具链并在构建脚本中增加 `bindgen` 步骤；团队需遵守「层 A 热路径冻结、层 B 全量声明式生成」的接口分工纪律。
- **风险**：`uniffi` 与 `ohos-rs` 的版本升级及与 Rust Edition 2024 / MSRV `1.85` 的兼容性需提前通过最小 POC 锁版本验证，且严格隔离在 `publish = false` 的应用/桥接层内，避免影响 crates.io 上 13 个核心包的极简依赖树。
