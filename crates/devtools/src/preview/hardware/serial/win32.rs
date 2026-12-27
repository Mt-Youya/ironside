//! Microsoft Win32 Communications API raw 8N1 serial transport (`\\.\COM<N>`, `DCB`, `COMMTIMEOUTS`).

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;

use super::normalize_windows_com_path;

type Handle = *mut core::ffi::c_void;
const INVALID_HANDLE_VALUE: Handle = (-1isize) as Handle;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;

#[repr(C)]
struct Dcb {
    dcb_length: u32,
    baud_rate: u32,
    flags: u32,
    w_reserved: u16,
    xon_lim: u16,
    xoff_lim: u16,
    byte_size: u8,
    parity: u8,
    stop_bits: u8,
    xon_char: i8,
    xoff_char: i8,
    error_char: i8,
    eof_char: i8,
    evt_char: i8,
    w_reserved1: u16,
}

#[repr(C)]
struct CommTimeouts {
    read_interval_timeout: u32,
    read_total_timeout_multiplier: u32,
    read_total_timeout_constant: u32,
    write_total_timeout_multiplier: u32,
    write_total_timeout_constant: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        lp_file_name: *const u16,
        dw_desired_access: u32,
        dw_share_mode: u32,
        lp_security_attributes: *mut core::ffi::c_void,
        dw_creation_disposition: u32,
        dw_flags_and_attributes: u32,
        h_template_file: Handle,
    ) -> Handle;
    fn GetCommState(h_file: Handle, lp_dcb: *mut Dcb) -> i32;
    fn SetCommState(h_file: Handle, lp_dcb: *const Dcb) -> i32;
    fn SetCommTimeouts(h_file: Handle, lp_comm_timeouts: *const CommTimeouts) -> i32;
    fn WriteFile(
        h_file: Handle,
        lp_buffer: *const u8,
        n_number_of_bytes_to_write: u32,
        lp_number_of_bytes_written: *mut u32,
        lp_overlapped: *mut core::ffi::c_void,
    ) -> i32;
    fn ReadFile(
        h_file: Handle,
        lp_buffer: *mut u8,
        n_number_of_bytes_to_read: u32,
        lp_number_of_bytes_read: *mut u32,
        lp_overlapped: *mut core::ffi::c_void,
    ) -> i32;
    fn CloseHandle(h_object: Handle) -> i32;
}

fn wide_path(port: &str) -> Vec<u16> {
    let normalized = normalize_windows_com_path(port);
    OsStr::new(&normalized)
        .encode_wide()
        .chain(core::iter::once(0))
        .collect()
}

pub(super) fn probe_port_exists(port: &str) -> bool {
    let path = wide_path(port);
    // SAFETY: `path` is a NUL-terminated UTF-16 string and valid handles are closed immediately.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            core::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            core::ptr::null_mut(),
        )
    };
    if handle != INVALID_HANDLE_VALUE {
        // SAFETY: `handle` is valid and uniquely owned.
        unsafe { CloseHandle(handle) };
        true
    } else {
        false
    }
}

pub(super) struct Win32Serial {
    handle: Handle,
}

impl Win32Serial {
    pub(super) fn open(port: &str, baud: u32) -> Result<Self, String> {
        let path = wide_path(port);
        // SAFETY: `path` is a valid NUL-terminated UTF-16 device path.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                core::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(format!(
                "failed to open Win32 serial `{port}`: {}",
                std::io::Error::last_os_error()
            ));
        }
        let serial = Self { handle };
        // SAFETY: `Dcb` is C POD initialized with `dcb_length = size_of::<Dcb>()`.
        let mut dcb: Dcb = unsafe { core::mem::zeroed() };
        dcb.dcb_length = core::mem::size_of::<Dcb>() as u32;
        // SAFETY: `serial.handle` is open and `&mut dcb` is valid.
        if unsafe { GetCommState(serial.handle, &mut dcb) } == 0 {
            return Err(format!(
                "GetCommState failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        dcb.baud_rate = baud;
        dcb.flags = 0x0001; // fBinary = 1, no software flow control
        dcb.byte_size = 8;
        dcb.parity = 0;
        dcb.stop_bits = 0;
        // SAFETY: `serial.handle` is open and `&dcb` is valid.
        if unsafe { SetCommState(serial.handle, &dcb) } == 0 {
            return Err(format!(
                "SetCommState({baud}) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let timeouts = CommTimeouts {
            read_interval_timeout: 5,
            read_total_timeout_multiplier: 0,
            read_total_timeout_constant: 20,
            write_total_timeout_multiplier: 0,
            write_total_timeout_constant: 500,
        };
        // SAFETY: `serial.handle` is open and `&timeouts` is valid.
        let _ = unsafe { SetCommTimeouts(serial.handle, &timeouts) };
        Ok(serial)
    }

    pub(super) fn write_all(&mut self, data: &[u8]) -> Result<(), String> {
        let mut written = 0u32;
        // SAFETY: `self.handle` is open and `data` is valid for `data.len()` bytes.
        let ok = unsafe {
            WriteFile(
                self.handle,
                data.as_ptr(),
                data.len() as u32,
                &mut written,
                core::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(format!(
                "Win32 serial WriteFile failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub(super) fn read_chunk(
        &mut self,
        buf: &mut [u8],
        _timeout: Duration,
    ) -> Result<usize, String> {
        let mut read = 0u32;
        // SAFETY: `self.handle` is open and `buf` is valid for `buf.len()` writable bytes.
        let ok = unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut read,
                core::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(format!(
                "Win32 serial ReadFile failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(read as usize)
    }
}

impl Drop for Win32Serial {
    fn drop(&mut self) {
        // SAFETY: `self.handle` is uniquely owned and closed once.
        unsafe { CloseHandle(self.handle) };
    }
}
