# 01 · 发布与 CI 门禁

> 这一类坑的共同点：**本地绿、main 绿、Release 绿是三件事**。发布链路上的失败很少来自代码本身——tag 指向旧提交、平台条件编译、runner 没有 GPU，每一条都能让一个"已经修好"的提交继续红。

`topic` release-ci · `pitfalls` 9 · `batch` 2026-12-20

---

<a id="deploy-01"></a>

### DEPLOY-01 · tag 停在旧提交，把修复推到 main 不会让失败的 Release 变绿

`batch` 2026-12-14 · `severity` 高 · `status` 已修 · `source` `claude-code/b1ac3248` CC:283-292

- **怎么出现**：Release run 49239410431（分支 `v0.3.0`）在 "Verify Release Gates" 失败。两个修复 `9dda39b`、`4643bae` 已经在 main 上，但 `git rev-parse v0.3.0^{commit}` 仍然是 `a8c24ce`，`git tag --contains 9dda39b` 没有任何输出。
- **怎么定位**：先看 `gh run view --json headSha` 拿到被构建的 SHA，再 `git log --oneline a8c24ce..origin/main` 对比，确认修复不在这个 SHA 里。
- **怎么修**：重跑旧 tag 没有意义；改为发 `v0.3.1`（tag 对象 `00aca41` → 提交 `73660b7`），父提交正是 `4643bae`。
- **验证到哪一步**：tag 与父提交用 `git tag` 核实过。`v0.3.1` 触发的 Release（run 49247584849）最终在 09:11:18 UTC 完成、`conclusion=success`——但它第一次 publish 撞了 token 403，重跑才通过（见 DEPLOY-06）。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-01

---

<a id="deploy-02"></a>

### DEPLOY-02 · macOS 上 clippy 全绿是假绿：Linux-only 模块根本没参与编译

`batch` 2026-12-14 · `severity` 高 · `status` 已修 · `source` `claude-code/b1ac3248` CC:326-350 · `dsh/session-f23ae609` DSH:1868-1930 · `agy/ab4803f4` export:9815-9828,10248-10259 · `magent/01a279ba` export:24691-24702 · `magent/01a27d8c` export:23565-23620 · `claude-code/cd7bfb06` export:5228-5247

- **怎么出现**：CI 报 `error: field \`placeholder\` is never read --> crates/platform/src/native_island/linux.rs:21:5`，而本机跑同一条 `cargo clippy --workspace --all-targets --locked -- -D warnings` 是通过的。
- **根因**：`native_island.rs` 里写的是 `#[cfg(target_os = "linux")] pub mod linux;`，宿主是 macOS 时这个模块根本不参与编译；Windows 模块同理。默认 target 的绿只覆盖了 macOS 那一半。
- **怎么定位与修**：`rustup target add x86_64-unknown-linux-gnu` 后加 `--target` 重跑，逐字复现 CI 的错误行号；删掉字段后立刻又报 `error: unused variable: \`placeholder\``，再把参数改成 `_placeholder`，`windows.rs` 的同型死字段一并处理。
- **2026-12-15 固化门禁**：`agy/ab4803f4` 在 `crates/xtask/src/main.rs` 加入 `CROSS_CLIPPY_TARGETS`（`x86_64-unknown-linux-gnu` 与 `x86_64-pc-windows-msvc`），把双目标交叉 `clippy` 写进 `cargo release` 第 4 步门禁（提交 `8c89930`）并同步进 `.agents/rules/ironside-architecture.md` 与 `docs/RELEASE.md`。补这 23 行当时一度把 `xtask/src/main.rs` 推到 508 行，超出单文件 500 行上限，后续会话 `01a2794a` 已将其拆为 `release/{mod,version,tests}.rs` 收回。
- **2026-12-16~17 反向边界（C/汇编与 `pkg-config` 依赖打断交叉 `clippy`）**：macOS 无交叉 C 链接器与 Linux sysroot 时，开启拉入原生构建脚本的可选特性或依赖会立刻打断交叉 `clippy`——`01a279ba` 开启 `otel-otlp` 拉入 `ring v0.17.14` 报 `ToolNotFound: failed to find tool "x86_64-linux-gnu-gcc"`，`01a27d24-6dd8` 开启 `wasm-sandbox` 在交叉目标编译 `wasmtime v34.0.2` 失败，`01a27d8c` 在 `crates/ui` 引入 `rfd`/`muda`/`tray-icon` 时先因 `rfd` 单开 `xdg-portal` 漏配 `tokio` 触发 `build.rs` panic，补上后又因 Linux `muda`/`tray-icon` 拉入 `gobject-sys v0.18.0` 报 `pkg-config has not been configured to support cross-compilation`；另外 `cd7bfb06` 与 `01a27d8c` 在 Linux 剔除托盘后均触发 `ShowFromTray` 变体 `dead_code` 告警。解法是将 `otel-otlp`/`wasm-sandbox` 保持默认关闭特性隔离，`rfd` 使用 `default-features = false, features = ["xdg-portal", "tokio"]`，`muda`/`tray-icon` 仅挂 macOS/Windows `dev-dependencies`，并将托盘命令枚举限定到对应目标；同期 3A 阶段已把原先的 `linux.rs`/`windows.rs` placeholder 升级为真实 X11/Wayland 与 Win32 `EDIT` 宿主模块。
- **验证到哪一步**：Linux 与 Windows 两个 target 在 macOS 本机默认特性均 `Finished`（不需链接器），但 clippy 只检查不链接，Linux/Win32 运行期行为仍未在实机验证；新机器首次执行需先安装这两个 rustup target。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-02

---

<a id="deploy-03"></a>

### DEPLOY-03 · CI runner 没有 GPU：wgpu 找不到 adapter，装 lavapipe 才算真跑

`batch` 2026-12-14 · `severity` 高 · `status` 已修 · `source` `dsh/session-f23ae609` DSH:2284-2290,3147-3161,3241-3250

- **怎么出现**：`test_gpu_renderer_headless_creation ... FAILED`，panic 文本是 `no compatible wgpu adapter found: ... vulkan drivers/libraries could not be loaded, metal support not compiled in, dx12 support not compiled in ...`。
- **根因**：GitHub 托管 runner 没有 GPU；macOS 本机有 Metal，所以推送前 `cargo test --workspace` 的 35 个 `test result: ok` 完全掩盖了这个环境依赖。
- **怎么修**：在 `ci.yml` 与 `release.yml` 的 test 步骤之前插入 `sudo apt-get update && sudo apt-get install -y mesa-vulkan-drivers libvulkan1`，提交 `4643bae`。
- **验证到哪一步**：run 49246432360 绿，并且日志里 `headless_gpu_renders_solid_rectangle_exact_pixels`、`headless_gpu_enforces_push_clip_and_restores_on_pop_clip`、`cosmic_text_measurer_*` 逐条 `ok`——证明测试真的执行了，不是被 ignore 或 skip。`release.yml` 里同一段是否在 tag 路径生效，当时没有验证。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-03

---

<a id="deploy-04"></a>

### DEPLOY-04 · 在 main 上 workflow_dispatch dry_run 不等于验证 tag 发布

`batch` 2026-12-14 · `severity` 中 · `status` 已修 · `source` `dsh/session-f23ae609` DSH:1350-1360,3272-3286

- **怎么出现**：修完两个红灯后，在 main 上触发 `gh workflow run release.yml -f dry_run=true`，返回的 run 49247089679 事件是 `workflow_dispatch`。
- **根因**：`release.yml` 里 "Verify tag matches workspace version" 这一步带 `if: startsWith(github.ref, 'refs/tags/v')`，main 上直接跳过；publish job 又被 `inputs.dry_run == false` 的条件跳过。于是"tag 与版本号一致"和 `cargo publish` 这两道真正的发布门禁一次都没执行。
- **正确的验证姿势**：要么在真实 tag 上跑一次；要么显式接受"这次只验证了 verify job 在装了 lavapipe 后能过"，并在报告里写清覆盖边界。
- **验证到哪一步**：会话结束时 run 仍在 `in_progress`。事后 `gh run list` 显示 49247089679 `completed success`，但这只证明 verify job 能过；`v0.3.1` 的 tag 路径后来确实跑了：Verify Release Gates 通过，publish 先 403 再重跑成功（见 DEPLOY-06）。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-04

---

<a id="deploy-05"></a>

### DEPLOY-05 · 0.1.0 早已发布：`cargo publish --dry-run` 通过不代表版本可发

`batch` 2026-12-14 · `severity` 中 · `status` 已修 · `source` `magent/01a26b10`（export:25158-25171；chat_history 第 620–713 行）

- **怎么出现**：`cargo publish --workspace --dry-run` 与 `cargo search` 之后才发现，"这 5 个核心 crate 的 `0.1.0` 版本已经存在于 crates.io 索引上"；另一个实现会话里的 dry-run 直接 `exit 101`，错误是 `crate ironside-types@0.2.0 already exists on crates.io index`。
- **根因**：早期实验已经把这些版本发出去过。`--dry-run` 只做本地打包与编译，不会查索引；发布检查清单里没有"查 crates.io"这一步。
- **怎么修**：用户拍板改用 `0.2.0`，整仓 bump 后重跑 dry-run 通过；后续 0.3.0、0.3.1 都是新版本号。
- **验证到哪一步**：dry-run 通过、后续版本实际发出。但"索引上 0.2.0 确实不存在"当时没有直接查询，是从 dry-run 通过间接推断的。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-05

---

<a id="deploy-06"></a>

### DEPLOY-06 · Release Verify 全绿，publish 仍会 403：CARGO_REGISTRY_TOKEN 缺 `publish-new` / `publish-update`

`batch` 2026-12-14 · `severity` 高 · `status` 已修 · `source` `dsh/session-f23ae609` export:3542-3562,3849-3872

- **怎么出现**：`v0.3.1` 的 Release 里 Verify 与 CI 都已通过，`Publish to crates.io and GitHub Release` job 却在第一条 publish 就失败：`error: failed to publish ironside-core v0.3.1 ... the remote server responded with an error (status 403 Forbidden): this token does not have the required permissions to perform this action`。
- **怎么定位**：查 crates.io API：`ironside-reactivity` 已有 0.1.0 / 0.2.0，而 `ironside-core`、`ironside-engine`、`ironside-platform`、`ironside-render-gpu`、`ironside-render-terminal` 五个名字都还不存在。所以不是"名字被占"，是 `CARGO_REGISTRY_TOKEN` 缺 `publish-new` / `publish-update`。
- **怎么修**：新建带两个 scope 的 token，更新仓库 `release` environment 里的 `CARGO_REGISTRY_TOKEN`，然后 `gh run rerun 49247584849 --failed`（不必重新打 tag）。该 run 在 09:11:18 UTC 变为 `completed` / `success`。
- **教训**：verify 绿只说明代码门禁过了，不等于能发布；403 不要先猜成名字冲突，先查 crates.io API 与 token scope。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-06

---

<a id="deploy-07"></a>

### DEPLOY-07 · 悬空 `160000` gitlink、Worker 改名与 `devEngines: pnpm` 三连拦截 Cloudflare Workers 自动部署

`batch` 2026-12-20 · `severity` 高 · `status` 已修 · `source` `agy/bc287359`（export:5025-5055,5229-5255,6322-6352,7481-7496；Original line 122, 133, 177, 212）· `agy/74d3cff1`（export:4621-4622）· `magent/01a27c87`（export:8911-8935）

- **怎么出现**：将 `apps/web` 通过 GitHub 自动构建挂到自定义域名 `ironside.rs` 时连续四次受阻：① `cf` 默认登录账号下查不到 `ironside.rs` Zone；② 手动绑定 GitHub 后触发构建 `9465e8a9`，12 秒即失败：`Cloning repository... Failed: error occurred while updating repository submodules`（前一天 GitHub Actions `v0.4.0` 发布日志里也已出现 `fatal: No url found for submodule path 'crates-publish/ironside' in .gitmodules` 告警）；③ 修复克隆并推送 `805bbab` 后，构建通过但部署步骤报错：`Executing user deploy command: npx cf deploy --prebuilt` → `npm error code EBADDEVENGINES` / `Invalid name "pnpm" does not match "npm" for "packageManager"`。
- **怎么定位**：`cf` 多账号排查确认 `ironside.rs` 托管在另一账号（`cyrus-me` profile）；检查 Git 索引发现早期占坑包目录 `crates-publish/ironside` 内含独立 `.git` 且在初始提交 `e5f32d1` 时被误记为 `160000` gitlink，后续加进 `.gitignore` 无法清除已追踪索引；同时云端 Worker 名称为 `ironside-rs`，而本地 `apps/web/cloudflare.config.ts` 仍写着 `name: "ironside-web"`；最后定位 `apps/web/package.json` 的 `devEngines.packageManager` 强制锁定 `pnpm`，直接拒绝了 Cloudflare Workers Builds 默认生成的 `npx` 部署命令。
- **方案与取舍**：相比直接删掉本地占坑目录或放宽 `devEngines`，选择在本地完整保留 `crates-publish/ironside` 仅移除 Git 索引（`git rm --cached crates-publish/ironside`）、把 `cloudflare.config.ts` 的 `name` 对齐为 `"ironside-rs"`，并通过 Cloudflare API 将生产与预览部署命令改为 `pnpm exec cf deploy --prebuilt` 与 `pnpm exec cf previews deploy`。
- **怎么修与验证到哪一步**：提交 `805bbab` 推送 `main` 并更新部署命令后，重触发构建 `d87847e4` 返回 `build_outcome: success`（Worker 版本 `2ef764f9`），实测请求 `https://ironside.rs/` 返回最新静态产物（仅绑定了裸域名 `ironside.rs`，`www.ironside.rs` 未配置）。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-07

---

<a id="deploy-08"></a>

### DEPLOY-08 · Linux CI 软件 Vulkan 驱动 Mesa `lavapipe` 在并行单测下偶发 `SIGSEGV (signal: 11)`

`batch` 2026-12-20 · `severity` 高 · `status` 未修 · `source` `agy/c85eca0c`（export:125-136,3213-3246；Original line 6, 40）

- **怎么出现**：仅改版本号的 `v0.5.0` 提交 `fdd0ae3` 触发 GitHub Actions `CI`（run `50021900425` / job `154197227351`），在 `Run test suite` 执行 `cargo test --workspace --locked` 时崩溃：`error: test failed, to rerun pass '-p ironside-render-gpu --test headless_primitives'`，进程以 `signal: 11, SIGSEGV: invalid memory reference` 异常退出。
- **怎么定位**：核查 `crates/render-gpu` 确认全库零 `unsafe` 代码，且同一提交 `fdd0ae3` 在同样运行于 `ubuntu-latest` + Mesa `lavapipe` 的另外两个任务（`CI` 的 `Rust Code Coverage` 与 `Release` 的 `Verify Release Gates`）均顺利通过。对照 `crates/render-gpu/tests/headless_primitives.rs` 与 `renderer/mod.rs` 锁定原因：Cargo 默认多线程并行运行 3 个测试，每个测试同时调用 `GpuRenderer::new_headless_async()` 创建并销毁独立 `wgpu::Instance` / `Device` 与 WGSL→LLVM JIT 上下文，触发软件驱动 `lavapipe` / `llvmpipe` 的多线程对象销毁竞态。
- **方案与取舍**：短期可通过 `gh run rerun --failed` 绕过偶发崩溃；根治方案是在 CI 中对 `ironside-render-gpu` 集成测试传 `-- --test-threads=1`（或在测试进程内复用只读无头设备 / 以互斥锁串行化创建与销毁）。
- **怎么修与验证到哪一步**：该会话止步于根因分析与手工重跑建议，CI 工作流与 `headless_primitives.rs` 均未落地串行化防护，在 `ubuntu-latest` + `lavapipe` 环境下仍有偶发 `SIGSEGV` 风险。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-08

---

<a id="deploy-09"></a>

### DEPLOY-09 · `cargo release --push` 先落本地提交与 Tag 再被远端 `403` 与代理缺失截断，留下半发布态

`batch` 2026-12-20 · `severity` 中 · `status` 未修 · `source` `magent/01a292be`（export:13179-13187,13225-13244；Original line 260, 267）· `current session 2026-12-20`

- **怎么出现**：在 `01a292be` 中执行 `git push origin main` 与在 `2026-12-20` 当前会话中执行 `cargo release 0.6.0 --push` 时先后撞上两层阻碍：① macOS 系统代理（`127.0.0.1:7897`）未自动同步至非交互终端环境变量，直连 `https://github.com` 报 `curl: (28) Operation timed out` 或 `git ls-remote` 长时间挂起；② 注入代理执行 `cargo release 0.6.0 --push` 后，全部 5 步门禁与打包干跑通过，第 6 步已在本地创建发版提交 `a50d645`（`chore(release): bump workspace version to 0.6.0`）并打上注解 Tag `v0.6.0`，最后一步 `git push origin main` 却返回 `remote: Permission to yundu-ai/ironside.git denied to Mt-Youya.` / `The requested URL returned error: 403`（`exit 128`），发布流程在已改版本、已占 Tag 但未推送的状态下中止。
- **怎么定位**：执行 `gh auth status` 与 `git config --show-origin --get-regexp credential` 确认，本机 `git` HTTPS 凭据委托给 `gh auth git-credential`，当前活跃账号为对 `yundu-ai/ironside` 无写权限的 `Mt-Youya`，而保存的另一账号 `cyrus-doyle` 返回 `HTTP 403: Sorry. Your account was suspended`，且本机未配置 GitHub SSH 密钥指纹。
- **方案与取舍**：`crates/xtask/src/release/mod.rs` 当前在第 1 步只检查分支与工作区干净，不校验远端连通性与推送写权限；应在改动 `Cargo.toml` 或打 Tag 之前增加远端访问/账号预检（如 `--push` 模式下先检查 `git push --dry-run` 或 `gh` 权限）。在已落本地 Tag 的半发布态下，切勿重复执行 `cargo release 0.6.0`（会被同名 Tag 拦截），只需修复账号权限后直接推送 `main` 与 `v0.6.0`。
- **怎么修与验证到哪一步**：截至 `2026-12-20`，`v0.6.0` 仍停留在本地提交 `a50d645` 与本地 Tag `v0.6.0` 待用户重新授权后推送，`xtask` 推送前预检尚未实现。
- 📎 excerpt: [evidence.gz](./evidence.gz) → DEPLOY-09
