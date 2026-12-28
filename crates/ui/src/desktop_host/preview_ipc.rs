//! Child-process Live Preview loopback IPC bridge (`#[cfg(feature = "debug")]`, ADR-0042).
//!
//! Automatically connects to the long-lived `PreviewIpcHost` (owned by `is dev --qr`) when
//! `IRONSIDE_PREVIEW_IPC_ADDR` and `IRONSIDE_PREVIEW_IPC_SECRET` are present, streaming real
//! `RenderScene` frames and `.native()` control snapshots while routing inbound mobile pointer,
//! scroll, IME, and native-control events back into [`DesktopApp`].

use std::collections::BTreeMap;
use std::time::Duration;

use ironside_core::geometry::Insets;
use ironside_core::theme::SystemColorScheme;
use ironside_devtools::preview::{
    AppToRelayMsg, PreviewInputEvent, PreviewIpcClient, PreviewPointerKind, RelayToAppMsg,
    ViewportMetrics,
};
use ironside_engine::runtime::{
    ImeEventKind, Modifiers as KeyModifiers, PointerButton, PointerEventKind, PointerType,
    ScrollDelta,
};
use ironside_widget::{ThemeMode, set_system_color_scheme, set_theme_mode};

use super::DesktopApp;

const MAX_MESSAGES_PER_PUMP: usize = 64;
const IPC_POLL_TIMEOUT: Duration = Duration::from_millis(1);

/// Summary of one non-blocking [`PreviewIpcBridge::pump`] cycle.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PreviewPumpResult {
    pub messages_processed: usize,
    pub frames_sent: usize,
    pub shutdown_requested: bool,
    pub app_mutated: bool,
}

/// Child-process Live Preview IPC bridge streaming [`DesktopApp`] frames to `PreviewIpcHost`.
pub struct PreviewIpcBridge {
    client: PreviewIpcClient,
    sessions: BTreeMap<u64, ViewportMetrics>,
    last_broadcast_generation: u64,
    last_broadcast_revision: u64,
}

impl PreviewIpcBridge {
    /// Connects automatically when `IRONSIDE_PREVIEW_IPC_ADDR` and `IRONSIDE_PREVIEW_IPC_SECRET`
    /// are present in the process environment.
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(client) = PreviewIpcClient::from_env()? else {
            return Ok(None);
        };
        Ok(Some(Self::from_client(client)))
    }

    /// Connects explicitly to a loopback `PreviewIpcHost` at `addr` with `secret`.
    pub fn connect(addr: &str, secret: &str) -> Result<Self, String> {
        let client = PreviewIpcClient::connect(addr, secret)?;
        Ok(Self::from_client(client))
    }

    fn from_client(client: PreviewIpcClient) -> Self {
        Self {
            client,
            sessions: BTreeMap::new(),
            last_broadcast_generation: u64::MAX,
            last_broadcast_revision: u64::MAX,
        }
    }

    pub fn active_session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn active_session_ids(&self) -> Vec<u64> {
        self.sessions.keys().copied().collect()
    }

    /// Non-blockingly drains inbound relay messages, dispatches remote mobile input into `app`,
    /// pushes fresh `RenderScene` frames for affected sessions, and broadcasts local/kernel updates
    /// to all connected preview sessions.
    pub fn pump(
        &mut self,
        app: &mut DesktopApp,
        kernel_revision: u64,
    ) -> Result<PreviewPumpResult, String> {
        let mut result = PreviewPumpResult::default();
        let mut broadcast_needed = false;

        for _ in 0..MAX_MESSAGES_PER_PUMP {
            let Some(msg) = self.client.recv_timeout(IPC_POLL_TIMEOUT)? else {
                break;
            };
            result.messages_processed += 1;
            match msg {
                RelayToAppMsg::AuthAck => {}
                RelayToAppMsg::SessionConnected {
                    session_id,
                    viewport,
                }
                | RelayToAppMsg::ViewportChanged {
                    session_id,
                    viewport,
                } => {
                    self.sessions.insert(session_id, viewport.clone());
                    apply_viewport_metrics(app, &viewport);
                    self.send_session_frame(session_id, app, kernel_revision)?;
                    result.frames_sent += 1;
                    result.app_mutated = true;
                }
                RelayToAppMsg::InputBatch { session_id, events } => {
                    if !events.is_empty() {
                        for event in events {
                            dispatch_preview_input(app, event);
                        }
                        let _ = app.flush_external_updates();
                        app.request_redraw();
                        result.app_mutated = true;
                    }
                    if self.sessions.contains_key(&session_id) {
                        self.send_session_frame(session_id, app, kernel_revision)?;
                        result.frames_sent += 1;
                    }
                    if self.sessions.len() > 1 {
                        broadcast_needed = true;
                    }
                }
                RelayToAppMsg::SessionDisconnected { session_id } => {
                    self.sessions.remove(&session_id);
                }
                RelayToAppMsg::ReloadAssets { .. } | RelayToAppMsg::ResetState => {
                    let _ = app.flush_external_updates();
                    app.request_redraw();
                    result.app_mutated = true;
                    broadcast_needed = true;
                }
                RelayToAppMsg::KernelRpcRequest { request_id, .. } => {
                    let response_json = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": request_id,
                        "error": {
                            "code": -32601,
                            "message": "kernel RPC forwarding requires a kernel-backed preview session"
                        }
                    })
                    .to_string();
                    self.client.send(&AppToRelayMsg::KernelRpcResponse {
                        request_id,
                        response_json,
                    })?;
                }
                RelayToAppMsg::Shutdown => {
                    result.shutdown_requested = true;
                    break;
                }
            }
        }

        if result.shutdown_requested || self.sessions.is_empty() {
            return Ok(result);
        }

        let external_dirty = app.flush_external_updates();
        if external_dirty {
            result.app_mutated = true;
        }
        let gen_changed = app.scene_generation() != self.last_broadcast_generation
            || kernel_revision != self.last_broadcast_revision;
        if broadcast_needed || (result.frames_sent == 0 && (external_dirty || gen_changed)) {
            let sent = self.broadcast_active_sessions(app, kernel_revision)?;
            result.frames_sent += sent;
        }

        Ok(result)
    }

    fn send_session_frame(
        &mut self,
        session_id: u64,
        app: &DesktopApp,
        kernel_revision: u64,
    ) -> Result<(), String> {
        let scene = app.build_scene().unwrap_or_default();
        let native_controls = app.collect_native_controls();
        self.client.send(&AppToRelayMsg::SessionFrame {
            session_id,
            kernel_revision,
            scene: Box::new(scene),
            native_controls,
        })?;
        self.last_broadcast_generation = app.scene_generation();
        self.last_broadcast_revision = kernel_revision;
        Ok(())
    }

    fn broadcast_active_sessions(
        &mut self,
        app: &DesktopApp,
        kernel_revision: u64,
    ) -> Result<usize, String> {
        let scene = app.build_scene().unwrap_or_default();
        let native_controls = app.collect_native_controls();
        let session_ids: Vec<u64> = self.sessions.keys().copied().collect();
        for session_id in &session_ids {
            self.client.send(&AppToRelayMsg::SessionFrame {
                session_id: *session_id,
                kernel_revision,
                scene: Box::new(scene.clone()),
                native_controls: native_controls.clone(),
            })?;
        }
        self.last_broadcast_generation = app.scene_generation();
        self.last_broadcast_revision = kernel_revision;
        Ok(session_ids.len())
    }
}

fn apply_viewport_metrics(app: &mut DesktopApp, viewport: &ViewportMetrics) {
    let scale = if viewport.scale_factor.is_finite() && viewport.scale_factor > 0.0 {
        viewport.scale_factor
    } else {
        1.0
    };
    let phys_w = (viewport.logical_width.max(1.0) * scale).round().max(1.0) as u32;
    let phys_h = (viewport.logical_height.max(1.0) * scale).round().max(1.0) as u32;
    app.handle_resize(phys_w, phys_h, scale);

    let safe = Insets::new(
        sanitize_non_negative(viewport.safe_area[0]),
        sanitize_non_negative(viewport.safe_area[1]),
        sanitize_non_negative(viewport.safe_area[2]),
        sanitize_non_negative(viewport.safe_area[3]),
    );
    app.set_safe_area_insets(safe);
    app.runtime_mut().set_viewport_offset((safe.left, safe.top));

    let mut prefs = app.runtime().accessibility_preferences();
    if viewport.font_scale.is_finite() && viewport.font_scale > 0.0 {
        prefs.font_scale = viewport.font_scale.clamp(0.5, 3.0);
    }
    prefs.reduced_motion = viewport.reduce_motion;
    app.runtime_mut().set_accessibility_preferences(prefs);
    ironside_widget::set_accessibility_preferences(prefs);

    set_theme_mode(ThemeMode::System);
    set_system_color_scheme(if viewport.dark_mode {
        SystemColorScheme::Dark
    } else {
        SystemColorScheme::Light
    });
    let _ = app.flush_external_updates();
    app.request_redraw();
}

fn dispatch_preview_input(app: &mut DesktopApp, event: PreviewInputEvent) {
    match event {
        PreviewInputEvent::Pointer { kind, position, .. } => {
            let scale = f64::from(app.scale_factor());
            let mapped = match kind {
                PreviewPointerKind::Down => PointerEventKind::Down,
                PreviewPointerKind::Move => PointerEventKind::Move,
                PreviewPointerKind::Up => PointerEventKind::Up,
                PreviewPointerKind::Cancel => PointerEventKind::Cancel,
            };
            let _ = app.handle_physical_pointer(
                mapped,
                f64::from(position.x) * scale,
                f64::from(position.y) * scale,
                PointerButton::Left,
                PointerType::Touch,
                KeyModifiers::default(),
            );
        }
        PreviewInputEvent::Scroll {
            position,
            delta_x,
            delta_y,
        } => {
            let scale = f64::from(app.scale_factor());
            let _ = app.handle_physical_wheel(
                f64::from(position.x) * scale,
                f64::from(position.y) * scale,
                ScrollDelta::Pixels(delta_x, delta_y),
                KeyModifiers::default(),
            );
        }
        PreviewInputEvent::ImePreedit { text, cursor } => {
            let _ = app.handle_ime(ImeEventKind::Preedit {
                text,
                cursor: cursor.map(|c| (c, c)),
            });
        }
        PreviewInputEvent::ImeCommit { text } => {
            let _ = app.handle_ime(ImeEventKind::Commit(text));
        }
        PreviewInputEvent::NativeControl { event } => {
            let _ = app.dispatch_native_control_event(event);
        }
        PreviewInputEvent::KeyboardHeight { .. } | PreviewInputEvent::Hardware { .. } => {
            app.request_redraw();
        }
    }
}

fn sanitize_non_negative(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}
