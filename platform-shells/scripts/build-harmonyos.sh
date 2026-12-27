#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OHOS_DIR="$ROOT_DIR/platform-shells/harmonyos"
LIBS_DIR="$OHOS_DIR/libs"

TARGET_MODE="all"
PROFILE="release"
CARGO_PROFILE_FLAG="--release"
SKIP_HVIGOR=0
TARGET_ARCH="arm64-v8a"
RUST_TARGET="aarch64-unknown-linux-ohos"

usage() {
  cat <<'EOF'
Usage: bash platform-shells/scripts/build-harmonyos.sh [--hap | --har | --all] [--debug | --release] [--sim | --device] [--skip-hvigor]

Builds Ironside native HarmonyOS shared libraries (libironside_ui.so; zero winit, zero Web DOM/ArkWeb)
into platform-shells/harmonyos/libs/<arch>/ and invokes hvigorw to assemble the HarmonyOS HAR/HAP.

Options:
  --hap          Build entry HAP only
  --har          Build reusable ironside HAR only
  --all          Build both HAR and entry HAP (default)
  --device       Target aarch64-unknown-linux-ohos (arm64-v8a, default)
  --sim          Target x86_64-unknown-linux-ohos (x86_64 simulator)
  --debug        Build with Cargo debug profile
  --release      Build with Cargo release profile (default)
  --skip-hvigor  Build Rust .so library only, skipping hvigorw HAP/HAR assembly
  -h, --help     Show this help message
EOF
}

for arg in "$@"; do
  case "$arg" in
    --hap) TARGET_MODE="hap" ;;
    --har) TARGET_MODE="har" ;;
    --all) TARGET_MODE="all" ;;
    --device)
      TARGET_ARCH="arm64-v8a"
      RUST_TARGET="aarch64-unknown-linux-ohos"
      ;;
    --sim)
      TARGET_ARCH="x86_64"
      RUST_TARGET="x86_64-unknown-linux-ohos"
      ;;
    --debug)
      PROFILE="debug"
      CARGO_PROFILE_FLAG=""
      ;;
    --release)
      PROFILE="release"
      CARGO_PROFILE_FLAG="--release"
      ;;
    --skip-hvigor) SKIP_HVIGOR=1 ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      usage >&2
      exit 2
      ;;
  esac
done

cd "$ROOT_DIR"

echo "==> Auditing zero-winit, zero-Web-DOM, and six-platform slice purity for ironside-ui..."
FORBIDDEN_RE='\b(winit|web-sys|wasm-bindgen|wasm-bindgen-futures|js-sys|wry|webkit2gtk|webview2-com|tauri-runtime-wry|ironside-render-software|ironside-render-terminal|ironside-plugins|ironside-protocol|ironside-devtools|ironside-debug)\b'
OHOS_FEATURES="${IRONSIDE_OHOS_FEATURES:-bitmap,mobile-bridge,flagship}"
TREE_OUTPUT="$(cargo tree -p ironside-ui --no-default-features --features "$OHOS_FEATURES" --edges normal --locked)"
if grep -Eiq "$FORBIDDEN_RE" <<< "$TREE_OUTPUT"; then
  echo "[ERROR] Forbidden desktop/Web DOM/cross-platform dependency detected in HarmonyOS feature set ($OHOS_FEATURES)!" >&2
  grep -Ei "$FORBIDDEN_RE" <<< "$TREE_OUTPUT" >&2
  exit 1
fi

echo "==> Checking local OpenHarmony / DevEco NDK toolchain..."
if [[ -z "${OHOS_NDK_HOME:-}" || ! -d "${OHOS_NDK_HOME}" ]]; then
  echo "[ERROR] OHOS_NDK_HOME is not set or does not exist." >&2
  echo "        Install DevEco Studio / OpenHarmony SDK (API 12+), then export OHOS_NDK_HOME=/path/to/native." >&2
  exit 1
fi

if ! command -v rustup >/dev/null 2>&1; then
  echo "[ERROR] rustup is required for HarmonyOS cross-compilation." >&2
  exit 1
fi

if ! rustup target list --installed | grep -qx "$RUST_TARGET"; then
  echo "==> Installing missing Rust target: $RUST_TARGET"
  rustup target add "$RUST_TARGET"
fi

echo "==> Building ironside-ui ($PROFILE) for HarmonyOS ($RUST_TARGET, zero winit / zero Web DOM, features=$OHOS_FEATURES)..."
if [[ -n "$CARGO_PROFILE_FLAG" ]]; then
  cargo build -p ironside-ui "$CARGO_PROFILE_FLAG" --target "$RUST_TARGET" --no-default-features --features "$OHOS_FEATURES" --locked
else
  cargo build -p ironside-ui --target "$RUST_TARGET" --no-default-features --features "$OHOS_FEATURES" --locked
fi

mkdir -p "$LIBS_DIR/$TARGET_ARCH"
cp "$ROOT_DIR/target/$RUST_TARGET/$PROFILE/libironside_ui.so" "$LIBS_DIR/$TARGET_ARCH/libironside_ui.so"
echo "==> Staged native library: $LIBS_DIR/$TARGET_ARCH/libironside_ui.so"

if [[ "$SKIP_HVIGOR" -eq 1 ]]; then
  echo "==> Skipping hvigorw HAP/HAR assembly (--skip-hvigor)."
  exit 0
fi

HVIGOR_BIN=""
if [[ -x "$OHOS_DIR/hvigorw" ]]; then
  HVIGOR_BIN="$OHOS_DIR/hvigorw"
elif command -v hvigorw >/dev/null 2>&1; then
  HVIGOR_BIN="$(command -v hvigorw)"
fi

if [[ -z "$HVIGOR_BIN" ]]; then
  echo "[ERROR] hvigorw not found. Install DevEco Studio command-line tools or pass --skip-hvigor." >&2
  exit 1
fi

cd "$OHOS_DIR"
case "$TARGET_MODE" in
  har) "$HVIGOR_BIN" assembleHar --mode module -p module=ironside@default -p buildMode="$PROFILE" ;;
  hap) "$HVIGOR_BIN" assembleHap --mode module -p module=entry@default -p buildMode="$PROFILE" ;;
  all)
    "$HVIGOR_BIN" assembleHar --mode module -p module=ironside@default -p buildMode="$PROFILE"
    "$HVIGOR_BIN" assembleHap --mode module -p module=entry@default -p buildMode="$PROFILE"
    ;;
esac
echo "==> HarmonyOS build completed ($TARGET_MODE, $PROFILE)."
