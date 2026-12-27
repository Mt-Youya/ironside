//! Managed wired USB port forwarding (`iproxy` for iOS, `adb reverse` for Android)
//! for `is dev --qr --usb` with automatic cleanup on exit and graceful fallback hints
//! when host tools are absent (ADR-0042 / Ticket 04).

use std::process::{Child, Command, Stdio};

/// Summary of an active or degraded USB forwarding attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbForwardStatus {
    pub ios_active: bool,
    pub android_active: bool,
    pub messages: Vec<String>,
}

/// Pluggable backend for spawning/cleaning up USB port-forwarding tools (mockable in tests).
pub trait UsbForwardBackend {
    fn has_tool(&self, program: &str) -> bool;
    fn spawn_iproxy(&self, port: u16) -> Result<Box<dyn ManagedTunnel>, String>;
    fn start_adb_reverse(&self, port: u16) -> Result<(), String>;
    fn stop_adb_reverse(&self, port: u16);
}

/// Handle to a managed background forwarding child process that terminates on drop.
pub trait ManagedTunnel: Send {
    fn terminate(&mut self);
}

struct ChildTunnel(Child);

impl ManagedTunnel for ChildTunnel {
    fn terminate(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Production host backend invoking real `iproxy` and `adb` binaries on `PATH`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemUsbForwardBackend;

impl UsbForwardBackend for SystemUsbForwardBackend {
    fn has_tool(&self, program: &str) -> bool {
        Command::new(program)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
            || Command::new("which")
                .arg(program)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
    }

    fn spawn_iproxy(&self, port: u16) -> Result<Box<dyn ManagedTunnel>, String> {
        let p = port.to_string();
        let child = Command::new("iproxy")
            .args([&p, &p])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to launch iproxy: {e}"))?;
        Ok(Box::new(ChildTunnel(child)))
    }

    fn start_adb_reverse(&self, port: u16) -> Result<(), String> {
        let spec = format!("tcp:{port}");
        let status = Command::new("adb")
            .args(["reverse", &spec, &spec])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("failed to execute adb reverse: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("adb reverse exited with status {status}"))
        }
    }

    fn stop_adb_reverse(&self, port: u16) {
        let spec = format!("tcp:{port}");
        let _ = Command::new("adb")
            .args(["reverse", "--remove", &spec])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// RAII guard owning managed USB forwarding tunnels and cleaning them up on `Drop`.
pub struct UsbForwardGuard<'a> {
    port: u16,
    backend: &'a dyn UsbForwardBackend,
    iproxy: Option<Box<dyn ManagedTunnel>>,
    android_active: bool,
    status: UsbForwardStatus,
}

impl<'a> UsbForwardGuard<'a> {
    /// Probes `iproxy` and `adb`, starts any available tunnels, and collects graceful
    /// fallback instructions for any missing tool.
    pub fn start(port: u16, backend: &'a dyn UsbForwardBackend) -> Self {
        let mut messages = Vec::new();
        let mut iproxy = None;
        let mut ios_active = false;
        if backend.has_tool("iproxy") {
            match backend.spawn_iproxy(port) {
                Ok(tunnel) => {
                    iproxy = Some(tunnel);
                    ios_active = true;
                    messages.push(format!("USB iOS tunnel active: iproxy {port} {port}"));
                }
                Err(err) => {
                    messages.push(format!(
                        "USB iOS tunnel unavailable ({err}); run manually: iproxy {port} {port}"
                    ));
                }
            }
        } else {
            messages.push(format!(
                "USB iOS tool `iproxy` not found (install libimobiledevice/usbmuxd); manual fallback: iproxy {port} {port}"
            ));
        }

        let mut android_active = false;
        if backend.has_tool("adb") {
            match backend.start_adb_reverse(port) {
                Ok(()) => {
                    android_active = true;
                    messages.push(format!(
                        "USB Android tunnel active: adb reverse tcp:{port} tcp:{port}"
                    ));
                }
                Err(err) => {
                    messages.push(format!(
                        "USB Android tunnel unavailable ({err}); run manually: adb reverse tcp:{port} tcp:{port}"
                    ));
                }
            }
        } else {
            messages.push(format!(
                "USB Android tool `adb` not found (install Android Platform Tools); manual fallback: adb reverse tcp:{port} tcp:{port}"
            ));
        }

        Self {
            port,
            backend,
            iproxy,
            android_active,
            status: UsbForwardStatus {
                ios_active,
                android_active,
                messages,
            },
        }
    }

    pub fn status(&self) -> &UsbForwardStatus {
        &self.status
    }
}

impl Drop for UsbForwardGuard<'_> {
    fn drop(&mut self) {
        if let Some(mut tunnel) = self.iproxy.take() {
            tunnel.terminate();
        }
        if self.android_active {
            self.backend.stop_adb_reverse(self.port);
            self.android_active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    struct MockTunnel(Arc<AtomicBool>);
    impl ManagedTunnel for MockTunnel {
        fn terminate(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    struct MockUsbBackend {
        has_iproxy: bool,
        has_adb: bool,
        iproxy_killed: Arc<AtomicBool>,
        adb_removed: Arc<AtomicBool>,
    }

    impl UsbForwardBackend for MockUsbBackend {
        fn has_tool(&self, program: &str) -> bool {
            match program {
                "iproxy" => self.has_iproxy,
                "adb" => self.has_adb,
                _ => false,
            }
        }
        fn spawn_iproxy(&self, _port: u16) -> Result<Box<dyn ManagedTunnel>, String> {
            Ok(Box::new(MockTunnel(Arc::clone(&self.iproxy_killed))))
        }
        fn start_adb_reverse(&self, _port: u16) -> Result<(), String> {
            Ok(())
        }
        fn stop_adb_reverse(&self, _port: u16) {
            self.adb_removed.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn usb_forward_guard_manages_tunnels_and_gracefully_degrades_when_missing() {
        let killed = Arc::new(AtomicBool::new(false));
        let removed = Arc::new(AtomicBool::new(false));
        let backend = MockUsbBackend {
            has_iproxy: true,
            has_adb: true,
            iproxy_killed: Arc::clone(&killed),
            adb_removed: Arc::clone(&removed),
        };
        {
            let guard = UsbForwardGuard::start(9876, &backend);
            assert!(guard.status().ios_active);
            assert!(guard.status().android_active);
        }
        assert!(killed.load(Ordering::SeqCst));
        assert!(removed.load(Ordering::SeqCst));

        // Missing tools degrade gracefully with manual hints.
        let empty = MockUsbBackend {
            has_iproxy: false,
            has_adb: false,
            iproxy_killed: Arc::new(AtomicBool::new(false)),
            adb_removed: Arc::new(AtomicBool::new(false)),
        };
        let guard = UsbForwardGuard::start(9876, &empty);
        assert!(!guard.status().ios_active);
        assert!(!guard.status().android_active);
        let joined = guard.status().messages.join("\n");
        assert!(joined.contains("iproxy 9876 9876"));
        assert!(joined.contains("adb reverse tcp:9876 tcp:9876"));
    }
}
