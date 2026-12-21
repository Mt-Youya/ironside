# 05 · 核心内核、协议契约与并发安全

> 这一类坑的共同点：**Rust 编译和单元测试都过了，但跨边界的协议契约、并发顺序或安全不变量裂了一道口子**。Schema 元校验、跨线程 happens-before、权限检查顺序和状态机原子性，每一处都要靠专门的契约与负向测试才能拦住。

`topic` kernel-contracts · `pitfalls` 7 · `batch` 2026-12-20

---

<a id="data-01"></a>

### DATA-01 · `#[serde(tag = "kind")]` 与变体字段 `kind` 同名，Rust 零报错但导出非法 JSON Schema Draft 2020-12

`batch` 2026-12-15 · `severity` 高 · `status` 已修 · `source` `magent/01a278a7`（export:8446-8498；Original line 269, 272）

- **怎么出现**：实现 `SemanticPayload` 时（`crates/core/src/semantic/media.rs`），枚举标注了内联标签 `#[serde(tag = "kind", rename_all = "snake_case")]`，而其 `MediaTrack` 变体内部本身已有名为 `kind: MediaTrackKind` 的字段。`cargo check`、`serde` 派生和 `schemars` 派生全部零报错零警告。
- **怎么定位**：执行 `cargo test -p ironside-protocol --test semantic_and_schema_contracts` 时，`jsonschema 0.66.1` 对导出文档执行 Draft 2020-12 Meta-Schema 校验，立即失败：`invalid JSON Schema Draft 2020-12: ["kind","id","kind","lang","label"] has non-unique elements`——`required` 数组里重复写入了两次 `"kind"`，违反规范的 `uniqueItems: true`。
- **方案与取舍**：备选方案包括重命名 `MediaTrack.kind`（偏离 HTML `<track kind="...">` 语义）、改用外部标签（破坏扁平载荷）或将内联标签字段名改为 `payload_type`。最终选用 `#[serde(tag = "payload_type", rename_all = "snake_case")]`，既保留标准 WebVTT 字段名，又维持扁平 JSON 结构。
- **怎么修与验证到哪一步**：改完后 `exported_core_schemas_pass_draft_2020_12_meta_schema_validation` 与实例级契约测试全部通过。教训：**任何导出的 JSON Schema 都必须过真实 Draft 2020-12 Meta-Schema 校验器，不能只测 Rust 编译或 serde 往返**。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DATA-01

---

<a id="data-02"></a>

### DATA-02 · `KernelHandle` 单写者线程先 `reply.complete()` 后通知订阅者，引发间歇性跨线程唤醒竞态

`batch` 2026-12-15 · `severity` 高 · `status` 已修 · `source` `magent/01a278a7`（export:13520-13545,13702-13718；Original line 625, 631, 643–644）

- **怎么出现**：`crates/ui/tests/semantic_surface_rendering.rs` 在前面多轮测试中偶然通过，却在审查修复后的全量回归里突然失败：`assertion failed: gpu_wakes.load(Ordering::SeqCst) >= 1`——调用方 `handle.dispatch(...).wait()` 已经返回 `PendingApproval`，但渲染面注册的变更订阅回调尚未执行。
- **怎么定位**：读取 `crates/kernel/src/handle.rs:180-324` 锁定原因：后台单写者工作线程在 `match cmd` 内先调用了 `reply.complete(...)` 唤醒等待中的调用线程，退出 `match` 之后才遍历 `subscribers` 触发通知，调用返回与订阅回调之间缺失 happens-before 顺序。
- **方案与取舍**：在测试里加轮询等待只会掩盖真实并发竞态；应改为在工作线程内对 `Dispatch`、`DecideApproval`、`AdvanceClock` 三个分支统一先调用 `notify_if_changed(...)` 再执行 `reply.complete(...)`。
- **怎么修与验证到哪一步**：调整通知顺序后，对 `semantic_surface_rendering` 与 `agent_kernel_todo_e2e` 连跑 5 轮压力测试（10/10 全部通过）。**未闭合风险**：订阅回调在工作线程持锁期间同步执行，若回调内部反调 `KernelHandle::*.wait()` 会触发死锁，当前没有防重入保护。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DATA-02

---

<a id="data-03"></a>

### DATA-03 · 内核权限、审批与租约管线连环漏洞：Agent 可自批、省略 `target` 绕过 `EditLease`、顺序倒置制造侧信道

`batch` 2026-12-15 · `severity` 高 · `status` 部分修复 · `source` `magent/01a27969-b1d5`（export:4548-4560,5867-5878,6052-6062,6360-6374）· `magent/01a278a7`（export:13044-13076；Original line 618, 621）· `magent/01a2794a`（export:12711-12728）

- **怎么出现**：初版 Agent Kernel 通过全部自测后，Spec 审查一举拦下四类安全与发现漏洞：① `AgentKernel::decide_approval` 与 CLI `approvals approve`（默认 `--actor-kind agent`）不校验裁决者身份，受限 Agent 可直接自批自己的 `PendingApproval`；② `dispatch.rs:68` 只在 `request.target` 为 `Some` 时检查 `EditLease`，调用方省略 `target` 即可绕过人类正在编辑节点的租约保护；③ `authorized_actions_for` 固定传 `target = None` 评估策略，导致带 `target_prefix` 限定的授权规则在 MCP `tools/list` 与 CLI `actions` 中集体消失；④ `crates/plugins/src/runtime.rs:70-78` 加载插件时只拦截 `CapabilityEffect::Deny`，对 `RequireApproval` 直接免审放行。
- **怎么定位（含修复引发的侧信道回归）**：主会话修复前 3 项并在 `dispatch.rs` Step 3 加入无目标破坏性动作的 `EditLease` 兜底检查后，既有测试 `mcp_protocol_adapter.rs:268` 立即报错：`left: Some(-32003), right: Some(-32001)`。原因在于权限检查仍停在 Step 4，未授权 Agent 调用 `admin.wipe` 先拿到 `ERR_LEASE_CONFLICT (-32003)` 而非 `ERR_PERMISSION_DENIED (-32001)`，形成了越权探测并发版本与活动租约的侧信道。此外 `01a2794a` 随后又补发现 `decide_approval` 复核租约时同样漏掉了 `affected_targets`。
- **方案与取舍**：在 `dispatch.rs` 将 `CapabilityEffect::Deny` 前移至 Step 2（紧随动作存在与参数校验之后，先于乐观并发与 `EditLease`）；`decide_approval` 仅放行 `Human`/`System` 裁决批准或拒绝；新增 `KernelApp::affected_targets` 与共享 `find_lease_conflict`；新增 `CapabilityPolicy::may_invoke_action` 供目录发现。
- **怎么修与验证到哪一步**：上述内核与 MCP 修复均已落盘并补齐回归测试（208+ 项测试通过）；但第 4 项漏洞 **`crates/plugins/src/runtime.rs:70-78` 放行 `RequireApproval`** 因被审查员压字数删掉（见 `AGENT-05`），截至 2026-12-15 仍停留在工作区代码中未修。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DATA-03

---

<a id="data-04"></a>

### DATA-04 · 反序列化绕过树校验、`SemanticKey` Schema 放行 `..`，`commit_action` 仍缺原子回滚且只读 Action 仍递增 `Revision`

`batch` 2026-12-15 · `severity` 高 · `status` 部分修复 · `source` `magent/01a2794a`（export:10714-10738；Original line 100, 177–197, 209）· `magent/01a27969-b1d5`（export:6108-6120,6200-6212）

- **怎么出现**：静态与不变量审计在核心模型与状态机里挖出 7 类可立即复现的反例：① `SemanticTree::from_nodes` 未校验 `parent` 双向一致，放行 DAG 共享子节点、不可达孤立节点与孤立环，且 `#[derive(Deserialize)]` 直接绕过 `from_nodes` 令非法 JSON 触发 `expect` panic；② `SemanticKey` 导出的 Schema 正则 `^[A-Za-z0-9._:-]+(/[A-Za-z0-9._:-]+)*$` 接受 `"."`、`".."`、`"a/../b"`，与 Rust `validate_semantic_key` 冲突；③ `AgentKernel` 审批 TTL=0 新建即过期、`ApprovalStale` 作废不记 `ActionLog`、`replay_action_log_ndjson` 重放租约升级审批会报错中止；④ `Runtime::update` 仅快照一次 `dirty_ids`，钩子内级联写留下未收敛脏状态；⑤ `LayoutTree::upsert_container` 写入自环或父子环后 `compute` 栈溢出；⑥ `commit_action` 先执行 `self.app.execute(request)?` 再 `project_semantic_tree()`，投影失败时 `revision` 留在旧版但 `app` 内部状态已不可逆偏移；⑦ `dispatch.rs:120` 对 `ActionRisk::Read` 只读动作同样调用 `commit_action` 递增 `Revision` 并保存快照。
- **方案与取舍**：为 `SemanticTree` 实现自定义 `Deserialize` 与完整树校验；把 `SemanticKey` Schema 正则改为无回溯排除 `.` / `..`；钳制 TTL≥1、作废落日志、新增 `replay_pending_approval`；`Runtime::update` 改为 `MAX_UPDATE_PASSES = 64` 收敛循环；`LayoutTree` 过滤成环子节点并设遍历深度上限。
- **怎么修与验证到哪一步**：前 5 类反例已修复并新增 5 个 `proptest` 属性测试套件验证；同时存在 3 处未闭合缺陷与 3 处行为边界——**未修**：⑥ `commit_action` 原子性缺口（`01a2794a` 静默跳过）、⑦ 只读 Action 递增 `Revision`（被 `AGENT-05` 截断漏报）、以及 `01a2794a` 优化阶段新引入的 `McpServerAdapter::action_cache` 永久缓存无失效机制；**行为边界**：`Runtime::update` 超过 64 轮静默退出、`LayoutTree::upsert_container` 对成环输入静默过滤而非返回 `Err`、`state_machine_properties.rs` 跳过了 `ApprovalStatus::Expired` 的重放比对。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DATA-04

---

<a id="data-05"></a>

### DATA-05 · `LayoutTree` 跳过文本测量优化误判 Flexbox 自动最小尺寸，导致 `Overflow::Visible` 节点测量回归

`batch` 2026-12-20 · `severity` 中 · `status` 已修 · `source` `magent/01a279ba`（export:6805-6829,7320-7344；Original line 90, 106）

- **怎么出现**：审查热路径优化时，为 `crates/engine/src/layout/tree/compute.rs` 补写等价性测试 `explicit_width_and_height_text_skips_text_measurer`，连续两轮执行 `cargo test -p ironside-engine --test layout_incremental_equivalence` 均 `FAILED`（先后在 `layout_incremental_equivalence.rs:75` 与 `:79` 触发 `assertion left == right failed`）。
- **怎么定位**：对照 Taffy 0.16 源码核查 `compute_leaf_layout` 调用链发现，在默认 `Overflow::Visible` 且 `min_size: Auto` 下，Flexbox 为确定自动最小尺寸仍会触发 `ContentSize` 测量；只有在节点同时具备显式 `min_width`/`min_height`（或 `Overflow::Clip`）并进入 `InherentSize` / `PerformLayout` 阶段时，才能完全跳过 `TextMeasurer::measure`。盲目假设"给了 `width`/`height` 就 0 次调用 measurer"要么破坏 Flexbox 自动收缩语义，要么与 Taffy 实际路径不符。
- **方案与取舍**：修正 `compute.rs` 区分 `ContentSize` 探测与 `InherentSize` 布局短路条件，并在等价性测试中把两类场景拆开断言：显式 `width`/`height` + `min_width: 0`/`min_height: 0` 严格 0 次测量；默认 `Overflow::Visible` 下允许最多 1 次 `ContentSize` 探测并校验收缩后几何一致。
- **怎么修与验证到哪一步**：更新 `compute.rs` 与 `layout_incremental_equivalence.rs` 后，4 项增量等价测试与 `ironside-engine` 全量测试全部通过。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DATA-05

---

<a id="data-06"></a>

### DATA-06 · 多窗口 `WinitHost` 与位图纹理同步初版埋下 5 类生命周期与纹理泄漏缺陷，全靠双轴审查拦下

`batch` 2026-12-20 · `severity` 高 · `status` 已修 · `source` `magent/01a289ff-eeab`（export:9431-9459；Original line 67）· `magent/01a289ff-eead`（export:9286-9296；Original line 90）

- **怎么出现**：提交 `be595cb` 落地 ADM 桌面迁移 3 项框架缺口（PNG/JPEG 位图解码与纹理同步、多窗口 `WinitHost`、宿主系统主题与尺寸事件）且全部自测通过后，Standards 与 Spec 双轴审查集中拦下 5 类高危缺陷：
  1. **GPU 纹理泄漏与吞错**：`sync_gpu_textures` 先推进同步游标再逐项 `upload_rgba_texture(...)?`，上传中途失败会使游标永久超前且 `window_state.rs:187` 以 `let _ =` 吞掉错误；`reupload_all=true` 先 `invalidate()` 吞掉同帧 `removals`，`set_bitmap_registry` 切换注册表同样泄漏旧纹理。
  2. **多窗口关闭生命周期遗漏**：关闭子窗口未调用 `runtime_mut().unmount()`，`on_window_closed` 后未刷新剩余窗口导致回调修改 `Signal` 不即时重绘，主窗关闭未清理 `primary_handle`。
  3. **主题风暴与首帧双构建**：`set_system_color_scheme` 未判等即写 `Signal`，winit 按每个窗口各发一次 `ThemeChanged` 触发 N² 次全窗重建；`resumed` 先挂载根组件再读初始 `window.theme()` 导致启动双构建。
  4. **最小化闪窗与缩放滞后**：`start_minimized` 先显窗后最小化致视觉闪现，`0x0` 最小化窗口仍推送 `Size(0,0)`，`on_window_resized` 后未 `flush_external_updates()` 致布局滞后一帧。
  5. **Feature 门控漏配**：`crates/ui/tests/bitmap_texture_sync.rs` 引用了 `#[cfg(feature = "bitmap")]` 项却缺 `#![cfg(feature = "bitmap")]`，导致 `--no-default-features` 编译失败（再度印证 `VER-07`），另 `TerminalRenderer` 空 `alt_text` 误报降级并硬编码白色前景。
- **方案与取舍**：改为非破坏性 `BitmapSyncPlan` 逐项上传成功后再推进游标，在 `reupload_all` 与 `mark_registry_switched` 期间保留 `removals`；将多窗口状态与关闭卸载统一收敛进 `WindowTable`；挂载前先同步 `window.theme()` 并对 `set_system_color_scheme` 判等去重；`start_minimized` 先隐藏再最小化、过滤 `0x0` resize 并在回调后刷新响应式更新；为集成测试补齐 `#![cfg(feature = "bitmap")]`。
- **怎么修与验证到哪一步**：全部缺陷在提交 `32511cc` 中修复并通过全目标质量门禁（`cargo release 0.6.0 --dry-run` 与全套 WASM 门禁均绿）；审查指出的 `WindowConfig` 等 0.x 公共结构破坏性变更已通过升主次版本号至 `0.6.0` 承接，但 `WinitRunner` 多窗口路由单测覆盖仍偏薄。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DATA-06

---

<a id="data-07"></a>

### DATA-07 · UI 协调器重建期覆写子组件实例，`build()` 内新建状态或写 `Signal` 导致跨刷新丢草稿

`batch` 2026-12-20 · `severity` 高 · `status` 已修 · `source` `magent/01a2887c`（export:335-380；Original line 4）· `claude-code/d31ab7ed`（export:12900-12914；Original line 1995）

- **怎么出现**：在 `adownloadmanager` 基于 Ironside 搭建桌面端时连续暴露两类隐蔽状态退化：① `TextInput` 将聚焦态存于自身私有 `Signal`，父壳一收到 daemon 1Hz 任务进度刷新，蓝色焦点边框立即被重置为灰色；② 迁移 8 个业务领域时，多处父视图在 `build()` 中现建 `SettingsCenter` / 弹窗 / 子视图并内联分配 `Signal`，或直接在 `build()` 里调用 `ctx.update_state` / 写 `Signal` 登记远端位图缓存，导致表单草稿与异步响应在后台进度 tick 到达瞬间丢失或触发额外脏标记重建。
- **怎么定位**：核对 Ironside Reconciler 语义确认其核心不变量：父组件 `build()` 每次返回新的 `WidgetNode::component(Child::new(...))` 时，协调器会替换子组件实例；因此跨刷新需要保留的状态绝不能由 `build()` 现场构造，也不能在 `build()` 读取期间反向写入被订阅的 `Signal`。
- **方案与取舍**：框架侧由 `Runtime` 持有唯一焦点真源并通过 `BuildContext::is_focused()` 注入（提交 `3b9dae0`）；应用侧将需要保活的领域视图、抽屉和弹窗实现为 `Clone` 持久化结构体并由父级持有，把纯非响应缓存（如本地/远端位图请求去重表）放进 `RefCell` 而非 `Signal`，并补齐跨 1Hz 进度 tick 保留草稿的 `UiTestHarness` 回归测试。
- **怎么修与验证到哪一步**：框架焦点注入（`3b9dae0`）与 ADM 侧状态保活改造（`5915f00`）均已通过对应 `UiTestHarness` 回归验证；后续编写自定义复合组件时须将此 Reconciler 不变量作为硬约束检查。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DATA-07
