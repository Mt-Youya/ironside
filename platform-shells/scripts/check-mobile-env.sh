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
           Swift/JNI/N-API call-site arity parity, C11 strict syntax check, <=500-line Rust audit,
           <=600-line non-Rust embedder audit, generic embedder decoupling guard,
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
TMP_DIRS=()

cleanup_tmp_dirs() {
  if [[ ${#TMP_DIRS[@]} -gt 0 ]]; then
    for d in "${TMP_DIRS[@]}"; do
      if [[ -n "$d" && -d "$d" ]]; then
        rm -rf "$d"
      fi
    done
  fi
}
trap cleanup_tmp_dirs EXIT INT TERM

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
    "platform-shells/ios/IronsideOsCapabilities.swift" \
    "platform-shells/ios/IronsideOsCapabilitiesSecurity.swift" \
    "platform-shells/ios/IronsideOsCapabilitiesSharing.swift" \
    "platform-shells/ios/IronsideOsCapabilitiesDevice.swift" \
    "platform-shells/ios/IronsideNativeIslandHost.swift" \
    "platform-shells/ios/App/IronsideAppDelegate.swift" \
    "platform-shells/ios/App/IronsideGlassTabBar.swift" \
    "platform-shells/android/jni/ironside_jni.c" \
    "platform-shells/android/jni/ironside_jni_codec_input.c" \
    "platform-shells/android/ironside-shell/src/main/cpp/ironside_control_jni_gen.c" \
    "platform-shells/harmonyos/napi/ironside_napi.c" \
    "platform-shells/harmonyos/napi/ironside_napi_os_cap.c" \
    "platform-shells/harmonyos/napi/ironside_napi_surface.c" \
    "platform-shells/harmonyos/napi/ironside_napi_arkui_node.c" \
    "platform-shells/harmonyos/napi/ironside_napi_arkui_node_ops.c" \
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
        "IronsideOsCapabilityHandlerFn": "Option<IronsideOsCapabilityHandlerFn>",
        "IronsideHostStringFreeFn": "Option<IronsideHostStringFreeFn>",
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
    for rs_file in sorted(directory.rglob("*.rs")):
        # `preview_client.rs` is strictly gated behind `--features preview-client` and excluded
        # from the stable production `IronsideBridge.h` ABI (ADR-0042).
        if rs_file.name in ("tests.rs", "preview_client.rs"):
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
call_pattern = re.compile(r"\b(ironside_(?:app_[a-z0-9_]+|string_free|register_font_bytes))\s*\(")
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

# 2. C11 header syntax & Android JNI / HarmonyOS N-API compile + link verification when `cc` is available
if command -v cc >/dev/null 2>&1; then
  if cc -x c -fsyntax-only -std=c11 -Wall -Wextra -Werror "$HEADER_FILE" >/dev/null 2>&1; then
    report_pass "C11 header syntax check: $HEADER_FILE (-x c -std=c11 -Wall -Wextra -Werror)"
  else
    report_fail "C11 header syntax check failed: $HEADER_FILE"
    cc -x c -fsyntax-only -std=c11 -Wall -Wextra -Werror "$HEADER_FILE" || true
  fi

  if ! command -v python3 >/dev/null 2>&1; then
    report_fail "python3 is required to generate C11 FFI stub link check"
  else
    C_LINK_TMP="$(mktemp -d)"
    TMP_DIRS+=("$C_LINK_TMP")
    mkdir -p \
      "$C_LINK_TMP/android_inc/android" \
      "$C_LINK_TMP/ohos_inc/napi" \
      "$C_LINK_TMP/ohos_inc/ace/xcomponent" \
      "$C_LINK_TMP/ohos_arkui_inc/arkui" \
      "$C_LINK_TMP/ohos_arkui_inc/ace/xcomponent" \
      "$C_LINK_TMP/ohos_arkui_inc/multimedia/image_framework/image"

    cat > "$C_LINK_TMP/android_inc/android/log.h" <<'EOF'
#ifndef IRONSIDE_STUB_ANDROID_LOG_H
#define IRONSIDE_STUB_ANDROID_LOG_H
enum { ANDROID_LOG_ERROR = 6 };
int __android_log_print(int prio, const char *tag, const char *fmt, ...);
#endif
EOF

    cat > "$C_LINK_TMP/android_inc/android/native_window.h" <<'EOF'
#ifndef IRONSIDE_STUB_ANDROID_NATIVE_WINDOW_H
#define IRONSIDE_STUB_ANDROID_NATIVE_WINDOW_H
typedef struct ANativeWindow ANativeWindow;
void ANativeWindow_release(ANativeWindow *window);
#endif
EOF

    cat > "$C_LINK_TMP/android_inc/jni.h" <<'EOF'
#ifndef IRONSIDE_STUB_JNI_H
#define IRONSIDE_STUB_JNI_H
#include <stddef.h>
#include <stdint.h>

#define JNIEXPORT
#define JNICALL
#define JNI_FALSE 0
#define JNI_TRUE 1
#define JNI_OK 0
#define JNI_EDETACHED (-2)
#define JNI_VERSION_1_6 0x00010006
#define JNI_ABORT 2

typedef uint8_t jboolean;
typedef int8_t jbyte;
typedef uint16_t jchar;
typedef int32_t jint;
typedef int64_t jlong;
typedef float jfloat;
typedef jint jsize;

typedef void *jobject;
typedef jobject jclass;
typedef jobject jstring;
typedef jobject jarray;
typedef jarray jbyteArray;
typedef jarray jfloatArray;
typedef struct _jmethodID *jmethodID;

struct JNINativeInterface;
struct JNIInvokeInterface;
typedef const struct JNINativeInterface *JNIEnv;
typedef const struct JNIInvokeInterface *JavaVM;

struct JNINativeInterface {
    jstring (*NewString)(JNIEnv *env, const jchar *unicodeChars, jsize len);
    jsize (*GetStringLength)(JNIEnv *env, jstring str);
    const jchar *(*GetStringChars)(JNIEnv *env, jstring str, jboolean *isCopy);
    void (*ReleaseStringChars)(JNIEnv *env, jstring str, const jchar *chars);
    void (*CallVoidMethod)(JNIEnv *env, jobject obj, jmethodID methodID, ...);
    jobject (*CallObjectMethod)(JNIEnv *env, jobject obj, jmethodID methodID, ...);
    jboolean (*ExceptionCheck)(JNIEnv *env);
    void (*ExceptionClear)(JNIEnv *env);
    void (*DeleteGlobalRef)(JNIEnv *env, jobject globalRef);
    jint (*GetJavaVM)(JNIEnv *env, JavaVM **vm);
    jclass (*GetObjectClass)(JNIEnv *env, jobject obj);
    jmethodID (*GetMethodID)(JNIEnv *env, jclass clazz, const char *name, const char *sig);
    void (*DeleteLocalRef)(JNIEnv *env, jobject localRef);
    jobject (*NewGlobalRef)(JNIEnv *env, jobject obj);
    jfloatArray (*NewFloatArray)(JNIEnv *env, jsize length);
    void (*SetFloatArrayRegion)(JNIEnv *env, jfloatArray array, jsize start, jsize len, const jfloat *buf);
    jsize (*GetArrayLength)(JNIEnv *env, jarray array);
    jbyte *(*GetByteArrayElements)(JNIEnv *env, jbyteArray array, jboolean *isCopy);
    void (*ReleaseByteArrayElements)(JNIEnv *env, jbyteArray array, jbyte *elems, jint mode);
};

struct JNIInvokeInterface {
    jint (*GetEnv)(JavaVM *vm, void **penv, jint version);
    jint (*AttachCurrentThread)(JavaVM *vm, JNIEnv **p_env, void *thr_args);
    jint (*DetachCurrentThread)(JavaVM *vm);
};
#endif
EOF

    cat > "$C_LINK_TMP/android_inc/android/native_window_jni.h" <<'EOF'
#ifndef IRONSIDE_STUB_ANDROID_NATIVE_WINDOW_JNI_H
#define IRONSIDE_STUB_ANDROID_NATIVE_WINDOW_JNI_H
#include <android/native_window.h>
#include <jni.h>
ANativeWindow *ANativeWindow_fromSurface(JNIEnv *env, jobject surface);
#endif
EOF

    cat > "$C_LINK_TMP/ohos_inc/napi/native_api.h" <<'EOF'
#ifndef IRONSIDE_STUB_NAPI_NATIVE_API_H
#define IRONSIDE_STUB_NAPI_NATIVE_API_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define NAPI_AUTO_LENGTH ((size_t)-1)

typedef struct napi_env__ *napi_env;
typedef struct napi_value__ *napi_value;
typedef struct napi_ref__ *napi_ref;
typedef struct napi_handle_scope__ *napi_handle_scope;
typedef struct napi_callback_info__ *napi_callback_info;
typedef struct napi_threadsafe_function__ *napi_threadsafe_function;

typedef enum {
    napi_undefined = 0,
    napi_null = 1,
    napi_boolean = 2,
    napi_number = 3,
    napi_string = 4,
    napi_symbol = 5,
    napi_object = 6,
    napi_function = 7,
    napi_external = 8
} napi_valuetype;

typedef enum {
    napi_ok = 0,
    napi_invalid_arg = 1
} napi_status;

typedef enum {
    napi_default = 0
} napi_property_attributes;

typedef enum {
    napi_tsfn_nonblocking = 0,
    napi_tsfn_blocking = 1
} napi_threadsafe_function_call_mode;

typedef enum {
    napi_tsfn_release = 0,
    napi_tsfn_abort = 1
} napi_threadsafe_function_release_mode;

typedef napi_value (*napi_callback)(napi_env env, napi_callback_info info);
typedef void (*napi_finalize)(napi_env env, void *finalize_data, void *finalize_hint);
typedef void (*napi_threadsafe_function_call_js)(napi_env env, napi_value js_callback, void *context, void *data);

typedef struct {
    const char *utf8name;
    napi_value name;
    napi_callback method;
    napi_callback getter;
    napi_callback setter;
    napi_value value;
    napi_property_attributes attributes;
    void *data;
} napi_property_descriptor;

typedef napi_value (*napi_addon_register_func)(napi_env env, napi_value exports);

typedef struct napi_module {
    int nm_version;
    unsigned int nm_flags;
    const char *nm_filename;
    napi_addon_register_func nm_register_func;
    const char *nm_modname;
    void *nm_priv;
    void *reserved[4];
} napi_module;

napi_status napi_create_int32(napi_env env, int32_t value, napi_value *result);
napi_status napi_create_int64(napi_env env, int64_t value, napi_value *result);
napi_status napi_create_double(napi_env env, double value, napi_value *result);
napi_status napi_create_string_utf8(napi_env env, const char *str, size_t length, napi_value *result);
napi_status napi_create_object(napi_env env, napi_value *result);
napi_status napi_get_undefined(napi_env env, napi_value *result);
napi_status napi_get_null(napi_env env, napi_value *result);
napi_status napi_get_boolean(napi_env env, bool value, napi_value *result);
napi_status napi_get_value_int32(napi_env env, napi_value value, int32_t *result);
napi_status napi_get_value_int64(napi_env env, napi_value value, int64_t *result);
napi_status napi_get_value_double(napi_env env, napi_value value, double *result);
napi_status napi_get_value_bool(napi_env env, napi_value value, bool *result);
napi_status napi_get_value_string_utf8(napi_env env, napi_value value, char *buf, size_t bufsize, size_t *result);
napi_status napi_get_arraybuffer_info(napi_env env, napi_value arraybuffer, void **data, size_t *byte_length);
napi_status napi_get_cb_info(napi_env env, napi_callback_info cbinfo, size_t *argc, napi_value *argv, napi_value *this_arg, void **data);
napi_status napi_call_function(napi_env env, napi_value recv, napi_value func, size_t argc, const napi_value *argv, napi_value *result);
napi_status napi_create_threadsafe_function(
    napi_env env,
    napi_value func,
    napi_value async_resource,
    napi_value async_resource_name,
    size_t max_queue_size,
    size_t initial_thread_count,
    void *thread_finalize_data,
    napi_finalize thread_finalize_cb,
    void *context,
    napi_threadsafe_function_call_js call_js_cb,
    napi_threadsafe_function *result
);
napi_status napi_call_threadsafe_function(napi_threadsafe_function func, void *data, napi_threadsafe_function_call_mode is_blocking);
napi_status napi_release_threadsafe_function(napi_threadsafe_function func, napi_threadsafe_function_release_mode mode);
napi_status napi_get_named_property(napi_env env, napi_value object, const char *utf8name, napi_value *result);
napi_status napi_set_named_property(napi_env env, napi_value object, const char *utf8name, napi_value value);
napi_status napi_unwrap(napi_env env, napi_value js_object, void **result);
napi_status napi_define_properties(napi_env env, napi_value object, size_t property_count, const napi_property_descriptor *properties);
napi_status napi_create_reference(napi_env env, napi_value value, uint32_t initial_refcount, napi_ref *result);
napi_status napi_delete_reference(napi_env env, napi_ref ref);
napi_status napi_get_reference_value(napi_env env, napi_ref ref, napi_value *result);
napi_status napi_open_handle_scope(napi_env env, napi_handle_scope *result);
napi_status napi_close_handle_scope(napi_env env, napi_handle_scope scope);
napi_status napi_typeof(napi_env env, napi_value value, napi_valuetype *result);
napi_status napi_is_exception_pending(napi_env env, bool *result);
napi_status napi_get_and_clear_last_exception(napi_env env, napi_value *result);
void napi_module_register(napi_module *mod);
#endif
EOF

    cat > "$C_LINK_TMP/ohos_inc/ace/xcomponent/native_interface_xcomponent.h" <<'EOF'
#ifndef IRONSIDE_STUB_OH_NATIVE_XCOMPONENT_H
#define IRONSIDE_STUB_OH_NATIVE_XCOMPONENT_H
#include <stdbool.h>
#include <stdint.h>

#define OH_NATIVE_XCOMPONENT_OBJ "__NATIVE_XCOMPONENT_OBJ__"
#define OH_MAX_TOUCH_POINTS_NUMBER 10

enum {
    OH_NATIVEXCOMPONENT_RESULT_SUCCESS = 0
};

typedef struct OH_NativeXComponent OH_NativeXComponent;

typedef struct OH_NativeXComponent_TouchPoint {
    int32_t id;
    float screenX;
    float screenY;
    float x;
    float y;
    int32_t type;
    double size;
    float force;
    int64_t timeStamp;
    bool isPressed;
} OH_NativeXComponent_TouchPoint;

typedef struct OH_NativeXComponent_TouchEvent {
    int32_t id;
    float screenX;
    float screenY;
    float x;
    float y;
    int32_t type;
    double size;
    float force;
    int64_t deviceId;
    int64_t timeStamp;
    OH_NativeXComponent_TouchPoint touchPoints[OH_MAX_TOUCH_POINTS_NUMBER];
    uint32_t numPoints;
} OH_NativeXComponent_TouchEvent;

typedef struct OH_NativeXComponent_Callback {
    void (*OnSurfaceCreated)(OH_NativeXComponent *component, void *window);
    void (*OnSurfaceChanged)(OH_NativeXComponent *component, void *window);
    void (*OnSurfaceDestroyed)(OH_NativeXComponent *component, void *window);
    void (*DispatchTouchEvent)(OH_NativeXComponent *component, void *window);
} OH_NativeXComponent_Callback;

int32_t OH_NativeXComponent_GetXComponentSize(OH_NativeXComponent *component, const void *window, uint64_t *width, uint64_t *height);
int32_t OH_NativeXComponent_GetXComponentOffset(OH_NativeXComponent *component, const void *window, double *x, double *y);
int32_t OH_NativeXComponent_GetTouchEvent(OH_NativeXComponent *component, const void *window, OH_NativeXComponent_TouchEvent *touchEvent);
int32_t OH_NativeXComponent_RegisterCallback(OH_NativeXComponent *component, OH_NativeXComponent_Callback *callback);
#endif
EOF

    cat > "$C_LINK_TMP/ohos_arkui_inc/deviceinfo.h" <<'EOF'
#ifndef IRONSIDE_STUB_DEVICEINFO_H
#define IRONSIDE_STUB_DEVICEINFO_H
int OH_GetSdkApiVersion(void);
#endif
EOF

    cat > "$C_LINK_TMP/ohos_arkui_inc/multimedia/image_framework/image/pixelmap_native.h" <<'EOF'
#ifndef IRONSIDE_STUB_OH_PIXELMAP_NATIVE_H
#define IRONSIDE_STUB_OH_PIXELMAP_NATIVE_H
typedef struct OH_PixelmapNative OH_PixelmapNative;
#endif
EOF

    cat > "$C_LINK_TMP/ohos_arkui_inc/arkui/native_interface.h" <<'EOF'
#ifndef IRONSIDE_STUB_ARKUI_NATIVE_INTERFACE_H
#define IRONSIDE_STUB_ARKUI_NATIVE_INTERFACE_H
#include <stdint.h>

typedef enum {
    ARKUI_NATIVE_NODE = 0
} ArkUI_NativeAPIVariantKind;

void *OH_ArkUI_QueryModuleInterfaceByName(ArkUI_NativeAPIVariantKind type, const char *structName);
#endif
EOF

    cat > "$C_LINK_TMP/ohos_arkui_inc/arkui/native_node.h" <<'EOF'
#ifndef IRONSIDE_STUB_ARKUI_NATIVE_NODE_H
#define IRONSIDE_STUB_ARKUI_NATIVE_NODE_H
#include <stdint.h>

typedef struct ArkUI_NodeContent *ArkUI_NodeContentHandle;
typedef struct ArkUI_Node *ArkUI_NodeHandle;
typedef struct ArkUI_NodeEvent ArkUI_NodeEvent;
typedef struct ArkUI_NodeContentEvent ArkUI_NodeContentEvent;
typedef void (*ArkUI_NodeContentCallback)(ArkUI_NodeContentEvent *event);

typedef union {
    float f32;
    int32_t i32;
    uint32_t u32;
} ArkUI_NumberValue;

typedef struct {
    const ArkUI_NumberValue *value;
    int32_t size;
    const char *string;
    void *object;
} ArkUI_AttributeItem;

typedef struct {
    int32_t width;
    int32_t height;
} ArkUI_IntSize;

typedef enum {
    ARKUI_NODE_COLUMN = 1,
    ARKUI_NODE_XCOMPONENT = 2
} ArkUI_NodeType;

typedef enum {
    NODE_WIDTH = 0,
    NODE_HEIGHT,
    NODE_WIDTH_PERCENT,
    NODE_HEIGHT_PERCENT,
    NODE_CLIP,
    NODE_ID,
    NODE_XCOMPONENT_ID,
    NODE_FOCUSABLE,
    NODE_FOCUS_ON_TOUCH,
    NODE_ACCESSIBILITY_TEXT,
    NODE_ACCESSIBILITY_DESCRIPTION,
    NODE_ACCESSIBILITY_MODE
} ArkUI_NodeAttributeType;

typedef enum {
    ARKUI_ACCESSIBILITY_MODE_AUTO = 0,
    ARKUI_ACCESSIBILITY_MODE_ENABLED = 1,
    ARKUI_ACCESSIBILITY_MODE_DISABLED = 2,
    ARKUI_ACCESSIBILITY_MODE_DISABLED_FOR_DESCENDANTS = 3
} ArkUI_AccessibilityMode;

typedef enum {
    NODE_ON_FOCUS = 1,
    NODE_ON_BLUR = 2,
    NODE_ON_SIZE_CHANGE = 30
} ArkUI_NodeEventType;

typedef enum {
    NODE_CONTENT_EVENT_ON_ATTACH_TO_WINDOW = 0,
    NODE_CONTENT_EVENT_ON_DETACH_FROM_WINDOW = 1
} ArkUI_NodeContentEventType;

typedef struct {
    ArkUI_NodeHandle (*createNode)(ArkUI_NodeType type);
    void (*disposeNode)(ArkUI_NodeHandle node);
    int32_t (*addChild)(ArkUI_NodeHandle parent, ArkUI_NodeHandle child);
    int32_t (*setAttribute)(ArkUI_NodeHandle node, ArkUI_NodeAttributeType attribute, const ArkUI_AttributeItem *item);
    const ArkUI_AttributeItem *(*getAttribute)(ArkUI_NodeHandle node, ArkUI_NodeAttributeType attribute);
    int32_t (*registerNodeEvent)(ArkUI_NodeHandle node, ArkUI_NodeEventType eventType, int32_t targetId, void *userData);
    void (*unregisterNodeEvent)(ArkUI_NodeHandle node, ArkUI_NodeEventType eventType);
    int32_t (*addNodeEventReceiver)(ArkUI_NodeHandle node, void (*eventReceiver)(ArkUI_NodeEvent *event));
    int32_t (*removeNodeEventReceiver)(ArkUI_NodeHandle node, void (*eventReceiver)(ArkUI_NodeEvent *event));
} ArkUI_NativeNodeAPI_1;

ArkUI_NodeEventType OH_ArkUI_NodeEvent_GetEventType(ArkUI_NodeEvent *event);
int32_t OH_ArkUI_NodeContent_RegisterCallback(ArkUI_NodeContentHandle content, ArkUI_NodeContentCallback callback);
ArkUI_NodeContentEventType OH_ArkUI_NodeContentEvent_GetEventType(ArkUI_NodeContentEvent *event);
ArkUI_NodeContentHandle OH_ArkUI_NodeContentEvent_GetNodeContentHandle(ArkUI_NodeContentEvent *event);
int32_t OH_ArkUI_NodeContent_AddNode(ArkUI_NodeContentHandle content, ArkUI_NodeHandle node);
int32_t OH_ArkUI_NodeContent_RemoveNode(ArkUI_NodeContentHandle content, ArkUI_NodeHandle node);
int32_t OH_ArkUI_NodeUtils_GetLayoutSize(ArkUI_NodeHandle node, ArkUI_IntSize *size);
#endif
EOF

    cat > "$C_LINK_TMP/ohos_arkui_inc/arkui/native_node_napi.h" <<'EOF'
#ifndef IRONSIDE_STUB_ARKUI_NATIVE_NODE_NAPI_H
#define IRONSIDE_STUB_ARKUI_NATIVE_NODE_NAPI_H
#include <arkui/native_node.h>
#include <napi/native_api.h>

int32_t OH_ArkUI_GetNodeContentFromNapiValue(napi_env env, napi_value value, ArkUI_NodeContentHandle *content);
#endif
EOF

    cat > "$C_LINK_TMP/ohos_arkui_inc/ace/xcomponent/native_interface_xcomponent.h" <<'EOF'
#ifndef IRONSIDE_STUB_OH_NATIVE_XCOMPONENT_ARKUI_H
#define IRONSIDE_STUB_OH_NATIVE_XCOMPONENT_ARKUI_H
#include <arkui/native_node.h>
#include <stdbool.h>
#include <stdint.h>

#define OH_NATIVE_XCOMPONENT_OBJ "__NATIVE_XCOMPONENT_OBJ__"
#define OH_MAX_TOUCH_POINTS_NUMBER 10

enum {
    OH_NATIVEXCOMPONENT_RESULT_SUCCESS = 0
};

typedef struct OH_NativeXComponent OH_NativeXComponent;
typedef struct NativeWindow OHNativeWindow;
typedef struct OH_ArkUI_SurfaceHolder OH_ArkUI_SurfaceHolder;
typedef struct OH_ArkUI_SurfaceCallback OH_ArkUI_SurfaceCallback;

typedef struct OH_NativeXComponent_TouchPoint {
    int32_t id;
    float screenX;
    float screenY;
    float x;
    float y;
    int32_t type;
    double size;
    float force;
    int64_t timeStamp;
    bool isPressed;
} OH_NativeXComponent_TouchPoint;

typedef struct OH_NativeXComponent_TouchEvent {
    int32_t id;
    float screenX;
    float screenY;
    float x;
    float y;
    int32_t type;
    double size;
    float force;
    int64_t deviceId;
    int64_t timeStamp;
    OH_NativeXComponent_TouchPoint touchPoints[OH_MAX_TOUCH_POINTS_NUMBER];
    uint32_t numPoints;
} OH_NativeXComponent_TouchEvent;

typedef struct OH_NativeXComponent_Callback {
    void (*OnSurfaceCreated)(OH_NativeXComponent *component, void *window);
    void (*OnSurfaceChanged)(OH_NativeXComponent *component, void *window);
    void (*OnSurfaceDestroyed)(OH_NativeXComponent *component, void *window);
    void (*DispatchTouchEvent)(OH_NativeXComponent *component, void *window);
} OH_NativeXComponent_Callback;

int32_t OH_NativeXComponent_GetXComponentSize(OH_NativeXComponent *component, const void *window, uint64_t *width, uint64_t *height);
int32_t OH_NativeXComponent_GetXComponentOffset(OH_NativeXComponent *component, const void *window, double *x, double *y);
int32_t OH_NativeXComponent_GetTouchEvent(OH_NativeXComponent *component, const void *window, OH_NativeXComponent_TouchEvent *touchEvent);
int32_t OH_NativeXComponent_RegisterCallback(OH_NativeXComponent *component, OH_NativeXComponent_Callback *callback);

OH_ArkUI_SurfaceHolder *OH_ArkUI_SurfaceHolder_Create(ArkUI_NodeHandle node);
void OH_ArkUI_SurfaceHolder_Dispose(OH_ArkUI_SurfaceHolder *surfaceHolder);
OH_ArkUI_SurfaceCallback *OH_ArkUI_SurfaceCallback_Create(void);
void OH_ArkUI_SurfaceCallback_Dispose(OH_ArkUI_SurfaceCallback *callback);
void OH_ArkUI_SurfaceCallback_SetSurfaceCreatedEvent(
    OH_ArkUI_SurfaceCallback *callback,
    void (*onSurfaceCreated)(OH_ArkUI_SurfaceHolder *surfaceHolder)
);
void OH_ArkUI_SurfaceCallback_SetSurfaceChangedEvent(
    OH_ArkUI_SurfaceCallback *callback,
    void (*onSurfaceChanged)(OH_ArkUI_SurfaceHolder *surfaceHolder, uint64_t width, uint64_t height)
);
void OH_ArkUI_SurfaceCallback_SetSurfaceDestroyedEvent(
    OH_ArkUI_SurfaceCallback *callback,
    void (*onSurfaceDestroyed)(OH_ArkUI_SurfaceHolder *surfaceHolder)
);
int32_t OH_ArkUI_SurfaceHolder_AddSurfaceCallback(
    OH_ArkUI_SurfaceHolder *surfaceHolder,
    OH_ArkUI_SurfaceCallback *callback
);
int32_t OH_ArkUI_SurfaceHolder_RemoveSurfaceCallback(
    OH_ArkUI_SurfaceHolder *surfaceHolder,
    OH_ArkUI_SurfaceCallback *callback
);
OHNativeWindow *OH_ArkUI_XComponent_GetNativeWindow(OH_ArkUI_SurfaceHolder *surfaceHolder);
#endif
EOF

    python3 - "$HEADER_FILE" "$C_LINK_TMP/ffi_stubs.c" <<'PYEOF'
import pathlib
import re
import sys

header_path = pathlib.Path(sys.argv[1])
out_path = pathlib.Path(sys.argv[2])

raw = header_path.read_text(encoding="utf-8")
raw = re.sub(r"/\*.*?\*/", "", raw, flags=re.S)
raw = re.sub(r"//[^\n]*", "", raw)
lines = [
    line for line in raw.splitlines()
    if not line.lstrip().startswith("#") and 'extern "C"' not in line
]
cleaned = "\n".join(lines)
cleaned = re.sub(r"\bIRONSIDE_COUNTED_BY\s*\([^)]*\)", "", cleaned)

pattern = re.compile(
    r"([A-Za-z_][A-Za-z0-9_\s\*]*?)\b(ironside_[a-z0-9_]+)\s*\(([^)]*)\)\s*;",
    re.S,
)

chunks = [
    '#include <stddef.h>',
    '#include <stdint.h>',
    '#include "IronsideBridge.h"',
    '',
]

count = 0
for m in pattern.finditer(cleaned):
    ret_raw = re.sub(r"\s+", " ", m.group(1).strip())
    if ret_raw.startswith("typedef"):
        continue
    name = m.group(2)
    params_raw = re.sub(r"\s+", " ", m.group(3).strip())
    param_names = []
    if params_raw and params_raw != "void":
        for p in params_raw.split(","):
            pm = re.match(r"^(.*?)([A-Za-z_][A-Za-z0-9_]*)$", p.strip())
            if not pm:
                raise SystemExit(f"Cannot parse C parameter '{p}' in {name}")
            param_names.append(pm.group(2))
    sig_params = params_raw if params_raw else "void"
    body_lines = [f"    (void){pn};" for pn in param_names]
    if ret_raw == "void":
        pass
    elif "*" in ret_raw:
        body_lines.append("    return NULL;")
    elif ret_raw == "float":
        body_lines.append("    return 0.0f;")
    else:
        body_lines.append("    return 0;")
    body = "\n".join(body_lines)
    chunks.append(f"{ret_raw} {name}({sig_params}) {{\n{body}\n}}\n")
    count += 1

if count == 0:
    raise SystemExit("No ironside_* prototypes found while generating ffi_stubs.c")

out_path.write_text("\n".join(chunks), encoding="utf-8")
PYEOF

    cat > "$C_LINK_TMP/android_stubs.c" <<'EOF'
#include <android/log.h>
#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <jni.h>
#include <stddef.h>

#include "ironside_jni_internal.h"

int __android_log_print(int prio, const char *tag, const char *fmt, ...) {
    (void)prio;
    (void)tag;
    (void)fmt;
    return 0;
}

void ANativeWindow_release(ANativeWindow *window) {
    (void)window;
}

ANativeWindow *ANativeWindow_fromSurface(JNIEnv *env, jobject surface) {
    (void)env;
    (void)surface;
    return NULL;
}

static IronsideJniContext *(*volatile g_ref_ctx)(jlong) = ironside_jni_ctx_from_handle;
static jlong (*volatile g_ref_wrap)(IronsideAppHandle *) = ironside_jni_wrap_app_handle;
static uint8_t *(*volatile g_ref_j2u)(JNIEnv *, jstring, size_t *) = ironside_jni_jstring_to_utf8;
static jstring (*volatile g_ref_u2j)(JNIEnv *, const char *) = ironside_jni_utf8_to_jstring;

int main(void) {
    return (g_ref_ctx != NULL && g_ref_wrap != NULL && g_ref_j2u != NULL && g_ref_u2j != NULL)
        ? 0
        : 1;
}
EOF

    cat > "$C_LINK_TMP/ohos_stubs.c" <<'EOF'
#include <ace/xcomponent/native_interface_xcomponent.h>
#include <napi/native_api.h>
#include <stddef.h>

#include "ironside_napi_internal.h"

napi_status napi_create_int32(napi_env env, int32_t value, napi_value *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_create_int64(napi_env env, int64_t value, napi_value *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_create_double(napi_env env, double value, napi_value *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_create_string_utf8(napi_env env, const char *str, size_t length, napi_value *result) {
    (void)env; (void)str; (void)length; (void)result; return napi_ok;
}
napi_status napi_create_object(napi_env env, napi_value *result) {
    (void)env; (void)result; return napi_ok;
}
napi_status napi_get_undefined(napi_env env, napi_value *result) {
    (void)env; (void)result; return napi_ok;
}
napi_status napi_get_null(napi_env env, napi_value *result) {
    (void)env; (void)result; return napi_ok;
}
napi_status napi_get_boolean(napi_env env, bool value, napi_value *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_get_value_int32(napi_env env, napi_value value, int32_t *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_get_value_int64(napi_env env, napi_value value, int64_t *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_get_value_double(napi_env env, napi_value value, double *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_get_value_bool(napi_env env, napi_value value, bool *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_get_value_string_utf8(napi_env env, napi_value value, char *buf, size_t bufsize, size_t *result) {
    (void)env; (void)value; (void)buf; (void)bufsize; (void)result; return napi_ok;
}
napi_status napi_get_arraybuffer_info(napi_env env, napi_value arraybuffer, void **data, size_t *byte_length) {
    (void)env; (void)arraybuffer; (void)data; (void)byte_length; return napi_ok;
}
napi_status napi_get_cb_info(napi_env env, napi_callback_info cbinfo, size_t *argc, napi_value *argv, napi_value *this_arg, void **data) {
    (void)env; (void)cbinfo; (void)argc; (void)argv; (void)this_arg; (void)data; return napi_ok;
}
napi_status napi_call_function(napi_env env, napi_value recv, napi_value func, size_t argc, const napi_value *argv, napi_value *result) {
    (void)env; (void)recv; (void)func; (void)argc; (void)argv; (void)result; return napi_ok;
}
napi_status napi_create_threadsafe_function(
    napi_env env,
    napi_value func,
    napi_value async_resource,
    napi_value async_resource_name,
    size_t max_queue_size,
    size_t initial_thread_count,
    void *thread_finalize_data,
    napi_finalize thread_finalize_cb,
    void *context,
    napi_threadsafe_function_call_js call_js_cb,
    napi_threadsafe_function *result
) {
    (void)env; (void)func; (void)async_resource; (void)async_resource_name;
    (void)max_queue_size; (void)initial_thread_count; (void)thread_finalize_data;
    (void)thread_finalize_cb; (void)context; (void)call_js_cb; (void)result;
    return napi_ok;
}
napi_status napi_call_threadsafe_function(napi_threadsafe_function func, void *data, napi_threadsafe_function_call_mode is_blocking) {
    (void)func; (void)data; (void)is_blocking; return napi_ok;
}
napi_status napi_release_threadsafe_function(napi_threadsafe_function func, napi_threadsafe_function_release_mode mode) {
    (void)func; (void)mode; return napi_ok;
}
napi_status napi_get_named_property(napi_env env, napi_value object, const char *utf8name, napi_value *result) {
    (void)env; (void)object; (void)utf8name; (void)result; return napi_ok;
}
napi_status napi_set_named_property(napi_env env, napi_value object, const char *utf8name, napi_value value) {
    (void)env; (void)object; (void)utf8name; (void)value; return napi_ok;
}
napi_status napi_unwrap(napi_env env, napi_value js_object, void **result) {
    (void)env; (void)js_object; (void)result; return napi_ok;
}
napi_status napi_define_properties(napi_env env, napi_value object, size_t property_count, const napi_property_descriptor *properties) {
    (void)env; (void)object; (void)property_count; (void)properties; return napi_ok;
}
napi_status napi_create_reference(napi_env env, napi_value value, uint32_t initial_refcount, napi_ref *result) {
    (void)env; (void)value; (void)initial_refcount; (void)result; return napi_ok;
}
napi_status napi_delete_reference(napi_env env, napi_ref ref) {
    (void)env; (void)ref; return napi_ok;
}
napi_status napi_get_reference_value(napi_env env, napi_ref ref, napi_value *result) {
    (void)env; (void)ref; (void)result; return napi_ok;
}
napi_status napi_open_handle_scope(napi_env env, napi_handle_scope *result) {
    (void)env; (void)result; return napi_ok;
}
napi_status napi_close_handle_scope(napi_env env, napi_handle_scope scope) {
    (void)env; (void)scope; return napi_ok;
}
napi_status napi_typeof(napi_env env, napi_value value, napi_valuetype *result) {
    (void)env; (void)value; (void)result; return napi_ok;
}
napi_status napi_is_exception_pending(napi_env env, bool *result) {
    (void)env; (void)result; return napi_ok;
}
napi_status napi_get_and_clear_last_exception(napi_env env, napi_value *result) {
    (void)env; (void)result; return napi_ok;
}
void napi_module_register(napi_module *mod) {
    (void)mod;
}
int32_t OH_NativeXComponent_GetXComponentSize(OH_NativeXComponent *component, const void *window, uint64_t *width, uint64_t *height) {
    (void)component; (void)window; (void)width; (void)height; return OH_NATIVEXCOMPONENT_RESULT_SUCCESS;
}
int32_t OH_NativeXComponent_GetXComponentOffset(OH_NativeXComponent *component, const void *window, double *x, double *y) {
    (void)component; (void)window; (void)x; (void)y; return OH_NATIVEXCOMPONENT_RESULT_SUCCESS;
}
int32_t OH_NativeXComponent_GetTouchEvent(OH_NativeXComponent *component, const void *window, OH_NativeXComponent_TouchEvent *touchEvent) {
    (void)component; (void)window; (void)touchEvent; return OH_NATIVEXCOMPONENT_RESULT_SUCCESS;
}
int32_t OH_NativeXComponent_RegisterCallback(OH_NativeXComponent *component, OH_NativeXComponent_Callback *callback) {
    (void)component; (void)callback; return OH_NATIVEXCOMPONENT_RESULT_SUCCESS;
}

int ironside_stub_verify_base_refs(void);

int ironside_stub_verify_base_refs(void) {
    IronsideAppHandle *(*volatile ref_app)(void) = ironside_napi_app_handle;
    napi_value (*volatile ref_install)(napi_env, IronsideAppHandle *) = ironside_napi_install_app_handle;
    napi_value (*volatile ref_i32)(napi_env, int32_t) = ironside_napi_make_int32;
    napi_value (*volatile ref_i64)(napi_env, int64_t) = ironside_napi_make_int64;
    napi_value (*volatile ref_f64)(napi_env, double) = ironside_napi_make_double;
    char *(*volatile ref_utf8)(napi_env, napi_value, size_t *) = ironside_napi_read_utf8_arg;
    void (*volatile ref_reg)(napi_env, napi_value) = ironside_napi_register_control_plane;
    return (ref_app != NULL && ref_install != NULL && ref_i32 != NULL &&
            ref_i64 != NULL && ref_f64 != NULL && ref_utf8 != NULL &&
            ref_reg != NULL)
        ? 1
        : 0;
}

#ifndef IRONSIDE_STUB_NO_MAIN
int main(void) {
    if (!ironside_stub_verify_base_refs()) {
        return 1;
    }
    if (ironside_napi_arkui_capi_compiled() != 0 ||
        ironside_napi_runtime_api_version() != 0 ||
        ironside_napi_arkui_version_supported(18) != 0 ||
        ironside_napi_arkui_version_supported(26) != 0) {
        return 2;
    }
    return 0;
}
#endif
EOF

    cat > "$C_LINK_TMP/ohos_arkui_stubs.c" <<'EOF'
#include <ace/xcomponent/native_interface_xcomponent.h>
#include <arkui/native_interface.h>
#include <arkui/native_node.h>
#include <arkui/native_node_napi.h>
#include <deviceinfo.h>
#include <napi/native_api.h>
#include <stddef.h>

#include "ironside_napi_internal.h"

int OH_GetSdkApiVersion(void) {
    return 19;
}
void *OH_ArkUI_QueryModuleInterfaceByName(ArkUI_NativeAPIVariantKind type, const char *structName) {
    (void)type; (void)structName; return NULL;
}
int32_t OH_ArkUI_GetNodeContentFromNapiValue(napi_env env, napi_value value, ArkUI_NodeContentHandle *content) {
    (void)env; (void)value; (void)content; return 0;
}
ArkUI_NodeEventType OH_ArkUI_NodeEvent_GetEventType(ArkUI_NodeEvent *event) {
    (void)event; return NODE_ON_FOCUS;
}
int32_t OH_ArkUI_NodeContent_RegisterCallback(ArkUI_NodeContentHandle content, ArkUI_NodeContentCallback callback) {
    (void)content; (void)callback; return 0;
}
ArkUI_NodeContentEventType OH_ArkUI_NodeContentEvent_GetEventType(ArkUI_NodeContentEvent *event) {
    (void)event; return NODE_CONTENT_EVENT_ON_ATTACH_TO_WINDOW;
}
ArkUI_NodeContentHandle OH_ArkUI_NodeContentEvent_GetNodeContentHandle(ArkUI_NodeContentEvent *event) {
    (void)event; return NULL;
}
int32_t OH_ArkUI_NodeContent_AddNode(ArkUI_NodeContentHandle content, ArkUI_NodeHandle node) {
    (void)content; (void)node; return 0;
}
int32_t OH_ArkUI_NodeContent_RemoveNode(ArkUI_NodeContentHandle content, ArkUI_NodeHandle node) {
    (void)content; (void)node; return 0;
}
int32_t OH_ArkUI_NodeUtils_GetLayoutSize(ArkUI_NodeHandle node, ArkUI_IntSize *size) {
    (void)node; (void)size; return 0;
}
OH_ArkUI_SurfaceHolder *OH_ArkUI_SurfaceHolder_Create(ArkUI_NodeHandle node) {
    (void)node; return NULL;
}
void OH_ArkUI_SurfaceHolder_Dispose(OH_ArkUI_SurfaceHolder *surfaceHolder) {
    (void)surfaceHolder;
}
OH_ArkUI_SurfaceCallback *OH_ArkUI_SurfaceCallback_Create(void) {
    return NULL;
}
void OH_ArkUI_SurfaceCallback_Dispose(OH_ArkUI_SurfaceCallback *callback) {
    (void)callback;
}
void OH_ArkUI_SurfaceCallback_SetSurfaceCreatedEvent(
    OH_ArkUI_SurfaceCallback *callback,
    void (*onSurfaceCreated)(OH_ArkUI_SurfaceHolder *surfaceHolder)
) {
    (void)callback; (void)onSurfaceCreated;
}
void OH_ArkUI_SurfaceCallback_SetSurfaceChangedEvent(
    OH_ArkUI_SurfaceCallback *callback,
    void (*onSurfaceChanged)(OH_ArkUI_SurfaceHolder *surfaceHolder, uint64_t width, uint64_t height)
) {
    (void)callback; (void)onSurfaceChanged;
}
void OH_ArkUI_SurfaceCallback_SetSurfaceDestroyedEvent(
    OH_ArkUI_SurfaceCallback *callback,
    void (*onSurfaceDestroyed)(OH_ArkUI_SurfaceHolder *surfaceHolder)
) {
    (void)callback; (void)onSurfaceDestroyed;
}
int32_t OH_ArkUI_SurfaceHolder_AddSurfaceCallback(
    OH_ArkUI_SurfaceHolder *surfaceHolder,
    OH_ArkUI_SurfaceCallback *callback
) {
    (void)surfaceHolder; (void)callback; return 0;
}
int32_t OH_ArkUI_SurfaceHolder_RemoveSurfaceCallback(
    OH_ArkUI_SurfaceHolder *surfaceHolder,
    OH_ArkUI_SurfaceCallback *callback
) {
    (void)surfaceHolder; (void)callback; return 0;
}
OHNativeWindow *OH_ArkUI_XComponent_GetNativeWindow(OH_ArkUI_SurfaceHolder *surfaceHolder) {
    (void)surfaceHolder; return NULL;
}

extern int ironside_stub_verify_base_refs(void);

int main(void) {
    if (!ironside_stub_verify_base_refs()) {
        return 1;
    }
    if (ironside_napi_arkui_capi_compiled() != 1 ||
        ironside_napi_runtime_api_version() != 19 ||
        ironside_napi_arkui_version_supported(12) != 0 ||
        ironside_napi_arkui_version_supported(18) != 0 ||
        ironside_napi_arkui_version_supported(19) != 1 ||
        ironside_napi_arkui_version_supported(26) != 1) {
        return 3;
    }
    return 0;
}
EOF

    ANDROID_JNI_SOURCES=(
      platform-shells/android/jni/ironside_jni.c
      platform-shells/android/jni/ironside_jni_codec_input.c
      platform-shells/android/ironside-shell/src/main/cpp/ironside_control_jni_gen.c
    )
    OHOS_NAPI_SOURCES=(
      platform-shells/harmonyos/napi/ironside_napi.c
      platform-shells/harmonyos/napi/ironside_napi_os_cap.c
      platform-shells/harmonyos/napi/ironside_napi_surface.c
      platform-shells/harmonyos/napi/ironside_napi_arkui_node.c
      platform-shells/harmonyos/napi/ironside_napi_arkui_node_ops.c
      platform-shells/harmonyos/ironside/src/main/cpp/ironside_control_napi_gen.c
    )

    if cc -std=c11 -Wall -Wextra -Werror \
      -I "$C_LINK_TMP/android_inc" \
      -I platform-shells/ios \
      -I platform-shells/android/ironside-shell/src/main/cpp \
      "${ANDROID_JNI_SOURCES[@]}" \
      "$C_LINK_TMP/ffi_stubs.c" \
      "$C_LINK_TMP/android_stubs.c" \
      -o "$C_LINK_TMP/verify_android_jni"; then
      report_pass "C11 compile + link check: Android JNI (ironside_jni.c + ironside_jni_codec_input.c + ironside_control_jni_gen.c, -std=c11 -Wall -Wextra -Werror)"
    else
      report_fail "C11 compile + link check failed: Android JNI (ironside_jni*.c + ironside_control_jni_gen.c)"
    fi

    # HarmonyOS offline Mode 1: no ArkUI SDK headers (auto-detect + explicit IRONSIDE_OHOS_ARKUI_CAPI=0)
    if cc -std=c11 -Wall -Wextra -Werror \
      -I "$C_LINK_TMP/ohos_inc" \
      -I platform-shells/ios \
      -I platform-shells/harmonyos/ironside/src/main/cpp \
      "${OHOS_NAPI_SOURCES[@]}" \
      "$C_LINK_TMP/ffi_stubs.c" \
      "$C_LINK_TMP/ohos_stubs.c" \
      -o "$C_LINK_TMP/verify_harmonyos_napi_auto" \
      && "$C_LINK_TMP/verify_harmonyos_napi_auto" \
      && cc -std=c11 -Wall -Wextra -Werror \
      -DIRONSIDE_OHOS_ARKUI_CAPI=0 \
      -DIRONSIDE_OHOS_DEVICEINFO_NDK=0 \
      -I "$C_LINK_TMP/ohos_inc" \
      -I platform-shells/ios \
      -I platform-shells/harmonyos/ironside/src/main/cpp \
      "${OHOS_NAPI_SOURCES[@]}" \
      "$C_LINK_TMP/ffi_stubs.c" \
      "$C_LINK_TMP/ohos_stubs.c" \
      -o "$C_LINK_TMP/verify_harmonyos_napi_compat" \
      && "$C_LINK_TMP/verify_harmonyos_napi_compat"; then
      report_pass "C11 compile + link + probe: HarmonyOS N-API compat mode (auto + IRONSIDE_OHOS_ARKUI_CAPI=0, -std=c11 -Wall -Wextra -Werror)"
    else
      report_fail "C11 compile + link check failed: HarmonyOS N-API compat mode (IRONSIDE_OHOS_ARKUI_CAPI=0)"
    fi

    # HarmonyOS offline Mode 2: ArkUI C-API + DeviceInfo stub headers (auto-detect + explicit IRONSIDE_OHOS_ARKUI_CAPI=1)
    if cc -std=c11 -Wall -Wextra -Werror \
      -DIRONSIDE_STUB_NO_MAIN \
      -I "$C_LINK_TMP/ohos_arkui_inc" \
      -I "$C_LINK_TMP/ohos_inc" \
      -I platform-shells/ios \
      -I platform-shells/harmonyos/ironside/src/main/cpp \
      "${OHOS_NAPI_SOURCES[@]}" \
      "$C_LINK_TMP/ffi_stubs.c" \
      "$C_LINK_TMP/ohos_stubs.c" \
      "$C_LINK_TMP/ohos_arkui_stubs.c" \
      -o "$C_LINK_TMP/verify_harmonyos_napi_arkui_auto" \
      && "$C_LINK_TMP/verify_harmonyos_napi_arkui_auto" \
      && cc -std=c11 -Wall -Wextra -Werror \
      -DIRONSIDE_OHOS_ARKUI_CAPI=1 \
      -DIRONSIDE_OHOS_DEVICEINFO_NDK=1 \
      -DIRONSIDE_STUB_NO_MAIN \
      -I "$C_LINK_TMP/ohos_arkui_inc" \
      -I "$C_LINK_TMP/ohos_inc" \
      -I platform-shells/ios \
      -I platform-shells/harmonyos/ironside/src/main/cpp \
      "${OHOS_NAPI_SOURCES[@]}" \
      "$C_LINK_TMP/ffi_stubs.c" \
      "$C_LINK_TMP/ohos_stubs.c" \
      "$C_LINK_TMP/ohos_arkui_stubs.c" \
      -o "$C_LINK_TMP/verify_harmonyos_napi_arkui" \
      && "$C_LINK_TMP/verify_harmonyos_napi_arkui"; then
      report_pass "C11 compile + link + probe: HarmonyOS N-API ArkUI C-API stub mode (auto + IRONSIDE_OHOS_ARKUI_CAPI=1, runtime API >= 19 gate)"
    else
      report_fail "C11 compile + link check failed: HarmonyOS N-API ArkUI C-API stub mode (IRONSIDE_OHOS_ARKUI_CAPI=1)"
    fi
  fi
else
  report_skip "C11 header & JNI/N-API compile+link checks (cc compiler not found in PATH)"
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

# 5b. <= 600 lines hard ceiling check on handwritten non-generated embedder files (ADR-0054)
check_non_rust_embedder_line_ceiling() {
  local shells_root="${1:-platform-shells}"
  local max_allowed="${2:-600}"
  python3 - "$shells_root" "$max_allowed" <<'PYEOF'
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
ceiling = int(sys.argv[2])
exts = {".swift", ".kt", ".ets", ".c"}
exclude_dirs = {
    "build", "target", "oh_modules", ".hvigor", "Generated", ".build",
    ".gradle", "DerivedData", "hvigor", ".cxx", ".externalNativeBuild",
    "CMakeFiles",
}

checked = 0
max_lines = 0
max_file = ""
violations = []

for sub in ("ios", "android", "harmonyos"):
    base = root / sub
    if not base.exists():
        continue
    for path in sorted(base.rglob("*")):
        if not path.is_file() or path.suffix not in exts:
            continue
        rel = path.relative_to(base)
        if any(part in exclude_dirs or part.startswith(".") for part in rel.parts[:-1]):
            continue
        name = path.name
        if "_gen." in name or name.startswith("IronsideControlPlane.") or name == "index.d.ts":
            continue
        lines = sum(1 for _ in path.open("rb"))
        checked += 1
        if lines > max_lines:
            max_lines = lines
            max_file = str(path)
        if lines > ceiling:
            violations.append((lines, str(path)))

if violations:
    for lines, fpath in sorted(violations, reverse=True):
        print(f"  - {fpath} ({lines} lines > {ceiling})", file=sys.stderr)
    sys.exit(1)

print(
    f"Non-Rust embedder line ceiling (<={ceiling}): {checked} handwritten .swift/.kt/.ets/.c "
    f"files compliant (max: {max_file} = {max_lines} lines)"
)
PYEOF
}

if ! command -v python3 >/dev/null 2>&1; then
  report_fail "python3 is required for non-Rust embedder line ceiling & decoupling guards"
else
  if LINE_GUARD_REPORT="$(check_non_rust_embedder_line_ceiling "platform-shells" 600)"; then
    report_pass "$LINE_GUARD_REPORT"
  else
    report_fail "Non-Rust embedder line ceiling (<=600) violated in platform-shells/{ios,android,harmonyos}"
  fi
fi

# 5c. Generic Platform Embedder zero business-app hardcoding guard (ADR-0054)
check_generic_embedder_decoupling() {
  local shells_root="${1:-platform-shells}"
  python3 - "$shells_root" <<'PYEOF'
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
exts = {".swift", ".kt", ".ets", ".c", ".h"}
exclude_dirs = {
    "build", "target", "oh_modules", ".hvigor", "Generated", ".build",
    ".gradle", "DerivedData", "hvigor", ".cxx", ".externalNativeBuild",
    "CMakeFiles",
}
# Business showcase entry shells and debug harnesses are explicitly allowed to wire demo apps.
excluded_rel_prefixes = (
    "ios/App/",
    "android/app/src/",
    "harmonyos/entry/src/main/ets/",
    "harmonyos/entry/src/debug/ets/",
)
excluded_name_tokens = ("DeviceSelfTest", "PreviewHost", "PreviewClient")

forbidden = re.compile(
    r"(IronsideGlassTabBar|DaypulseGlassTabBar|\bdaypulse\b|DAYPULSE_TABS)",
    re.IGNORECASE,
)

checked = 0
violations = []

for sub in ("ios", "android", "harmonyos"):
    base = root / sub
    if not base.exists():
        continue
    for path in sorted(base.rglob("*")):
        if not path.is_file() or path.suffix not in exts:
            continue
        rel_sub = path.relative_to(base)
        if any(part in exclude_dirs or part.startswith(".") for part in rel_sub.parts[:-1]):
            continue
        name = path.name
        if "_gen." in name or name.startswith("IronsideControlPlane.") or name == "index.d.ts":
            continue
        rel_root = path.relative_to(root).as_posix()
        if any(rel_root.startswith(prefix) for prefix in excluded_rel_prefixes):
            continue
        if any(tok in name for tok in excluded_name_tokens):
            continue
        checked += 1
        text = path.read_text(encoding="utf-8", errors="ignore")
        for lineno, line in enumerate(text.splitlines(), start=1):
            m = forbidden.search(line)
            if m:
                violations.append((str(path), lineno, m.group(0), line.strip()))

if violations:
    for fpath, lineno, token, snippet in violations:
        print(f"  - {fpath}:{lineno}: forbidden business identifier '{token}' -> {snippet}", file=sys.stderr)
    sys.exit(1)

print(
    f"Generic embedder decoupling guard: {checked} generic host files verified "
    f"(zero daypulse / IronsideGlassTabBar hardcoding)"
)
PYEOF
}

if command -v python3 >/dev/null 2>&1; then
  if DECOUPLE_REPORT="$(check_generic_embedder_decoupling "platform-shells")"; then
    report_pass "$DECOUPLE_REPORT"
  else
    report_fail "Generic Platform Embedder contains forbidden business-app hardcoding (daypulse / IronsideGlassTabBar)"
  fi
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
  platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideActivity.kt \
  platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideActivityDelegates.kt \
  platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideSurfaceView.kt \
  platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideImeSyncController.kt \
  platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideAccessibilityProvider.kt \
  platform-shells/android/build.gradle.kts \
  platform-shells/android/app/build.gradle.kts \
  platform-shells/android/ironside-shell/build.gradle.kts \
  platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/generated/IronsideControlPlane.kt \
  platform-shells/android/ironside-shell/src/main/cpp/ironside_control_jni_gen.c \
  platform-shells/android/AndroidManifest.xml \
  platform-shells/android/jni/ironside_jni.c \
  platform-shells/android/jni/ironside_jni_codec_input.c \
  platform-shells/android/jni/CMakeLists.txt \
  platform-shells/android/README.md \
  platform-shells/harmonyos/IronsidePage.ets \
  platform-shells/harmonyos/oh-package.json5 \
  platform-shells/harmonyos/build-profile.json5 \
  platform-shells/harmonyos/AppScope/app.json5 \
  platform-shells/harmonyos/entry/build-profile.json5 \
  platform-shells/harmonyos/ironside/build-profile.json5 \
  platform-shells/harmonyos/ironside/src/main/ets/IronsideHostA11yOverlay.ets \
  platform-shells/harmonyos/ironside/src/main/ets/generated/IronsideControlPlane.ets \
  platform-shells/harmonyos/ironside/src/main/cpp/ironside_control_napi_gen.c \
  platform-shells/harmonyos/napi/ironside_napi.c \
  platform-shells/harmonyos/napi/ironside_napi_os_cap.c \
  platform-shells/harmonyos/napi/ironside_napi_surface.c \
  platform-shells/harmonyos/napi/ironside_napi_arkui_node.c \
  platform-shells/harmonyos/napi/ironside_napi_arkui_node_ops.c \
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

  SWIFT_TMP="$(mktemp -d)"
  TMP_DIRS+=("$SWIFT_TMP")
  IOS_SDK_PATH="$(DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" xcrun --sdk iphoneos --show-sdk-path 2>/dev/null || true)"
  if [[ -n "$IOS_SDK_PATH" ]]; then
    mkdir -p "$SWIFT_TMP/headers" "$SWIFT_TMP/preview_headers"
    cp "$HEADER_FILE" "$SWIFT_TMP/headers/IronsideBridge.h"
    cat > "$SWIFT_TMP/headers/module.modulemap" <<'EOF'
module CIronsideBridge {
    header "IronsideBridge.h"
    export *
}
EOF
    cp "$HEADER_FILE" "$SWIFT_TMP/preview_headers/IronsideBridge.h"
    cp platform-shells/ios/IronsidePreviewBridge.h "$SWIFT_TMP/preview_headers/IronsidePreviewBridge.h"
    cat > "$SWIFT_TMP/preview_headers/module.modulemap" <<'EOF'
module CIronsideBridge {
    header "IronsideBridge.h"
    header "IronsidePreviewBridge.h"
    export *
}
EOF
    IOS_SWIFT_FILES=(
      platform-shells/ios/Generated/IronsideControlPlane.swift
      platform-shells/ios/IronsideViewController.swift
      platform-shells/ios/IronsideAccessibility.swift
      platform-shells/ios/IronsideMetalView.swift
      platform-shells/ios/IronsideTextInputBridge.swift
      platform-shells/ios/IronsideKeyboardInsetAnimator.swift
      platform-shells/ios/IronsidePlatformViewDtos.swift
      platform-shells/ios/IronsidePlatformViewHost.swift
      platform-shells/ios/IronsideNativeIslandHost.swift
      platform-shells/ios/IronsideSystemCapabilities.swift
      platform-shells/ios/IronsideOsCapabilities.swift
      platform-shells/ios/IronsideOsCapabilitiesSecurity.swift
      platform-shells/ios/IronsideOsCapabilitiesSharing.swift
      platform-shells/ios/IronsideOsCapabilitiesDevice.swift
      platform-shells/ios/IronsidePreviewHost.swift
      platform-shells/ios/IronsideDeviceSelfTest.swift
      platform-shells/ios/App/IronsideAppDelegate.swift
      platform-shells/ios/App/IronsideGlassTabBar.swift
    )
    if DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" xcrun --sdk iphoneos swiftc \
      -typecheck -warnings-as-errors \
      -target arm64-apple-ios16.0 \
      -sdk "$IOS_SDK_PATH" \
      -module-cache-path "$SWIFT_TMP/module-cache-release" \
      -I "$SWIFT_TMP/headers" \
      "${IOS_SWIFT_FILES[@]}" >/dev/null 2>&1 \
      && DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" xcrun --sdk iphoneos swiftc \
      -typecheck -warnings-as-errors -D DEBUG \
      -target arm64-apple-ios16.0 \
      -sdk "$IOS_SDK_PATH" \
      -module-cache-path "$SWIFT_TMP/module-cache-debug" \
      -I "$SWIFT_TMP/headers" \
      "${IOS_SWIFT_FILES[@]}" >/dev/null 2>&1 \
      && DEVELOPER_DIR="${IOS_DEV_DIR:-${DEVELOPER_DIR:-}}" xcrun --sdk iphoneos swiftc \
      -typecheck -warnings-as-errors -D DEBUG -D IRONSIDE_PREVIEW_CLIENT \
      -target arm64-apple-ios16.0 \
      -sdk "$IOS_SDK_PATH" \
      -module-cache-path "$SWIFT_TMP/module-cache-preview" \
      -I "$SWIFT_TMP/preview_headers" \
      "${IOS_SWIFT_FILES[@]}" >/dev/null 2>&1; then
      report_pass "iOS Swift SDK typecheck (all ${#IOS_SWIFT_FILES[@]} iOS Swift files, Release + DEBUG + DEBUG/IRONSIDE_PREVIEW_CLIENT -warnings-as-errors)"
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
      -I platform-shells/android/ironside-shell/src/main/cpp \
      platform-shells/android/jni/ironside_jni.c \
      platform-shells/android/jni/ironside_jni_codec_input.c \
      platform-shells/android/ironside-shell/src/main/cpp/ironside_control_jni_gen.c >/dev/null 2>&1; then
      report_pass "Android JNI C11 compiler check (ironside_jni.c + ironside_jni_codec_input.c + ironside_control_jni_gen.c against Android NDK headers)"
    else
      report_fail "Android JNI C11 compiler check failed (ironside_jni*.c + ironside_control_jni_gen.c)"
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
  KT_TMP="$(mktemp -d)"
  TMP_DIRS+=("$KT_TMP")
  if kotlinc -cp "$ANDROID_SDK_JAR" -d "$KT_TMP" \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideActivity.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideActivityDelegates.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideSurfaceView.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideImeSyncController.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideAccessibilityProvider.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/generated/IronsideControlPlane.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideOsCapabilities.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideOsSecurityHandlers.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideOsPlatformHandlers.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideNativeIslandHost.kt \
    platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideNativeControlBinder.kt >/dev/null 2>&1; then
    report_pass "Android Kotlin compiler check (all split IronsideActivity / OS capabilities / NativeIslandHost files)"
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

  if [[ -x "$OHOS_NDK_HOME/llvm/bin/clang" ]]; then
    OHOS_CLANG="$OHOS_NDK_HOME/llvm/bin/clang"
  else
    OHOS_CLANG="$(find "$OHOS_NDK_HOME" -name 'clang' -path '*/llvm/bin/clang' \( -type f -o -type l \) 2>/dev/null | head -n 1 || true)"
  fi
  if [[ -d "$OHOS_NDK_HOME/sysroot" ]]; then
    OHOS_SYSROOT="$OHOS_NDK_HOME/sysroot"
  else
    OHOS_SYSROOT="$(find "$OHOS_NDK_HOME" -maxdepth 3 -name 'sysroot' -type d 2>/dev/null | head -n 1 || true)"
  fi
  if [[ -n "$OHOS_CLANG" && -n "$OHOS_SYSROOT" ]]; then
    if "$OHOS_CLANG" --target=aarch64-linux-ohos --sysroot="$OHOS_SYSROOT" \
      -fsyntax-only -std=c11 -Wall -Wextra -Werror \
      -DIRONSIDE_OHOS_ARKUI_CAPI=1 \
      -DIRONSIDE_OHOS_DEVICEINFO_NDK=1 \
      -I platform-shells/ios \
      -I platform-shells/harmonyos/ironside/src/main/cpp \
      platform-shells/harmonyos/napi/ironside_napi.c \
      platform-shells/harmonyos/napi/ironside_napi_os_cap.c \
      platform-shells/harmonyos/napi/ironside_napi_surface.c \
      platform-shells/harmonyos/napi/ironside_napi_arkui_node.c \
      platform-shells/harmonyos/napi/ironside_napi_arkui_node_ops.c \
      platform-shells/harmonyos/ironside/src/main/cpp/ironside_control_napi_gen.c >/dev/null 2>&1 \
      && "$OHOS_CLANG" --target=aarch64-linux-ohos --sysroot="$OHOS_SYSROOT" \
      -fsyntax-only -std=c11 -Wall -Wextra -Werror \
      -DIRONSIDE_OHOS_ARKUI_CAPI=0 \
      -DIRONSIDE_OHOS_DEVICEINFO_NDK=0 \
      -I platform-shells/ios \
      -I platform-shells/harmonyos/ironside/src/main/cpp \
      platform-shells/harmonyos/napi/ironside_napi.c \
      platform-shells/harmonyos/napi/ironside_napi_os_cap.c \
      platform-shells/harmonyos/napi/ironside_napi_surface.c \
      platform-shells/harmonyos/napi/ironside_napi_arkui_node.c \
      platform-shells/harmonyos/napi/ironside_napi_arkui_node_ops.c \
      platform-shells/harmonyos/ironside/src/main/cpp/ironside_control_napi_gen.c >/dev/null 2>&1; then
      report_pass "HarmonyOS N-API C11 compiler check (IRONSIDE_OHOS_ARKUI_CAPI=1 & 0 across all 6 N-API C files against OHOS NDK sysroot)"
    else
      report_fail "HarmonyOS N-API C11 compiler check failed (ironside_napi*.c + ironside_control_napi_gen.c)"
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
