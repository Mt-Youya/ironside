# 鸿蒙同机基准执行协议（Kuikly / Flutter-OHOS 参考组）

本文件是 Ticket 09 的固定条件、等价负载和采集步骤清单；指标定义与归一化格式复用 [METRICS.md](METRICS.md) 与 `metrics.py`，不另造分析框架。当前尚未采集任何真实设备样本，不得发布排名或推断结论。

## 固定条件

- 设备别名：`nova16-A`（HUAWEI nova 16 `EMA-AL00U`，HarmonyOS `7.0.0.130`，API 26，`arm64-v8a`，物理机，`1152×2520`，120 Hz）；轨迹与报告只写别名，不放序列号。
- 温度范围：`20-25C`，全程记录电池/机身温度与充电状态；超温或条件变化轮次保留原始数据并标为不可比。
- 环境：同一亮度/音量、关闭自动旋转、关闭读屏与通知打扰、保持同一 USB 供电与网络状态；每次运行前确认系统时间/刷新率与前台应用。

```json
{
  "configuration": "nova16-A-hmos700-api26",
  "clock": "monotonic",
  "framework": "Ironside | Kuikly | Flutter-OHOS",
  "version": "candidate-version",
  "optimization": "release",
  "conditions": {
    "device": "nova16-A",
    "data": "daypulse-history-10k-v1",
    "font": "HarmonyOS-Sans-SC",
    "row_height": 58,
    "viewport": "1152x2520",
    "hz": 120,
    "temperature": "20-25C",
    "cache_policy": "fixed-1"
  }
}
```

`conditions` 在单方归一化轨迹与报告中必须逐字段一致；不一致或缺失时只报单项结果，不进入对照/排名。该实验与 `.scratch/native-release-validation/issues/16-flutter-comparison.md` 的 Flutter/Slint 结论分开归档；现有 `metrics.py --compare` 只接受 Ironside 与 Flutter/Slint，Kuikly/Flutter-OHOS 先各自执行 `metrics.py <trace.json>` 单方分析，不强行改写工具或伪造 framework 字段。

## 等价负载

- 数据：固定 `daypulse-history-10k-v1`，10,000 行；分类顺序 `Movies/Reading/Music/Photos/Gaming` 循环；标题 `#N · <Category> session`；副标题按每 3 行（0-based `index % 3 == 0`）为 `<VOL. xx> · Deep focus archive notes & highlights`，其余为 `<VOL. xx> · Quick archive log`；时长 `15 + (index % 4) * 15` 分钟；行高每 3 行为 `84`、其余 `58`（逻辑像素，`row_height` 记录常规值 58，变高规则在清单中固定）。
- 字体：`HarmonyOS Sans SC` 系统字体（Ironside 已内存映射；参考组不得额外打包不同字体，除非三方统一同一字体文件并更新 `font` 条件）。
- 视口：整屏 `1152×2520`；Ironside 使用 Daypulse `10k` History 虚拟列表区域（`HISTORY_VIEWPORT_HEIGHT = 460lp`）作为滚动区域；参考组实现同数据/行高/字号的等价列表。
- 构建：Release 优化包；记录 HAP SHA-256、字节数、构建命令与版本。禁止用 debug 包参与可比结论。
- 缓存：`fixed-1`。冷启动 `cold` 先 `aa force-stop <bundle>` 并确认进程不存在；热启动 `warm` 先 Home 切后台、保持进程存活再 `aa start`。每次启动前恢复同一初态，不清除系统缓存/字体缓存。

## 采样量与轮换

- 每方、每个可比配置至少 `10` 次独立冷启动与 `10` 次独立热启动（归一化 `launches_ms.cold/warm` 各不少于 10）；滚动每方累计至少 `1,000` 个系统轨迹确认的**实际呈现帧**（不是提交帧），每条帧有唯一 `(run_id, start_ms)`。
- 双方同轮交替运行：`order` 每轮写 `1`（本轮先运行）或 `2`（后运行），另一方写 `3 - x`；双方启动的 `cache` 顺序必须一致。单方当前无法对照时也保留 `order` 与逐次值，只报单项。
- 异常轮次（卡顿/超温/锁屏/应用被杀/权限弹窗/通知）保留原始轨迹并在报告中注明，不得静默删除。

## 采集步骤

1. 连接并解锁物理设备：`hdc list targets` 必须包含目标序列号；`hdc -t <serial> shell aa start ...` 报 `10106102` 表示锁屏，需人工解锁，不得用模拟器或构建成功替代。
2. 准备候选包并记录 `sha256sum`：
   - Ironside：`bash platform-shells/scripts/build-harmonyos.sh --hap --flagship --release`（或使用已签收候选 HAP，记录同一产物摘要）。
   - Kuikly：按 `Tencent-TDS/KuiklyUI` 的 `2.4.21_ohos_demo_build.sh`（Kotlin `2.4.21-KBA-001`、Gradle 8.13）产出 `libshared.so`，拷入 `ohosApp/entry/libs/arm64-v8a/`，配置等价列表页后 `hvigorw assembleHap`；每个参考工程用 `devecocli signature generate` 生成独立调试签名与 bundle 名。
   - Flutter-OHOS：使用 `OpenHarmony-SIG/flutter_flutter` `3.7.12-ohos-1.0.4`，实现等价列表后 `flutter build hap --release --target-platform ohos-arm64`；同样独立签名与 bundle 名。
3. 安装并确认版本：`hdc -t <serial> install -r <hap>`，`bm dump -n <bundle>` 核对包名/版本；`installed_bytes` 取设备已安装 bundle 目录实测字节数（不可读时用签名 HAP 字节数并注明口径）。
4. 启动采集：用同一单调时钟源采集进程启动到首次可交互/首帧实际呈现；`hitrace --trace_clock mono` 先 `hitrace -l` 核实 `graphic`、`window`、`ace`、`sched` 等类别，原始轨迹落盘。`interactive_ms` 必须是真实首次可交互/呈现时间，禁止用 `aa start` 返回时刻或 GPU 提交代替。
5. 滚动采集：在等价列表顶部开始，用固定参数 `uitest uiInput fling/swipe`（固定起止坐标、速度、时长，例如从列表区域上滑 1,000px）重复到累计至少 1,000 个实际呈现帧；每次滚动前重置列表到顶部，原始轨迹与归一化帧时间戳同目录保存。
6. 资源采集：`peak_bytes` 取该次运行 PSS 峰值（`hidumper --mem <pid>` 轮询或等效系统内存轨迹，先核对设备输出）；`idle_frames`/`idle_ms`/`resume_ms` 按 METRICS.md 由系统轨迹记录，无观测则留空使分析为 `pending`。
7. 归一化与归档：按 METRICS.md 生成 JSON（`launches`、`frames`、`peak_bytes`、`installed_bytes`、`idle_frames`、`idle_ms`、`resume_ms` 等），以顶层 `configuration` 关联设备配置；原始轨迹、归一化输入、异常轮次、构建摘要和报告归档到 `.scratch/harmonyos-arkui-node-embedding/evidence/bench/<framework>-<date>/`。仅运行：
   ```sh
   python3 scripts/native_validation/metrics.py <normalized-trace.json>
   python3 -B -m unittest discover -s scripts/native_validation
   ```
   缺预算或样本不足时只输出单项与 `pending`，不发布排名；该协议不阻断平台交付。

## 提交前检查

- [ ] 固定设备/数据/字体/视口/刷新率/温度/构建/缓存条件全部写入。
- [ ] 每方冷/热各 >=10 次独立启动，逐次值与中位数已保留。
- [ ] 每方滚动 >=1,000 个系统轨迹确认的实际呈现帧，异常轮次保留。
- [ ] 原始轨迹、归一化轨迹、峰值内存、安装体积与产物摘要已归档。
- [ ] 条件不一致或缺样本时只报单项，结论与 Flutter/Slint 对照分开。
