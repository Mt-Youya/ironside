# WHATWG 剩余 6 项规范 WPT 级高密度测试矩阵待办规格

> **背景**：在 `crates/testing/tests/whatwg/`（commit `9bdb168`）中，全部 23 项 WHATWG Living Standards 已接入 Ironside 真实生产 API 与 Option A `#[ignore = "spec gap: ..."]` 缺口追踪。其中 17 项核心/硬件规范已打透至 WPT 级别；其余 6 项规范当前处于**中等深度（每项 20–40+ 条表驱动规范向量）**，后续需按本待办列表逐项扩充至 WPT 级别高密度测试矩阵，并随对应生产能力落地逐步消除 `spec gap`。

## 目标规范与工单索引

| 序号 | 规范 | 现有测试模块 | 当前状态（Active / Spec-Gap） | 待办工单 |
| :--- | :--- | :--- | :---: | :--- |
| 01 | **Compression** (`https://compression.spec.whatwg.org/`) | `crates/testing/tests/whatwg/compression.rs` | 1 / 5（38 条向量） | [01-compression-wpt.md](issues/01-compression-wpt.md) |
| 02 | **MIME Sniffing** (`https://mimesniff.spec.whatwg.org/`) | `crates/testing/tests/whatwg/mimesniff/` | 4 / 4（36 条 gap 向量） | [02-mimesniff-wpt.md](issues/02-mimesniff-wpt.md) |
| 03 | **Streams** (`https://streams.spec.whatwg.org/`) | `crates/testing/tests/whatwg/streams.rs` | 2 / 4（35 条向量） | [03-streams-wpt.md](issues/03-streams-wpt.md) |
| 04 | **URL** (`https://url.spec.whatwg.org/`) | `crates/testing/tests/whatwg/url.rs` | 2 / 4（38 条 gap 向量） | [04-url-wpt.md](issues/04-url-wpt.md) |
| 05 | **URLPattern** (`https://urlpattern.spec.whatwg.org/`) | `crates/testing/tests/whatwg/urlpattern.rs` | 2 / 3（30 条 gap 向量） | [05-urlpattern-wpt.md](issues/05-urlpattern-wpt.md) |
| 06 | **Web IDL** (`https://webidl.spec.whatwg.org/`) | `crates/testing/tests/whatwg/webidl.rs` | 2 / 5（78 条 gap 向量） | [06-webidl-wpt.md](issues/06-webidl-wpt.md) |

## 统一工程与验收红线

1. **零玩具实现（Zero Toy Oracles）**：所有 active 测试必须调用 Ironside 真实生产 API；尚未在生产 crate 中实现的规范条款继续使用 Option A `#[ignore = "spec gap: WHATWG <Spec> §<Section> — ..."]`。
2. **模块化与 500 行红线**：每项规范扩充到 WPT 级后按章节拆分为子目录模块（`<spec>/{mod,...}.rs`），单文件严格 `<= 500` 行，零 `module_inception`，零 `#[path = "..."]`。
3. **验证命令**：
   ```bash
   cargo fmt --all -- --check
   cargo clippy -p ironside-testing --test whatwg --locked -- -D warnings
   cargo test -p ironside-testing --test whatwg --locked
   cargo test -p ironside-testing --test whatwg --locked -- --list --ignored
   ```
