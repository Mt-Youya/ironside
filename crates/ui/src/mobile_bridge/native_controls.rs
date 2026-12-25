//! Layer B declarative control-plane C-FFI entry points for Native Control Binding and
//! iOS/mobile System Capabilities (ADR-0030, ADR-0041).

use std::ffi::{CString, c_char};
use std::ptr;
use std::slice;

use super::IronsideAppHandle;

/// Exports all live `.native()` control descriptors as a heap-allocated NUL-terminated UTF-8
/// JSON array, or NULL on error. Caller MUST free via `ironside_string_free`.
///
/// # Safety
/// `handle` must be null or a valid, UI-thread-affine [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_export_native_controls_json(
    handle: *const IronsideAppHandle,
) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Caller guarantees valid read access on the UI thread.
    let handle = unsafe { &*handle };
    let Some(json) = handle.controller.export_native_controls_json() else {
        return ptr::null_mut();
    };
    match CString::new(json) {
        Ok(cstr) => cstr.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

/// Dispatches an inbound `NativeControlEvent` JSON string emitted by a platform native control
/// (`1` handled, `0` ignored, `-1` invalid argument or non-UTF-8).
///
/// # Safety
/// `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
/// When `json_len > 0`, `json_ptr` must be valid for reads of `json_len` bytes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_dispatch_native_control_event_json(
    handle: *mut IronsideAppHandle,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    if handle.is_null() || (json_ptr.is_null() && json_len > 0) {
        return -1;
    }
    let bytes = if json_len == 0 {
        &[]
    } else {
        // SAFETY: Caller guarantees `json_ptr` is readable for `json_len` bytes.
        unsafe { slice::from_raw_parts(json_ptr, json_len) }
    };
    let Ok(json) = std::str::from_utf8(bytes) else {
        return -1;
    };
    // SAFETY: Caller guarantees exclusive UI-thread access.
    let handle = unsafe { &mut *handle };
    i32::from(handle.controller.dispatch_native_control_event_json(json))
}

/// Updates OS Dynamic Type text scale multiplier (`1` changed, `0` unchanged, `-1` invalid).
///
/// # Safety
/// `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_set_dynamic_type_scale(
    handle: *mut IronsideAppHandle,
    scale: f32,
) -> i32 {
    if handle.is_null() || !scale.is_finite() {
        return -1;
    }
    // SAFETY: Caller guarantees exclusive UI-thread access.
    let handle = unsafe { &mut *handle };
    i32::from(handle.controller.set_dynamic_type_scale(scale))
}

/// Updates OS Reduce Motion accessibility preference (`1` changed, `0` unchanged, `-1` null).
///
/// # Safety
/// `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_set_reduce_motion(
    handle: *mut IronsideAppHandle,
    enabled: i32,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees exclusive UI-thread access.
    let handle = unsafe { &mut *handle };
    i32::from(handle.controller.set_reduce_motion(enabled != 0))
}

/// Notifies the engine of an OS low-memory warning (`1` handled, `0` noop, `-1` null).
///
/// # Safety
/// `handle` must be null or a valid, exclusively owned UI-thread [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_on_memory_warning(handle: *mut IronsideAppHandle) -> i32 {
    if handle.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees exclusive UI-thread access.
    let handle = unsafe { &mut *handle };
    i32::from(handle.controller.on_memory_warning())
}

/// Returns the engine's preferred status-bar style (`1 = DarkContent`, `2 = LightContent`,
/// `-1` on null handle).
///
/// # Safety
/// `handle` must be null or a valid, UI-thread-affine [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_preferred_status_bar_style(
    handle: *const IronsideAppHandle,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees valid read access on the UI thread.
    let handle = unsafe { &*handle };
    handle.controller.preferred_status_bar_style()
}
