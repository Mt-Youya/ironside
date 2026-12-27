# 0044: 嵌入式 MCU 第七原生生产目标与免烧录硬件实时预览（Hardware Live Preview）

## 状态

已采纳 - 2026-12-27。本 ADR 延续 ADR-0024（纯原生生产边界）、ADR-0026（零 WebView / **Native Atom**）、ADR-0029（**Software Renderer** 与帧间脏区差分）、ADR-0038（两级开发态热重载与零残留门禁）、ADR-0042（**Live Preview** / **Preview Relay** 体系）与 ADR-0043（**Platform Slice** 按目标裁剪）。术语严格遵循根目录 `GLOSSARY.md`。

## 背景

嵌入式开发者在 ESP32（如 ESP32-S3 / ESP32-C3）等 MCU 开发板上迭代显示屏用户界面时，面临两重核心痛点：

1. **烧录迭代反馈极其缓慢**：每修改一行配色、间距或交互逻辑都需要经历 MCU 交叉编译、镜像打包、串口擦写 Flash 与芯片重启，单次循环通常耗时 15–60 秒，同时持续损耗片上 SPI Flash 寿命；
2. **开发体验与量产固件割裂**：若使用独立桌面模拟器开发，则难以真实感受物理 SPI TFT（RGB565）或 I2C OLED（1-bit 单色）的色彩、对比度与旋钮/实体按键手感；若要求量产固件脱离宿主机独立运行在 MCU 上，又必须在零 WebView、严守五层单向依赖、且兼顾 `esp-hal`（`#![no_std]`）与 `esp-idf`（`std`）两条生态路径的前提下统一渲染与显示契约。

与此同时，嵌入式与硬件通信领域拥有成熟的国际、行业与 Rust 社区权威规范，协议、像素格式、串口成帧、硬件输入语义与 JSON 契约均必须严格对齐一手规范而非临时拍脑袋自造格式。

## 决策

### 1. 官方权威规范基线（Normative Standards Baseline）

本架构在协议、像素、串口、硬件输入与机器可读契约各层严格遵循以下已核验的权威标准：

| 层次 | 权威标准 / 社区规范 | 规范版本与关键约束 |
| :--- | :--- | :--- |
| **串行帧边界定界** | **COBS**（Cheshire & Baker, *IEEE/ACM Trans. Networking*, 1999） | 最大 254 非零字节块、`0x00` 帧尾定界符、最坏开销 `ceil(N/254) + 1` 字节（对齐 `cobs 0.5.1`） |
| **帧完整性校验** | **IEEE Std 802.3-2022 / ISO/IEC 13239 / ITU-T V.42 (03/2002) CRC-32/ISO-HDLC** | 反射多项式 `0xEDB88320`，初始值与终值异或 `0xFFFFFFFF`，标准测试向量 `CRC32("123456789") == 0xCBF43926`（与 ESP-IDF `esp_rom_crc32_le` 一致） |
| **网络字节序与像素序** | **IETF STD 5 / RFC 791** Big-Endian + **MIPI DBI-2** | 协议帧头、矩形坐标与控制字段统一采用大端网络字节序；RGB565 显式区分 `Rgb565Be`（MIPI DBI-2 SPI 线序）与 `Rgb565Le`（CPU/DMA 本地帧缓冲序） |
| **显示窗口与色彩** | **MIPI DCS v2.1 (July 2024)**（`mipidsi 0.10.0`）+ **Solomon Systech SSD1306** + **IEC 61966-2-1:1999/COR1:2014 (sRGB) / ITU-R BT.709-6** | 脏矩形窗口语义对齐 `CASET` (`0x2A`) / `RASET` (`0x2B`) / `RAMWR` (`0x2C`)、`COLMOD` (`0x3A`, 16bpp=`0b101`)、`MADCTL` (`0x36`, `0/90/180/270°`)；单色屏支持水平 MSB 行序与 SSD1306 垂直 8px 页序（`Mono1VerticalPage`）；灰度量化使用 ITU-R BT.709-6 亮度公式 `0.2126 R + 0.7152 G + 0.0722 B` |
| **Rust 嵌入式官方生态** | **Rust Embedded WG** & **`embedded-graphics`** & **`esp-rs`** | 对齐 `embedded-hal 1.0.0`、`embedded-io 0.7.1`、`embedded-graphics-core 0.4.1`、`mipidsi 0.10.0`、`ssd1306 0.10.0`、`esp-hal 1.3.0`（`#![no_std]`）、`esp-idf-svc 0.54.2`（`std`）、`espflash 4.7.0`、`postcard 1.2.0` |
| **USB 串口设备标识** | **Espressif USB PID Registry (`VID 0x303A`)** & `espflash` 官方清单 | 优先识别 `0x303A:0x1001`（Espressif USB Serial/JTAG）、`0x10C4:0xEA60`（Silicon Labs CP210x）、`0x1A86:0x7523`（WCH CH340）及 `0x0403`（FTDI） |
| **宿主机串口 OS 契约** | **IEEE Std 1003.1-2024 (POSIX.1-2024, Issue 8) `termios`** + **Apple Darwin `<IOKit/serial/ioss.h>`** + **Win32 Communications API** | POSIX raw mode 8N1 且关闭 `IXON`/`IXOFF` 防止吞掉二进制字节 `0x11`/`0x13`；64-bit macOS 通过 `IOSSIOSPEED`（`_IOW('T', 2, speed_t) = 0x80085402`）支持 `460800`/`921600`/`1500000` 高波特率；Win32 统一使用 `\\.\COM<N>` 设备前缀 + `DCB` (`fBinary = 1`) + `COMMTIMEOUTS` |
| **硬件输入与发现** | **USB HID Usage Tables 1.7 / Linux `input-event-codes.h`** + **RFC 6763 (updated by RFC 8553) DNS-SD** | 物理按键（`Pressed`/`Released`/`Repeat`/`LongPress`）、正交旋转编码器（`REL_DIAL` 增量）、多点触控与结构化 GPIO/传感器事件；局域网服务类型 `_ironside-hw._tcp.local.` |
| **外部契约与 CLI/MCP** | **JSON Schema Draft 2020-12** + **clig.dev** + **MCP `2026-07-28`** | 所有新增硬件 DTO 纳入 `ironside-protocol` 核心 Schema 注册表并经元模式校验；`is` CLI 与 `is mcp` 严格遵循 `--json` 信封、确定性退出码与受控 `--dry-run` 写边界 |

### 2. 第七原生生产目标与双轨嵌入式分层架构

正式将 **Embedded MCU**（以 ESP32-S3 / ESP32-C3 为首个参考实现，协议层保持 MCU 无关）纳入 Ironside 官方第七原生生产目标，并新增第 5 种官方 **Renderer** — **Embedded Renderer**：

1. **Layer 2 (`ironside-core`)**：新增纯数据协议模块 `hardware`（`DisplayTarget`、`PixelFormat`、`DisplayRotation`、`HardwareInputEvent`、`HardwareDeviceDescriptor`、`HardwareBridgeStatus`），并向 `Event` 枚举新增 `Event::HardwareInput(HardwareInputEvent)` 变体，零外部重依赖；开启 `schema` feature 时全部派生 `schemars::JsonSchema`。
2. **Layer 4 (`crates/render-embedded` / `ironside-render-embedded`，新增第 20 个 workspace crate)**：
   - **默认 `#![no_std]`、零外部重依赖、严守 Layer 4 零横向依赖**（可选 `alloc`、`std`、`scene` feature；仅开启 `scene` 时单向依赖 Layer 2 `ironside-core`）；
   - 承载 **Display Target** 规格、sRGB → `Rgb565Be`/`Rgb565Le`/`Gray8`/`Mono1Msb`/`Mono1VerticalPage` 像素转换与条带（strip/tile）分块、零堆分配 O(1) 栈状态像素级 RLE 压缩/解压、COBS + IEEE 802.3 CRC-32 二进制帧编解码器（`BinaryV1`）、**Hardware Preview Bridge** 端侧无堆状态机、`EmbeddedDisplaySink` 刷屏抽象，以及开启 `scene` 时的纯 Rust 轻量点阵字体与基础图元本地光栅器；
   - **双轨生产路径同时贯通**：
     - **裸机 `esp-hal 1.3.0`（`#![no_std]`）**：零漂移直接引用 `ironside-render-embedded` 编译一次性 **Hardware Preview Bridge** 开发固件，或构建极低内存本地固件；
     - **ESP-IDF `esp-idf-svc 0.54.2`（`std`，如 ESP32-S3 / P4 带 PSRAM）**：直接复用完整 `KernelApp` + `Runtime` + Taffy + **Software Renderer** 经 `ironside-render-embedded` 条带输出至真实硬件屏幕，脱离 PC 独立运行。
3. **Layer 4 (`ironside-protocol`)**：将 `DisplayTarget`、`HardwareInputEvent`、`HardwareDeviceDescriptor`、`HardwareBridgeStatus` 注册为 4 个新的核心 JSON Schema Draft 2020-12 契约（核心 Schema 总数由 18 升至 22），全量通过离线元模式校验。
4. **Layer 5 (`ironside-devtools::preview`)**：
   - 扩展 `PreviewEncoding` 增加 `BinaryV1 = 2`（分块脏矩形像素流 + 1-slot 丢旧帧 + `FrameAck { frame_seq }` 背压流控）并预留 `SceneBinaryV1 = 3` 能力协商位；
   - 新增 `preview::hardware` 子模块：封装 `HardwarePreviewRelay`（将 **Software Renderer** 增量脏区转为符合目标 `max_tile_bytes` 预算的 `DirtyTile` 块并经 COBS + CRC-32 发送）、零新增外部 crates.io 依赖的 POSIX `termios`（含 64-bit macOS `IOSSIOSPEED`）/ Win32 COM 串口传输抽象、Wi-Fi TCP 通道与内置虚拟硬件屏模拟器（`SimulatedHardwareBridge`）。
5. **Layer 5 (`ironside-cli` / `is` & `is mcp`)**：
   - 按 `cli-creator` 规范扩展统一 `is` CLI：`DevTarget` 新增 `Esp32` 与 `Embedded`；新增 `is hardware { list, resolve, inspect, init-bridge, flash-bridge, send-input, frame }` 命令族、`is doctor --target <esp32|embedded>`、`is dev --target <esp32|embedded>`、`is run`/`is package` 嵌入式目标计划，以及配置文件 `~/.ironside/hardware.toml`（CLI 参数 > `IRONSIDE_HW_*` 环境变量 > 配置文件）；
   - `is mcp` 新增 3 个工具（`ironside_hardware_list`、`ironside_hardware_inspect`、`ironside_hardware_send_input`，总计 14 个 `ironside_*` 工具）。
6. **参考固件模板与 `xtask audit` 零残留门禁**：
   - 在 `platform-shells/embedded/esp32/` 落地 `bridge-esp-hal/`（`#![no_std]` 一次性烧录桥接模板）与 `standalone-esp-idf/`（脱离 PC 独立运行生产模板）；
   - 将 `ironside-render-embedded` 登记至 `crates/xtask/src/release/`（`layering.rs`、`web_guard.rs`、`residue.rs`、`slice_guard.rs`、`preview_guard.rs`），强制守卫 Layer 4 零横向依赖、六端默认构建零嵌入式/预览依赖渗透，以及嵌入式生产构建零 Debug/Preview 残留。

### 3. 免烧录硬件实时响应闭环（`is dev --target esp32`）

1. 板卡首次（仅一次）烧录轻量 **Hardware Preview Bridge** 固件（或开发期先使用内置 `sim` 虚拟硬件屏）；
2. 启动 `is dev --target esp32` 后，**Preview Relay** 建立串口（COBS + CRC-32）或 Wi-Fi TCP 长连接并接收板卡上报的 **Display Target**；
3. **Level 1 资产变更（`<= 50ms`）**：零重编刷新 `Signal`，宿主机增量光栅化并仅推送脏区像素块上屏；
4. **Rust 代码变更（免烧录增量重编）**：**Preview Relay** 保持硬件连接不断开并下发轻量 `Rebuilding` 状态条，宿主机仅对本地原生进程增量重编（彻底绕过 MCU 交叉编译与 Flash 擦写），启动后回放 `DevReloadSnapshot` / `Action Log` 恢复状态并立即推送首帧，借由 1-slot 合并与 `FrameAck` 背压确保快速连保存零积压；
5. 板端触控、实体按键、旋转编码器与自定义 GPIO 经 **Hardware Input Event** 实时回传宿主机 `Runtime`。

## Considered Options

- **仅做宿主机像素投屏而不纳入官方第七生产目标**：实现最短，但无法回答嵌入式开发者“开发完之后如何脱离 PC 烧录量产”的闭环诉求；放弃。
- **本轮直接将全部核心 crate（`reactivity`/`core`/`kernel`/`engine`）改写为 `#![no_std]`**：需重写 `json-patch`、全局 `thread_local!` 与锁抽象，单轮变更面过大且拖慢开发期免烧录热重载交付；改为以 `#![no_std]` Layer-4 `ironside-render-embedded` + ESP-IDF `std` 独立运行率先闭环，把全核心 `no_std` 化留作后续独立里程碑。
- **仅通过 JSON-over-TCP 推完整 `RenderScene` 到板端本地光栅化**：对仅 400KB SRAM 的 ESP32-C3 而言板端 TTF/CJK 字体光栅化与复杂抗锯齿内存压力过大；改为首期采用宿主机 **Software Renderer** 脏区像素块流（`BinaryV1` + RLE）立刻保障全系 MCU 满保真渲染，同时在握手协商中预留 `SceneBinaryV1` 能力位。
- **为串口传输引入外部 `serialport` crate**：会引入 `libudev`/`pkg-config` 跨平台链接复杂度与 `Cargo.lock` 变动；改为基于工作区已有 `libc` / `windows-sys` 封装遵循 POSIX.1-2024 / Darwin `IOSSIOSPEED` / Win32 Communications API 的极薄串口层，保持零新增外部依赖。

## 后果

- **好处**：开发者获得与移动端 **Live Preview** 一致的「保存即上真机屏、免擦写 Flash、不断连、保活状态」硬件迭代体验；**Hardware Preview Bridge** 与宿主机共享同一份 `#![no_std]` 协议与像素编码实现，零漂移；ESP32-S3/C3 兼具开发期毫秒级预览与量产期脱离 PC 独立运行两条完整路径；全链路契约受 JSON Schema Draft 2020-12 与 `xtask audit` 自动守卫。
- **代价**：Workspace 增至 20 个 crate，需维护 `ironside-render-embedded` 的 `#![no_std]` 编译门禁、串口跨平台条件编译检查（macOS / Linux / Windows）以及 `skills/ironside-hardware` 等 4 个双语 Skill 同步。
- **实证边界**：在当前无物理 ESP32 开发板及 `espflash` 工具链的宿主环境下，全部协议/像素/RLE/COBS/CRC-32/虚拟硬件屏模拟器/CLI/MCP 与 `xtask audit` 均已由自动化测试实证，`FEATURE_MATRIX.md` 将 `Embedded MCU (ESP32)` 诚实标注为 **`Partial`**，待物理板卡实测点亮屏幕与回传物理按键后晋升 `Verified`。
