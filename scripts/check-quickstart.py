"""Check documented entry points, workspace metadata, stability contract, ADR range, C-FFI count, and platform tiers/statuses against workspace sources."""
import json
from pathlib import Path
import re
import subprocess

STATUS_PATTERN = re.compile(r"\b(Verified|Partial|Scaffold|Unsupported)\b")
TIER_PATTERN = re.compile(r"\b(Tier [123]|Out of Scope)\b")
PLATFORM_PATTERNS = (
    ("headless", ("headless / cli / mcp",)),
    ("terminal", ("terminal tui", "terminal")),
    ("wasm", ("headless webassembly", "无头 webassembly")),
    ("web", ("web browser", "web 浏览器")),
    ("macos", ("macos",)),
    ("linux", ("linux",)),
    ("windows", ("windows",)),
    ("ios", ("ios",)),
    ("android", ("android",)),
    ("harmonyos", ("harmonyos",)),
    ("embedded", ("embedded mcu",)),
)
EXPECTED_PLATFORM_TIERS = {
    "headless": "Tier 1",
    "terminal": "Tier 1",
    "macos": "Tier 1",
    "linux": "Tier 1",
    "windows": "Tier 1",
    "wasm": "Tier 1",
    "ios": "Tier 1",
    "android": "Tier 2",
    "harmonyos": "Tier 2",
    "embedded": "Tier 3",
    "web": "Out of Scope",
}
MEMBER_COUNT_PATTERN = re.compile(
    r"(\d+)(?:-crate| 包|-member)\s*(?:Cargo\s+)?(?:[Ww]orkspace|五层|five-layer)"
)
PUBLISHABLE_COUNT_PATTERN = re.compile(r"(\d+)\s*(?:publishable crates?|个可发布(?:\s*crate)?)")
HISTORICAL_MARKERS = ("historical", "历史", "not part of the", "not in the", "不在当前")
ADR_FILENAME_PATTERN = re.compile(r"^(\d+)-.*\.md$")
ADR_RANGE_PATTERN = re.compile(r"ADR-(\d{3,4})\s*(?:–|~|-|—)\s*ADR-(\d{3,4})")
CFFI_COUNT_PATTERN = re.compile(r"\b(\d+)(?:-symbol\b|\s*prototypes?\b|\s*符号)")
STABILITY_PUB_HEADING = re.compile(
    r"^##\s+Publishable Workspace Crates\s*\((\d+)\s+Crates?.*\)\s*$"
)
STABILITY_PRIV_HEADING = re.compile(
    r"^##\s+Unpublished.*\(.*?(\d+)\s+Crates?.*\)\s*$"
)
STABILITY_TABLE_CRATE = re.compile(r"^\|\s*`(ironside[-a-z0-9]*)`\s*\|")
STABILITY_BULLET_CRATE = re.compile(r"^-\s*`(ironside[-a-z0-9]*)`")
ADR_STATUS_HEADING = re.compile(r"^##\s+(?:Status|状态)\s*$", re.M)
VALID_TRIAGE_STATUSES = frozenset({
    "needs-triage",
    "needs-info",
    "ready-for-agent",
    "ready-for-human",
    "wontfix",
    "done",
    "resolved",
})
SCRATCH_IGNORED_DIRS = frozenset({
    "_archive",
    "logo-design",
    "visual-audit",
    "android-acceptance",
    "daypulse-android",
})
ISSUE_STATUS_LINE = re.compile(r"^\s*(?:\*\*)?Status(?:\*\*)?\s*[:：]\s*(.+?)\s*$", re.I | re.M)
TOOLING_HMOS_STATUS = re.compile(
    r"`FEATURE_MATRIX\.md`\s*中\s*HarmonyOS\s*(?:状态为|维持)\s*`(Verified|Partial|Scaffold|Unsupported)`"
)


def load_workspace_packages(root):
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        cwd=root,
    ))
    return {
        package["name"]: package
        for package in metadata["packages"]
        if package["id"] in metadata["workspace_members"]
    }


def parse_table_with_header(text, header_pattern):
    lines = text.splitlines()
    for index, line in enumerate(lines):
        if not re.match(header_pattern, line):
            continue
        header = [cell.strip() for cell in line.strip().strip("|").split("|")]
        rows = []
        for row in lines[index + 1:]:
            if not row.lstrip().startswith("|"):
                break
            cells = [cell.strip() for cell in row.strip().strip("|").split("|")]
            if len(cells) < 2 or all(set(cell) <= set("-: ") for cell in cells):
                continue
            rows.append(cells)
        return header, rows
    return [], []


def parse_table(text, header_pattern):
    _, rows = parse_table_with_header(text, header_pattern)
    return rows


def find_tier_column(header):
    for idx, cell in enumerate(header):
        lowered = cell.lower()
        if "tier" in lowered or "分级" in cell:
            return idx
    return None


def platform_key(label):
    text = label.replace("**", "").strip().lower()
    for key, needles in PLATFORM_PATTERNS:
        if any(needle in text for needle in needles):
            return key
    return None


def platform_statuses(rows, source, tier_col=None):
    statuses = {}
    errors = []
    for cells in rows:
        label, status_cell = cells[0], cells[1]
        key = platform_key(label)
        if key is None:
            errors.append(f"{source}: 无法识别平台行 → {label}")
            continue
        if key in statuses:
            errors.append(f"{source}: 平台重复 → {label}")
            continue
        status = STATUS_PATTERN.search(status_cell)
        if status is None:
            errors.append(f"{source}: 无法识别平台状态 → {label} / {status_cell}")
            continue
        tier_value = None
        if tier_col is not None:
            if tier_col >= len(cells):
                errors.append(f"{source}: 平台行缺少维护分级列 → {label}")
                continue
            tier_match = TIER_PATTERN.search(cells[tier_col])
            if tier_match is None:
                errors.append(f"{source}: 无法识别维护分级 → {label} / {cells[tier_col]}")
                continue
            tier_value = tier_match.group(1)
        statuses[key] = (label, status.group(1), tier_value)
    return statuses, errors


def strip_rust_comments(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return re.sub(r"//.*", "", text)


def find_esp32_compile_error_files(root):
    esp32_dir = root / "platform-shells/embedded/esp32"
    if not esp32_dir.is_dir():
        return []
    hits = []
    for rs_file in sorted(esp32_dir.rglob("*.rs")):
        if "src" not in rs_file.relative_to(esp32_dir).parts:
            continue
        cleaned = strip_rust_comments(rs_file.read_text(encoding="utf-8"))
        if "compile_error!" in cleaned:
            hits.append(str(rs_file.relative_to(root)))
    return hits


def check_platform_statuses(root):
    matrix_text = (root / "FEATURE_MATRIX.md").read_text(encoding="utf-8")
    matrix_header, matrix_rows = parse_table_with_header(
        matrix_text, r"^\|\s*Platform / Target\s*\|"
    )
    if not matrix_rows:
        raise SystemExit("FEATURE_MATRIX.md: 缺少 Platform Matrix 平台表")
    matrix_tier_col = find_tier_column(matrix_header)
    if matrix_tier_col is None:
        raise SystemExit("FEATURE_MATRIX.md: Platform Matrix 缺少 Maintenance Tier（Tier 1/2/3）维护分级列")

    matrix, errors = platform_statuses(matrix_rows, "FEATURE_MATRIX.md", matrix_tier_col)
    if errors:
        raise SystemExit("\n".join(errors))
    if not matrix:
        raise SystemExit("FEATURE_MATRIX.md: Platform Matrix 平台表为空")

    problems = []
    present_tiers = {tier for _, _, tier in matrix.values()}
    for required_tier in ("Tier 1", "Tier 2", "Tier 3"):
        if required_tier not in present_tiers:
            problems.append(f"FEATURE_MATRIX.md: Platform Matrix 缺少 {required_tier} 维护分级声明")
        if required_tier not in matrix_text.split("## 1. Platform Matrix")[0]:
            problems.append(f"FEATURE_MATRIX.md: 顶部分级说明缺少 {required_tier} 定义")

    for key, (label, status, tier) in matrix.items():
        expected_tier = EXPECTED_PLATFORM_TIERS.get(key)
        if expected_tier and tier != expected_tier:
            problems.append(
                f"FEATURE_MATRIX.md: {label} 维护分级为 {tier}，与 ADR-0052 约定不符（应为 {expected_tier}）"
            )
        if status == "Unsupported" and tier != "Out of Scope":
            problems.append(f"FEATURE_MATRIX.md: {label} 状态为 Unsupported，但维护分级为 {tier}（应为 Out of Scope）")
        if tier == "Out of Scope" and status != "Unsupported":
            problems.append(f"FEATURE_MATRIX.md: {label} 维护分级为 Out of Scope，但状态为 {status}（应为 Unsupported）")

    esp32_stubs = find_esp32_compile_error_files(root)
    if esp32_stubs and "embedded" in matrix and matrix["embedded"][1] == "Verified":
        problems.append(
            "FEATURE_MATRIX.md: Embedded MCU 行不得标为 Verified，因为存在 compile_error! 固件入口: "
            + ", ".join(esp32_stubs)
        )

    for filename in ("README.md", "README.zh-CN.md"):
        doc = (root / filename).read_text(encoding="utf-8")
        header, rows = parse_table_with_header(doc, r"^\|\s*(?:Platform|平台)\s*\|")
        if not rows:
            problems.append(f"{filename}: 缺少平台状态表")
            continue
        readme_tier_col = find_tier_column(header)
        if readme_tier_col is None:
            problems.append(f"{filename}: 平台状态表缺少 Tier / 维护分级列")
            continue
        statuses, parse_errors = platform_statuses(rows, filename, readme_tier_col)
        problems.extend(parse_errors)
        for key, (label, _, _) in matrix.items():
            if key not in statuses:
                problems.append(f"{filename}: 平台表缺少矩阵中的平台 {label}")
        for key, (label, _, _) in statuses.items():
            if key not in matrix:
                problems.append(f"{filename}: 平台表存在矩阵外的平台 {label}")
        for key, (label, status, tier) in statuses.items():
            if key in matrix:
                if status != matrix[key][1]:
                    problems.append(
                        f"{filename}: {label} 状态 {status} 与 FEATURE_MATRIX.md 不一致"
                        f"（矩阵为 {matrix[key][1]}）"
                    )
                if tier != matrix[key][2]:
                    problems.append(
                        f"{filename}: {label} 维护分级 {tier} 与 FEATURE_MATRIX.md 不一致"
                        f"（矩阵为 {matrix[key][2]}）"
                    )
    if problems:
        raise SystemExit("\n".join(problems))
    return len(matrix)


def check_workspace_metadata(root, packages):
    public = {name for name, package in packages.items() if package["publish"] != []}
    private = set(packages) - public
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
            release = next((line for line in doc.splitlines() if "publish = false" in line), None)
            if release is None:
                raise SystemExit(f"{filename}: 缺少 publish = false 发布名单说明")
            listed = re.findall(r"`(ironside[-a-z]*)`", release)
            if (set(listed[:len(public)]) != public or set(listed[len(public):]) != private
                    or not re.search(rf"\b{len(public)}(?: publishable| 个可发布)", release)):
                raise SystemExit(f"{filename}: 发布数量或名单与 Cargo 元数据不一致")

    for filename in ("README.md", "README.zh-CN.md", "FEATURE_MATRIX.md"):
        doc = (root / filename).read_text(encoding="utf-8")
        counts = [int(value) for value in MEMBER_COUNT_PATTERN.findall(doc)]
        if not counts:
            raise SystemExit(f"{filename}: 缺少工作区成员数量声明")
        if any(value != len(packages) for value in counts):
            raise SystemExit(
                f"{filename}: 工作区成员数量应为 {len(packages)}，发现 {sorted(set(counts))}"
            )
        published = [int(value) for value in PUBLISHABLE_COUNT_PATTERN.findall(doc)]
        if any(value != len(public) for value in published):
            raise SystemExit(
                f"{filename}: 可发布 crate 数量应为 {len(public)}，发现 {sorted(set(published))}"
            )
    return entry


def check_stability_doc(root, packages):
    stability_path = root / "docs/STABILITY.md"
    if not stability_path.is_file():
        raise SystemExit("docs/STABILITY.md: 文件不存在")
    doc = stability_path.read_text(encoding="utf-8")
    public = {name for name, package in packages.items() if package["publish"] != []}
    private = set(packages) - public

    lines = doc.splitlines()
    pub_idx = None
    priv_idx = None
    pub_declared = None
    priv_declared = None
    for idx, line in enumerate(lines):
        m_pub = STABILITY_PUB_HEADING.match(line.strip())
        if m_pub:
            pub_idx = idx
            pub_declared = int(m_pub.group(1))
        m_priv = STABILITY_PRIV_HEADING.match(line.strip())
        if m_priv:
            priv_idx = idx
            priv_declared = int(m_priv.group(1))

    if pub_idx is None:
        raise SystemExit("docs/STABILITY.md: 缺少 `## Publishable Workspace Crates (<N> Crates...)` 标题")
    if priv_idx is None or priv_idx <= pub_idx:
        raise SystemExit("docs/STABILITY.md: 缺少 `## Unpublished ... (<M> Crates)` 标题")

    problems = []
    if pub_declared != len(public):
        problems.append(
            f"docs/STABILITY.md: 标题声明的可发布 crate 数量为 {pub_declared}，与 Cargo 元数据不一致（应为 {len(public)}）"
        )
    if priv_declared != len(private):
        problems.append(
            f"docs/STABILITY.md: 标题声明的 publish = false crate 数量为 {priv_declared}，与 Cargo 元数据不一致（应为 {len(private)}）"
        )

    pub_listed = []
    for line in lines[pub_idx + 1:priv_idx]:
        m = STABILITY_TABLE_CRATE.match(line.strip())
        if m:
            pub_listed.append(m.group(1))

    priv_end = len(lines)
    for idx in range(priv_idx + 1, len(lines)):
        if lines[idx].startswith("## "):
            priv_end = idx
            break
    priv_listed = []
    for line in lines[priv_idx + 1:priv_end]:
        m = STABILITY_BULLET_CRATE.match(line.strip())
        if m:
            priv_listed.append(m.group(1))

    if len(pub_listed) != len(set(pub_listed)):
        problems.append(f"docs/STABILITY.md: 可发布 crate 表存在重复条目: {pub_listed}")
    if len(priv_listed) != len(set(priv_listed)):
        problems.append(f"docs/STABILITY.md: 未发布 crate 列表存在重复条目: {priv_listed}")

    missing_pub = sorted(public - set(pub_listed))
    extra_pub = sorted(set(pub_listed) - public)
    if missing_pub or extra_pub:
        problems.append(
            f"docs/STABILITY.md: 可发布 crate 名单与 Cargo 元数据不一致"
            f"（缺少 {missing_pub}，多余 {extra_pub}）"
        )

    missing_priv = sorted(private - set(priv_listed))
    extra_priv = sorted(set(priv_listed) - private)
    if missing_priv or extra_priv:
        problems.append(
            f"docs/STABILITY.md: publish = false crate 名单与 Cargo 元数据不一致"
            f"（缺少 {missing_priv}，多余 {extra_priv}）"
        )

    counts = [int(value) for value in MEMBER_COUNT_PATTERN.findall(doc)]
    if any(value != len(packages) for value in counts):
        problems.append(
            f"docs/STABILITY.md: 工作区成员数量应为 {len(packages)}，发现 {sorted(set(counts))}"
        )
    published_mentions = [int(value) for value in PUBLISHABLE_COUNT_PATTERN.findall(doc)]
    if any(value != len(public) for value in published_mentions):
        problems.append(
            f"docs/STABILITY.md: 可发布 crate 数量应为 {len(public)}，发现 {sorted(set(published_mentions))}"
        )

    if problems:
        raise SystemExit("\n".join(problems))
    return len(pub_listed), len(priv_listed)


def check_adr_range(root):
    adr_dir = root / "docs/adr"
    if not adr_dir.is_dir():
        return 0, 0
    nums = []
    for path in adr_dir.glob("*.md"):
        m = ADR_FILENAME_PATTERN.match(path.name)
        if m:
            nums.append(int(m.group(1)))
    if not nums:
        raise SystemExit("docs/adr: 未发现任何 ADR 文档")
    min_adr, max_adr = min(nums), max(nums)

    problems = []
    for filename in ("README.md", "README.zh-CN.md"):
        doc = (root / filename).read_text(encoding="utf-8")
        matches = [(int(a), int(b)) for a, b in ADR_RANGE_PATTERN.findall(doc)]
        if not matches:
            problems.append(
                f"{filename}: 缺少 ADR 编号范围说明（应为 ADR-{min_adr:04d} – ADR-{max_adr:04d}）"
            )
            continue
        for start, end in matches:
            if start != min_adr or end != max_adr:
                problems.append(
                    f"{filename}: ADR 编号范围 ADR-{start:04d}–ADR-{end:04d} 与 docs/adr/ 不一致"
                    f"（应为 ADR-{min_adr:04d}–ADR-{max_adr:04d}）"
                )
    if problems:
        raise SystemExit("\n".join(problems))
    return min_adr, max_adr


def count_c_ffi_prototypes(header_path):
    raw = header_path.read_text(encoding="utf-8")
    no_comments = re.sub(r"/\*.*?\*/", "", raw, flags=re.S)
    no_comments = re.sub(r"//.*", "", no_comments)
    lines = [
        line for line in no_comments.splitlines()
        if not line.lstrip().startswith("#") and 'extern "C"' not in line
    ]
    cleaned = "\n".join(lines)
    cleaned = re.sub(r"\bIRONSIDE_COUNTED_BY\s*\([^)]*\)", "", cleaned)
    pattern = re.compile(
        r"([A-Za-z_][A-Za-z0-9_\s\*]*?)\b(ironside_[a-z0-9_]+)\s*\(([^)]*)\)\s*;",
        re.S,
    )
    names = []
    for match in pattern.finditer(cleaned):
        ret_raw, name = match.group(1), match.group(2)
        if ret_raw.strip().startswith("typedef"):
            continue
        names.append(name)
    return len(set(names))


def check_c_ffi_symbol_count(root):
    header = root / "platform-shells/ios/IronsideBridge.h"
    if not header.is_file():
        raise SystemExit("platform-shells/ios/IronsideBridge.h: 文件不存在")
    expected = count_c_ffi_prototypes(header)
    if expected == 0:
        raise SystemExit("platform-shells/ios/IronsideBridge.h: 未解析到任何 ironside_* C-FFI 函数原型")

    problems = []
    for filename in ("FEATURE_MATRIX.md", "README.md", "README.zh-CN.md"):
        doc = (root / filename).read_text(encoding="utf-8")
        found = [int(value) for value in CFFI_COUNT_PATTERN.findall(doc)]
        if not found:
            problems.append(
                f"{filename}: 缺少 C-FFI 符号数量声明（IronsideBridge.h 当前为 {expected} 个原型）"
            )
            continue
        if any(value != expected for value in found):
            problems.append(
                f"{filename}: C-FFI 符号数量应为 {expected}（源自 IronsideBridge.h），发现 {sorted(set(found))}"
            )
    if problems:
        raise SystemExit("\n".join(problems))
    return expected


def check_historical_facade(root, packages):
    docs = {
        filename: (root / filename).read_text(encoding="utf-8")
        for filename in ("README.md", "README.zh-CN.md", "FEATURE_MATRIX.md")
    }
    if "ironside" in packages:
        for filename, doc in docs.items():
            if "Historical only" in doc or "不在当前" in doc:
                raise SystemExit(f"{filename}: crates/ironside 已进入工作区，但文档仍标为历史单包")
        return

    problems = []
    for filename, doc in docs.items():
        lowered = doc.lower()
        if "crates/ironside" not in doc:
            problems.append(f"{filename}: 未说明历史单包 crates/ironside（当前不在工作区）")
        elif not any(marker in lowered for marker in HISTORICAL_MARKERS):
            problems.append(f"{filename}: 未将 crates/ironside 标为历史单包且不在当前工作区")
    if problems:
        raise SystemExit("\n".join(problems))


def check_adr_status_sections(root):
    adr_dir = root / "docs/adr"
    if not adr_dir.is_dir():
        return
    missing = []
    for path in sorted(adr_dir.glob("*.md")):
        if not ADR_FILENAME_PATTERN.match(path.name):
            continue
        text = path.read_text(encoding="utf-8")
        if not ADR_STATUS_HEADING.search(text):
            missing.append(path.name)
    if missing:
        raise SystemExit(
            "docs/adr/: 以下 ADR 缺少 `## 状态` 或 `## Status` 小节: " + ", ".join(missing)
        )


def check_active_scratch(root):
    scratch_dir = root / ".scratch"
    if not scratch_dir.is_dir():
        return
    problems = []
    for entry in sorted(scratch_dir.iterdir()):
        if not entry.is_dir() or entry.name.startswith(".") or entry.name in SCRATCH_IGNORED_DIRS:
            continue
        if not (entry / "spec.md").is_file():
            problems.append(f".scratch/{entry.name}: 活跃 feature 目录缺少 spec.md")
        issues_dir = entry / "issues"
        if not issues_dir.is_dir():
            continue
        for issue in sorted(issues_dir.glob("*.md")):
            text = issue.read_text(encoding="utf-8")
            match = ISSUE_STATUS_LINE.search(text)
            if not match:
                problems.append(f".scratch/{entry.name}/issues/{issue.name}: 缺少 Status 行")
                continue
            status_val = match.group(1).strip().strip("*`").strip()
            if status_val not in VALID_TRIAGE_STATUSES:
                problems.append(
                    f".scratch/{entry.name}/issues/{issue.name}: 非法 Status 值 `{status_val}`"
                    f"（允许: {', '.join(sorted(VALID_TRIAGE_STATUSES))}）"
                )
    if problems:
        raise SystemExit("\n".join(problems))


def check_agent_tooling_docs(root, expected_ffi):
    agents_dir = root / "docs/agents"
    if not agents_dir.is_dir():
        return
    problems = []
    for name in ("xcode-tooling.md", "android-tooling.md", "harmonyos-tooling.md"):
        doc_path = agents_dir / name
        if not doc_path.is_file():
            continue
        doc = doc_path.read_text(encoding="utf-8")
        found = [int(value) for value in CFFI_COUNT_PATTERN.findall(doc)]
        if any(value != expected_ffi for value in found):
            problems.append(
                f"docs/agents/{name}: C-FFI 符号数量应为 {expected_ffi}（源自 IronsideBridge.h），发现 {sorted(set(found))}"
            )
    hmos_path = agents_dir / "harmonyos-tooling.md"
    if hmos_path.is_file():
        matrix_text = (root / "FEATURE_MATRIX.md").read_text(encoding="utf-8")
        _, rows = parse_table_with_header(matrix_text, r"^\|\s*Platform / Target\s*\|")
        matrix, _ = platform_statuses(rows, "FEATURE_MATRIX.md")
        if "harmonyos" in matrix:
            expected_status = matrix["harmonyos"][1]
            m = TOOLING_HMOS_STATUS.search(hmos_path.read_text(encoding="utf-8"))
            if m and m.group(1) != expected_status:
                problems.append(
                    f"docs/agents/harmonyos-tooling.md: HarmonyOS 状态 `{m.group(1)}` 与 FEATURE_MATRIX.md 不一致"
                    f"（矩阵为 `{expected_status}`）"
                )
    if problems:
        raise SystemExit("\n".join(problems))


def check_docs_detailed(root, packages):
    platforms = check_platform_statuses(root)
    entry = check_workspace_metadata(root, packages)
    pub_count, priv_count = check_stability_doc(root, packages)
    min_adr, max_adr = check_adr_range(root)
    check_adr_status_sections(root)
    ffi_count = check_c_ffi_symbol_count(root)
    check_historical_facade(root, packages)
    check_active_scratch(root)
    check_agent_tooling_docs(root, ffi_count)
    return platforms, entry, (pub_count, priv_count), (min_adr, max_adr), ffi_count


def check_docs(root, packages):
    platforms, entry, _, _, _ = check_docs_detailed(root, packages)
    return platforms, entry


def main():
    root = Path(__file__).resolve().parents[1]
    packages = load_workspace_packages(root)
    platforms, entry, (pub_count, priv_count), (min_adr, max_adr), ffi_count = (
        check_docs_detailed(root, packages)
    )
    print(f"平台状态与维护分级与能力矩阵一致（{platforms} 项）")
    print(f"稳定度契约与 Cargo 元数据一致（{pub_count} 可发布 + {priv_count} 内部包）")
    if min_adr and max_adr:
        print(f"ADR 范围一致（ADR-{min_adr:04d} – ADR-{max_adr:04d}），C-FFI 原型一致（{ffi_count} 个）")
    else:
        print(f"C-FFI 原型一致（{ffi_count} 个）")
    print("快速开始与包体入口一致", *entry)


if __name__ == "__main__":
    main()
