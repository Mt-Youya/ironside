# 0029: 独立渲染提交线程、持久化 GPU 管线缓存、局部脏区与纯 CPU `SoftwareRenderer` 回退

## 状态

已批准 - 2026-12-25（已落地：不可变 `Arc<RenderScene>` 1-slot 合并邮箱独立渲染线程、版本化磁盘 `PipelineCache`、帧间局部脏区差分、`ironside-render-software` 纯 Rust CPU 软件渲染器、自动 GPU 降级与跨后端像素黄金测试）。本 ADR 演进 ADR-004（重绘策略）、ADR-0021（GPU 资源池化与合成管线）与 ADR-0024 决策 3 & 4（软件光栅化兜底与渲染线程解耦），面向 Windows / macOS / Linux / Android / iOS / HarmonyOS 六大原生平台确立下一代高性能与高可用渲染架构。术语遵循 `GLOSSARY.md`。

## 背景

当前 `ironside-render-gpu` 已具备持久顶点/实例缓冲池、ROI 降采样 Dual-Kawase 毛玻璃、线性 sRGB、MSAA 4×、64px 桶化离屏层池与 Skyline LRU 字形图集，并在物理 iPhone 17 Pro 实机达到单帧 GPU `62.17 µs` 的轻量场景成绩。但在对照 **Google Filament**（`CommandBufferQueue` + 独立驱动线程 + `CompilerThreadPool` + `BlobCacheKey`）、**bgfx**（多线程提交分离）、**GTK4 GSK**（不可变渲染节点树 + `gskdiff` + Cairo 软件回退）与 **ThorVG**（`cpu_engine` + `gpu_engine`）审计后，确认 Ironside 渲染层仍存在四项阻止其在大规模生产力应用与极端兼容环境下稳定运行的结构性瓶颈：

1. **UI 线程与 GPU 提交强耦合**：`DesktopApp` 与 `AppController` 在主 UI 线程上顺序执行响应式更新、Taffy 布局、`SceneBuilder`、字形光栅化、`wgpu` 编码与 `surface.present()`；一旦业务层发生大列表重算或驱动层 `acquire_current_texture()` 阻塞 VSync，会直接阻塞输入事件分发与 120Hz 手势物理动画。
2. **冷启动着色器编译与管线创建零持久化缓存**：每次进程冷启动均重新将 WGSL 编译为 Metal / DX12 / Vulkan 管线（iPhone 17 Pro 实测首帧 `PendingWrites` 与初始化耗时 `13.52 ms`，在低端 Android Vulkan 驱动与 Windows DXC 上可达百毫秒级白屏卡顿）。
3. **单押 GPU 驱动，缺乏生产级纯 CPU 软件回退**：当前 `MemoryRenderer` 仅用于最简单元测试，无法渲染文本、圆角、阴影、渐变、图片与矢量；当应用运行在无 GPU 虚拟机、Windows RDP/无显卡服务器、老旧虚拟化桌面或遇到不可恢复的 GPU `DeviceLost` 时直接无法出图。
4. **帧间整屏无差别重绘**：在 CPU 软件渲染路径或高分屏局部闪烁光标（如代码编辑器光标每秒 2 次闪烁）场景下，缺乏 `RenderScene` 级局部脏矩形差分，导致微局部变化触发整屏重新光栅化。

## 决策

### 1. 不可变 `RenderScene` 快照与独立渲染提交线程（`RenderThread`）

- **不可变帧交付契约**：`SceneBuilder` 输出的 **RenderScene** 包装为不可变 `Arc<RenderScene>`（连同帧序号、物理尺寸、`scale_factor` 与增量纹理/字体变更包），作为 UI 线程与渲染线程之间的唯一单向数据边界，严禁共享可变 `WidgetTree` 或 `Signal`。
- **单槽最新帧邮箱（1-Slot Conflating Mailbox）**：
  - UI 线程向渲染线程提交新 `Arc<RenderScene>` 时采用无锁/轻量互斥单槽覆盖机制：若渲染线程正忙于上一帧编码或 VSync 阻塞，中间过时的未消费帧自动被最新帧覆盖，彻底避免帧队列积压造成的高延迟（Input Lag）；
  - 渲染线程独占 `wgpu::Device`、`wgpu::Queue`、`wgpu::Surface`、GPU 缓冲池、字形图集与纹理缓存，异步完成编码与 `present()`，并通过回调通道上报帧耗时、Surface Lost 或 Device Lost 事件给宿主。
- **确定性模式保留与同步屏障**：
  - 无头测试（`render_to_rgba`）、截帧诊断（`debug.capture_frame`）与单线程受限环境保留同步直连路径；
  - 面对窗口 Resize 与移动端切后台（`onBackground` / `surfaceDestroyed`），宿主通过显式同步屏障命令（`RenderCommand::SuspendAndReleaseSurface`）等待渲染线程安全完成在途命令并释放 **Surface** 后再返回操作系统回调，杜绝 iOS/Android 后台 GPU 提交崩溃。

### 2. 持久化 GPU 管线与着色器磁盘缓存（`PipelineCache`）

- 在 `ironside-render-gpu` 中引入可选且默认启用的持久化 `PipelineCache` 机制（基于 `wgpu::PipelineCache` 与平台适配）：
  - **版本化缓存键**：按 `(adapter_vendor_id, adapter_device_id, driver_info_hash, surface_format, msaa_samples, wgsl_source_blake3_or_fnv_hash, ironside_version)` 生成唯一缓存文件名，存放于各平台标准缓存目录（macOS/iOS `Library/Caches`、Windows `%LOCALAPPDATA%`、Linux `$XDG_CACHE_HOME`、Android `cacheDir`、HarmonyOS `cacheDir`）；
  - **安全容错**：冷启动时尝试加载并校验缓存二进制；管线构建完成后仅在缓存内容变更时异步原子写回磁盘；遇驱动升级、数据损坏或不支持 `PipelineCache` 的后端时静默重建零崩溃。

### 3. 内置生产级纯 CPU `SoftwareRenderer` 回退后端

- 新增面向生产环境的纯 CPU 软件光栅化渲染器（**Software Renderer**，归属第 4 层独立模块或 crate `ironside-render-software`，严格遵守五层单向依赖与第 4 层零横向依赖，严禁向 `ironside-core` 泄漏 `tiny-skia` 等后端类型）：
  - **完整 `RenderScene` 能力对齐**：消费与 **GPU Renderer** 完全相同的 `RenderScene`，使用纯 Rust `tiny-skia` + `cosmic-text`（iOS 复用 CoreText 文本光栅化接缝）实现：线性 sRGB 混合、圆角矩形与独立四角半径、实线/虚线边框、线性/径向渐变、阴影与离屏组透明度层、嵌套圆角裁剪、RGBA8 位图采样、矢量路径填充与抗锯齿文本；毛玻璃（`backdrop_blur`）采用降采样盒式/高斯近似或按能力矩阵降级为半透明磨砂底色；
  - **零像素拷贝/低拷贝呈现对接**：输出标准 RGBA8/BGRA8 帧缓冲切片，桌面端通过轻量软件表面（如 macOS `CGImage`/`CALayer`、Windows `StretchDIBits`/GDI、Linux X11/Wayland SHM 缓冲）直接呈像，移动端可在模拟器/无硬件上下文场景安全兜底；
  - **自动降级策略**：宿主初始化 **GPU Renderer** 失败（如无适配器、软件虚拟环境或驱动黑名单）或运行期遭遇连续不可恢复 `DeviceLost` 时，按显式策略无缝切换至 **Software Renderer** 并上报 `Debug Event` / 观测日志，保证应用界面永不黑屏白屏。

### 4. `RenderScene` 帧间局部脏区差分（Dirty Region Diff）

- 借鉴 GTK4 GSK `gskdiff`，在引擎/渲染共用工具层提供基于几何包围盒与内容指纹的帧间差分算法：
  - 将当前帧与上一帧 `RenderScene` 的绘制指令按层/子树包围盒比对，计算合并后的有限个脏矩形（Dirty Rectangles，默认上限 8 个，超限时自动合并为全屏）；
  - **Software Renderer** 优先消费脏矩形：仅清除并重绘与脏区相交的裁剪区域与图元，并仅向操作系统提交脏区像素块，在静态界面光标闪烁、单行状态刷新等场景下将 CPU 光栅化开销压低 80%–95%；
  - **GPU Renderer** 保留整帧提交默认路径，同时预留面向 Metal `MTLRenderPassDescriptor` / Vulkan `VK_KHR_incremental_present` 脏区裁剪的扩展钩子。

## Considered Options

- **立即引入完整的多核多线程软件瓦片分块渲染（类似 WebRender / Vello CPU 瓦片架构）**：可进一步提升 4K 纯 CPU 全屏动画帧率。放弃原因：实现与调试复杂度极高，而 **Software Renderer** 在 Ironside 中的定位是无 GPU 兜底与低端兼容后端；「`tiny-skia` + 帧间脏矩形差分」以极简代码量即可满足绝大多数办公、工具与兜底场景。
- **使用浏览器引擎或 ANGLE（OpenGL ES → DX/Metal 翻译层）做老旧设备兼容**：可少写一套软件光栅器。放弃原因：ANGLE 仍依赖底层 GPU 驱动且引入庞大 C++ 动态库体积，在彻底无 GPU 的虚拟化/容器环境依旧失效；纯 Rust `tiny-skia` 零 C/C++ 依赖、体积小且 100% 契合六端原生路线。
- **将渲染线程与 UI 线程拆分为跨进程 IPC 合成器（类似 Chromium GPU 进程）**：驱动崩溃隔离最强。放弃原因：跨进程共享纹理与进程拉起开销过重，且在 iOS / 移动沙盒环境下平台本身禁止随意拉起子进程；同进程独立渲染线程 + 不可变 `Arc<RenderScene>` 邮箱是六端统一且延迟最低的架构选择。

## 后果

- **好处**：消除高负载业务重算对 120Hz 手势与帧提交的阻塞；大幅缩短六端冷启动首帧时间；让 Ironside 在无 GPU 虚拟机、远程桌面和老旧驱动设备上也能提供高保真可用界面；大幅降低静态局部变化下的 CPU 渲染功耗。
- **代价**：需要在 `ironside-render-gpu` 中重构资源所有权以支持移交独立线程（`Send` 边界与生命周期屏障）；需要新增并维护 **Software Renderer** 及其与 **GPU Renderer** 的跨后端像素一致性黄金基线测试（`cross_driver_golden` 扩展覆盖 CPU 软件后端）。
- **风险**：不同 OS 窗口系统对非主线程操作原生 `Surface`（尤其是 macOS AppKit / iOS `CAMetalLayer` Resize 期间）存在严格线程同步约束，Resize 与后台挂起必须严格经由同步屏障串行化，防止驱动级竞态崩溃。
