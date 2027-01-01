# 05 — URLPattern Standard WPT 级测试矩阵扩充

Status: ready-for-agent

## 目标规范
- **规范**：WHATWG URLPattern Standard (`https://urlpattern.spec.whatwg.org/`)
- **现有模块**：`crates/testing/tests/whatwg/urlpattern.rs`（当前 2 active + 3 spec-gap，30 条 gap 向量）
- **建议拆分结构**：`crates/testing/tests/whatwg/urlpattern/{mod.rs, active.rs, components.rs, syntax.rs}`

## 待扩充的 WPT 级测试矩阵
- [ ] **§1.2–§1.4 全 8 组件联合匹配（对标 WPT `urlpattern/resources/urlpatterntestdata.json`）**：`protocol`/`username`/`password`/`hostname`/`port`/`pathname`/`search`/`hash` 默认通配继承、特殊 scheme 默认端口省略后匹配、IPv6 主机名模式、opaque path 匹配。
- [ ] **§2 Pattern String 语法与分词器**：命名组 `:name` 与自定义正则 `:id(\\d+)`、匿名组 `(\\d+)` 与顺序编号、通配符 `*`、前缀/后缀分隔符（`/` 与 `.` 在 `pathname` vs `hostname` 中的不同默认分隔符）、大括号 `{...}` 分组、量词 `?`/`+`/`*`、反斜杠转义、重复组名拒绝（`TypeError`）、非法正则与不支持的正则特性（如后行断言）拒绝。
- [ ] **§1.6 `baseURL` 继承与 `URLPatternOptions`**：相对路径与 `baseURL` 组合、`URLPatternInit` 覆盖规则、`ignoreCase: true` 对 `pathname`/`search`/`hash` 生效与对 `protocol`/`hostname` 始终不敏感的差异、`hasRegExpGroups` 布尔标志。

## Comments
