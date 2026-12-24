//! Real Win32 `HWND` / `EDIT` child-window FFI implementation isolated behind [`Win32Backend`].

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{DEFAULT_GUI_FONT, GetStockObject, InvalidateRect};
use windows_sys::Win32::UI::Controls::EM_SETCUEBANNER;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, ES_LEFT,
    GWL_STYLE, GetWindowTextLengthW, GetWindowTextW, HMENU, IsChild, IsWindow, SW_HIDE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetWindowPos, SetWindowTextW, ShowWindow,
    WM_COMMAND, WM_NCDESTROY, WM_SETFONT, WS_BORDER, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_TABSTOP, WS_VISIBLE,
};

use super::super::{NativeIslandError, NativeViewKind};
use super::model::{Win32Backend, Win32RawEvent, encode_utf16_null};

static NEXT_SUBCLASS_ID: AtomicUsize = AtomicUsize::new(0x4952_4F4E_0001);

/// Opaque numeric wrapper around a Win32 `HWND`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Win32Hwnd(usize);

impl Win32Hwnd {
    fn from_raw(hwnd: HWND) -> Self {
        Self(hwnd as usize)
    }

    fn as_raw(self) -> HWND {
        self.0 as HWND
    }

    pub(super) fn as_usize(self) -> usize {
        self.0
    }
}

struct Win32SharedState {
    parent_alive: Cell<bool>,
    subclass_installed: Cell<bool>,
    suppress_echo: Cell<bool>,
    events: RefCell<Vec<Win32RawEvent<Win32Hwnd>>>,
    on_wake: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Win32SharedState {
    fn new() -> Self {
        Self {
            parent_alive: Cell::new(true),
            subclass_installed: Cell::new(false),
            suppress_echo: Cell::new(false),
            events: RefCell::new(Vec::new()),
            on_wake: RefCell::new(None),
        }
    }

    fn push_event(&self, event: Win32RawEvent<Win32Hwnd>) {
        if let Ok(mut queue) = self.events.try_borrow_mut() {
            queue.push(event);
        }
    }

    fn notify_wake(&self, parent_hwnd: HWND) {
        // Clone the `Rc` callback and release the `RefCell` borrow before invoking user code so
        // re-entrant `WM_NCDESTROY` or callback replacement cannot trigger a borrow conflict or UAF.
        let wake = self.on_wake.try_borrow().ok().and_then(|cb| cb.clone());
        if let Some(wake) = wake {
            wake();
            return;
        }
        // SAFETY: `parent_hwnd` is the live parent HWND currently dispatching a window message
        // on the UI thread; `InvalidateRect(hwnd, null, 0)` schedules a redraw without erasing.
        #[allow(unsafe_code)]
        unsafe {
            InvalidateRect(parent_hwnd, ptr::null(), 0);
        }
    }
}

/// Real Windows backend backed by Win32 `EDIT` child windows and a single parent window subclass.
pub struct RealWin32Backend {
    parent_hwnd: HWND,
    subclass_id: usize,
    shared: Rc<Win32SharedState>,
    ref_data_ptr: Option<*const Win32SharedState>,
}

impl RealWin32Backend {
    pub fn from_raw_handle(handle: RawWindowHandle) -> Result<Self, NativeIslandError> {
        let RawWindowHandle::Win32(win32) = handle else {
            return Err(NativeIslandError::UnsupportedWindowHandle {
                detail: "expected RawWindowHandle::Win32 on Windows".into(),
            });
        };
        let parent_hwnd = win32.hwnd.get() as HWND;
        if parent_hwnd.is_null() {
            return Err(NativeIslandError::UnsupportedWindowHandle {
                detail: "parent Win32 HWND is null".into(),
            });
        }
        Ok(Self {
            parent_hwnd,
            subclass_id: NEXT_SUBCLASS_ID.fetch_add(1, Ordering::Relaxed),
            shared: Rc::new(Win32SharedState::new()),
            ref_data_ptr: None,
        })
    }

    pub fn set_wake_callback(&mut self, callback: impl Fn() + 'static) {
        *self.shared.on_wake.borrow_mut() = Some(Rc::new(callback));
    }
}

#[allow(unsafe_code)]
unsafe extern "system" fn parent_subclass_proc(
    hwnd: HWND,
    umsg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uidsubclass: usize,
    dwrefdata: usize,
) -> LRESULT {
    if dwrefdata != 0 {
        // SAFETY: `dwrefdata` originates from `Rc::into_raw` in `install_subclass` and holds a
        // strong reference for the live subclass. Taking a temporary `Rc` guard via
        // `increment_strong_count` + `from_raw` guarantees `Win32SharedState` stays alive for the
        // entire stack frame even if `notify_wake` re-entrantly triggers `WM_NCDESTROY` or teardown.
        let state_ptr = dwrefdata as *const Win32SharedState;
        let state = unsafe {
            Rc::increment_strong_count(state_ptr);
            Rc::from_raw(state_ptr)
        };
        if umsg == WM_NCDESTROY {
            state.parent_alive.set(false);
            state.push_event(Win32RawEvent::ParentDestroyed);
            if state.subclass_installed.replace(false) {
                // SAFETY: `WM_NCDESTROY` is the terminal message for `hwnd`; removing the subclass
                // and reclaiming the single installed strong count cannot race with `remove_subclass`.
                unsafe {
                    RemoveWindowSubclass(hwnd, Some(parent_subclass_proc), uidsubclass);
                    drop(Rc::from_raw(state_ptr));
                }
            }
            drop(state);
            // SAFETY: Always chain to `DefSubclassProc` so winit receives `WM_NCDESTROY`.
            return unsafe { DefSubclassProc(hwnd, umsg, wparam, lparam) };
        }

        if umsg == WM_COMMAND && lparam != 0 && state.parent_alive.get() {
            let notify_code = ((wparam >> 16) & 0xffff) as u32;
            let handle = Win32Hwnd(lparam as usize);
            let event = match notify_code {
                EN_CHANGE if !state.suppress_echo.get() => {
                    Some(Win32RawEvent::TextChanged { handle })
                }
                EN_SETFOCUS => Some(Win32RawEvent::Focused { handle }),
                EN_KILLFOCUS => Some(Win32RawEvent::Blurred { handle }),
                _ => None,
            };
            if let Some(ev) = event {
                state.push_event(ev);
                state.notify_wake(hwnd);
            }
        }
    }

    // SAFETY: Forwarding all messages to `DefSubclassProc` preserves winit's original WNDPROC.
    unsafe { DefSubclassProc(hwnd, umsg, wparam, lparam) }
}

#[cfg(target_pointer_width = "64")]
#[allow(unsafe_code)]
unsafe fn get_window_style(hwnd: HWND) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) }
}

#[cfg(target_pointer_width = "64")]
#[allow(unsafe_code)]
unsafe fn set_window_style(hwnd: HWND, style: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);
    }
}

#[cfg(target_pointer_width = "32")]
#[allow(unsafe_code)]
unsafe fn get_window_style(hwnd: HWND) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongW;
    unsafe { GetWindowLongW(hwnd, GWL_STYLE) as isize }
}

#[cfg(target_pointer_width = "32")]
#[allow(unsafe_code)]
unsafe fn set_window_style(hwnd: HWND, style: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongW;
    unsafe {
        SetWindowLongW(hwnd, GWL_STYLE, style as i32);
    }
}

impl Win32Backend for RealWin32Backend {
    type Handle = Win32Hwnd;

    #[allow(unsafe_code)]
    fn ensure_parent_clip_children(&mut self) -> Result<(), NativeIslandError> {
        // SAFETY: `self.parent_hwnd` is a valid non-null UI-thread HWND validated at construction.
        unsafe {
            let current = get_window_style(self.parent_hwnd);
            let clip_bit = WS_CLIPCHILDREN as isize;
            if (current & clip_bit) == 0 {
                set_window_style(self.parent_hwnd, current | clip_bit);
            }
        }
        Ok(())
    }

    #[allow(unsafe_code)]
    fn install_subclass(&mut self) -> Result<(), NativeIslandError> {
        if self.shared.subclass_installed.get() {
            return Ok(());
        }
        let raw_ptr = Rc::into_raw(Rc::clone(&self.shared));
        // SAFETY: `self.parent_hwnd` is a live UI-thread HWND and `raw_ptr` transfers one strong
        // `Rc` ownership count to `parent_subclass_proc`, reclaimed on failure, `remove_subclass`,
        // or `WM_NCDESTROY`.
        let ok = unsafe {
            SetWindowSubclass(
                self.parent_hwnd,
                Some(parent_subclass_proc),
                self.subclass_id,
                raw_ptr as usize,
            )
        };
        if ok == 0 {
            // SAFETY: Subclass registration failed, so `raw_ptr` was never stored by Win32.
            unsafe {
                drop(Rc::from_raw(raw_ptr));
            }
            return Err(NativeIslandError::PlatformCallFailed {
                op: "SetWindowSubclass",
                detail: "failed to attach Win32 parent window subclass".into(),
            });
        }
        self.ref_data_ptr = Some(raw_ptr);
        self.shared.subclass_installed.set(true);
        Ok(())
    }

    #[allow(unsafe_code)]
    fn remove_subclass(&mut self) {
        if !self.shared.subclass_installed.get() {
            self.ref_data_ptr = None;
            return;
        }
        // SAFETY: `self.subclass_id` matches the installed subclass on `self.parent_hwnd`.
        let removed = unsafe {
            RemoveWindowSubclass(
                self.parent_hwnd,
                Some(parent_subclass_proc),
                self.subclass_id,
            )
        };
        if removed != 0 {
            self.shared.subclass_installed.set(false);
            if let Some(raw_ptr) = self.ref_data_ptr.take() {
                // SAFETY: Subclass removal succeeded so Win32 will no longer invoke
                // `parent_subclass_proc`; reclaim the single strong `Rc` handed off at install.
                unsafe {
                    drop(Rc::from_raw(raw_ptr));
                }
            }
        } else if unsafe { IsWindow(self.parent_hwnd) } == 0
            && self.shared.subclass_installed.replace(false)
        {
            // SAFETY: `IsWindow == 0` guarantees `parent_subclass_proc` can never be dispatched
            // again, and `replace(false)` confirms `WM_NCDESTROY` did not already reclaim `raw_ptr`.
            self.shared.parent_alive.set(false);
            if let Some(raw_ptr) = self.ref_data_ptr.take() {
                unsafe {
                    drop(Rc::from_raw(raw_ptr));
                }
            }
        }
        // If `RemoveWindowSubclass == 0` while `IsWindow != 0`, leave `subclass_installed = true`
        // so `WM_NCDESTROY` reclaims the installed `Rc` exactly once without UAF or leak.
    }

    #[allow(unsafe_code)]
    fn create_edit(
        &mut self,
        control_id: u16,
        rect: (i32, i32, i32, i32),
        value_utf16: &[u16],
        placeholder_utf16: &[u16],
    ) -> Result<Self::Handle, NativeIslandError> {
        let class_name = encode_utf16_null("EDIT");
        let style = WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | (ES_AUTOHSCROLL as u32)
            | (ES_LEFT as u32);
        // SAFETY: All UTF-16 buffers are NUL-terminated and live for the duration of the Win32
        // calls; `self.parent_hwnd` is a valid UI-thread parent window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                value_utf16.as_ptr(),
                style,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                self.parent_hwnd,
                usize::from(control_id) as HMENU,
                ptr::null_mut(),
                ptr::null::<c_void>(),
            )
        };
        if hwnd.is_null() {
            return Err(NativeIslandError::PlatformCallFailed {
                op: "CreateWindowExW",
                detail: "failed to create Win32 EDIT child window".into(),
            });
        }
        // SAFETY: `hwnd` was just created on the UI thread; stock `DEFAULT_GUI_FONT` is owned by
        // GDI and `placeholder_utf16` is NUL-terminated for the synchronous `EM_SETCUEBANNER`.
        unsafe {
            let font = GetStockObject(DEFAULT_GUI_FONT);
            if !font.is_null() {
                SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
            }
            if !placeholder_utf16.is_empty() {
                SendMessageW(
                    hwnd,
                    EM_SETCUEBANNER,
                    1,
                    placeholder_utf16.as_ptr() as LPARAM,
                );
            }
        }
        Ok(Win32Hwnd::from_raw(hwnd))
    }

    #[allow(unsafe_code)]
    fn create_custom_container(
        &mut self,
        control_id: u16,
        rect: (i32, i32, i32, i32),
        visible: bool,
        _kind: &NativeViewKind,
    ) -> Result<Self::Handle, NativeIslandError> {
        let class_name = encode_utf16_null("STATIC");
        let empty_title = encode_utf16_null("");
        let mut style = WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
        if visible {
            style |= WS_VISIBLE;
        }
        // SAFETY: UTF-16 strings are NUL-terminated and live for the duration of `CreateWindowExW`;
        // `self.parent_hwnd` is a validated live UI-thread parent HWND.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                empty_title.as_ptr(),
                style,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                self.parent_hwnd,
                usize::from(control_id) as HMENU,
                ptr::null_mut(),
                ptr::null::<c_void>(),
            )
        };
        if hwnd.is_null() {
            return Err(NativeIslandError::PlatformCallFailed {
                op: "CreateWindowExW",
                detail: "failed to create Win32 custom container child window".into(),
            });
        }
        Ok(Win32Hwnd::from_raw(hwnd))
    }

    #[allow(unsafe_code)]
    fn move_edit(&mut self, handle: Self::Handle, rect: (i32, i32, i32, i32)) {
        // SAFETY: `handle` belongs to a live child EDIT window managed by `Win32HostCore`.
        unsafe {
            SetWindowPos(
                handle.as_raw(),
                ptr::null_mut(),
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    #[allow(unsafe_code)]
    fn set_edit_text(&mut self, handle: Self::Handle, value_utf16: &[u16]) {
        // SAFETY: `handle` is a live EDIT HWND and `value_utf16` is NUL-terminated.
        unsafe {
            SetWindowTextW(handle.as_raw(), value_utf16.as_ptr());
        }
    }

    #[allow(unsafe_code)]
    fn get_edit_text(&self, handle: Self::Handle) -> Vec<u16> {
        // SAFETY: `handle` is a live EDIT HWND; buffer length includes space for NUL terminator.
        unsafe {
            let len = GetWindowTextLengthW(handle.as_raw());
            if len <= 0 {
                return vec![0];
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = GetWindowTextW(handle.as_raw(), buf.as_mut_ptr(), buf.len() as i32);
            let used = copied.max(0) as usize;
            buf.truncate(used.min(buf.len().saturating_sub(1)));
            buf.push(0);
            buf
        }
    }

    #[allow(unsafe_code)]
    fn is_focused(&self, handle: Self::Handle) -> bool {
        // SAFETY: `GetFocus` queries the current thread's focused HWND; `IsChild` detects focus
        // inside a descendant native control hosted by a custom container window.
        unsafe {
            let focused = GetFocus();
            !focused.is_null()
                && (focused == handle.as_raw() || IsChild(handle.as_raw(), focused) != 0)
        }
    }

    #[allow(unsafe_code)]
    fn focus_parent(&mut self) {
        if !self.shared.parent_alive.get() {
            return;
        }
        // SAFETY: `self.parent_hwnd` is alive on the UI thread; restoring focus returns keyboard
        // events from the child EDIT control to winit and the Rust runtime.
        unsafe {
            SetFocus(self.parent_hwnd);
        }
    }

    #[allow(unsafe_code)]
    fn set_edit_visible(&mut self, handle: Self::Handle, visible: bool) {
        if !self.shared.parent_alive.get() {
            return;
        }
        // SAFETY: `handle` is a live child EDIT window created by `create_edit`.
        unsafe {
            ShowWindow(handle.as_raw(), if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    #[allow(unsafe_code)]
    fn destroy_edit(&mut self, handle: Self::Handle) {
        if !self.shared.parent_alive.get() {
            return;
        }
        // SAFETY: `handle` is a live child EDIT window created by `create_edit`.
        unsafe {
            DestroyWindow(handle.as_raw());
        }
    }

    fn drain_raw_events(&mut self) -> Vec<Win32RawEvent<Self::Handle>> {
        std::mem::take(&mut *self.shared.events.borrow_mut())
    }

    fn set_echo_suppressed(&mut self, suppressed: bool) {
        self.shared.suppress_echo.set(suppressed);
    }

    fn is_parent_alive(&self) -> bool {
        self.shared.parent_alive.get()
    }
}
