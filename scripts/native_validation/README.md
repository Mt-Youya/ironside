# 候选版本验收

从仓库根目录执行。工具只生成能力矩阵的候选附表，不更改历史等级。先从受审的候选清单取得固定 SHA-256，再核查结果。不要在发布任务中从待验输入临时计算并信任新的摘要。

```sh
python3 -B -m unittest discover -s scripts/native_validation
python3 scripts/native_validation/release.py plan.json runs.json --pin "$APPROVED_PLAN_SHA256" > candidate.md
```

运行成功表示报告已生成。发布者只可引用汇总为「通过」的配置。独立存档清单、变更理由和差异、不可覆盖的运行历史及其证据。变更清单需要重新审核和采集。校验摘要可识别内容变化，记录真实性、清单完整性与签核由发布者负责。

## 清单和运行样例

以下只演示一个配置的手工记录。用真实提交、产物与证据摘要替换占位符。清单中的目标键唯一标识设备配置，不放序列号。配置标签使用英文、数字、点、下划线、加减号。

```json
{
  "version":"0.6.0-rc1", "commit":"<40位提交>",
  "targets":{"phone":{
    "platform":"Android","os":"15","arch":"arm64","model":"Pixel",
    "backend":"Vulkan","mode":"release","device":"physical",
    "artifact":"<64位产物摘要>","required":{"edit":"1","performance":"1"},
    "budgets":{"performance":{"p99_ms":{"direction":"max","limit":16,"tolerance":1,"baseline":"rc0"}}},
    "degraded":[]
  }}
}
```

```json
[{
  "id":"edit-01","target":"phone","version":"0.6.0-rc1","commit":"<40位提交>",
  "plan":"<64位清单摘要>","artifact":"<64位产物摘要>",
  "scenario":"edit","revision":"1","time":"2026-12-29T10:00:00Z",
  "method":"manual","steps":"daypulse-04","result":"pass",
  "evidence":"edit-01.json","sha256":"<64位附件摘要>"
}]
```

运行按追加次序排列。手工 steps 指向同目录的 Markdown 复现步骤（例如 daypulse-04.md，字段省略扩展名），自动执行使用 automated。result 取 pass、fail 或 skip。复测在同一范围用 replaces 指定先前运行 ID。所有运行 ID 全局唯一。附件与运行列表同目录，行为观察使用合成数据和数值或布尔字段，例如 `{"records_added":1,"minutes_added":55,"title_matches":true}`。人工判定与原始记录须一并留存。performance 附件使用[归一化轨迹](METRICS.md)，configuration 等于目标键，仅提交计时、资源、时钟和配置字段，去掉对照元数据、run_id、required 和 budgets。性能预算取冻结清单，缺预算不能通过。报告仅列证据代号，勿直接公开输入，附件和代号发布前须脱敏复核。

## 候选清单审查

- 对 Android、iOS、HarmonyOS、macOS、Windows、Linux 分别纳入安装、编辑、生命周期、系统读屏及 performance。桌面另测升级、键盘和缩放。Linux 的 session 分 X11 和 Wayland 两个配置。
- daypulse-04 从重置初态滚动打开面板，取消一次中文预编辑，录入「阅读📚」与 55 分钟。切后台再恢复，提交一次。确认标题、记录数增一、总时长增加 55 分钟、重开草稿标题为空。重置后用读屏复跑并验证焦点、名称、角色、值和激活。
- MCU 按 ESP32-S3、ESP32-C3 板屏组合分别填写 firmware、display、pixel、bus。记录实板图案、局刷边界、输入、断连恢复与资源预算核验。无光学测量不得报告亮屏耗时。
- degraded 列出降级能力代号，每项须另设 fallback.代号 场景验证降级。工具按已批准的 required 归并，无法发现清单外漏报的承诺。Flutter 和 Slint 实验独立归档。
