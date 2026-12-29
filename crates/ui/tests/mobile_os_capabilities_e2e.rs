use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::slice;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ironside_core::agent::{ApprovalDecision, ApprovalId};
use ironside_core::os_capabilities::{
    CAP_BIOMETRICS_AUTHENTICATE, CAP_CLIPBOARD_READ, CAP_CLIPBOARD_WRITE, CAP_DEEPLINK_OPEN,
    CAP_DEVICE_OBSERVE, CAP_NOTIFICATION_SEND, CAP_PERMISSION_QUERY, CAP_PICKER_OPEN,
    CAP_SECURE_STORAGE_READ, CAP_SECURE_STORAGE_WRITE, CAP_SHARE,
};
use ironside_ui::AppController;
use ironside_ui::mobile_bridge::{
    IronsideAppHandle, ironside_app_destroy, ironside_app_dispatch_os_capability_json,
    ironside_app_set_os_capability_handler, ironside_app_take_os_capability_result_json,
    ironside_string_free,
};
use serde_json::{Value, json};

struct NativeHostDouble {
    secrets: Mutex<HashMap<(String, String), String>>,
    clipboard_text: Mutex<Option<String>>,
    calls: AtomicUsize,
}

impl NativeHostDouble {
    fn new() -> Self {
        Self {
            secrets: Mutex::new(HashMap::new()),
            clipboard_text: Mutex::new(None),
            calls: AtomicUsize::new(0),
        }
    }

    fn execute(&self, req: &Value) -> Value {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let domain = req["domain"].as_str().unwrap_or("");
        let op = req["op"].as_str().unwrap_or("");
        let params = &req["params"];
        match (domain, op) {
            ("secure_storage", "set") => {
                let svc = params["service"].as_str().unwrap_or("").to_string();
                let acct = params["account"].as_str().unwrap_or("").to_string();
                let b64 = params["secret_base64"].as_str().unwrap_or("").to_string();
                self.secrets.lock().unwrap().insert((svc, acct), b64);
                json!({ "ok": true, "data": {} })
            }
            ("secure_storage", "get") => {
                let svc = params["service"].as_str().unwrap_or("").to_string();
                let acct = params["account"].as_str().unwrap_or("").to_string();
                match self.secrets.lock().unwrap().get(&(svc, acct)).cloned() {
                    Some(b64) => {
                        json!({ "ok": true, "data": { "found": true, "secret_base64": b64 } })
                    }
                    None => json!({ "ok": true, "data": { "found": false } }),
                }
            }
            ("permissions", "check") => {
                json!({ "ok": true, "data": { "status": "granted" } })
            }
            ("biometrics", "authenticate") => {
                json!({ "ok": true, "data": { "authenticated": true, "used_kind": "face" } })
            }
            ("notifications", "post") => {
                let id = params["id"].as_str().unwrap_or("native-notif-1");
                json!({ "ok": true, "data": { "id": id, "delivered": true } })
            }
            ("share_picker", "share") => {
                json!({ "ok": true, "data": { "completed": true, "target_activity": "com.apple.UIKit.activity.CopyToPasteboard" } })
            }
            ("share_picker", "pick_files") => {
                json!({ "ok": true, "data": { "items": [{ "path_or_uri": "/tmp/native-doc.pdf", "display_name": "native-doc.pdf", "size_bytes": 2048 }] } })
            }
            ("deep_links", "open_url") => {
                json!({ "ok": true, "data": { "opened": true } })
            }
            ("clipboard", "write_text") => {
                *self.clipboard_text.lock().unwrap() = params["text"].as_str().map(str::to_string);
                json!({ "ok": true, "data": {} })
            }
            ("clipboard", "read_text") => match self.clipboard_text.lock().unwrap().clone() {
                Some(text) => json!({ "ok": true, "data": { "found": true, "text": text } }),
                None => json!({ "ok": true, "data": { "found": false } }),
            },
            ("device_state", "sample") => json!({
                "ok": true,
                "data": {
                    "network": "wifi",
                    "network_metered": false,
                    "battery_level_percent": 88,
                    "charging": true,
                    "power_source": "ac",
                    "low_power_mode": false,
                    "thermal_state": "nominal"
                }
            }),
            _ => {
                json!({ "ok": false, "code": "unsupported", "error": format!("unhandled {domain}.{op}") })
            }
        }
    }
}

static HOST_STRING_FREES: AtomicUsize = AtomicUsize::new(0);

#[allow(unsafe_code)]
extern "C" fn native_os_handler(
    req_ptr: *const u8,
    req_len: usize,
    user_data: *mut c_void,
) -> *mut c_char {
    if user_data.is_null() || (req_len > 0 && req_ptr.is_null()) {
        return ptr::null_mut();
    }
    let bytes = if req_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(req_ptr, req_len) }
    };
    let Ok(req_str) = std::str::from_utf8(bytes) else {
        return ptr::null_mut();
    };
    let Ok(req_json) = serde_json::from_str::<Value>(req_str) else {
        return ptr::null_mut();
    };
    let host = unsafe { &*(user_data as *const NativeHostDouble) };
    let resp = host.execute(&req_json).to_string();
    CString::new(resp).map_or(ptr::null_mut(), CString::into_raw)
}

#[allow(unsafe_code)]
extern "C" fn native_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        HOST_STRING_FREES.fetch_add(1, Ordering::SeqCst);
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

fn call_os_cap(handle: *mut IronsideAppHandle, payload: Value) -> (i32, Value) {
    let body = payload.to_string();
    #[allow(unsafe_code)]
    unsafe {
        let rc = ironside_app_dispatch_os_capability_json(handle, body.as_ptr(), body.len());
        let raw = ironside_app_take_os_capability_result_json(handle);
        assert!(!raw.is_null(), "expected structured JSON response");
        let parsed: Value = serde_json::from_str(CStr::from_ptr(raw).to_str().unwrap()).unwrap();
        ironside_string_free(raw);
        assert!(ironside_app_take_os_capability_result_json(handle).is_null());
        (rc, parsed)
    }
}

#[test]
fn unregistered_host_returns_unsupported_instead_of_faking_memory_success() {
    #[allow(unsafe_code)]
    unsafe {
        assert_eq!(
            ironside_app_set_os_capability_handler(
                ptr::null_mut(),
                Some(native_os_handler),
                Some(native_string_free),
                ptr::null_mut(),
            ),
            -1
        );
    }

    let ctrl = AppController::new();
    assert!(!ctrl.has_os_capability_callback());
    let handle = IronsideAppHandle::from_controller(ctrl);

    // Ordinary capability fails truthfully with `unsupported` when no host handler is registered.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_DEVICE_OBSERVE, "actor": "human", "params": {} }),
    );
    assert_eq!(rc, -2, "unregistered device observe must fail: {res}");
    assert_eq!(res["ok"], false);
    assert!(
        res["error"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("unsupported"),
        "expected unsupported error, got: {res}"
    );

    // High-sensitivity capability for human also returns `unsupported` (never fakes memory success).
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_SECURE_STORAGE_WRITE,
            "actor": "human",
            "params": { "service": "ai.ironside.mobile", "account": "token", "secret_utf8": "s3cr3t" }
        }),
    );
    assert_eq!(rc, -2, "unregistered secret write must fail: {res}");
    assert_eq!(res["ok"], false);
    assert!(
        res["error"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("unsupported"),
        "expected unsupported error, got: {res}"
    );

    // High-sensitivity agent request still suspends at AgentKernel Approval before reaching host.
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_SECURE_STORAGE_READ,
            "actor": "agent",
            "params": { "service": "ai.ironside.mobile", "account": "token" }
        }),
    );
    assert_eq!(rc, 1, "agent secret read must still queue approval: {res}");
    assert_eq!(res["status"], "pending_approval");

    #[allow(unsafe_code)]
    unsafe {
        ironside_app_destroy(handle);
    }
}

#[test]
fn declarative_mobile_cffi_routes_all_eight_os_capability_domains_with_governance() {
    let host_double = Box::new(NativeHostDouble::new());
    let host_ptr: *const NativeHostDouble = &*host_double;
    let frees_before = HOST_STRING_FREES.load(Ordering::SeqCst);

    let ctrl = AppController::new();
    let handle = IronsideAppHandle::from_controller(ctrl);

    #[allow(unsafe_code)]
    unsafe {
        assert_eq!(
            ironside_app_set_os_capability_handler(
                handle,
                Some(native_os_handler),
                Some(native_string_free),
                host_ptr as *mut c_void,
            ),
            0
        );
        assert!((&*handle).controller().has_os_capability_callback());
    }

    // 1. Secure Storage write + read (human allowed; agent high-risk triggers PendingApproval).
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_SECURE_STORAGE_WRITE,
            "actor": "human",
            "params": { "service": "ai.ironside.mobile", "account": "token", "secret_utf8": "s3cr3t" }
        }),
    );
    assert_eq!(rc, 0, "secure storage write: {res}");
    assert_eq!(res["ok"], true);

    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_SECURE_STORAGE_READ,
            "actor": "human",
            "params": { "service": "ai.ironside.mobile", "account": "token" }
        }),
    );
    assert_eq!(rc, 0, "secure storage read: {res}");
    assert_eq!(res["output"]["secret_utf8"], "s3cr3t");

    let calls_before_agent = host_double.calls.load(Ordering::SeqCst);
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_SECURE_STORAGE_READ,
            "actor": "agent",
            "params": { "service": "ai.ironside.mobile", "account": "token" }
        }),
    );
    assert_eq!(rc, 1, "agent secret read must suspend for approval: {res}");
    assert_eq!(res["status"], "pending_approval");
    assert_eq!(
        host_double.calls.load(Ordering::SeqCst),
        calls_before_agent,
        "host callback must NOT fire before human approval"
    );

    // Approving the queued agent request penetrates to the real host callback and returns the secret.
    let approval_id = ApprovalId::new(res["approval_id"].as_u64().expect("approval_id"));
    #[allow(unsafe_code)]
    let resolution = unsafe {
        (&mut *handle)
            .controller_mut()
            .decide_os_capability_approval(
                approval_id,
                ApprovalDecision::Approve {
                    reason: Some("user approved native keychain read".into()),
                },
            )
            .expect("approval execution succeeds")
    };
    let outcome = resolution
        .outcome
        .expect("approved high-sensitivity OS capability must apply and return outcome");
    assert_eq!(outcome.output["secret_utf8"], "s3cr3t");
    assert_eq!(
        host_double.calls.load(Ordering::SeqCst),
        calls_before_agent + 1,
        "host callback must execute exactly once upon approval"
    );

    // 2. Permissions query.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_PERMISSION_QUERY, "actor": "human", "params": { "permission": "camera" } }),
    );
    assert_eq!(rc, 0, "permission query: {res}");

    // 3. Biometrics authenticate.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_BIOMETRICS_AUTHENTICATE, "actor": "human", "params": { "reason": "Unlock vault" } }),
    );
    assert_eq!(rc, 0, "biometrics auth: {res}");
    assert_eq!(res["output"]["authenticated"], true);

    // 4. Local notification send.
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_NOTIFICATION_SEND,
            "actor": "human",
            "params": { "request": { "id": "n-1", "title": "Build", "body": "Ready" } }
        }),
    );
    assert_eq!(rc, 0, "notification send: {res}");

    // 5. Share & File picker (human succeeds; agent share suspends for approval).
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_SHARE, "actor": "human", "params": { "text": "Shared via Ironside" } }),
    );
    assert_eq!(rc, 0, "share: {res}");
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_SHARE, "actor": "agent", "params": { "text": "Agent share" } }),
    );
    assert_eq!(rc, 1, "agent share must suspend for approval: {res}");

    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_PICKER_OPEN, "actor": "human", "params": { "op": "pick_files" } }),
    );
    assert_eq!(rc, 0, "file picker: {res}");

    // 6. Deep links open.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_DEEPLINK_OPEN, "actor": "human", "params": { "url": "ironside://open/item/42" } }),
    );
    assert_eq!(rc, 0, "deeplink open: {res}");

    // 7. Multimodal Clipboard write + read.
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_CLIPBOARD_WRITE,
            "actor": "human",
            "params": { "payload": { "kind": "text", "text": "Copied on mobile" } }
        }),
    );
    assert_eq!(rc, 0, "clipboard write: {res}");
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_CLIPBOARD_READ,
            "actor": "human",
            "params": { "format": "text" }
        }),
    );
    assert_eq!(rc, 0, "clipboard read: {res}");
    assert_eq!(res["output"]["text"], "Copied on mobile");

    // 8. Device state observe.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_DEVICE_OBSERVE, "actor": "human", "params": {} }),
    );
    assert_eq!(rc, 0, "device observe: {res}");
    assert_eq!(res["output"]["battery_level_percent"], 88);
    assert_eq!(res["output"]["thermal_state"], "nominal");

    // Every non-NULL string returned by the native handler was released via `free_fn`.
    let total_calls = host_double.calls.load(Ordering::SeqCst);
    assert!(total_calls >= 11);
    assert_eq!(
        HOST_STRING_FREES.load(Ordering::SeqCst) - frees_before,
        total_calls
    );

    // Clearing the callback restores strict `unsupported` behavior and prevents dangling access.
    #[allow(unsafe_code)]
    unsafe {
        assert_eq!(
            ironside_app_set_os_capability_handler(handle, None, None, ptr::null_mut()),
            0
        );
        assert!(!(&*handle).controller().has_os_capability_callback());
    }
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_DEVICE_OBSERVE, "actor": "human", "params": {} }),
    );
    assert_eq!(
        rc, -2,
        "cleared host handler must return unsupported: {res}"
    );

    // Malformed JSON returns structured `-1` invalid_input error without panicking.
    #[allow(unsafe_code)]
    unsafe {
        let bad = "{not-json";
        let rc = ironside_app_dispatch_os_capability_json(handle, bad.as_ptr(), bad.len());
        assert_eq!(rc, -1);
        let raw = ironside_app_take_os_capability_result_json(handle);
        assert!(!raw.is_null());
        let parsed: Value = serde_json::from_str(CStr::from_ptr(raw).to_str().unwrap()).unwrap();
        ironside_string_free(raw);
        assert_eq!(parsed["code"], "invalid_input");
        ironside_app_destroy(handle);
    }
}

#[test]
fn with_memory_os_capabilities_opt_in_double_works_for_headless_tests() {
    let handle = IronsideAppHandle::from_controller(AppController::with_memory_os_capabilities());
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_SECURE_STORAGE_WRITE,
            "actor": "human",
            "params": { "service": "test.svc", "account": "k", "secret_utf8": "mem-val" }
        }),
    );
    assert_eq!(rc, 0, "opt-in memory double write: {res}");
    let (rc, res) = call_os_cap(
        handle,
        json!({
            "action": CAP_SECURE_STORAGE_READ,
            "actor": "human",
            "params": { "service": "test.svc", "account": "k" }
        }),
    );
    assert_eq!(rc, 0, "opt-in memory double read: {res}");
    assert_eq!(res["output"]["secret_utf8"], "mem-val");
    #[allow(unsafe_code)]
    unsafe {
        ironside_app_destroy(handle);
    }
}
