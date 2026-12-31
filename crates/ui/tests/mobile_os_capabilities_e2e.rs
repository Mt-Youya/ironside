//! End-to-end acceptance tests for unified 8-domain mobile OS capabilities (ADR-0035 / ADR-0054).
//!
//! - **Section A (Native Host C-FFI Acceptance)**: drives `AppController::new()` strictly via
//!   `ironside_app_set_os_capability_handler` (zero `MemoryOsCapabilities` double) across iOS,
//!   Android, and HarmonyOS for: (1) all 8 domains succeeding, (2) OS/user denial & cancellation,
//!   and (3) unregistered / cleared explicit `Unsupported` diagnostics.
//! - **Section B (Kernel Protocol Memory Double)**: isolated opt-in headless double verification.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::ptr;
use std::slice;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ironside_core::agent::{ApprovalDecision, ApprovalId};
use ironside_core::os_capabilities::{
    CAP_BIOMETRICS_AUTHENTICATE, CAP_CLIPBOARD_READ, CAP_CLIPBOARD_WRITE, CAP_DEEPLINK_OPEN,
    CAP_DEVICE_OBSERVE, CAP_NOTIFICATION_SEND, CAP_PERMISSION_QUERY, CAP_PERMISSION_REQUEST,
    CAP_PICKER_OPEN, CAP_SECURE_STORAGE_READ, CAP_SECURE_STORAGE_WRITE, CAP_SHARE,
};
use ironside_ui::AppController;
use ironside_ui::mobile_bridge::{
    IronsideAppHandle, ironside_app_destroy, ironside_app_dispatch_os_capability_json,
    ironside_app_set_os_capability_handler, ironside_app_take_os_capability_result_json,
    ironside_string_free,
};
use serde_json::{Value, json};

type PlatformMeta = (&'static str, &'static str, &'static str);
const PLATFORMS: [PlatformMeta; 3] = [
    ("ios", "face", "com.apple.UIKit.activity.CopyToPasteboard"),
    ("android", "fingerprint", "android.intent.action.SEND"),
    ("harmonyos", "face", "ohos.want.action.sendData"),
];

struct HostBridge {
    meta: PlatformMeta,
    deny: bool,
    secrets: Mutex<HashMap<(String, String), String>>,
    clipboard: Mutex<Option<String>>,
    calls: AtomicUsize,
}

fn ok(data: Value) -> Value {
    json!({"ok": true, "data": data})
}

fn err(code: &str, msg: String) -> Value {
    json!({"ok": false, "code": code, "error": msg})
}

impl HostBridge {
    fn new(meta: PlatformMeta, deny: bool) -> Self {
        Self {
            meta,
            deny,
            secrets: Mutex::new(HashMap::new()),
            clipboard: Mutex::new(None),
            calls: AtomicUsize::new(0),
        }
    }

    fn execute(&self, req: &Value) -> Value {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let d = req["domain"].as_str().unwrap_or("");
        let op = req["op"].as_str().unwrap_or("");
        let pm = &req["params"];
        let (p, bio, target) = self.meta;
        if self.deny {
            return match (d, op) {
                ("permissions", "check") => ok(json!({"status": "denied"})),
                ("permissions", "request") => ok(json!({"status": "permanently_denied"})),
                ("biometrics", "authenticate") | ("share_picker", "share" | "pick_files") => {
                    err("cancelled", format!("{p} cancelled {d}"))
                }
                ("device_state", "sample") => err("restricted", format!("{p} restricted")),
                _ => err("denied", format!("{p} denied {d}.{op}")),
            };
        }
        let skey = || {
            (
                pm["service"].as_str().unwrap_or("").to_string(),
                pm["account"].as_str().unwrap_or("").to_string(),
            )
        };
        match (d, op) {
            ("secure_storage", "set") => {
                let b64 = pm["secret_base64"].as_str().unwrap_or("").to_string();
                self.secrets.lock().unwrap().insert(skey(), b64);
                ok(json!({}))
            }
            ("secure_storage", "get") => match self.secrets.lock().unwrap().get(&skey()).cloned() {
                Some(b64) => ok(json!({"found": true, "secret_base64": b64})),
                None => ok(json!({"found": false})),
            },
            ("permissions", "check" | "request") => ok(json!({"status": "granted"})),
            ("biometrics", "authenticate") => ok(json!({"authenticated": true, "used_kind": bio})),
            ("notifications", "post") => {
                let id = pm["id"].as_str().unwrap_or("n");
                ok(json!({"id": format!("{p}-{id}"), "delivered": true}))
            }
            ("share_picker", "share") => ok(json!({"completed": true, "target_activity": target})),
            ("share_picker", "pick_files") => {
                let f = format!("{p}.pdf");
                let path = format!("/tmp/{f}");
                ok(json!({"items": [{"path_or_uri": path, "display_name": f, "size_bytes": 2048}]}))
            }
            ("deep_links", "open_url") => ok(json!({"opened": true})),
            ("clipboard", "write_text") => {
                *self.clipboard.lock().unwrap() = pm["text"].as_str().map(str::to_string);
                ok(json!({}))
            }
            ("clipboard", "read_text") => match self.clipboard.lock().unwrap().clone() {
                Some(t) => ok(json!({"found": true, "text": t})),
                None => ok(json!({"found": false})),
            },
            ("device_state", "sample") => ok(j(
                r#"{"network":"wifi","network_metered":false,"battery_level_percent":88,"charging":true,"power_source":"ac","low_power_mode":false,"thermal_state":"nominal"}"#,
            )),
            _ => err("unsupported", format!("{p}:{d}.{op}")),
        }
    }
}

static HOST_STRING_FREES: AtomicUsize = AtomicUsize::new(0);

#[allow(unsafe_code)]
extern "C" fn native_os_handler(ptr: *const u8, len: usize, ud: *mut c_void) -> *mut c_char {
    if ud.is_null() || (len > 0 && ptr.is_null()) {
        return ptr::null_mut();
    }
    let bytes = if len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(ptr, len) }
    };
    let Some(req) = std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| serde_json::from_str(s).ok())
    else {
        return ptr::null_mut();
    };
    let host = unsafe { &*(ud as *const HostBridge) };
    CString::new(host.execute(&req).to_string()).map_or(ptr::null_mut(), CString::into_raw)
}

#[allow(unsafe_code)]
extern "C" fn native_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        HOST_STRING_FREES.fetch_add(1, Ordering::SeqCst);
        unsafe { drop(CString::from_raw(ptr)) };
    }
}

#[allow(unsafe_code)]
fn set_host(h: *mut IronsideAppHandle, host: Option<&HostBridge>) -> i32 {
    let ud = host.map_or(ptr::null_mut(), |b| (b as *const HostBridge) as *mut c_void);
    let (cb, free) = if host.is_some() {
        (Some(native_os_handler as _), Some(native_string_free as _))
    } else {
        (None, None)
    };
    unsafe { ironside_app_set_os_capability_handler(h, cb, free, ud) }
}

#[allow(unsafe_code)]
fn destroy(h: *mut IronsideAppHandle) {
    unsafe { ironside_app_destroy(h) };
}

fn j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn call(h: *mut IronsideAppHandle, actor: &str, action: &str, params: Value) -> (i32, Value) {
    let body = json!({"action": action, "actor": actor, "params": params}).to_string();
    #[allow(unsafe_code)]
    unsafe {
        let rc = ironside_app_dispatch_os_capability_json(h, body.as_ptr(), body.len());
        let raw = ironside_app_take_os_capability_result_json(h);
        assert!(!raw.is_null(), "expected structured JSON response");
        let parsed = j(CStr::from_ptr(raw).to_str().unwrap());
        ironside_string_free(raw);
        assert!(ironside_app_take_os_capability_result_json(h).is_null());
        (rc, parsed)
    }
}

fn human(h: *mut IronsideAppHandle, action: &str, params: Value) -> (i32, Value) {
    call(h, "human", action, params)
}

static HOST_FREE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn with_host(
    meta: PlatformMeta,
    deny: bool,
    min_calls: usize,
    body: impl FnOnce(*mut IronsideAppHandle, &HostBridge),
) {
    let _guard = HOST_FREE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let host = Box::new(HostBridge::new(meta, deny));
    let frees_before = HOST_STRING_FREES.load(Ordering::SeqCst);
    let h = IronsideAppHandle::from_controller(AppController::new());
    assert_eq!(set_host(h, Some(&host)), 0);
    body(h, &host);
    let total = host.calls.load(Ordering::SeqCst);
    let freed = HOST_STRING_FREES.load(Ordering::SeqCst) - frees_before;
    assert!(
        total >= min_calls && freed == total,
        "calls={total} freed={freed}"
    );
    assert_eq!(set_host(h, None), 0);
    destroy(h);
}

fn deny_probes() -> [(&'static str, &'static str, &'static str); 8] {
    let sec = r#"{"service":"s","account":"a","secret_utf8":"v"}"#;
    let ntf = r#"{"request":{"id":"n","title":"T","body":"B"}}"#;
    let url = r#"{"url":"javascript:alert(1)"}"#;
    [
        ("[denied]", CAP_SECURE_STORAGE_WRITE, sec),
        (
            "[cancelled]",
            CAP_BIOMETRICS_AUTHENTICATE,
            r#"{"reason":"Unlock"}"#,
        ),
        ("[denied]", CAP_NOTIFICATION_SEND, ntf),
        ("[cancelled]", CAP_SHARE, r#"{"text":"Shared"}"#),
        ("[cancelled]", CAP_PICKER_OPEN, r#"{"op":"pick_files"}"#),
        ("[denied]", CAP_DEEPLINK_OPEN, url),
        ("[denied]", CAP_CLIPBOARD_READ, r#"{"format":"text"}"#),
        ("[restricted]", CAP_DEVICE_OBSERVE, r#"{}"#),
    ]
}

fn assert_all_eight_unsupported(h: *mut IronsideAppHandle, phase: &str) {
    let perm = (
        "unsupported",
        CAP_PERMISSION_QUERY,
        r#"{"permission":"camera"}"#,
    );
    for (_, action, raw) in std::iter::once(perm).chain(deny_probes()) {
        let (rc, res) = human(h, action, j(raw));
        let msg = res["error"].as_str().unwrap_or("").to_ascii_lowercase();
        assert_eq!(
            (rc, res["ok"].as_bool()),
            (-2, Some(false)),
            "{phase} {action}: {res}"
        );
        assert!(msg.contains("unsupported"), "{phase} {action}: {res}");
    }
}

// ============================================================================
// Section A: Real C-FFI Host Callback Acceptance (iOS / Android / HarmonyOS)
// ============================================================================

#[test]
fn unregistered_and_cleared_host_returns_explicit_unsupported_across_all_eight_domains() {
    let _guard = HOST_FREE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dummy = HostBridge::new(PLATFORMS[1], false);
    assert_eq!(set_host(ptr::null_mut(), Some(&dummy)), -1);

    let ctrl = AppController::new();
    assert!(!ctrl.has_os_capability_callback());
    let h = IronsideAppHandle::from_controller(ctrl);
    assert_all_eight_unsupported(h, "unregistered");

    let key = j(r#"{"service":"ai.ironside","account":"token"}"#);
    let (rc, res) = call(h, "agent", CAP_SECURE_STORAGE_READ, key);
    assert_eq!((rc, res["status"].as_str()), (1, Some("pending_approval")));

    let host = Box::new(HostBridge::new(PLATFORMS[1], false));
    assert_eq!(set_host(h, Some(&host)), 0);
    assert_eq!(human(h, CAP_DEVICE_OBSERVE, json!({})).0, 0);

    assert_eq!(set_host(h, None), 0);
    assert_all_eight_unsupported(h, "cleared");

    #[allow(unsafe_code)]
    unsafe {
        let bad = "{not-json";
        let rc = ironside_app_dispatch_os_capability_json(h, bad.as_ptr(), bad.len());
        assert_eq!(rc, -1);
        let raw = ironside_app_take_os_capability_result_json(h);
        let parsed = j(CStr::from_ptr(raw).to_str().unwrap());
        ironside_string_free(raw);
        assert_eq!(parsed["code"], "invalid_input");
    }
    destroy(h);
}

#[test]
fn cffi_host_callback_succeeds_across_all_eight_domains_for_ios_android_and_harmonyos() {
    for meta in PLATFORMS {
        let (tag, bio_kind, _) = meta;
        with_host(meta, false, 12, |h, host| {
            let secret = format!("s3cr3t-{tag}");
            let key = j(r#"{"service":"ai.ironside","account":"token"}"#);
            let put = json!({"service": "ai.ironside", "account": "token", "secret_utf8": secret});
            assert_eq!(human(h, CAP_SECURE_STORAGE_WRITE, put).0, 0);
            let (rc, res) = human(h, CAP_SECURE_STORAGE_READ, key.clone());
            assert_eq!(
                (rc, res["output"]["secret_utf8"].as_str()),
                (0, Some(secret.as_str()))
            );

            let before = host.calls.load(Ordering::SeqCst);
            let (rc, res) = call(h, "agent", CAP_SECURE_STORAGE_READ, key);
            assert_eq!((rc, host.calls.load(Ordering::SeqCst)), (1, before));
            let id = ApprovalId::new(res["approval_id"].as_u64().unwrap());
            let dec = ApprovalDecision::Approve {
                reason: Some(format!("{tag} ok")),
            };
            #[allow(unsafe_code)]
            let out = unsafe {
                (&mut *h)
                    .controller_mut()
                    .decide_os_capability_approval(id, dec)
                    .unwrap()
            };
            assert_eq!(out.outcome.unwrap().output["secret_utf8"], secret);
            assert_eq!(host.calls.load(Ordering::SeqCst), before + 1);

            let (rc, res) = human(h, CAP_PERMISSION_QUERY, j(r#"{"permission":"camera"}"#));
            assert_eq!((rc, res["output"]["status"].as_str()), (0, Some("granted")));
            let req = j(r#"{"permission":"camera","rationale":"Scan"}"#);
            let (rc, res) = human(h, CAP_PERMISSION_REQUEST, req);
            assert_eq!((rc, res["output"]["status"].as_str()), (0, Some("granted")));

            let (rc, res) = human(h, CAP_BIOMETRICS_AUTHENTICATE, j(r#"{"reason":"Unlock"}"#));
            assert_eq!(
                (rc, res["output"]["authenticated"].as_bool()),
                (0, Some(true))
            );
            assert_eq!(res["output"]["used_kind"], bio_kind);

            let notif = j(r#"{"request":{"id":"n-1","title":"Build","body":"Ready"}}"#);
            let (rc, res) = human(h, CAP_NOTIFICATION_SEND, notif);
            assert_eq!((rc, res["output"]["delivered"].as_bool()), (0, Some(true)));

            assert_eq!(human(h, CAP_SHARE, j(r#"{"text":"Shared"}"#)).0, 0);
            assert_eq!(call(h, "agent", CAP_SHARE, j(r#"{"text":"Agent"}"#)).0, 1);
            assert_eq!(human(h, CAP_PICKER_OPEN, j(r#"{"op":"pick_files"}"#)).0, 0);
            assert_eq!(
                human(h, CAP_DEEPLINK_OPEN, j(r#"{"url":"ironside://open/42"}"#)).0,
                0
            );

            let clip = format!("Copied-{tag}");
            let w = json!({"payload": {"kind": "text", "text": clip}});
            assert_eq!(human(h, CAP_CLIPBOARD_WRITE, w).0, 0);
            let (rc, res) = human(h, CAP_CLIPBOARD_READ, j(r#"{"format":"text"}"#));
            assert_eq!(
                (rc, res["output"]["text"].as_str()),
                (0, Some(clip.as_str()))
            );

            let (rc, res) = human(h, CAP_DEVICE_OBSERVE, json!({}));
            assert_eq!(
                (rc, res["output"]["battery_level_percent"].as_u64()),
                (0, Some(88))
            );
            assert_eq!(res["output"]["thermal_state"], "nominal");
        });
    }
}

#[test]
fn cffi_host_callback_propagates_denial_and_cancellation_for_ios_android_and_harmonyos() {
    for meta in PLATFORMS {
        let (tag, _, _) = meta;
        with_host(meta, true, 10, |h, _| {
            let (rc, res) = human(h, CAP_PERMISSION_QUERY, j(r#"{"permission":"camera"}"#));
            assert_eq!((rc, res["output"]["status"].as_str()), (0, Some("denied")));
            let req = j(r#"{"permission":"camera","rationale":"Scan"}"#);
            let (rc, res) = human(h, CAP_PERMISSION_REQUEST, req);
            assert_eq!(
                (rc, res["output"]["status"].as_str()),
                (0, Some("permanently_denied"))
            );

            for (token, action, raw) in deny_probes() {
                let (rc, res) = human(h, action, j(raw));
                assert_eq!(rc, -2, "{tag} {action}: {res}");
                assert!(
                    res["error"].as_str().unwrap_or("").contains(token),
                    "{tag}: {res}"
                );
            }
        });
    }
}

#[test]
fn three_platform_embedders_register_os_capability_handler_before_first_frame() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).expect(rel);
    let check_order = |rel: &str, markers: &str| {
        let src = read(rel);
        let mut prev = 0;
        for m in markers.split('|') {
            let pos = src.find(m).unwrap_or_else(|| panic!("{rel} missing `{m}`"));
            assert!(pos >= prev, "{rel}: `{m}` out of order");
            prev = pos;
        }
    };
    let check_syms = |src: &str, label: &str, syms: &str| {
        for s in syms.split('|') {
            assert!(src.contains(s), "{label} missing `{s}`");
        }
    };

    check_order(
        "platform-shells/ios/IronsideViewController.swift",
        "appHandle = createAppHandle()|registerOsCapabilityHandler(handle: handle)|metalView.ensureDisplayLinkRunning()|ironside_app_set_os_capability_handler(handle, nil, nil, nil)",
    );
    check_order(
        "platform-shells/android/IronsideActivity.kt",
        "appHandle = createAppHandle()|nativeRegisterOsCapabilityHandler(appHandle, this)|setContentView(rootContainer)|nativeClearOsCapabilityHandler(appHandle)|nativeDestroy(appHandle)",
    );
    check_order(
        "platform-shells/harmonyos/ironside/src/main/ets/IronsideHostView.ets",
        "this.session.initializeNativeSession(|this.executeNativeOsCapabilityJson(|mountArkUiNode(|this.session.teardownNativeSession()",
    );
    check_order(
        "platform-shells/harmonyos/ironside/src/main/ets/IronsideHostRuntimeSupport.ets",
        "createIronsideAppWithFallback(|ironsideNative.registerOsCapabilityHandler(|ironsideNative.clearOsCapabilityHandler()|ironsideNative.destroy()",
    );
    check_order(
        "platform-shells/harmonyos/IronsidePage.ets",
        "this.createAppWithFallback();|this.registerOsCapabilityHandler();|this.syncColorScheme();|ironsideNative.clearOsCapabilityHandler();|ironsideNative.destroy();",
    );

    let domains = "secure_storage|permissions|biometrics|notifications|share_picker|deep_links|clipboard|device_state";
    for (rel, q) in [
        ("platform-shells/ios/IronsideOsCapabilities.swift", '"'),
        (
            "platform-shells/android/ironside-shell/src/main/java/ai/yundu/ironside/IronsideOsCapabilities.kt",
            '"',
        ),
        (
            "platform-shells/harmonyos/ironside/src/main/ets/IronsideOsCapabilities.ets",
            '\'',
        ),
    ] {
        let src = read(rel);
        for d in domains.split('|') {
            assert!(
                src.contains(&format!("{q}{d}{q}")),
                "{rel} missing domain {d}"
            );
        }
    }

    check_syms(
        &read("platform-shells/android/jni/ironside_jni.c"),
        "Android JNI",
        "Java_ai_yundu_ironside_IronsideActivity_nativeRegisterOsCapabilityHandler|Java_ai_yundu_ironside_IronsideActivity_nativeClearOsCapabilityHandler|ironside_app_set_os_capability_handler|executeNativeOsCapabilityJson|ExceptionClear",
    );
    let napi = format!(
        "{}\n{}",
        read("platform-shells/harmonyos/napi/ironside_napi.c"),
        read("platform-shells/harmonyos/napi/ironside_napi_os_cap.c"),
    );
    check_syms(
        &napi,
        "HarmonyOS N-API",
        "\"registerOsCapabilityHandler\"|\"clearOsCapabilityHandler\"|ironside_app_set_os_capability_handler|napi_call_function|napi_create_threadsafe_function|napi_call_threadsafe_function",
    );
    check_syms(
        &read("platform-shells/harmonyos/ironside/src/main/cpp/types/libironside_napi/index.d.ts"),
        "HarmonyOS d.ts",
        "registerOsCapabilityHandler|clearOsCapabilityHandler",
    );
}

// ============================================================================
// Section B: Isolated Kernel Protocol Memory Double (Opt-In Headless Only)
// ============================================================================

#[test]
fn kernel_protocol_memory_double_opt_in_is_isolated_from_production_cffi_host() {
    let h = IronsideAppHandle::from_controller(AppController::with_memory_os_capabilities());
    let put = j(r#"{"service":"test.svc","account":"k","secret_utf8":"mem-val"}"#);
    assert_eq!(human(h, CAP_SECURE_STORAGE_WRITE, put).0, 0);
    let (rc, res) = human(
        h,
        CAP_SECURE_STORAGE_READ,
        j(r#"{"service":"test.svc","account":"k"}"#),
    );
    assert_eq!(
        (rc, res["output"]["secret_utf8"].as_str()),
        (0, Some("mem-val"))
    );
    destroy(h);
}
