"""Render candidate evidence as a Markdown supplement to FEATURE_MATRIX."""
import argparse
import hashlib
import json
import math
import re
from collections import Counter
from datetime import datetime
from pathlib import Path

from metrics import analyze

PLATFORMS = {"Android", "iOS", "HarmonyOS", "macOS", "Windows", "Linux", "MCU"}
LABEL = {"pass": "通过", "fail": "失败", "pending": "待验"}


def token(value):
    return isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9_.+-]{1,96}", value)


def proof(root, run):
    filename = run.get("evidence")
    if not token(filename) or not filename.endswith(".json"):
        return False
    path = root / filename
    if path.is_symlink() or not path.is_file():
        return False
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != run.get("sha256"):
        return False
    try:
        values = json.loads(data)
        timestamp = datetime.fromisoformat(run["time"].replace("Z", "+00:00"))
    except (ValueError, KeyError, AttributeError):
        return False
    if timestamp.tzinfo is None or not isinstance(values, dict) or not values:
        return False
    if run["scenario"] == "performance":
        return isinstance(values, dict) and values.get("configuration") == run["target"]
    return all(token(k) and k.lower() not in {"token", "serial", "imei", "udid", "password"}
               and type(v) in (float, int, bool) and math.isfinite(v)
               for k, v in values.items())


def scenario_result(root, runs, duplicates, budget):
    active = {}
    for run in runs:
        key = run.get("id")
        if not token(key) or duplicates[key] > 1:
            active[None] = "pending"
            continue
        method = run.get("method")
        valid = method == "automated" or (method == "manual" and token(run.get("steps")))
        result = run.get("result")
        if not valid or result not in ("pass", "fail") or not proof(root, run):
            active[key] = "pending"
            continue
        if run["scenario"] == "performance" and result == "pass":
            trace = json.loads((root / run["evidence"]).read_bytes())
            trace.update(budgets=budget or {}, required=list(budget or {}))
            result = analyze(trace)["status"]
        if "replaces" in run:
            prior = run["replaces"]
            if prior not in active or prior is None:
                active[key] = "pending"
                continue
            del active[prior]
        active[key] = result
    if "fail" in active.values():
        return "fail"
    if budget is None or not active or "pending" in active.values():
        return "pending"
    return "pass"


def render(plan, pin, runs, root):
    targets = plan["targets"]
    counts = Counter(r.get("id") for r in runs)
    print("## 候选验收", plan["version"], plan["commit"], pin)
    print("\n|配置|场景|结论|运行与证据|\n|---|---|---|---|")
    passed = set()
    complete = True
    for name, target in targets.items():
        fields = ["platform", "os", "arch", "model", "backend", "mode", "device"]
        platform = target["platform"]
        if platform == "MCU":
            fields.extend(["firmware", "display", "pixel", "bus"])
        if platform == "Linux":
            fields.append("session")
        if not token(name) or platform not in PLATFORMS or not all(token(target.get(k)) for k in fields):
            raise ValueError("配置缺失或格式错误")
        if not re.fullmatch("[0-9a-f]{64}", target["artifact"]) or not target["required"]:
            raise ValueError("缺产物摘要或必测项")
        config = name + " " + " ".join(target[k] for k in fields)
        outcomes = []
        for scenario, rev in target["required"].items():
            if not token(scenario) or not token(rev):
                raise ValueError("场景或版本无效")
            scope = dict(plan=pin, version=plan["version"], commit=plan["commit"],
                         target=name, artifact=target["artifact"], scenario=scenario, revision=rev)
            matches = [r for r in runs if all(r.get(k) == v for k, v in scope.items())]
            budget = target["budgets"].get(scenario, False)
            if scenario == "performance" and not budget:
                budget = None
            status = scenario_result(root, matches, counts, budget)
            if target["device"] != "physical" or target["mode"] != "release":
                status = "pending" if status == "pass" else status
            outcomes.append(status)
            refs = [r["id"] + "/" + r["evidence"] for r in matches
                    if token(r.get("id")) and proof(root, r)]
            print(f'|{config}|{scenario}@{rev}|{LABEL[status]}|{", ".join(refs) or "缺有效证据"}|')
        verdict = "fail" if "fail" in outcomes else "pending" if "pending" in outcomes else "pass"
        if verdict == "pass":
            passed.add(platform)
        degraded = target["degraded"]
        if not all(token(item) for item in degraded):
            raise ValueError("降级项必须使用公开代号")
        print(f'|{name} 汇总|{target["artifact"]}|{LABEL[verdict]}|降级 {", ".join(degraded) or "无"}|')
        if verdict != "pass":
            complete = False
    print("\n七端完整" if complete and passed == PLATFORMS else "\n七端未完成")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("runs", type=Path)
    parser.add_argument("--pin", required=True)
    args = parser.parse_args()
    data = args.plan.read_bytes()
    if hashlib.sha256(data).hexdigest() != args.pin:
        parser.error("清单已变化，请复核承诺差异与变更原因")
    plan = json.loads(data)
    if not token(plan["version"]) or not re.fullmatch("[0-9a-f]{40}", plan["commit"]):
        parser.error("候选标识无效")
    render(plan, args.pin, json.loads(args.runs.read_bytes()), args.runs.parent)


if __name__ == "__main__":
    main()
