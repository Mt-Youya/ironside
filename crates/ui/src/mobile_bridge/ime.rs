//! Read-only bidirectional IME geometry and text-context C-FFI entry points.

use std::ffi::{CString, c_char};
use std::ptr;

use super::IronsideAppHandle;

/// Queries the focused editable widget's caret rectangle in logical viewport coordinates
/// (incorporating ancestor scroll, four-sided safe-area insets, soft-keyboard avoidance, and
/// elastic overscroll).
///
/// Writes `(x, y, width, height)` to the out pointers and returns:
/// - `1` when an editable control is currently focused,
/// - `0` when no editable control is focused (out pointers are zeroed),
/// - `-1` when `handle` or any out pointer is `NULL`.
///
/// # Safety
/// `handle` must be null or a valid UI-thread [`IronsideAppHandle`] pointer; all four `out_*`
/// pointers must be valid for non-overlapping `f32` writes when non-null.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_ime_caret_rect(
    handle: *const IronsideAppHandle,
    out_x: *mut f32,
    out_y: *mut f32,
    out_width: *mut f32,
    out_height: *mut f32,
) -> i32 {
    if handle.is_null()
        || out_x.is_null()
        || out_y.is_null()
        || out_width.is_null()
        || out_height.is_null()
    {
        return -1;
    }
    // SAFETY: Caller guarantees shared UI-thread read access to `handle` and writable out pointers.
    let handle = unsafe { &*handle };
    match handle.controller.ime_caret_rect() {
        Some(rect) => {
            unsafe {
                *out_x = rect.x;
                *out_y = rect.y;
                *out_width = rect.width;
                *out_height = rect.height;
            }
            1
        }
        None => {
            unsafe {
                *out_x = 0.0;
                *out_y = 0.0;
                *out_width = 0.0;
                *out_height = 0.0;
            }
            0
        }
    }
}

/// Serializes the focused editable widget's read-only IME geometry and surrounding text context as
/// a NUL-terminated UTF-8 JSON object (`ImeTextContextDto`), or returns `NULL` when `handle` is
/// null, no editable control is focused, or serialization fails.
///
/// `max_before_chars` and `max_after_chars` bound the returned character slices immediately before
/// and after the caret.
///
/// The caller owns any non-null string returned and MUST release it via
/// [`super::ironside_string_free`].
///
/// # Safety
/// `handle` must be null or a valid UI-thread [`IronsideAppHandle`] pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ironside_app_ime_text_context_json(
    handle: *const IronsideAppHandle,
    max_before_chars: usize,
    max_after_chars: usize,
) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Caller guarantees shared UI-thread read access to `handle`.
    let handle = unsafe { &*handle };
    let Some(dto) = handle
        .controller
        .ime_text_context_dto(max_before_chars, max_after_chars)
    else {
        return ptr::null_mut();
    };
    let Ok(json) = serde_json::to_string(&dto) else {
        return ptr::null_mut();
    };
    let Ok(cstr) = CString::new(json) else {
        return ptr::null_mut();
    };
    cstr.into_raw()
}
