#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT_DIR"

SKIP_CARGO=0
for arg in "$@"; do
  case "$arg" in
    --skip-cargo)
      SKIP_CARGO=1
      ;;
    -h|--help)
      cat <<'EOF'
Usage: bash platform-shells/scripts/check-mobile-env.sh [--skip-cargo]

Layered mobile & Agent Kernel bridge self-check:
  Layer A: Offline automated checks (C header <-> Rust FFI exact prototype & arity parity,
           Swift/JNI/N-API call-site arity parity, C11 strict syntax check, <=500-line audit,
           build script syntax check, cargo tests)
  Layer B: Conditional cross-compilation & native compiler probes (honest PASS / SKIP when SDK
           or Rust target is missing)
  Layer C: On-device / simulator manual verification checklist reminder
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

PASS_COUNT=0
SKIP_COUNT=0
FAIL_COUNT=0

report_pass() {
  PASS_COUNT=$((PASS_COUNT + 1))
  printf '[PASS] %s\n' "$1"
}

report_skip() {
  SKIP_COUNT=$((SKIP_COUNT + 1))
  printf '[SKIP] %s\n' "$1"
}

report_fail() {
  FAIL_COUNT=$((FAIL_COUNT + 1))
  printf '[FAIL] %s\n' "$1"
}

echo "================================================================="
echo "Ironside Mobile Agent Kernel Bridge Self-Check (Stage 3B+)"
echo "Workspace: $ROOT_DIR"
echo "================================================================="

echo ""
echo "--- Layer A: Offline Automated Checks ---"

HEADER_FILE="platform-shells/ios/IronsideBridge.h"
FFI_DIR="crates/ui/src/mobile_bridge"

# 1. C header <-> Rust C-FFI symbol, prototype, type & Swift/JNI/N-API call-site arity check
if [[ ! -f "$HEADER_FILE" || ! -d "$FFI_DIR" ]]; then
  report_fail "Missing $HEADER_FILE or $FFI_DIR"
elif ! command -v python3 >/dev/null 2>&1; then
  report_fail "python3 is required for C header <-> Rust FFI prototype & call-site arity check"
else
  if ABI_REPORT="$(python3 - "$HEADER_FILE" "$FFI_DIR" \
    "platform-shells/ios/Generated/IronsideControlPlane.swift" \
    "platform-shells/ios/IronsideViewController.swift" \
    "platform-shells/ios/IronsideAccessibility.swift" \
    "platform-shells/ios/IronsideMetalView.swift" \
    "platform-shells/ios/IronsideTextInputBridge.swift" \
    "platform-shells/ios/IronsideKeyboardInsetAnimator.swift" \
    "platform-shells/ios/IronsidePlatformViewDtos.swift" \
    "platform-shells/ios/IronsidePlatformViewHost.swift" \
    "platform-shells/ios/IronsideSystemCapabilities.swift" \
    "platform-shells/ios/IronsideGlassTabBar.swift" \
    "platform-shells/android/jni/ironside_jni.c" \
    "platform-shells/android/ironside-shell/src/main/cpp/ironside_control_jni_gen.c" \
    "platform-shells/harmonyos/napi/ironside_napi.c" \
    "platform-shells/harmonyos/ironside/src/main/cpp/ironside_control_napi_gen.c" <<'PYEOF'
import pathlib
import re
import sys

header_path = pathlib.Path(sys.argv[1])
ffi_dir = pathlib.Path(sys.argv[2])
callsite_paths = [pathlib.Path(p) for p in sys.argv[3:]]


def strip_c_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r"//[^\n]*", "", text)
    return text


def strip_c_or_swift_comments_and_strings(text: str) -> str:
    out = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if ch == "/" and nxt == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
        elif ch == "/" and nxt == "*":
            i += 2
            depth = 1
            while i < n and depth > 0:
                if i + 1 < n and text[i] == "/" and text[i + 1] == "*":
                    depth += 1
                    i += 2
                elif i + 1 < n and text[i] == "*" and text[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    i += 1
        elif ch == '"':
            out.append('""')
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    i += 2
                elif text[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
        elif ch == "'":
            out.append("''")
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    i += 2
                elif text[i] == "'":
                    i += 1
                    break
                else:
                    i += 1
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def norm_c_type(raw: str) -> str:
    s = re.sub(r"\s+", " ", raw.strip())
    s = re.sub(r"\s*\*\s*", " *", s)
    mapping = {
        "void": "void",
        "int32_t": "i32",
        "int64_t": "i64",
        "uint32_t": "u32",
        "uint64_t": "u64",
        "size_t": "usize",
        "float": "f32",
        "double": "f64",
        "IronsideAppHandle *": "*mut IronsideAppHandle",
        "const IronsideAppHandle *": "*const IronsideAppHandle",
        "const uint8_t *": "*const u8",
        "uint8_t *": "*mut u8",
        "void *": "*mut c_void",
        "const void *": "*const c_void",
        "char *": "*mut c_char",
        "const char *": "*const c_char",
        "float *": "*mut f32",
        "const float *": "*const f32",
        "IronsideRedrawCallback": "Option<IronsideRedrawCallback>",
        "IronsideHapticCallback": "Option<IronsideHapticCallback>",
        "IronsideUserDataRelease": "Option<IronsideUserDataRelease>",
    }
    return mapping.get(s, f"C_UNMAPPED({s})")


def norm_rust_type(raw: str) -> str:
    s = re.sub(r"\s+", " ", raw.strip())
    if not s or s == "()":
        return "void"
    return s


def parse_c_header(path: pathlib.Path):
    raw = strip_c_comments(path.read_text(encoding="utf-8"))
    lines = [
        line for line in raw.splitlines()
        if not line.lstrip().startswith("#") and 'extern "C"' not in line
    ]
    cleaned = "\n".join(lines)
    # Strip header-only bounds-safety macros (e.g. IRONSIDE_COUNTED_BY(len)) before prototype parsing.
    cleaned = re.sub(r"\bIRONSIDE_COUNTED_BY\s*\([^)]*\)", "", cleaned)
    pattern = re.compile(
        r"([A-Za-z_][A-Za-z0-9_\s\*]*?)\b(ironside_[a-z0-9_]+)\s*\(([^)]*)\)\s*;",
        re.S,
    )
    protos = {}
    for m in pattern.finditer(cleaned):
        ret_raw, name, params_raw = m.group(1), m.group(2), m.group(3).strip()
        if ret_raw.strip().startswith("typedef"):
            continue
        ret_ty = norm_c_type(ret_raw)
        if not params_raw or params_raw == "void":
            param_types = []
        else:
            param_types = []
            for p in params_raw.split(","):
                p = p.strip()
                # Strip parameter name while preserving pointer stars.
                pm = re.match(r"^(.*?)([A-Za-z_][A-Za-z0-9_]*)$", p)
                if not pm:
                    raise SystemExit(f"Cannot parse C parameter '{p}' in {name}")
                param_types.append(norm_c_type(pm.group(1)))
        protos[name] = (ret_ty, param_types)
    return protos


def parse_rust_ffi(directory: pathlib.Path):
    pattern = re.compile(
        r'pub\s+(?:unsafe\s+)?extern\s+"C"\s+fn\s+(ironside_[a-z0-9_]+)\s*\(([^)]*)\)\s*(?:->\s*([^\{]+))?\{',
        re.S,
    )
    protos = {}
    for rs_file in sorted(directory.glob("*.rs")):
        if rs_file.name == "tests.rs":
            continue
        cleaned = strip_c_comments(rs_file.read_text(encoding="utf-8"))
        for m in pattern.finditer(cleaned):
            name = m.group(1)
            params_raw = m.group(2).strip()
            ret_raw = (m.group(3) or "()").strip()
            ret_ty = norm_rust_type(ret_raw)
            param_types = []
            if params_raw:
                for p in params_raw.split(","):
                    p = p.strip()
                    if not p:
                        continue
                    if ":" not in p:
                        raise SystemExit(f"Cannot parse Rust parameter '{p}' in {name}")
                    _, ty = p.split(":", 1)
                    param_types.append(norm_rust_type(ty))
            protos[name] = (ret_ty, param_types)
    return protos


def count_call_args(text: str, open_paren_idx: int) -> int:
    depth_paren = 1
    depth_brace = 0
    depth_bracket = 0
    i = open_paren_idx + 1
    n = len(text)
    has_non_ws = False
    commas = 0
    while i < n and depth_paren > 0:
        ch = text[i]
        if ch == "(":
            depth_paren += 1
            has_non_ws = True
        elif ch == ")":
            depth_paren -= 1
            if depth_paren == 0:
                break
        elif ch == "{":
            depth_brace += 1
            has_non_ws = True
        elif ch == "}":
            depth_brace = max(0, depth_brace - 1)
        elif ch == "[":
            depth_bracket += 1
            has_non_ws = True
        elif ch == "]":
            depth_bracket = max(0, depth_bracket - 1)
        elif ch == "," and depth_paren == 1 and depth_brace == 0 and depth_bracket == 0:
            commas += 1
        elif not ch.isspace():
            has_non_ws = True
        i += 1
    if depth_paren != 0:
        return -1
    return (commas + 1) if has_non_ws else 0


c_protos = parse_c_header(header_path)
rs_protos = parse_rust_ffi(ffi_dir)
errors = []

if not c_protos or not rs_protos:
    errors.append(f"Empty FFI prototype set (header={len(c_protos)}, rust={len(rs_protos)})")

for sym in sorted(set(c_protos) ^ set(rs_protos)):
    where = "only in IronsideBridge.h" if sym in c_protos else "only in mobile_bridge/"
    errors.append(f"Symbol mismatch: {sym} ({where})")

for sym in sorted(set(c_protos) & set(rs_protos)):
    c_ret, c_params = c_protos[sym]
    r_ret, r_params = rs_protos[sym]
    if c_ret != r_ret:
        errors.append(f"Return type drift on {sym}: header={c_ret} vs rust={r_ret}")
    if len(c_params) != len(r_params):
        errors.append(
            f"Arity drift on {sym}: header={len(c_params)} params vs rust={len(r_params)} params"
        )
    else:
        for idx, (ct, rt) in enumerate(zip(c_params, r_params)):
            if ct != rt:
                errors.append(
                    f"Param #{idx + 1} type drift on {sym}: header={ct} vs rust={rt}"
                )

call_checks = 0
call_pattern = re.compile(r"\b(ironside_(?:app_[a-z0-9_]+|string_free))\s*\(")
for cs_path in callsite_paths:
    if not cs_path.exists():
        errors.append(f"Missing call-site file: {cs_path}")
        continue
    raw = cs_path.read_text(encoding="utf-8")
    cleaned = strip_c_or_swift_comments_and_strings(raw)
    for m in call_pattern.finditer(cleaned):
        sym = m.group(1)
        open_idx = m.end() - 1
        arity = count_call_args(cleaned, open_idx)
        call_checks += 1
        if sym not in c_protos:
            errors.append(f"{cs_path}: calls undeclared FFI symbol '{sym}'")
            continue
        expected = len(c_protos[sym][1])
        if arity != expected:
            errors.append(
                f"{cs_path}: call to {sym} passes {arity} args, header declares {expected}"
            )

if errors:
    for err in errors:
        print(f"  - {err}", file=sys.stderr)
    sys.exit(1)

print(
    f"FFI ABI parity: {len(rs_protos)} prototypes (name + return + param types + arity) "
    f"and {call_checks} Swift/JNI/N-API call sites match IronsideBridge.h 100%"
)
PYEOF
  )"; then
    report_pass "$ABI_REPORT"
  else
    report_fail "FFI prototype / call-site ABI parity check failed"
  fi
fi

# 2. C11 header syntax & strict warning check when `cc` is available
if command -v cc >/dev/null 2>&1; then
  if cc -x c -fsyntax-only -std=c11 -Wall -Wextra -Werror "$HEADER_FILE" >/dev/null 2>&1; then
    report_pass "C11 header syntax check: $HEADER_FILE (-x c -std=c11 -Wall -Wextra -Werror)"
  else
    report_fail "C11 header syntax check failed: $HEADER_FILE"
    cc -x c -fsyntax-only -std=c11 -Wall -Wextra -Werror "$HEADER_FILE" || true
  fi
else
  report_skip "C11 header syntax check (cc compiler not found in PATH)"
fi

# 3. Verify iOS Swift shell avoids deprecated UIScreen.main and hardcoded IME (0, 0, 2, 20) placeholder
IOS_VC="platform-shells/ios/IronsideViewController.swift"
if grep -Eq 'UIScreen\.main|CGRect\(x:\s*0,\s*y:\s*0,\s*width:\s*2,\s*height:\s*20\)' "$IOS_VC"; then
  report_fail "iOS shell still contains deprecated UIScreen.main or hardcoded (0, 0, 2, 20) IME rect"
else
  report_pass "iOS shell guard: zero UIScreen.main and zero hardcoded (0, 0, 2, 20) IME caret placeholders"
fi

# 4. Verify crates/ui/Cargo.toml declares staticlib + cdylib + desktop-winit and crates/platform/Cargo.toml declares winit-host
UI_MANIFEST="crates/ui/Cargo.toml"
PLATFORM_MANIFEST="crates/platform/Cargo.toml"
if [[ ! -f "$UI_MANIFEST" || ! -f "$PLATFORM_MANIFEST" ]]; then
  report_fail "Missing $UI_MANIFEST or $PLATFORM_MANIFEST"
else
  if grep -Eq 'crate-type\s*=.*staticlib' "$UI_MANIFEST" \
    && grep -Eq 'crate-type\s*=.*cdylib' "$UI_MANIFEST" \
    && grep -Eq '^desktop-winit\s*=.*ironside-platform/winit-host' "$UI_MANIFEST" \
    && grep -Eq '^winit-host\s*=' "$PLATFORM_MANIFEST"; then
    report_pass "Packaging manifest: $UI_MANIFEST (staticlib + cdylib + desktop-winit) & $PLATFORM_MANIFEST (optional winit-host)"
  else
    report_fail "Packaging manifest missing staticlib/cdylib/desktop-winit forwarding in $UI_MANIFEST or winit-host in $PLATFORM_MANIFEST"
  fi
fi

# 5. <= 500 lines hard ceiling check on mobile/engine/UI source files
LINE_VIOLATIONS=0
MAX_LINES=0
MAX_FILE=""
for file in \
  crates/engine/src/runtime/*.rs \
  crates/engine/src/runtime/*/*.rs \
  crates/widget/src/semantic_surface/*.rs \
  crates/ui/src/app_controller/*.rs \
  crates/ui/src/app_controller/mobile/*.rs \
  crates/ui/src/mobile_bridge/*.rs \
  crates/ui/src/desktop_host/mod.rs \
  crates/ui/src/lib.rs; do
  [[ -f "$file" ]] || continue
  lines="$(wc -l < "$file" | tr -d ' ')"
  if [[ "$lines" -gt "$MAX_LINES" ]]; then
    MAX_LINES="$lines"
    MAX_FILE="$file"
  fi
  if [[ "$lines" -gt 500 ]]; then
    report_fail "Source file exceeds 500-line ceiling: $file ($lines lines)"
    LINE_VIOLATIONS=$((LINE_VIOLATIONS + 1))
  fi
done
if [[ "$LINE_VIOLATIONS" -eq 0 ]]; then
  report_pass "Line-count ceiling (<=500): all mobile/engine/UI Rust files compliant (max: $MAX_FILE = $MAX_LINES lines)"
fi

# 6. Verify three-platform shell templates, accessibility/IME bridges, native glue, manifests & build scripts exist
SHELL_OK=1
for required in \
  platform-shells/README.md \
  platform-shells/scripts/build-ios.sh \
  platform-shells/scripts/build-android.sh \
  platform-shells/scripts/build-harmonyos.sh \
  platform-shells/ios/IronsideBridge.h \
  platform-shells/ios/Generated/IronsideControlPlane.swift \
  platform-shells/ios/IronsideAccessibility.swift \
  platform-shells/ios/IronsideViewController.swift \
  platform-shells/ios/Package.swift \
  platform-shells/ios/README.md \
  platform-shells/android/settings.gradle.kts \
  platform-shells/android/IronsideActivity.kt \
  platform-shells/android/IronsideAccessibilityProvider.kt \
  platform-shells/android/build.gradle.kts \
  platform-shells/android/app/build.gradle.kts \
  platform-shells/android/ironside-shell/build.gradle.kts \
  platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/generated/IronsideControlPlane.kt \
  platform-shells/android/ironside-shell/src/main/cpp/ironside_control_jni_gen.c \
  platform-shells/android/AndroidManifest.xml \
  platform-shells/android/jni/ironside_jni.c \
  platform-shells/android/jni/CMakeLists.txt \
  platform-shells/android/README.md \
  platform-shells/harmonyos/IronsidePage.ets \
  platform-shells/harmonyos/oh-package.json5 \
  platform-shells/harmonyos/build-profile.json5 \
  platform-shells/harmonyos/AppScope/app.json5 \
  platform-shells/harmonyos/entry/build-profile.json5 \
  platform-shells/harmonyos/ironside/build-profile.json5 \
  platform-shells/harmonyos/ironside/src/main/ets/generated/IronsideControlPlane.ets \
  platform-shells/harmonyos/ironside/src/main/cpp/ironside_control_napi_gen.c \
  platform-shells/harmonyos/napi/ironside_napi.c \
  platform-shells/harmonyos/napi/CMakeLists.txt \
  platform-shells/harmonyos/README.md; do
  if [[ ! -f "$required" ]]; then
    report_fail "Missing platform shell file: $required"
    SHELL_OK=0
  fi
done
if [[ "$SHELL_OK" -eq 1 ]]; then
  report_pass "Platform shells, A11y/IME bridges, native C glue (JNI / N-API), manifests, and build scripts present"
fi

# 7. Shell build script syntax check (`bash -n`)
if bash -n platform-shells/scripts/build-ios.sh \
  && bash -n platform-shells/scripts/build-android.sh \
  && bash -n platform-shells/scripts/build-harmonyos.sh \
  && bash -n platform-shells/scripts/check-mobile-env.sh; then
  report_pass "Mobile build & check scripts syntax verified (bash -n)"
else
  report_fail "Mobile build / check script syntax check failed"
fi

# 8. Offline Rust fmt, zero-winit staticlib/cdylib build & test suites
if [[ "$SKIP_CARGO" -eq 1 ]]; then
  report_skip "Cargo offline gates skipped via --skip-cargo"
else
  if cargo fmt -p ironside-engine -p ironside-ui -- --check >/dev/null 2>&1; then
    report_pass "cargo fmt -p ironside-engine -p ironside-ui -- --check"
  else
    report_fail "cargo fmt -p ironside-engine -p ironside-ui -- --check"
  fi

  if cargo build -p ironside-ui --no-default-features --features bitmap --locked >/dev/null 2>&1; then
    report_pass "cargo build -p ironside-ui --no-default-features --features bitmap --locked (zero-winit staticlib/cdylib)"
  else
    report_fail "cargo build -p ironside-ui --no-default-features --features bitmap --locked"
  fi

  if cargo tree -p ironside-ui --no-default-features --features bitmap --edges normal --locked | grep -Eiq '\b(winit|web-sys|wasm-bindgen|wasm-bindgen-futures|js-sys|wry|webkit2gtk|webview2-com|tauri-runtime-wry)\b'; then
    report_fail "cargo tree -p ironside-ui --no-default-features --features bitmap contains unexpected winit or Web DOM/WebView dependency"
  else
    report_pass "cargo tree zero-winit & zero-Web-DOM/WebView assertion: ironside-ui --no-default-features --features bitmap"
  fi

  if cargo test -p ironside-engine --locked --quiet >/dev/null 2>&1; then
    report_pass "cargo test -p ironside-engine --locked"
  else
    report_fail "cargo test -p ironside-engine --locked"
  fi

  if cargo test -p ironside-ui --lib --test mobile_safe_area_and_ffi --test app_controller_mobile --test mobile_input_gaps --test app_controller_kernel_e2e --locked --quiet >/dev/null 2>&1; then
    report_pass "cargo test -p ironside-ui --lib --test mobile_safe_area_and_ffi --test app_controller_mobile --test mobile_input_gaps --test app_controller_kernel_e2e --locked"
  else
    report_fail "cargo test -p ironside-ui --lib --test mobile_safe_area_and_ffi --test app_controller_mobile --test mobile_input_gaps --test app_controller_kernel_e2e --locked"
  fi
fi

echo ""
echo "--- Layer B: Conditional Cross-Compilation & Native Compiler Probes ---"

INSTALLED_TARGETS=""
if command -v rustup >/dev/null 2>&1; then
  INSTALLED_TARGETS="$(rustup target list --installed 2>/dev/null || true)"
fi

has_target() {
  printf '%s\n' "$INSTALLED_TARGETS" | grep -qx "$1"
}

# iOS probe
IOS_DEV_DIR="${DEVELOPER_DIR:-}"
if ! xcodebuild -version >/dev/null 2>&1 && [[ -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  IOS_DEV_DIR="/Applications/Xcode.app/Contents/Developer"
fi

if [[ -n "$IOS_DEV_DIR" ]] || xcodebuild -version >/dev/null 2>&1; then
  if has_target "aarch64-apple-ios-sim" && has_target "aarch64-apple-ios"; then
    if [[ "$SKIP_CARGO" -eq 1 ]]; then
      report_skip "iOS (Xcode + aarch64-apple-ios / sim detected; cargo check skipped via --skip-cargo)"
    elif DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-apple-ios --locked >/dev/null 2>&1 \
      && DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-apple-ios-sim --locked >/dev/null 2>&1; then
      report_pass "iOS cross-check (aarch64-apple-ios & aarch64-apple-ios-sim zero-winit cargo check)"
    else
      report_fail "iOS cross-check (aarch64-apple-ios / aarch64-apple-ios-sim cargo check)"
    fi
  else
    report_skip "iOS Rust cross-check (requires rustup targets aarch64-apple-ios & aarch64-apple-ios-sim)"
  fi

  SWIFT_TMP="$(mktemp -d /tmp/ironside-swift-check.XXXXXX)"
  IOS_SDK_PATH="$(DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" xcrun --sdk iphoneos --show-sdk-path 2>/dev/null || true)"
  if [[ -n "$IOS_SDK_PATH" ]]; then
    mkdir -p "$SWIFT_TMP/headers"
    cp "$HEADER_FILE" "$SWIFT_TMP/headers/IronsideBridge.h"
    cat > "$SWIFT_TMP/headers/module.modulemap" <<'EOF'
module CIronsideBridge {
    header "IronsideBridge.h"
    export *
}
EOF
    if DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" xcrun --sdk iphoneos swiftc \
      -typecheck \
      -target arm64-apple-ios16.0 \
      -sdk "$IOS_SDK_PATH" \
      -module-cache-path "$SWIFT_TMP/module-cache" \
      -I "$SWIFT_TMP/headers" \
      platform-shells/ios/Generated/IronsideControlPlane.swift \
      platform-shells/ios/IronsideViewController.swift \
      platform-shells/ios/IronsideAccessibility.swift \
      platform-shells/ios/IronsideMetalView.swift \
      platform-shells/ios/IronsideTextInputBridge.swift \
      platform-shells/ios/IronsideKeyboardInsetAnimator.swift \
      platform-shells/ios/IronsidePlatformViewDtos.swift \
      platform-shells/ios/IronsidePlatformViewHost.swift \
      platform-shells/ios/IronsideSystemCapabilities.swift \
      platform-shells/ios/IronsideGlassTabBar.swift >/dev/null 2>&1; then
      report_pass "iOS Swift SDK typecheck (all 10 iOS Swift shell & generated files against iphoneos SDK)"
    else
      report_fail "iOS Swift SDK typecheck failed"
    fi
  else
    report_skip "iOS Swift SDK typecheck (iphoneos SDK not found)"
  fi
  rm -rf "$SWIFT_TMP"
else
  report_skip "iOS cross-check & Swift SDK typecheck (requires full Xcode; CommandLineTools lacks iphoneos SDK)"
fi

# Android probe (Rust + NDK JNI C11 + Kotlin)
if [[ -n "${ANDROID_NDK_HOME:-}" && -d "${ANDROID_NDK_HOME:-}" ]]; then
  if command -v cargo-ndk >/dev/null 2>&1 && has_target "aarch64-linux-android"; then
    if [[ "$SKIP_CARGO" -eq 1 ]]; then
      report_skip "Android Rust cross-check (NDK + cargo-ndk + target detected; skipped via --skip-cargo)"
    elif cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-linux-android --locked >/dev/null 2>&1; then
      report_pass "Android Rust cross-check (aarch64-linux-android zero-winit cargo check)"
    else
      report_fail "Android Rust cross-check (aarch64-linux-android cargo check)"
    fi
  else
    report_skip "Android Rust cross-check (requires cargo-ndk + rustup target aarch64-linux-android)"
  fi

  NDK_CLANG="$(find "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" -name 'aarch64-linux-android26-clang' -type f 2>/dev/null | head -n 1 || true)"
  if [[ -n "$NDK_CLANG" ]]; then
    if "$NDK_CLANG" -fsyntax-only -std=c11 -Wall -Wextra -Werror \
      -I platform-shells/ios \
      platform-shells/android/jni/ironside_jni.c >/dev/null 2>&1; then
      report_pass "Android JNI C11 compiler check (ironside_jni.c against Android NDK headers)"
    else
      report_fail "Android JNI C11 compiler check failed (ironside_jni.c)"
    fi
  else
    report_skip "Android JNI C11 compiler check (aarch64-linux-android26-clang not found in ANDROID_NDK_HOME)"
  fi
else
  report_skip "Android cross-check & JNI C11 compiler check (requires ANDROID_NDK_HOME)"
fi

ANDROID_SDK_JAR=""
if [[ -n "${ANDROID_HOME:-}" && -f "${ANDROID_HOME}/platforms/android-35/android.jar" ]]; then
  ANDROID_SDK_JAR="${ANDROID_HOME}/platforms/android-35/android.jar"
elif [[ -n "${ANDROID_SDK_ROOT:-}" && -f "${ANDROID_SDK_ROOT}/platforms/android-35/android.jar" ]]; then
  ANDROID_SDK_JAR="${ANDROID_SDK_ROOT}/platforms/android-35/android.jar"
fi
if command -v kotlinc >/dev/null 2>&1 && [[ -n "$ANDROID_SDK_JAR" ]]; then
  KT_TMP="$(mktemp -d /tmp/ironside-kt-check.XXXXXX)"
  if kotlinc -cp "$ANDROID_SDK_JAR" -d "$KT_TMP" \
    platform-shells/android/IronsideActivity.kt \
    platform-shells/android/IronsideAccessibilityProvider.kt >/dev/null 2>&1; then
    report_pass "Android Kotlin compiler check (IronsideActivity + IronsideAccessibilityProvider)"
  else
    report_fail "Android Kotlin compiler check failed"
  fi
  rm -rf "$KT_TMP"
else
  report_skip "Android Kotlin compiler check (requires kotlinc + Android SDK android-35 android.jar)"
fi

# HarmonyOS probe (Rust + OHOS NDK N-API C11)
if [[ -n "${OHOS_NDK_HOME:-}" && -d "${OHOS_NDK_HOME:-}" ]]; then
  if has_target "aarch64-unknown-linux-ohos"; then
    if [[ "$SKIP_CARGO" -eq 1 ]]; then
      report_skip "HarmonyOS Rust cross-check (OHOS NDK + target detected; skipped via --skip-cargo)"
    elif cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-unknown-linux-ohos --locked >/dev/null 2>&1; then
      report_pass "HarmonyOS Rust cross-check (aarch64-unknown-linux-ohos zero-winit cargo check)"
    else
      report_fail "HarmonyOS Rust cross-check (aarch64-unknown-linux-ohos cargo check)"
    fi
  else
    report_skip "HarmonyOS Rust cross-check (requires rustup target aarch64-unknown-linux-ohos)"
  fi

  OHOS_CLANG="$(find "$OHOS_NDK_HOME" -name 'clang' -path '*/llvm/bin/clang' -type f 2>/dev/null | head -n 1 || true)"
  OHOS_SYSROOT="$(find "$OHOS_NDK_HOME" -maxdepth 3 -name 'sysroot' -type d 2>/dev/null | head -n 1 || true)"
  if [[ -n "$OHOS_CLANG" && -n "$OHOS_SYSROOT" ]]; then
    if "$OHOS_CLANG" --target=aarch64-linux-ohos --sysroot="$OHOS_SYSROOT" \
      -fsyntax-only -std=c11 -Wall -Wextra -Werror \
      -I platform-shells/ios \
      platform-shells/harmonyos/napi/ironside_napi.c >/dev/null 2>&1; then
      report_pass "HarmonyOS N-API C11 compiler check (ironside_napi.c against OHOS NDK sysroot)"
    else
      report_fail "HarmonyOS N-API C11 compiler check failed (ironside_napi.c)"
    fi
  else
    report_skip "HarmonyOS N-API C11 compiler check (clang/sysroot not found in OHOS_NDK_HOME)"
  fi
else
  report_skip "HarmonyOS cross-check & N-API C11 compiler check (requires OHOS_NDK_HOME)"
fi

echo ""
echo "--- Layer C: Manual On-Device / Simulator Verification Checklist ---"
echo "  [MANUAL] Native Surface mount: CAMetalLayer (iOS) / ANativeWindow (Android) / OHNativeWindow (HarmonyOS)"
echo "  [MANUAL] 60/120Hz orientation rotation & HiDPI resize verification"
echo "  [MANUAL] System CJK/Latin IME caret anchoring, candidate bar, selection & blur dismissal"
echo "  [MANUAL] Background / lock-screen / phone-call interruption releases EditLease immediately & resumes without stale frames"
echo "  [MANUAL] External MCP/CLI high-risk action triggers live approval banner & >=44pt single-tap approve/reject"

echo ""
echo "================================================================="
printf 'Summary: PASS=%d  SKIP=%d  FAIL=%d\n' "$PASS_COUNT" "$SKIP_COUNT" "$FAIL_COUNT"
echo "================================================================="

if [[ "$FAIL_COUNT" -ne 0 ]]; then
  exit 1
fi
