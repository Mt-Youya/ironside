# 设备轨迹判定与同机对照

从仓库根目录执行。输入是系统采样工具导出的归一化 JSON，工具不直接读取 Instruments 或 Perfetto 二进制。原始轨迹、归一化输入、异常轮次与报告一同按候选产物归档，禁止使用个人设备标识。

```sh
python3 scripts/native_validation/metrics.py ironside.json
python3 scripts/native_validation/metrics.py ironside.json --compare flutter.json
python3 scripts/native_validation/metrics.py ironside.json --compare slint.json
python3 -B -m unittest discover -s scripts/native_validation -p test_metrics.py
```

单次报告读取 status，pass 表示给定预算通过，fail 列出超限项，pending 列出缺测项。进程退出码只代表是否成功生成报告。预算必须来自候选冻结清单，输入方负责核对配置、基线版本、必测清单和原始证据。

## 归一化输入

以下是合成示例，仅演示格式。每个事件的全部时间戳须已由采集端校准到同一 clock，单位毫秒。无法校准的事件保留原时钟标签，不能把不同域的时间拼成一个事件。start_ms 分别指进程启动和该帧开始，interactive_ms 为首次可交互，deadline_ms 为系统分配的呈现期限，present_ms 为实际呈现。禁止用提交或回读替代。静息帧数来自系统轨迹，resume_ms 为恢复到可交互耗时。

```json
{
  "configuration": "phone-A-os1",
  "clock": "monotonic",
  "launches": [
    {"cache":"cold","run_id":1,"start_ms":0,"interactive_ms":230,"clock":"monotonic"},
    {"cache":"warm","run_id":2,"start_ms":1000,"interactive_ms":1110,"clock":"monotonic"}
  ],
  "frames": [
    {"run_id":1,"start_ms":500,"deadline_ms":516,"present_ms":517,"clock":"monotonic"}
  ],
  "peak_bytes": 14000000, "installed_bytes": 9000000,
  "idle_frames": 0, "idle_ms": 5000, "resume_ms": 120,
  "required": ["p99_ms"],
  "budgets": {"p99_ms":{"direction":"max","limit":16,"tolerance":0,"baseline":"candidate-v1"}}
}
```

该例 P99 为 17 ms，超期占比 1，故超限。预算键取输出 metrics 中的统计量名称，tolerance 使用同单位绝对偏差，max 为上限，min 为下限。帧耗时取呈现减开始，排序后以向上取整的最近秩计算分位。启动只报告逐次值与中位数。无预算仍可采集基线。

## 比较条件

双方各补充以下顶层字段。configuration 表示共同设备环境。记录等价优化并人工复核，conditions 必须完全一致。设备为本次实验别名。移除超温轮次会产生偏差，应保留原始数据并把该组标为不可比。

```json
{
  "framework": "Ironside", "version": "test", "optimization": "release",
  "conditions": {
    "device":"phone-A","data":"fixed-1","font":"F","row_height":32,
    "viewport":"400x800","hz":60,"temperature":"20-25 C","cache_policy":"fixed-1"
  },
  "order":[1,2]
}
```

对方 framework 填 Flutter 或 Slint。每个独立启动给唯一 run_id，双方按相同缓存顺序记录，order 与启动一一对应，1 表示本轮先运行、2 表示后运行，双方交替。每方冷、热各至少 10 次、至少 1000 个独立帧，帧通过 run_id 与开始时间区分。比较输出 comparable 和原因，以及各方独立报告，不产生排名，不用于发布门禁。该工具无法核验真实设备身份、数据来源或实际温度，须由采集方复核。
