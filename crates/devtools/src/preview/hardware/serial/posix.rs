//! IEEE Std 1003.1-2024 (POSIX.1-2024, Issue 8) raw 8N1 `termios` serial transport with 64-bit Apple Darwin
//! `<IOKit/serial/ioss.h>` `IOSSIOSPEED` support for high baud rates (921600 / 1500000 / 2000000).

#![allow(unsafe_code)]

use std::ffi::CString;
use std::os::fd::RawFd;
use std::time::Duration;

/// Verified against macOS SDK `<IOKit/serial/ioss.h>`: `#define IOSSIOSPEED _IOW('T', 2, speed_t)`
/// (`sizeof(speed_t) == 8` on 64-bit Darwin -> `0x8008_5402`).
#[cfg(target_os = "macos")]
const IOSSIOSPEED: libc::c_ulong = 0x8008_5402;

pub(super) struct PosixSerial {
    fd: RawFd,
}

impl PosixSerial {
    pub(super) fn open(port: &str, baud: u32) -> Result<Self, String> {
        let c_path = CString::new(port)
            .map_err(|_| format!("serial port path `{port}` contains interior NUL"))?;
        // SAFETY: `c_path` is a valid NUL-terminated C string.
        let fd = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            return Err(format!(
                "failed to open serial port `{port}`: {}",
                std::io::Error::last_os_error()
            ));
        }

        let mut serial = Self { fd };
        serial.configure_raw_8n1(baud)?;
        Ok(serial)
    }

    fn configure_raw_8n1(&mut self, baud: u32) -> Result<(), String> {
        // SAFETY: `termios` is POD and initialized by `tcgetattr` before any reads.
        let mut tio: libc::termios = unsafe { core::mem::zeroed() };
        // SAFETY: `self.fd` is an open serial file descriptor and `&mut tio` is valid.
        if unsafe { libc::tcgetattr(self.fd, &mut tio) } != 0 {
            return Err(format!(
                "tcgetattr failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        // POSIX.1-2024 raw mode: disables canonical line editing, echo, and XON/XOFF (0x11/0x13).
        // SAFETY: `&mut tio` is valid.
        unsafe { libc::cfmakeraw(&mut tio) };
        tio.c_cflag |= libc::CLOCAL | libc::CREAD | libc::CS8;
        tio.c_cflag &= !(libc::PARENB | libc::CSTOPB);
        tio.c_cc[libc::VMIN] = 0;
        tio.c_cc[libc::VTIME] = 1;

        if let Some(std_speed) = standard_posix_speed(baud) {
            // SAFETY: `&mut tio` is valid and `std_speed` is a POSIX `speed_t` constant.
            unsafe {
                libc::cfsetispeed(&mut tio, std_speed);
                libc::cfsetospeed(&mut tio, std_speed);
            }
        }

        // SAFETY: `self.fd` is open and `&tio` is valid.
        if unsafe { libc::tcsetattr(self.fd, libc::TCSANOW, &tio) } != 0 {
            return Err(format!(
                "tcsetattr failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        #[cfg(target_os = "macos")]
        {
            let speed = baud as libc::speed_t;
            // SAFETY: `IOSSIOSPEED` takes a pointer to `libc::speed_t` per `<IOKit/serial/ioss.h>`.
            if unsafe { libc::ioctl(self.fd, IOSSIOSPEED, &speed) } != 0 {
                return Err(format!(
                    "macOS IOSSIOSPEED({baud}) failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
        }
        Ok(())
    }

    pub(super) fn write_all(&mut self, mut data: &[u8]) -> Result<(), String> {
        while !data.is_empty() {
            // SAFETY: `self.fd` is open and `data` points to `data.len()` readable bytes.
            let n = unsafe { libc::write(self.fd, data.as_ptr().cast(), data.len()) };
            if n > 0 {
                data = &data[n as usize..];
            } else {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::WouldBlock {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                return Err(format!("serial write failed: {err}"));
            }
        }
        Ok(())
    }

    pub(super) fn read_chunk(
        &mut self,
        buf: &mut [u8],
        timeout: Duration,
    ) -> Result<usize, String> {
        let mut pfd = libc::pollfd {
            fd: self.fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let wait_ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
        // SAFETY: `&mut pfd` points to 1 valid `pollfd` struct.
        let ready = unsafe { libc::poll(&mut pfd, 1, wait_ms) };
        if ready <= 0 {
            return Ok(0);
        }
        // SAFETY: `self.fd` is open and `buf` points to `buf.len()` writable bytes.
        let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::WouldBlock {
                return Ok(0);
            }
            return Err(format!("serial read failed: {err}"));
        }
        Ok(n as usize)
    }
}

impl Drop for PosixSerial {
    fn drop(&mut self) {
        // SAFETY: `self.fd` is uniquely owned by `PosixSerial` and closed exactly once.
        unsafe {
            libc::close(self.fd);
        }
    }
}

fn standard_posix_speed(baud: u32) -> Option<libc::speed_t> {
    match baud {
        9_600 => Some(libc::B9600),
        19_200 => Some(libc::B19200),
        38_400 => Some(libc::B38400),
        57_600 => Some(libc::B57600),
        115_200 => Some(libc::B115200),
        230_400 => Some(libc::B230400),
        #[cfg(target_os = "linux")]
        460_800 => Some(libc::B460800),
        #[cfg(target_os = "linux")]
        921_600 => Some(libc::B921600),
        #[cfg(target_os = "linux")]
        1_500_000 => Some(libc::B1500000),
        #[cfg(target_os = "linux")]
        2_000_000 => Some(libc::B2000000),
        _ => None,
    }
}
