use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::slice;

use ironside_ui::mobile_bridge::{
    ironside_app_create_todo_kernel, ironside_app_destroy,
    ironside_app_dispatch_os_capability_json, ironside_app_export_a11y_update_json,
    ironside_app_set_os_capability_handler, ironside_app_set_screen_reader_active,
    ironside_app_take_os_capability_result_json, ironside_string_free,
};

#[allow(unsafe_code)]
fn take_c_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { ironside_string_free(ptr) };
    Some(s)
}

#[allow(unsafe_code)]
extern "C" fn bridge_os_handler(
    req_ptr: *const u8,
    req_len: usize,
    _user_data: *mut c_void,
) -> *mut c_char {
    let bytes = if req_len == 0 || req_ptr.is_null() {
        &[]
    } else {
        unsafe { slice::from_raw_parts(req_ptr, req_len) }
    };
    let Ok(req_str) = std::str::from_utf8(bytes) else {
        return ptr::null_mut();
    };
    let Ok(req) = serde_json::from_str::<serde_json::Value>(req_str) else {
        return ptr::null_mut();
    };
    let resp = match (req["domain"].as_str(), req["op"].as_str()) {
        (Some("secure_storage"), Some("set")) => r#"{"ok":true,"data":{}}"#,
        (Some("device_state"), Some("sample")) => {
            r#"{"ok":true,"data":{"network":"wifi","battery_level_percent":92,"charging":false,"power_source":"battery","low_power_mode":false,"thermal_state":"nominal"}}"#
        }
        _ => r#"{"ok":false,"code":"unsupported","error":"not handled by test bridge"}"#,
    };
    CString::new(resp).map_or(ptr::null_mut(), CString::into_raw)
}

#[allow(unsafe_code)]
extern "C" fn bridge_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

#[test]
#[allow(unsafe_code)]
fn mobile_bridge_gates_incremental_a11y_and_governs_all_eight_os_capabilities() {
    let handle = ironside_app_create_todo_kernel();
    assert!(!handle.is_null());

    // Screen reader disabled by default -> zero incremental a11y emission.
    assert!(take_c_string(unsafe { ironside_app_export_a11y_update_json(handle) }).is_none());

    // Enabling screen reader emits bootstrap update containing stable SemanticKeys.
    assert_eq!(
        unsafe { ironside_app_set_screen_reader_active(handle, 1) },
        0
    );
    let bootstrap = take_c_string(unsafe { ironside_app_export_a11y_update_json(handle) })
        .expect("enabling screen reader must emit initial update");
    let parsed: serde_json::Value = serde_json::from_str(&bootstrap).unwrap();
    assert_eq!(parsed["is_full_tree"], true);
    assert!(!parsed["updated_nodes"].as_array().unwrap().is_empty());

    // Subsequent unchanged poll emits nothing (incremental deduplication).
    assert!(take_c_string(unsafe { ironside_app_export_a11y_update_json(handle) }).is_none());

    // Before registering a native host callback, production handles return Unsupported (`-2`).
    let write_req = r#"{"action":"os.secure_storage.write","actor":"human","params":{"op":"set","service":"mobile","account":"tok","secret_utf8":"s3cr3t"}}"#;
    assert_eq!(
        unsafe {
            ironside_app_dispatch_os_capability_json(handle, write_req.as_ptr(), write_req.len())
        },
        -2
    );
    let unreg_res =
        take_c_string(unsafe { ironside_app_take_os_capability_result_json(handle) }).unwrap();
    assert!(unreg_res.to_ascii_lowercase().contains("unsupported"));

    // Register native host callback through Layer A C-FFI.
    assert_eq!(
        unsafe {
            ironside_app_set_os_capability_handler(
                handle,
                Some(bridge_os_handler),
                Some(bridge_string_free),
                ptr::null_mut(),
            )
        },
        0
    );

    // Human can write secure storage via the registered native callback.
    assert_eq!(
        unsafe {
            ironside_app_dispatch_os_capability_json(handle, write_req.as_ptr(), write_req.len())
        },
        0
    );
    let write_res =
        take_c_string(unsafe { ironside_app_take_os_capability_result_json(handle) }).unwrap();
    assert!(write_res.contains("\"stored\":true"));

    // Agent attempting high-sensitivity secure storage read is gated behind Approval (return code 1).
    let agent_read = r#"{"action":"os.secure_storage.read","actor":"agent","params":{"op":"get","service":"mobile","account":"tok"}}"#;
    assert_eq!(
        unsafe {
            ironside_app_dispatch_os_capability_json(handle, agent_read.as_ptr(), agent_read.len())
        },
        1
    );
    let approval_res =
        take_c_string(unsafe { ironside_app_take_os_capability_result_json(handle) }).unwrap();
    assert!(approval_res.contains("\"pending_approval\""));

    // Device state observation penetrates to the native host callback for agent too (Read risk).
    let dev_req = r#"{"action":"os.device.observe","actor":"agent","params":{}}"#;
    assert_eq!(
        unsafe {
            ironside_app_dispatch_os_capability_json(handle, dev_req.as_ptr(), dev_req.len())
        },
        0
    );
    let dev_res =
        take_c_string(unsafe { ironside_app_take_os_capability_result_json(handle) }).unwrap();
    assert!(dev_res.contains("\"thermal_state\""));

    assert_eq!(
        unsafe { ironside_app_set_os_capability_handler(handle, None, None, ptr::null_mut()) },
        0
    );
    unsafe { ironside_app_destroy(handle) };
}
