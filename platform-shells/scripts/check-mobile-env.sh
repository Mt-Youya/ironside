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
  Layer A: Offline automated checks (C header <-> Rust FFI symbol parity, <=500-line audit, cargo tests)
  Layer B: Conditional cross-compilation probes (honest PASS / SKIP when SDK or Rust target is missing)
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
echo "Ironside Mobile Agent Kernel Bridge Self-Check (Stage 3B)"
echo "Workspace: $ROOT_DIR"
echo "================================================================="

echo ""
echo "--- Layer A: Offline Automated Checks ---"

# 1. C header <-> Rust C-FFI symbol parity check
HEADER_FILE="platform-shells/ios/IronsideBridge.h"
FFI_DIR="crates/ui/src/mobile_bridge"

if [[ ! -f "$HEADER_FILE" || ! -d "$FFI_DIR" ]]; then
  report_fail "Missing $HEADER_FILE or $FFI_DIR"
else
  HEADER_SYMS="$(mktemp)"
  RUST_SYMS="$(mktemp)"
  trap 'rm -f "$HEADER_SYMS" "$RUST_SYMS"' EXIT

  grep -Eo '\bironside_[a-z0-9_]+\s*\(' "$HEADER_FILE" \
    | sed -E 's/[[:space:]]*\($//' \
    | sort -u > "$HEADER_SYMS"

  grep -RhoE 'extern "C" fn ironside_[a-z0-9_]+' "$FFI_DIR" --exclude='tests.rs' \
    | sed -E 's/^extern "C" fn //' \
    | sort -u > "$RUST_SYMS"

  HEADER_COUNT="$(wc -l < "$HEADER_SYMS" | tr -d ' ')"
  RUST_COUNT="$(wc -l < "$RUST_SYMS" | tr -d ' ')"

  if [[ "$HEADER_COUNT" -eq 0 || "$RUST_COUNT" -eq 0 ]]; then
    report_fail "FFI symbol extraction returned empty set (header=$HEADER_COUNT, rust=$RUST_COUNT)"
  elif diff -u "$HEADER_SYMS" "$RUST_SYMS" >/dev/null; then
    report_pass "FFI symbol parity: IronsideBridge.h <-> mobile_bridge/ ($RUST_COUNT symbols match 100%)"
  else
    report_fail "FFI symbol mismatch between $HEADER_FILE and $FFI_DIR:"
    diff -u "$HEADER_SYMS" "$RUST_SYMS" || true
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

# 3. Verify crates/ui/Cargo.toml declares staticlib + cdylib + desktop-winit and crates/platform/Cargo.toml declares winit-host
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

# 4. <= 500 lines hard ceiling check on mobile/UI source files
LINE_VIOLATIONS=0
MAX_LINES=0
MAX_FILE=""
for file in \
  crates/widget/src/semantic_surface/*.rs \
  crates/ui/src/app_controller/*.rs \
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
  report_pass "Line-count ceiling (<=500): all mobile/UI Rust files compliant (max: $MAX_FILE = $MAX_LINES lines)"
fi

# 5. Verify three-platform shell templates, accessibility/IME bridges, native glue, and manifests exist
SHELL_OK=1
for required in \
  platform-shells/README.md \
  platform-shells/ios/IronsideBridge.h \
  platform-shells/ios/IronsideAccessibility.swift \
  platform-shells/ios/IronsideViewController.swift \
  platform-shells/ios/Package.swift \
  platform-shells/ios/README.md \
  platform-shells/android/IronsideActivity.kt \
  platform-shells/android/IronsideAccessibilityProvider.kt \
  platform-shells/android/build.gradle.kts \
  platform-shells/android/AndroidManifest.xml \
  platform-shells/android/jni/ironside_jni.c \
  platform-shells/android/jni/CMakeLists.txt \
  platform-shells/android/README.md \
  platform-shells/harmonyos/IronsidePage.ets \
  platform-shells/harmonyos/oh-package.json5 \
  platform-shells/harmonyos/build-profile.json5 \
  platform-shells/harmonyos/napi/ironside_napi.c \
  platform-shells/harmonyos/napi/CMakeLists.txt \
  platform-shells/harmonyos/README.md; do
  if [[ ! -f "$required" ]]; then
    report_fail "Missing platform shell file: $required"
    SHELL_OK=0
  fi
done
if [[ "$SHELL_OK" -eq 1 ]]; then
  report_pass "Platform shells, A11y/IME bridges, native C glue (JNI / N-API), and build manifests present for iOS, Android, and HarmonyOS"
fi

# 6. Offline Rust fmt, zero-winit staticlib/cdylib build & test suites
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

  if cargo tree -p ironside-ui --no-default-features --features bitmap --edges normal --locked | grep -qi '\bwinit\b'; then
    report_fail "cargo tree -p ironside-ui --no-default-features --features bitmap contains unexpected winit dependency"
  else
    report_pass "cargo tree zero-winit assertion: ironside-ui --no-default-features --features bitmap"
  fi

  if cargo test -p ironside-engine --locked --quiet >/dev/null 2>&1; then
    report_pass "cargo test -p ironside-engine --locked"
  else
    report_fail "cargo test -p ironside-engine --locked"
  fi

  if cargo test -p ironside-ui --lib --test app_controller_mobile --test mobile_input_gaps --test app_controller_kernel_e2e --locked --quiet >/dev/null 2>&1; then
    report_pass "cargo test -p ironside-ui --lib --test app_controller_mobile --test mobile_input_gaps --test app_controller_kernel_e2e --locked"
  else
    report_fail "cargo test -p ironside-ui --lib --test app_controller_mobile --test mobile_input_gaps --test app_controller_kernel_e2e --locked"
  fi
fi

echo ""
echo "--- Layer B: Conditional Cross-Compilation Probes ---"

INSTALLED_TARGETS=""
if command -v rustup >/dev/null 2>&1; then
  INSTALLED_TARGETS="$(rustup target list --installed 2>/dev/null || true)"
fi

has_target() {
  printf '%s\n' "$INSTALLED_TARGETS" | grep -qx "$1"
}

# iOS probe
if command -v xcodebuild >/dev/null 2>&1 && has_target "aarch64-apple-ios-sim"; then
  if [[ "$SKIP_CARGO" -eq 1 ]]; then
    report_skip "iOS (aarch64-apple-ios-sim toolchain detected; cargo check skipped via --skip-cargo)"
  elif cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-apple-ios-sim --locked >/dev/null 2>&1; then
    report_pass "iOS cross-check (cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-apple-ios-sim --locked)"
  else
    report_fail "iOS cross-check (cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-apple-ios-sim --locked)"
  fi
else
  report_skip "iOS cross-check (requires xcodebuild + rustup target aarch64-apple-ios-sim)"
fi

# Android probe
if [[ -n "${ANDROID_NDK_HOME:-}" && -d "${ANDROID_NDK_HOME:-}" ]] \
  && command -v cargo-ndk >/dev/null 2>&1 \
  && has_target "aarch64-linux-android"; then
  if [[ "$SKIP_CARGO" -eq 1 ]]; then
    report_skip "Android (NDK + cargo-ndk + target detected; build skipped via --skip-cargo)"
  elif cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-linux-android --locked >/dev/null 2>&1; then
    report_pass "Android cross-check (cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-linux-android --locked)"
  else
    report_fail "Android cross-check (cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-linux-android --locked)"
  fi
else
  report_skip "Android cross-check (requires ANDROID_NDK_HOME + cargo-ndk + aarch64-linux-android)"
fi

# HarmonyOS probe
if [[ -n "${OHOS_NDK_HOME:-}" && -d "${OHOS_NDK_HOME:-}" ]] \
  && has_target "aarch64-unknown-linux-ohos"; then
  if [[ "$SKIP_CARGO" -eq 1 ]]; then
    report_skip "HarmonyOS (OHOS NDK + target detected; cargo check skipped via --skip-cargo)"
  elif cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-unknown-linux-ohos --locked >/dev/null 2>&1; then
    report_pass "HarmonyOS cross-check (cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-unknown-linux-ohos --locked)"
  else
    report_fail "HarmonyOS cross-check (cargo check -p ironside-ui --no-default-features --features bitmap --target aarch64-unknown-linux-ohos --locked)"
  fi
else
  report_skip "HarmonyOS cross-check (requires OHOS_NDK_HOME + aarch64-unknown-linux-ohos; zero-winit build ready via --no-default-features --features bitmap)"
fi

echo ""
echo "--- Layer C: Manual On-Device / Simulator Verification Checklist ---"
echo "  [MANUAL] Native Surface mount: CAMetalLayer (iOS) / ANativeWindow (Android) / OHNativeWindow (HarmonyOS)"
echo "  [MANUAL] 60/120Hz orientation rotation & HiDPI resize verification"
echo "  [MANUAL] System CJK/Latin IME soft-keyboard commit, backspace, submit & blur dismissal"
echo "  [MANUAL] Background / lock-screen / phone-call interruption releases EditLease immediately & resumes without stale frames"
echo "  [MANUAL] External MCP/CLI high-risk action triggers live approval banner & >=44pt single-tap approve/reject"

echo ""
echo "================================================================="
printf 'Summary: PASS=%d  SKIP=%d  FAIL=%d\n' "$PASS_COUNT" "$SKIP_COUNT" "$FAIL_COUNT"
echo "================================================================="

if [[ "$FAIL_COUNT" -ne 0 ]]; then
  exit 1
fi
