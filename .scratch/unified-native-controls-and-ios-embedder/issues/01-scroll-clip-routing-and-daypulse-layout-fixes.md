# 01: 滚动容器严格几何裁剪、局部触控滚动路由与 Daypulse 真机布局修复

**What to build:** 修复真机实测暴露的 4 项布局与滚屏缺陷：确保所有声明 `overflow-y: auto` / `overflow-x: auto` / `overflow: clip` 的容器在渲染阶段严格压入几何裁剪矩形，且移动端触控滚动优先路由至命中可滚动容器内部而非误推全局安全区视口，彻底根治首页滚动时内容冲进灵动岛与底部 `New session` 卡片穿透绘制在 TabBar 后面的问题；同时修复 `My shelf` 侧边露出卡片被压窄折行、`In this collection` 列表行未撑满父宽两端对齐、以及 `New session` 分类胶囊窄屏拆断英文单词的问题，并部署至物理 iPhone 17 Pro 实机验证。

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] `overflow-y: auto` / `overflow-x: auto` / `overflow: clip` 容器在 `RenderScene` 中严格生成对应裁剪边界，子项绝不绘制到容器包围盒之外
- [ ] 移动端纵向滚动严格消费于命中滚动容器内部，顶部 Safe Area（灵动岛）与底部固定 TabBar 保持纹丝不动且无内容穿透
- [ ] `My shelf` 左右侧边露出卡片锁定不可收缩宽度，边缘被视口自然裁切且内部文字绝不纵向挤压拆行
- [ ] `In this collection` 列表行撑满父容器 100% 宽度并两端对齐标题与时长，`New session` 分类胶囊自动折行且不把英文单词拆断
- [ ] 无头 `SceneBuilder` 裁剪不变量测试与物理 iPhone 17 Pro 实机部署验证全部通过
