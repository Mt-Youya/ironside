# Ironside 插件系统架构与开放规范（Plugin Architecture Specification）

> 本文档定义 Ironside 插件系统的解耦架构、12 项开放标准映射、22 个规范领域契约与生态治理红线。
> 核心铁律：**插件就是插件，严禁与 `crates/` 核心引擎耦合**；宿主与插件之间仅通过版本化开放契约（WIT / JSON Schema / JSON-RPC 2.0 / MCP / LSP / OpenAPI）通信。

---

## 1. 核心解耦原则（三层零耦合拓扑）

1. **核心框架零感知（Core-Agnostic）**：
   - `crates/core`、`crates/kernel`、`crates/engine`、`crates/render/*`、`crates/platform`、`crates/widget` 对插件系统零感知，只提供通用的 `Actor`、`CapabilityPolicy`、`Action`、`SemanticTree` 与 `NativeViewIsland` 协议。
   - 插件专属契约（清单、兼容矩阵、打包、SBOM、Provenance、TUF、Registry、治理模型）统一收敛在零核心依赖的独立契约包 [`crates/plugins/spec`](../crates/plugins/spec)（`ironside-plugin-spec`，零 `ironside-*` 内部依赖）。
2. **宿主运行时可选（Opt-In Host）**：
   - 插件宿主运行时 [`crates/plugins/host`](../crates/plugins/host)（`ironside-plugins`）仅在应用装配层（Layer 5）按需接入，默认不进入最小核心渲染依赖树。
   - 宿主通过极薄的 `PluginHostBridge` Adapter 将插件动作桥接到 `AgentKernel` / `AppController`。
3. **插件本体彻底外置（External-First）**：
   - 第三方插件与官方生态扩展基于零宿主、零核心依赖的 [`crates/plugins/pdk`](../crates/plugins/pdk)（`ironside-plugin-pdk`，含 TypeScript / Go 多语言模板）开发，**严禁依赖任何 `crates/` 内部核心或宿主引擎**。
   - 坚持 **双轨安全隔离**：默认采用 **WebAssembly Component Model + WASI** 沙箱；重型/OS 驱动/常驻进程能力采用 **进程外 Sidecar（JSON-RPC 2.0 / MCP / LSP / OpenAPI）**，**禁止进程内 `.dylib` / `.so` 动态库热插拔**。

---

## 2. 12 项开放标准落位矩阵

| 规范 | 维护组织 | 在 Ironside 中的唯一职责 | 对应模块 |
| :--- | :--- | :--- | :--- |
| **WebAssembly Component Model** | Bytecode Alliance / W3C CG | 默认一等插件二进制组件封装与强类型 ABI | `crates/plugins/host/src/wasm/` |
| **WASI（0.2 → 0.3）** | WebAssembly 社区 | 默认零权限沙箱与能力注入（预留 WASI 0.3 原生 `async`/`stream`） | `crates/plugins/host/src/wasm/` |
| **WIT** | WebAssembly 社区 | 跨语言插件接口定义语言单一真源（`ironside:plugin@0.2.0`） | `crates/plugins/spec/wit/` |
| **OSGi Specification** | Eclipse Foundation | 借鉴 7 态生命周期、动态 Service Registry 与显式依赖解析（无 JVM） | `crates/plugins/host/src/{runtime,comm,resolver}/` |
| **OpenAPI 3.1** | OpenAPI Initiative | 远端 HTTP/SaaS 集成类插件的声明式动作与数据契约（零核心 HTTP 依赖） | `crates/plugins/host/src/transport/openapi.rs` |
| **JSON-RPC 2.0** | JSON-RPC 社区 | 进程外 Sidecar 原生插件通用 IPC 帧与调用协议 | `crates/plugins/host/src/transport/jsonrpc.rs` |
| **MCP** | Model Context Protocol | AI 工具与外部上下文插件标准，自动接入 `Capability`/`Approval` | `crates/plugins/host/src/transport/mcp.rs` |
| **LSP** | Microsoft / 开放社区 | 编辑器语言服务插件通信（诊断、补全、跳转） | `crates/plugins/host/src/transport/lsp.rs` |
| **Semantic Versioning 2.0.0** | SemVer 社区 | 插件版本、依赖区间求解与宿主 API/WIT 兼容协商 | `crates/plugins/spec/src/compatibility/` |
| **TUF** | CNCF | 分发元数据多角色签名、防回滚、防过期与密钥轮换 | `crates/plugins/spec/src/supply_chain/tuf.rs` |
| **SLSA v1.0** | OpenSSF | 构建溯源证明（in-toto Provenance），防止构建链投毒 | `crates/plugins/spec/src/packaging/provenance.rs` |
| **SPDX 2.3** | Linux Foundation | 强制许可证表达式校验与 `sbom.spdx.json` 软件物料清单 | `crates/plugins/spec/src/packaging/sbom.rs` |

---

## 3. 22 个规范领域设计总览

1. **Plugin Architecture**：三层解耦（Core 零感知 / 可选 Host / 仓外 Plugin）+ 双轨隔离（WASI Component + 进程外协议桥）。
2. **Plugin Manifest**：`ironside-plugin.toml`（JSON Schema Draft 2020-12），声明 `id`/`version`/`api`/`license`/`runtime`/`targets`/`dependencies`/`capabilities`/`activation_events`/`contributes`/`provides_services`/`consumes_services`/`config_schema`/`storage_quota_bytes`。
3. **Plugin API**：由 `ironside:plugin@0.2.0` WIT 接口族定义，覆盖 `semantic-read`、`action-dispatch`、`extension-registry`、`service-bus`、`config`、`storage`、`native-island`、`diagnostics`、`lifecycle`。
4. **Plugin ABI**：主轨为 Component Model Canonical ABI；进程外轨为 UTF-8 JSON-RPC 2.0 帧；禁止未稳定原生动态库 ABI。
5. **Plugin Lifecycle**：OSGi 风格状态机 `Discovered → Installed → Resolved → Starting → Active → Stopping → Uninstalled` + `Quarantined` 故障熔断态；支持声明式懒激活与卸载自动回收。
6. **Extension Points**：强类型扩展点注册表，支持 JSON Schema 载荷校验、优先级权重、单选/多选约束、单插件配额与独立 `required_capability`。
7. **Plugin Discovery**：分层目录扫描（内置 / 用户 / 工作区 / 开发态 `--plugin-dir`），启动仅解析清单建立索引缓存，避免冷启动编译 Wasm。
8. **Dependency Resolution**：确定性依赖求解器，支持 SemVer 区间校验、循环依赖检测、可选依赖、宿主 API 兼容检查与拓扑激活/逆序停用。
9. **Capability System**：Default-Deny 最小权限模型，与 `AgentKernel` 统一策略与 `Approval` 确认，支持运行时即时吊销。
10. **Plugin Isolation**：Wasmtime 独立 `Store` + 线性内存上限 + Fuel 预算 + Epoch Watchdog 超时抢占 + 单插件熔断隔离；进程外插件施加 OS 进程隔离。
11. **Compatibility**：WIT 多版本并存与 Adapter 兼容矩阵、SemVer 区间协商、大版本废弃过渡窗口与弃用告警。
12. **Plugin Communication**：禁止跨插件共享内存；通过宿主中介的 **Typed Service Registry** 与 **Scoped Event Bus** 通信，均受权限门控。
13. **Plugin Configuration**：声明式 `config_schema` + 四层覆盖（Defaults < User < Workspace < Managed Policy）+ 校验与热变更通知。
14. **Plugin Storage**：按 `plugin_id` 沙箱化的 KV / Scoped Blob 存储，支持字节配额限制、卸载自动清理与 DevTools `StorageInspectorProvider` 只读快照导出。
15. **Plugin Security**：安装前（TUF 防回滚 + SHA-256 完整性 + Ed25519 签名 + SLSA 溯源 + SPDX 合规 + CRL 吊销检查）→ 激活时授权 → 运行时沙箱与权限门控。
16. **Plugin Packaging**：自包含确定性归档格式 `.ispkg`（兼容 OCI Artifact v1.1 Media Types & Referrers API），内含 `ironside-plugin.toml`、`plugin.wasm`、`sbom.spdx.json`、`provenance.intoto.jsonl`、`checksums.json`。
17. **Plugin Distribution**：在线（HTTPS / OCI Registry + TUF 元数据）与离线（本地 `.ispkg` / 企业镜像）双通道，原子安装与一键回滚。
18. **Plugin Registry**：联邦化静态/OCI 索引协议，支持官方索引与企业私有索引，包含版本矩阵、权限摘要、信任分级与吊销列表。
19. **Plugin SDK / PDK**：零核心、零宿主依赖的 [`crates/plugins/pdk`](../crates/plugins/pdk)（`ironside-plugin-pdk`）及内置的 TypeScript / Go 多语言模板。
20. **Plugin CLI**：统一集成至 `is plugin {new, check, test, pack, audit, list}`（完整命令见 [COMMANDS.md](COMMANDS.md)）。
21. **Plugin Testing**：内置无头 **Conformance Test Kit（CTK）**，校验清单合规、生命周期状态机、Default-Deny 拒绝、资源配额与确定性行为。
22. **Plugin Governance**：三级信任标识（`Official` / `Verified` / `Community`）、高危权限人工复核红线、TUF 紧急吊销（Revocation List）与 API 废弃政策。

---

## 4. 信任分级与治理政策

| 信任等级 | 要求 | 允许的高危能力 |
| :--- | :--- | :--- |
| **`Official`** | Ironside 官方维护 + TUF 签名 + SLSA L3 + SPDX SBOM | 按需声明，首次激活提示用户 |
| **`Verified`** | 实名发布者签名 + SLSA L2 + SPDX SBOM + 权限审计通过 | 高危能力（`process.exec` / `net.http:*`）需显式 `Approval` |
| **`Community`** | 合法 Manifest + SPDX 许可 + SHA-256 完整性 | 严格受限沙箱，默认禁止进程执行与宽泛网络权限 |

任何已发布版本一旦发现恶意行为或严重漏洞，Registry 通过 TUF `Timestamp` / `RevocationList` 发布吊销条目，宿主在下次同步或启动自检时自动隔离（`Quarantined`）并阻断激活。
