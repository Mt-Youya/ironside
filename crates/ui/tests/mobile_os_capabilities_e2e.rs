use std::ffi::CStr;

use ironside_core::os_capabilities::{
    CAP_BIOMETRICS_AUTHENTICATE, CAP_CLIPBOARD_READ, CAP_CLIPBOARD_WRITE, CAP_DEEPLINK_OPEN,
    CAP_DEVICE_OBSERVE, CAP_NOTIFICATION_SEND, CAP_PERMISSION_QUERY, CAP_PICKER_OPEN,
    CAP_SECURE_STORAGE_READ, CAP_SECURE_STORAGE_WRITE, CAP_SHARE,
};
use ironside_ui::AppController;
use ironside_ui::mobile_bridge::{
    IronsideAppHandle, ironside_app_destroy, ironside_app_dispatch_os_capability_json,
    ironside_app_take_os_capability_result_json, ironside_string_free,
};
use serde_json::json;

fn call_os_cap(
    handle: *mut IronsideAppHandle,
    payload: serde_json::Value,
) -> (i32, serde_json::Value) {
    let body = payload.to_string();
    #[allow(unsafe_code)]
    unsafe {
        let rc = ironside_app_dispatch_os_capability_json(handle, body.as_ptr(), body.len());
        let raw = ironside_app_take_os_capability_result_json(handle);
        assert!(!raw.is_null(), "expected structured JSON response");
        let parsed: serde_json::Value =
            serde_json::from_str(CStr::from_ptr(raw).to_str().unwrap()).unwrap();
        ironside_string_free(raw);
        // Taking clears the single-shot slot.
        assert!(ironside_app_take_os_capability_result_json(handle).is_null());
        (rc, parsed)
    }
}

#[test]
fn declarative_mobile_cffi_routes_all_eight_os_capability_domains_with_governance() {
    let ctrl = AppController::new();
    let handle = IronsideAppHandle::from_controller(ctrl);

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

    // 2. Permissions query.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_PERMISSION_QUERY, "actor": "human", "params": { "permission": "camera" } }),
    );
    assert_eq!(rc, 0, "permission query: {res}");

    // 3. Biometrics availability / authenticate.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_BIOMETRICS_AUTHENTICATE, "actor": "human", "params": { "reason": "Unlock vault" } }),
    );
    assert_eq!(rc, 0, "biometrics auth: {res}");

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

    // 5. Share & File/Media picker (human succeeds; agent share suspends for approval).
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

    // 8. Device state observe.
    let (rc, res) = call_os_cap(
        handle,
        json!({ "action": CAP_DEVICE_OBSERVE, "actor": "human", "params": {} }),
    );
    assert_eq!(rc, 0, "device observe: {res}");
    assert!(
        res["output"]["thermal_state"].is_string() || res["output"]["connectivity"].is_string(),
        "unexpected device observe payload: {res}"
    );

    // Malformed JSON returns structured `-1` invalid_input error without panicking.
    #[allow(unsafe_code)]
    unsafe {
        let bad = "{not-json";
        let rc = ironside_app_dispatch_os_capability_json(handle, bad.as_ptr(), bad.len());
        assert_eq!(rc, -1);
        let raw = ironside_app_take_os_capability_result_json(handle);
        assert!(!raw.is_null());
        let parsed: serde_json::Value =
            serde_json::from_str(CStr::from_ptr(raw).to_str().unwrap()).unwrap();
        ironside_string_free(raw);
        assert_eq!(parsed["code"], "invalid_input");
        ironside_app_destroy(handle);
    }
}
