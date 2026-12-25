# 0031: 六大原生平台零拷贝硬件媒体管线与桌面三端安全自动更新闭环

## 状态

已批准 - 2026-12-25（已落地：`ExternalTextureHandle` 零拷贝外部硬件纹理与提交完成释放守卫、`NV12`/`P010` YUV 片元着色器及自动 RGBA8 回退、`AppUpdater` HTTPS/Ed25519/SHA-256/原子替换回滚/`Agent Kernel` 治理、桌面三端适配器与 `xtask update-manifest` 签名清单生成）。本 ADR 演进 ADR-0013（音视频与 **MediaTrack** 语义协议）、ADR-0021（GPU 纹理缓存与线性色彩管线）与 ADR-0027 决策 4（可分发打包流水线），面向纯原生六大目标平台补齐生产级多媒体硬件加速与桌面持续交付最后两块拼图。术语遵循 `GLOSSARY.md`。

## 背景

在桌面三端与物理 iPhone 17 Pro 具备稳定 GPU 渲染与六端可分发打包基础后，对照 **OBS Studio**（硬件纹理共享）、**mpv** / **VLC**（六端硬件解码直通）、**GTK4 `gskoffload`**（硬件子表面直通）、**Sparkle**（macOS EdDSA 增量更新）与 **Velopack**（Windows / macOS / Linux 跨桌面安装器与 Delta 自动更新），Ironside 在走向真实复杂商业应用（如媒体工作台、下载管理器、协作终端）时仍有两项关键商用能力空白：

1. **媒体渲染停留在 CPU 彩条模拟与 RGBA 拷贝**：当前 `crates/engine/src/media/` 仅内置离线确定性彩条 `SyntheticMediaProvider`；即便业务接入外部解码器，也只能先把 4K 视频帧从 GPU 解码器回读至 CPU 内存转成 RGBA8 再重新 `queue.write_texture` 上传至 GPU，内存带宽浪费超过 4 倍且在移动端 4K 60fps 下严重发热掉帧。
2. **桌面打包缺少安全自动更新通道**：`ironside-xtask` 已可产出 macOS `.app`/`.dmg`、Windows WiX `.msi` 与 Linux `.AppImage`/`.deb`，但缺少面向终端用户的签名增量自动更新机制，导致桌面端发版无法安全闭环触达用户。

## 决策

### 1. 六大原生平台零拷贝硬件媒体管线（`ExternalTextureHandle` + YUV 着色器采样）

- **坚守分层解耦与零核心重依赖红线**：
  - `ironside-core` 与 `ironside-engine` 保持纯数据与 **MediaTrack**（字幕、章节、音频描述）语义真相源不变，确保 AI Agent、无头测试与 **Terminal Renderer** 在零解码开销下完整理解媒体内容；
  - 严禁将 FFmpeg、GStreamer 或平台多媒体 SDK 设为默认必选依赖；所有原生硬件解码与音频播放实现均隔离在独立可选 Provider Crate / Feature 中（如 `ironside-media-native`，归属第 4/5 层可选扩展），零侵入核心编译体积。
- **GPU 零拷贝外部硬件纹理导入协议（`ExternalTextureHandle`）**：
  - 在 `ironside-render-gpu` 新增受控的外部原生硬件纹理导入与生命周期回收边界（内部通过 `wgpu::Device::create_texture_from_hal` / `wgpu-hal` 封装，公共 API 严禁泄漏 `wgpu` 或平台图形后端类型），使六大原生平台的硬件视频解码帧绕过 CPU 内存直接以 GPU 纹理送入 **RenderScene** 合成：
    - **macOS & iOS**：VideoToolbox `CVPixelBuffer`（`IOSurfaceRef`）→ Metal `MTLTexture` 零拷贝绑定；
    - **Windows**：Media Foundation / D3D11VA `ID3D11Texture2D`（DXGI Shared Handle / `NT HANDLE`）→ DX12 / Vulkan 外部纹理绑定；
    - **Linux**：VA-API / GStreamer `DMA-BUF` FD → Vulkan `VK_EXT_external_memory_dma_buf` 绑定；
    - **Android**：MediaCodec `Image` / `AHardwareBuffer` → Vulkan `VK_ANDROID_external_memory_android_hardware_buffer` 绑定；
    - **HarmonyOS**：AVCodec `OH_NativeBuffer` → Vulkan / GLES 外部纹理绑定。
- **硬件原生 YUV（NV12 / P010）片元管线与自动降级**：
  - 在 `ironside-render-gpu` 着色器管线中新增双平面 `NV12`（8-bit 4:2:0）与 `P010`（10-bit HDR）采样着色器，直接在片元阶段按 BT.709 / BT.2020 矩阵转换至线性 sRGB 空间并复用统一的圆角裁剪与透明度合成栈，消除额外的颜色空间转换 Pass；
  - 当运行于无零拷贝扩展的驱动、虚拟化环境或 **Software Renderer**（ADR-0029）时，自动安全回退至既有 `MediaFrame` RGBA8 上传路径，离线无头测试继续使用 `SyntheticMediaProvider`。
- **资源同步与防悬垂契约**：每帧导入的外部硬件表面必须持有平台引用计数守卫（`CFRetain`/`COM AddRef`/`AHardwareBuffer_acquire`/`dup(fd)`）直至 GPU 命令队列完成提交后由 `Queue::on_submitted_work_done` 释放，杜绝帧回收竞争花屏与崩溃。

### 2. 桌面三端（Windows / macOS / Linux）安全签名自动更新闭环

- **统一更新协议与安全红线**：
  - 确立平台无关的 `AppUpdater` 协议与标准 JSON 更新清单格式（`latest.json`，含 SemVer 版本、目标平台/架构映射、完整包与可选二进制差分补丁 URL、SHA-256 校验和、**Ed25519 / EdDSA 分离签名**与发布说明）；
  - **三条硬安全红线**：
    1. 强制 HTTPS 传输，拒绝明文 HTTP 更新源；
    2. 独立于操作系统代码签名的 **应用内置公钥 Ed25519 签名强校验**，清单与下载产物任一验签失败立即中止并清理临时文件；
    3. 所有下载与安装必须写入隔离暂存目录并在重启时执行原子替换，若新版本首次启动自检失败须支持自动回滚至上一已知健康版本。
- **与 `Agent Kernel` 治理体系原生融合**：
  - 将「检查更新」「后台下载」「应用重启安装」纳入 Ironside 的 **Capability** 与 **Approval** 模型：后台静默检查与下载可按只读/低风险策略自动执行；真正触发应用重启与二进制替换属于高风险操作，默认要求显式人类用户确认（**Approval**），同时留下结构化 **Action Log** 审计记录，防止失控重启打断用户活跃编辑（尊重 **EditLease**）。
- **三端落地形态与 `xtask` 发版集成**：
  - **macOS**：对齐 **Sparkle** 行业规范，支持已公证 `.app` / `.dmg` 的增量补丁替换与重启拉起（尊重 App Sandbox 场景：上架 Mac App Store 构建通过编译期特性关闭自更新器以合规过审）；
  - **Windows**：对齐 **Velopack** / WiX 规范，支持静默增量补丁或签名 `.msi` 无人值守升级；
  - **Linux**：支持 `.AppImage` 块级差分更新（`zsync` 风格）与针对 `.deb` / 系统包管理器安装环境的“仅通知不自改系统目录”只读检测模式；
  - **发版工具链整合**：在 `ironside-xtask` 的 `package` 与 `release` 流程中扩展自动生成带 Ed25519 签名的更新清单与校验和文件，且强制复用 ADR-0026 的生产零 Web DOM / 零 Debug 残留门禁。

## Considered Options

- **继续使用 CPU RGBA8 帧拷贝处理视频，不做 GPU 零拷贝导入**：实现简单无需碰 `wgpu-hal`。放弃原因：4K 60fps RGBA8 每秒高达 ~2 GB 内存往返拷贝，在 iPhone 17 Pro、Android 手机与核显笔记本上必然导致高功耗发热与严重掉帧，无法胜任现代生产力/媒体应用。
- **直接内嵌系统原生视频播放器控件（`AVPlayerLayer` / `ExoPlayer SurfaceView`）作为唯一视频方案**：接入快但缺乏统一合成自由度。放弃原因：原生视频视图会面临与 **Native View Island** 同样的 Z-Order 浮层遮挡和跨端样式割裂问题（难以实现圆角裁剪、毛玻璃叠层、任意 UI 弹窗覆盖视频）；零拷贝外部纹理导入能让视频作为 `RenderScene` 一等公民与全部 GPU 控件无缝混合合成。
- **仅靠平台应用商店分发桌面应用，不建框架级自动更新**：零更新器开发量。放弃原因：绝大多数桌面开发者工具、内部工具与专业软件在 macOS（直下 `.dmg`）、Windows（直下 `.msi`）和 Linux（`.AppImage`）上以官网/GitHub Releases 独立分发为主，内置签名自动更新是现代桌面跨端框架（如 Electron/Tauri/Velopack/Sparkle）不可或缺的生产闭环。

## 后果

- **好处**：打通六大原生平台 4K 60/120fps 低功耗零拷贝硬件视频合成能力且保留统一圆角/浮层/无障碍/Agent 语义轨道优势；补齐桌面三端从「能打包」到「可安全持续在线升级与回滚」的商业级交付最后一公里。
- **代价**：`wgpu-hal` 零拷贝外部纹理互操作涉及平台专属 `unsafe` 代码，需对每端建立严格的引用计数生命周期守卫与硬件/回退双路径测试；自动更新需在发布流水线安全保管 Ed25519 私钥并维护跨版本回滚测试。
- **风险**：不同操作系统 GPU 驱动对 `NV12`/`P010` 外部纹理采样与 `DMA-BUF` modifier 协商存在兼容性差异（尤其是 Linux 多桌面/多驱动组合），因此自动探测失败后无缝回退至标准 RGBA8 上传路径必须作为硬性保底能力长期保留。
