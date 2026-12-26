//! Layer B declarative C-FFI entry points for screen-reader-gated incremental accessibility
//! patches (ADR-0040 §4) and unified 8-domain OS capabilities governance (ADR-0035 / Ticket 09).

use std::ffi::{CString, c_char};
use std::ptr;
use std::slice;

use super::IronsideAppHandle;

/// Enables (`active != 0`) or disables (`active == 0`) screen-reader gating for incremental
/// accessibility updates (`0` on success, `-1` on null handle).
///
/// # Safety
/// `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_set_screen_reader_active(
    handle: *mut IronsideAppHandle,
    active: i32,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees exclusive UI-thread access to `handle`.
    let handle = unsafe { &mut *handle };
    handle.controller.set_screen_reader_active(active != 0);
    0
}

/// Exports the minimal incremental `A11yTreeUpdateDto` JSON (including `LiveRegion`
/// announcements) when a screen reader is active and changes exist; returns NULL otherwise.
/// Caller MUST free non-NULL strings via `ironside_string_free`.
///
/// # Safety
/// `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_export_a11y_update_json(
    handle: *mut IronsideAppHandle,
) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Caller guarantees exclusive UI-thread access to `handle`.
    let handle = unsafe { &mut *handle };
    let Some(update) = handle.controller.take_a11y_update() else {
        return ptr::null_mut();
    };
    let Ok(json) = serde_json::to_string(&update) else {
        return ptr::null_mut();
    };
    CString::new(json).map_or(ptr::null_mut(), CString::into_raw)
}

/// Dispatches any of the 8 unified ADR-0035 OS capabilities through `AgentKernel` governance
/// (`0` applied, `1` pending approval, `-1` invalid input/null, `-2` denied/error).
///
/// # Safety
/// - `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
/// - When `json_len > 0`, `json_ptr` must point to `json_len` valid readable bytes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_dispatch_os_capability_json(
    handle: *mut IronsideAppHandle,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    if handle.is_null() || (json_len > 0 && json_ptr.is_null()) {
        return -1;
    }
    let bytes = if json_len == 0 {
        &[]
    } else {
        // SAFETY: Caller guarantees `json_ptr` points to `json_len` readable bytes.
        unsafe { slice::from_raw_parts(json_ptr, json_len) }
    };
    let Ok(req_str) = std::str::from_utf8(bytes) else {
        return -1;
    };
    // SAFETY: Caller guarantees exclusive UI-thread access to `handle`.
    let handle = unsafe { &mut *handle };
    handle.controller.dispatch_os_capability_json(req_str)
}

/// Returns and clears the structured UTF-8 JSON result of the most recent OS capability dispatch,
/// or NULL when none is pending. Caller MUST free non-NULL strings via `ironside_string_free`.
///
/// # Safety
/// `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_take_os_capability_result_json(
    handle: *mut IronsideAppHandle,
) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Caller guarantees exclusive UI-thread access to `handle`.
    let handle = unsafe { &mut *handle };
    let Some(json) = handle.controller.take_os_capability_result_json() else {
        return ptr::null_mut();
    };
    CString::new(json).map_or(ptr::null_mut(), CString::into_raw)
}
