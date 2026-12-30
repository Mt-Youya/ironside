# 06: 鸿蒙真机交互与证据签收（晋升 Verified）

**What to build:** 在节点挂载路径上完成鸿蒙真机的系统交互与证据签收：中文输入法、系统读屏、后台恢复、键盘避让与触摸滚动全部按安装后应用实测并归档，能力矩阵据实更新，全部通过后将 HarmonyOS 从 `Partial` 晋升为 `Verified`。

**Blocked by:** 03（鸿蒙主嵌入改为 ArkUI NodeContent/ContentSlot 节点挂载）

**Status:** ready-for-agent

关联 ADR-0048 决策 6②，遵循 ADR-0047 验收方法；交互场景步骤复用 `.scratch/native-release-validation/issues/09-harmonyos-device.md`，不重复定义业务脚本。

- [ ] 在物理 HarmonyOS NEXT 设备安装候选产物，完成触摸/滚动、中文拼音输入法（取消组词无残留、切前台保留草稿与选区）、系统读屏（名称/角色/值/焦点，激活提交只产生一条记录）、30 秒后台恢复与键盘避让。
- [ ] 禁止用直接派发 Action、模拟器或构建成功代替；归档脱敏配置、步骤、观测值与轨迹，并明确区别于历史渲染/触摸记录。
- [ ] 按实际结果更新能力矩阵：全部通过后 HarmonyOS 由 `Partial` 晋升 `Verified`，任一缺失或失败记录为待验/失败并列出缺项。

## Comments

- 2026-12-30 模拟器（HarmonyOS 模拟器 API 24，TCP `127.0.0.1:5555`；物理 HUAWEI nova 16 API 26 当前离线）已完成部分验证，按 ADR-0047 不替代物理设备/读屏签收，矩阵维持 `Partial`：
  - 触摸/滚动/原生表单：`uitest` 点击 `+` 打开 `New session`，`TextInput` 聚焦显示光标与系统软键盘，键盘避让后表单上移；
  - 中文拼音 IME：键盘键入 `yue` 显示预编辑与候选栏，选首个候选上屏为“月”；再次组词 `yue` 后连续退格取消，`TextInput` 文本保持“月”无残留（`evidence/pinyin-preedit.jpeg`）；
  - 切后台 30 秒恢复：`uitest uiInput keyEvent Home` → 等待 31s → `aa start -a EntryAbility -b com.yonjay.ironside`，进程存活、表单与草稿“月”保留（`evidence/background-30s-resume.jpeg`）；
  - 系统屏幕朗读：设备存在 `com.huawei.hmos.screenreader`，但未在本次完成读屏开启、遍历与激活签收；待验；
  - 物理设备与 VoiceOver/读屏、键盘避让完整断言仍待验，缺口：物理 API 26 设备离线、系统读屏未启用验证。
