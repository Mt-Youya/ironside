//! Long-lived LAN `RenderScene` preview relay (`is dev --qr`) and custom native bridge
//! fallback detection (Tickets 02 & 07 / ADR-0042).

use std::fs;
use std::net::{IpAddr, UdpSocket};
use std::path::{Path, PathBuf};

use ironside_core::scene::RenderScene;
use ironside_devtools::preview::{
    PreviewNativeControlItem, PreviewServer, PreviewServerConfig, PreviewUri,
};
use serde::Serialize;

use super::qr::QrCode;

const IGNORED_SCAN_DIRS: &[&str] = &[
    "target",
    "node_modules",
    "build",
    "DerivedData",
    "Pods",
    "dist",
    "crates",
    "platform-shells",
    "docs",
    "skills",
    "preview-host",
    "ironside-preview",
];

const MAX_BRIDGE_SCAN_DEPTH: usize = 6;

/// Configuration for starting [`PreviewRelayHandle`].
#[derive(Debug, Clone, Default)]
pub struct PreviewRelayConfig {
    pub host: Option<String>,
    pub port: u16,
    pub usb: bool,
    pub token: Option<String>,
}

/// Long-lived preview relay wrapping [`PreviewServer`] so mobile shells stay connected
/// across `is dev` incremental rebuilds.
pub struct PreviewRelayHandle {
    server: PreviewServer,
    uri: PreviewUri,
    qr: QrCode,
    qr_terminal: String,
    usb: bool,
}

impl PreviewRelayHandle {
    /// Starts the preview relay server, generates the `ironside-dev://` URI, and encodes its QR.
    pub fn start(config: PreviewRelayConfig) -> Result<Self, String> {
        let advertise_host = config
            .host
            .filter(|h| !h.trim().is_empty())
            .unwrap_or_else(detect_lan_ip);

        let bind_host = if matches!(advertise_host.as_str(), "127.0.0.1" | "localhost") {
            "127.0.0.1"
        } else {
            "0.0.0.0"
        };
        let bind_addr = format!("{bind_host}:{}", config.port);

        let server = PreviewServer::start(PreviewServerConfig {
            bind_addr,
            advertise_host,
            token: config.token,
        })?;
        let uri = server.connection_uri();
        let qr = QrCode::encode(uri.to_uri_string().as_bytes())?;
        let qr_terminal = qr.render_terminal();

        Ok(Self {
            server,
            uri,
            qr,
            qr_terminal,
            usb: config.usb,
        })
    }

    pub fn uri_string(&self) -> String {
        self.uri.to_uri_string()
    }

    pub fn local_port(&self) -> u16 {
        self.server.local_addr().port()
    }

    #[cfg(test)]
    pub fn connected_client_count(&self) -> usize {
        self.server.connected_client_count()
    }

    pub fn qr_code(&self) -> &QrCode {
        &self.qr
    }

    /// Broadcasts `Rebuilding` to all connected clients while keeping TCP sockets alive
    /// across incremental Rust rebuilds.
    pub fn notify_rebuilding(&self, reason: impl Into<String>) -> usize {
        self.server.broadcast_rebuilding(reason)
    }

    /// Broadcasts a fresh `RenderScene` frame after rebuild completes.
    pub fn publish_frame(
        &self,
        kernel_revision: u64,
        scene: &RenderScene,
        native_controls: &[PreviewNativeControlItem],
    ) -> (u64, usize) {
        self.server
            .broadcast_frame(kernel_revision, scene, native_controls)
    }

    /// Formats the human-readable startup banner containing the URI, QR code, and optional USB hints.
    pub fn format_banner(&self) -> String {
        let mut out = String::new();
        out.push_str("Ironside Live Preview Relay (ADR-0042)\n");
        out.push_str(&format!("  URI:  {}\n", self.uri_string()));
        out.push_str(&format!("  Port: {}\n", self.local_port()));
        out.push_str(&self.qr_terminal);
        if self.usb {
            out.push_str(&format_usb_forwarding_hints(self.local_port()));
        }
        out
    }

    /// Stops the preview relay server.
    pub fn stop(&mut self) {
        self.server.stop();
    }
}

/// Probes the active LAN IPv4 address via UDP default-route lookup (`8.8.8.8:80`),
/// falling back to `127.0.0.1` when offline or sandboxed.
pub fn detect_lan_ip() -> String {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return "127.0.0.1".to_string();
    };
    if socket.connect("8.8.8.8:80").is_err() {
        return "127.0.0.1".to_string();
    }
    match socket.local_addr().map(|addr| addr.ip()) {
        Ok(IpAddr::V4(ip)) if !ip.is_loopback() && !ip.is_unspecified() => ip.to_string(),
        _ => "127.0.0.1".to_string(),
    }
}

/// Formats wired USB port-forwarding hints for iOS (`iproxy`) and Android (`adb reverse`).
pub fn format_usb_forwarding_hints(port: u16) -> String {
    format!(
        "USB Wired Forwarding:\n  iOS:     iproxy {port} {port}\n  Android: adb reverse tcp:{port} tcp:{port}\n"
    )
}

/// Summary of user-authored custom native bridge files detected in the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CustomNativeBridgeReport {
    pub files: Vec<PathBuf>,
    pub targets: Vec<String>,
}

impl CustomNativeBridgeReport {
    pub fn has_custom_bridges(&self) -> bool {
        !self.files.is_empty()
    }
}

/// Scans `project_root` for user-authored custom native bridge source files
/// (`.swift`, `.kt`, `.ets`) outside framework-owned and build directories.
pub fn detect_custom_native_bridges(project_root: &Path) -> CustomNativeBridgeReport {
    let mut files = Vec::new();
    let mut has_ios = false;
    let mut has_android = false;
    let mut has_harmonyos = false;

    scan_bridge_dir(
        project_root,
        project_root,
        0,
        &mut files,
        &mut has_ios,
        &mut has_android,
        &mut has_harmonyos,
    );

    files.sort();
    let mut targets = Vec::new();
    if has_ios {
        targets.push("ios".to_string());
    }
    if has_android {
        targets.push("android".to_string());
    }
    if has_harmonyos {
        targets.push("harmonyos".to_string());
    }
    CustomNativeBridgeReport { files, targets }
}

fn scan_bridge_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    files: &mut Vec<PathBuf>,
    has_ios: &mut bool,
    has_android: &mut bool,
    has_harmonyos: &mut bool,
) {
    if depth > MAX_BRIDGE_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if IGNORED_SCAN_DIRS.contains(&name_str.as_ref()) {
                continue;
            }
            scan_bridge_dir(
                root,
                &path,
                depth + 1,
                files,
                has_ios,
                has_android,
                has_harmonyos,
            );
        } else if file_type.is_file() {
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            match ext {
                "swift" => *has_ios = true,
                "kt" => *has_android = true,
                "ets" => *has_harmonyos = true,
                _ => continue,
            }
            let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            files.push(rel);
        }
    }
}

/// Formats a clear boundary warning and `is run --target <...>` fallback commands
/// when user-authored custom native bridge files are detected under `is dev --qr`.
pub fn format_custom_bridge_fallback_notice(report: &CustomNativeBridgeReport) -> Option<String> {
    if !report.has_custom_bridges() {
        return None;
    }
    let mut out = String::from(
        "Notice: Custom native bridge sources detected. The generic Preview Host only bundles built-in Ironside controls and cannot compile/load custom native bridges.\n",
    );
    out.push_str("  Detected files:\n");
    for file in report.files.iter().take(5) {
        out.push_str(&format!("    - {}\n", file.display()));
    }
    if report.files.len() > 5 {
        out.push_str(&format!("    - ... ({} more)\n", report.files.len() - 5));
    }
    out.push_str("  Fallback to a full native build:\n");
    for target in &report.targets {
        out.push_str(&format!("    is run --target {target}\n"));
    }
    Some(out)
}
