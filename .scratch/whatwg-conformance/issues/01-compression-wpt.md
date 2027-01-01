# 01 — Compression Standard WPT 级测试矩阵扩充

Status: ready-for-agent

## 目标规范
- **规范**：WHATWG Compression Standard (`https://compression.spec.whatwg.org/`)
- **现有模块**：`crates/testing/tests/whatwg/compression.rs`（当前 1 active + 5 spec-gap，38 条向量）
- **建议拆分结构**：`crates/testing/tests/whatwg/compression/{mod.rs, active.rs, gzip.rs, deflate.rs, streaming.rs}`

## 待扩充的 WPT 级测试矩阵
- [ ] **§3 `CompressionFormat`**：补齐空串、前后空白、非 ASCII 变体、未知算法全矩阵。
- [ ] **RFC 1952 `gzip`**：多成员拼接（concatenated members）、`FEXTRA`/`FNAME`/`FCOMMENT`/`FHCRC` 可选头字段、保留 `FLG` 位、CRC32 翻转、ISIZE 模 `2^32` 边界、尾随垃圾字节、截断成员。
- [ ] **RFC 1950 `deflate`（zlib）**：全部合法 `CINFO` 窗口（0..=7）、`(CMF*256+FLG)%31` 边界、`FDICT=1` 必拒、Adler-32 损坏、截断尾。
- [ ] **RFC 1951 `deflate-raw`**：未压缩块（BTYPE=00 `LEN`/`NLEN` 校验）、固定霍夫曼（BTYPE=01）、动态霍夫曼（BTYPE=10）、保留块（BTYPE=11 拒绝）、空载荷与大载荷（>64 KiB）多块边界。
- [ ] **RFC 7932 `brotli` & §4–§5 流式分块**：1 字节/随机边界分块输入等价性、`flush` 提前终止报错、高压缩比压缩炸弹背压保护。

## Comments
