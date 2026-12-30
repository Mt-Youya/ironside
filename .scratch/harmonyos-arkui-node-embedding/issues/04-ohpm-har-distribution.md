# 04: 鸿蒙 HAR 经 ohpm 分发

**What to build:** 让外部鸿蒙工程不必拷贝源码即可接入 Ironside：`@ironside/shell` HAR 具备可发布 ohpm 元数据与库/绑定声明，经 ohpm 拉取后在干净 ArkUI 工程中即可构建并运行；生产产物继续保持零 ArkWeb 且不含动态代码下发。

**Blocked by:** 03（鸿蒙主嵌入改为 ArkUI NodeContent/ContentSlot 节点挂载）

**Status:** ready-for-agent

**Completion:** partial（本地 HAR/ohpm 依赖消费已实证；公开 ohpm 发布与六端模板同步待后续）

关联 ADR-0048 决策 3、5。保持 ADR-0038 生产零残留与 ADR-0042 开发态隔离约束。

- [x] `@ironside/shell` HAR 具备可发布 ohpm 元数据与本地库/绑定声明，在干净 ArkUI 工程中经 `ohpm install`（或本地 ohpm 包）拉取后可完成 hvigor 构建并启动。
- [ ] 工程内本地文件拷贝引用被 ohpm 依赖取代，示例工程与六端模板同步更新且构建通过（外部干净工程已以 HAR 包为 ohpm 依赖构建通过；示例 entry 保留工作区本地模块引用，六端模板接入 ohpm HAR 尚未完成）。
- [x] 发布产物审计零 ArkWeb / DOM、Release HAP 不含调试 Preview Host/Client、自测或热补丁实现，且不包含生产动态包下发机制（宿主保留通用 `registerPreviewHooks`/`ironside-dev://` 开发态接缝，非 Release debug 源集实现）。

## 验证记录

- `hvigorw assembleHar` 产出 `ironside.har`（ohpm 可分发的 package 结构），包含预编译 `libs/arm64-v8a/{libironside_ui.so,libironside_napi.so,libc++_shared.so}` 与类型声明，不含 C/C++ 源需外部重编；`ohpm prepublish @ironside/shell 0.6.0 succeed`。
- 干净 ArkUI 工程 `/tmp/ironside-clean-arkui` 通过本地 `.tgz`（`ohpm install --all`）安装 `@ironside/shell`，页面 `import { IronsideHostView } from '@ironside/shell'` 后 `hvigorw assembleHap` `BUILD SUCCESSFUL`；产物 HAP 含两个 native 库且 SHA-256 与 HAR 一致。
- 示例工程 `assembleHar`/`assembleHap` `BUILD SUCCESSFUL`；HAR 与 HAP 无 `.html/.css/.js/.wasm`，零 `IronsidePreviewHost`/热补丁/Debug 残留。
- 说明：本机 ohpm 6.1.2.268 无 `pack` 子命令，使用 `hvigorw assembleHar` 生成的 `.har` 官方分发格式验证；HAR 当前仅 `arm64-v8a`。未向公开 ohpm registry 发布（待账号/凭据与发版冻结）。
