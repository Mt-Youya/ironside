# 03: 声明式控制面 ABI 扩展与 `xtask bindgen` 零漂移代码生成

**What to build:** 严格遵循双轨跨语言 ABI 边界，将 6 类原生控件控制面（挂载、属性/几何更新、浮层遮挡、销毁与用户事件回流）以及键盘动画曲线参数、全套键盘类型、Dynamic Type 字号倍率、Reduce Motion 偏好、低内存警告与动态状态栏样式全部纳入 Rust 单一真源控制面 schema，由 `xtask bindgen` 自动生成强类型 Swift 控制面绑定，彻底禁止再向手工 C 头文件追加新的控制面 `extern "C"` 函数。

**Blocked by:** 02: 跨端 6 类原生控件规范协议与显式 `.native()` 双轨 API（含回环去重与遮挡保护）

**Status:** ready-for-agent

- [ ] 全部新增原生控件与 iOS 系统能力控制面接口唯一定义在 Rust 单一真源 schema 中，零新增手工 C-FFI 控制面符号
- [ ] `xtask bindgen` 自动生成强类型、标准 UTF-8、内存安全的 Swift 控制面绑定代码
- [ ] `xtask bindgen --check` 校验生成产物与 Rust 真源零漂移，且生成的 Swift 代码通过真实 iPhoneOS SDK 类型检查
- [ ] 相关代码生成与往返序列化单元测试全量通过
