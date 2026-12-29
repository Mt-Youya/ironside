"""Check documented desktop entry points against the locked Cargo workspace."""
import json
from pathlib import Path
import re
import subprocess

root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=root
))
packages = {p["name"]: p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
private = {name for name, package in packages.items() if package["publish"] == []}
public = set(packages) - private
entry = None
for filename in ("README.md", "README.zh-CN.md", "docs/BENCHMARKS.md"):
    doc = (root / filename).read_text(encoding="utf-8")
    guide = filename.startswith("README")
    action = "run" if guide else "build --release"
    match = re.search(rf"^cargo {action} -p (\S+) --example (\S+) --locked$", doc, re.M)
    if not match:
        raise SystemExit(f"{filename}: 缺少 cargo {action} -p … --example … --locked")
    name, example = match.groups()
    if name not in packages or not any(
        "example" in target["kind"] and target["name"] == example
        for target in packages[name]["targets"]
    ):
        raise SystemExit(f"{filename}: 包或示例不存在 → {match[0]}")
    if entry and entry != match.groups():
        raise SystemExit(f"{filename}: 与快速开始入口 {entry} 不一致 → {match[0]}")
    entry = match.groups()
    if guide:
        if not re.search(rf"\b{len(packages)}(?:-crate| 包) Cargo [Ww]orkspace", doc):
            raise SystemExit(f"{filename}: 工作区成员数量应为 {len(packages)}")
        release = next(line for line in doc.splitlines() if "publish = false" in line)
        listed = re.findall(r"`(ironside[-a-z]*)`", release)
        if (set(listed[:len(public)]) != public or set(listed[len(public):]) != private
                or not re.search(rf"\b{len(public)}(?: publishable| 个可发布)", release)):
            raise SystemExit(f"{filename}: 发布数量或名单与 Cargo 元数据不一致")
print("快速开始与包体入口一致", *entry)
