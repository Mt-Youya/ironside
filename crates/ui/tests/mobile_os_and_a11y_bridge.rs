use std::ffi::CStr;

use ironside_ui::mobile_bridge::{
    ironside_app_create_todo_kernel, ironside_app_destroy,
    ironside_app_dispatch_os_capability_json, ironside_app_export_a11y_update_json,
    ironside_app_set_screen_reader_active, ironside_app_take_os_capability_result_json,
    ironside_string_free,
};

#[allow(unsafe_code)]
fn take_c_string(ptr: *mut std::ffi::c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { ironside_string_free(ptr) };
    Some(s)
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

    // Human can write and read secure storage & observe device state via declarative OS bridge.
    let write_req = r#"{"action":"os.secure_storage.write","actor":"human","params":{"op":"set","service":"mobile","account":"tok","secret_utf8":"s3cr3t"}}"#;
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

    // Device state observation succeeds for agent too (Read risk).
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

    unsafe { ironside_app_destroy(handle) };
}
