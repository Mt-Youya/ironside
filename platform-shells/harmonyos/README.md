# Ironside HarmonyOS 薄壳模板

本目录提供遵循 ADR-0011 与阶段 3B **Agent Kernel** 协同契约的 HarmonyOS ArkTS `XComponent` 薄壳模板，通过 N-API 与 `OHNativeWindow` 将触摸、软键盘输入、审批裁决与页面前后台生命周期转发给 Rust `AppController`。

## N-API 线程安全函数与零 UAF 边界规范

1. **非阻塞主线程派发（防死锁红线）**：N-API 胶水层通过 `napi_create_threadsafe_function` 包装 ArkTS 重绘回调，并将其句柄作为 `user_data` 传入 `ironside_app_set_redraw_callback`。后台 `ironside-agent-kernel` 工作线程触发回调时，只能调用 `napi_call_threadsafe_function(tsfn, NULL, napi_tsfn_nonblocking)` 异步派发到 ArkUI JS 主线程，严禁阻塞或直接重入 `ironside_app_*` FFI。
2. **退订静默与 `release_fn`**：在配套 `release_fn(user_data)` 中调用 `napi_release_threadsafe_function(tsfn, napi_tsfn_release)`。Rust 严格保证先 `drop(KernelSubscription)` 等候所有在途回调返回后，再精确调用一次 `release_fn`。
3. **前后台租约收口**：`onPageHide` 调用 `onBackground()`（委托 `ironside_app_on_background`）释放焦点、人类 **EditLease** 与 GPU **Surface** 同时保持 `KernelHandle` 活跃；`onPageShow` 重建 **Surface** 后自动 `sync_now()` 追平最新 **Revision** 并渲染首帧。
4. **触摸与审批映射**：N-API 层使用 `ironside_ui::mobile_bridge::map_harmony_touch_type` 映射 ArkUI `TouchType`，并在读取 `ironside_app_pending_approvals_json` 后立即调用 `ironside_string_free`。

## 打包与依赖隔离说明

- `crates/ui/Cargo.toml` 已配置 `crate-type = ["rlib", "staticlib", "cdylib"]` 并将直接依赖 `winit` 隔离在可选 `desktop-winit` feature 后，可通过 `--no-default-features --features bitmap` 编译产出 `libironside_ui.so` 与 `libironside_ui.a`（供 `napi/CMakeLists.txt` 链接）。
- `napi/ironside_napi.c` 与 `IronsidePage.ets` 已集成 `@kit.IMEKit` / `TextInput` 输入法预览与 `exportA11ySnapshotJson` / `dispatchA11yActionJson` 无障碍桥接。
- 注：完整 `aarch64-unknown-linux-ohos` 交叉链接仍需本机安装 HarmonyOS NDK，并需 `ironside-platform` 侧完成 OHOS 下 `winit` 隔离。
