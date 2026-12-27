//! Long-lived LAN `RenderScene` preview relay (`is dev --qr`) and custom native bridge
//! fallback detection (Tickets 02 & 07 / ADR-0042).

use std::fs;
use std::net::{IpAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ironside_core::scene::{ImageId, RenderScene};
use ironside_devtools::attach::{DebugModeConfig, DebugModeGuard};
use ironside_devtools::preview::{
    AppToRelayMsg, PreviewClientEvent, PreviewIpcHost, PreviewNativeControlItem, PreviewServer,
    PreviewServerConfig, PreviewUri, RelayToAppMsg,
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
    pub allow_wildcard_bind: bool,
    pub token: Option<String>,
    /// Optional discovery directory enabling the stable aggregated `DebugModeGuard` + MCP endpoint.
    pub discovery_dir: Option<PathBuf>,
    /// Optional application name advertised in `DiscoveryRegistry`.
    pub app_name: Option<String>,
}

/// Long-lived preview relay wrapping [`PreviewServer`], loopback [`PreviewIpcHost`], and a
/// stable [`DebugModeGuard`] so mobile shells and Inspector/MCP stay connected across rebuilds.
pub struct PreviewRelayHandle {
    server: PreviewServer,
    ipc: PreviewIpcHost,
    debug_guard: Option<DebugModeGuard>,
    uri: PreviewUri,
    qr: QrCode,
    qr_terminal: String,
    usb: bool,
}

impl PreviewRelayHandle {
    /// Starts the preview relay server, loopback IPC host, optional stable Discovery endpoint,
    /// generates the `ironside-dev://` URI, and encodes its QR.
    pub fn start(config: PreviewRelayConfig) -> Result<Self, String> {
        let advertise_host = if config.usb {
            "127.0.0.1".to_string()
        } else {
            config
                .host
                .filter(|h| !h.trim().is_empty())
                .unwrap_or_else(detect_lan_ip)
        };

        let bind_host = if config.usb {
            "127.0.0.1".to_string()
        } else if config.allow_wildcard_bind {
            "0.0.0.0".to_string()
        } else if advertise_host == "localhost" {
            "127.0.0.1".to_string()
        } else {
            advertise_host.clone()
        };
        let bind_addr = format!("{bind_host}:{}", config.port);

        let ipc = PreviewIpcHost::start()?;
        let mut debug_guard = None;
        let server_cfg = PreviewServerConfig {
            bind_addr,
            advertise_host,
            token: config.token,
            usb_only: config.usb,
            allow_wildcard_bind: config.allow_wildcard_bind,
            ..PreviewServerConfig::default()
        };
        let server = if config.discovery_dir.is_some() || config.app_name.is_some() {
            let mut dbg_cfg = DebugModeConfig::new(
                config
                    .app_name
                    .unwrap_or_else(|| "ironside-live-preview".to_string()),
            );
            dbg_cfg.discovery_dir = config.discovery_dir;
            dbg_cfg.pretty_stderr = false;
            dbg_cfg.kernel_forwarder = Some(ipc.kernel_rpc_forwarder(Duration::from_secs(3)));
            let guard = DebugModeGuard::start(dbg_cfg)?;
            let srv = PreviewServer::start_with_trace_sink(server_cfg, guard.live_buffer())?;
            debug_guard = Some(guard);
            srv
        } else {
            PreviewServer::start(server_cfg)?
        };

        let uri = server.connection_uri();
        let qr = QrCode::encode(uri.to_uri_string().as_bytes())?;
        let qr_terminal = qr.render_terminal();

        Ok(Self {
            server,
            ipc,
            debug_guard,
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

    /// Environment variables injecting the loopback IPC address and secret into the child app.
    pub fn child_ipc_env(&self) -> Vec<(String, String)> {
        self.ipc.child_env()
    }

    /// Stable local `DiscoveryRegistry` endpoint aggregating Inspector + Agent Kernel MCP.
    pub fn discovery_endpoint(&self) -> Option<&str> {
        self.debug_guard.as_ref().map(DebugModeGuard::endpoint)
    }

    /// Sends a Level 1 asset/theme-token hot-reload notification to the attached child process.
    pub fn notify_asset_reload(&self, paths: Vec<String>) -> bool {
        self.ipc
            .send_to_app(&RelayToAppMsg::ReloadAssets { paths })
            .is_ok()
    }

    /// Pumps one relay cycle: forwards mobile client events to the active child app via loopback
    /// TCP IPC and streams child-produced frames & bitmap registrations back to mobile clients.
    pub fn pump_once(&self) -> usize {
        let mut forwarded = 0usize;
        for ev in self.server.drain_events() {
            let ipc_msg = match ev {
                PreviewClientEvent::Connected {
                    session_id,
                    viewport,
                } => RelayToAppMsg::SessionConnected {
                    session_id,
                    viewport,
                },
                PreviewClientEvent::ViewportChanged {
                    session_id,
                    viewport,
                } => RelayToAppMsg::ViewportChanged {
                    session_id,
                    viewport,
                },
                PreviewClientEvent::InputBatch { session_id, events } => {
                    RelayToAppMsg::InputBatch { session_id, events }
                }
                PreviewClientEvent::ResetRequested { .. } => RelayToAppMsg::ResetState,
                PreviewClientEvent::Disconnected { session_id } => {
                    RelayToAppMsg::SessionDisconnected { session_id }
                }
            };
            if self.ipc.send_to_app(&ipc_msg).is_ok() {
                forwarded += 1;
            }
        }
        for msg in self.ipc.drain_inbound() {
            match msg {
                AppToRelayMsg::RegisterImage {
                    id,
                    width,
                    height,
                    rgba_base64,
                } => {
                    if let Ok(rgba) = decode_base64_simple(&rgba_base64) {
                        self.server
                            .register_image(ImageId::new(id), width, height, &rgba);
                    }
                    forwarded += 1;
                }
                AppToRelayMsg::SessionFrame {
                    session_id,
                    kernel_revision,
                    scene,
                    native_controls,
                } => {
                    let _ = self.server.send_frame_to_session(
                        session_id,
                        kernel_revision,
                        &scene,
                        &native_controls,
                    );
                    forwarded += 1;
                }
                AppToRelayMsg::Auth { .. } | AppToRelayMsg::KernelRpcResponse { .. } => {}
            }
        }
        forwarded
    }

    /// Stops the preview relay server, IPC host, and discovery guard.
    pub fn stop(&mut self) {
        self.server.stop();
        self.ipc.stop();
        self.debug_guard = None;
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
}

fn decode_base64_simple(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 {
        return Err("invalid base64 length".into());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks_exact(4) {
        let vals: [u8; 4] = [
            b64_val(chunk[0])?,
            b64_val(chunk[1])?,
            if chunk[2] == b'=' {
                0
            } else {
                b64_val(chunk[2])?
            },
            if chunk[3] == b'=' {
                0
            } else {
                b64_val(chunk[3])?
            },
        ];
        out.push((vals[0] << 2) | (vals[1] >> 4));
        if chunk[2] != b'=' {
            out.push((vals[1] << 4) | (vals[2] >> 2));
        }
        if chunk[3] != b'=' {
            out.push((vals[2] << 6) | vals[3]);
        }
    }
    Ok(out)
}

fn b64_val(b: u8) -> Result<u8, String> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(format!("invalid base64 byte: {b}")),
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
