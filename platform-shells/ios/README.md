# Ironside iOS 薄壳模板

本目录提供遵循 ADR-0011 与阶段 3B **Agent Kernel** 协同契约的 iOS 原生薄壳模板：零业务逻辑，仅负责向 Rust `AppController` 转发受控生命周期、触摸、软键盘 `UIKeyInput` 与主线程重绘调度。

## 关键安全契约

1. **非阻塞重绘回调（防死锁红线）**：`ironside_app_set_redraw_callback` 注册的 `ironsideOnRedrawWakeup` 运行在 `ironside-agent-kernel` 后台工作线程，必须通过 `DispatchQueue.main.async` 异步切回主线程后再调用 `ironside_app_sync_kernel` 与 `ironside_app_render_frame`。严禁使用 `DispatchQueue.main.sync` 或在回调体内直接重入任何 `ironside_app_*` FFI。
2. **`user_data` 零 UAF 释放**：通过 `Unmanaged.passRetained(RedrawToken)` 移交引用计数所有权，Rust 在丢弃 `KernelSubscription` 确保全部在途回调退出后精确调用一次 `ironsideReleaseRedrawToken` 执行 `Unmanaged.release()`。
3. **后台租约安全回收**：`handleDidEnterBackground` 调用 `ironside_app_on_background`，立即清焦点、批量释放人类 **EditLease** 并回收 GPU **Surface**，同时保持 `KernelHandle` 不断线；回前台 `handleWillEnterForeground` 自动追平最新 **Revision** 并重绘。
4. **审批 JSON 内存释放**：`ironside_app_pending_approvals_json` 返回的字符串必须配对调用 `ironside_string_free`。

## 构建说明（需 macOS + Xcode 环境）

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo build -p ironside-ui --release --target aarch64-apple-ios-sim --no-default-features --features bitmap
```

> 说明：`crates/ui/Cargo.toml` 已配置 `crate-type = ["rlib", "staticlib", "cdylib"]`，构建后直接生成 `libironside_ui.a` 与 `libironside_ui.dylib`。在 Xcode 工程或 SwiftPM（`Package.swift`）中引入 `IronsideBridge.h`、`IronsideAccessibility.swift` 与 `IronsideViewController.swift` 即可获得完整的 `CAMetalLayer`、`UITextInput`、VoiceOver `UIAccessibility` 与 UIKit Haptics 桥接。
