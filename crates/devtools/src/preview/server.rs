//! Multi-client LAN TCP `PreviewServer` with ephemeral Token authentication,
//! asset serving, reload status broadcast, and Inspector debug event ingestion (ADR-0042).

use std::collections::{HashMap, VecDeque};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use ironside_core::scene::{ImageId, RenderScene};
use ironside_debug::{DebugEventKind, DebugLayer};

use super::asset_cache::PreviewAssetRegistry;
use super::generate_session_token;
use super::protocol::{
    PreviewEncoding, PreviewHostMsg, PreviewInputEvent, PreviewNativeControlItem, PreviewUri,
    ViewportMetrics, write_frame,
};
use super::session::{SharedServerState, handle_client_connection};
use crate::trace::TraceRecord;

/// Configuration for [`PreviewServer`].
#[derive(Debug, Clone)]
pub struct PreviewServerConfig {
    pub bind_addr: String,
    pub advertise_host: String,
    pub token: Option<String>,
}

impl Default for PreviewServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".to_string(),
            advertise_host: "127.0.0.1".to_string(),
            token: None,
        }
    }
}

/// Events emitted by connected preview clients toward the host application.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewClientEvent {
    Connected {
        session_id: u64,
        viewport: ViewportMetrics,
    },
    ViewportChanged {
        session_id: u64,
        viewport: ViewportMetrics,
    },
    InputBatch {
        session_id: u64,
        events: Vec<PreviewInputEvent>,
    },
    Disconnected {
        session_id: u64,
    },
}

/// Long-lived multi-client TCP server streaming `RenderScene` frames to mobile preview shells.
pub struct PreviewServer {
    local_addr: SocketAddr,
    advertise_host: String,
    state: Arc<SharedServerState>,
    accept_thread: Option<JoinHandle<()>>,
}

impl PreviewServer {
    /// Starts a new preview server with its own internal Inspector trace buffer.
    pub fn start(config: PreviewServerConfig) -> Result<Self, String> {
        Self::start_with_trace_sink(config, Arc::new(Mutex::new(VecDeque::new())))
    }

    /// Starts a new preview server attached to a shared `Inspector` trace buffer so client
    /// diagnostics are immediately visible via Inspector/MCP queries.
    pub fn start_with_trace_sink(
        config: PreviewServerConfig,
        inspector_trace: Arc<Mutex<VecDeque<TraceRecord>>>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(&config.bind_addr)
            .map_err(|e| format!("failed to bind preview server on {}: {e}", config.bind_addr))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("failed to read preview server addr: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("failed to configure nonblocking listener: {e}"))?;

        let token = config.token.unwrap_or_else(generate_session_token);
        let state = Arc::new(SharedServerState {
            token,
            next_session_id: AtomicU64::new(1),
            next_frame_seq: AtomicU64::new(1),
            clients: Mutex::new(HashMap::new()),
            events: Mutex::new(VecDeque::new()),
            assets: Mutex::new(PreviewAssetRegistry::new()),
            inspector_trace,
            stop: AtomicBool::new(false),
        });

        let accept_state = Arc::clone(&state);
        let accept_thread = std::thread::spawn(move || {
            while !accept_state.stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _peer)) => {
                        let worker_state = Arc::clone(&accept_state);
                        std::thread::spawn(move || handle_client_connection(stream, worker_state));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            local_addr,
            advertise_host: config.advertise_host,
            state,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn token(&self) -> &str {
        &self.state.token
    }

    pub fn connection_uri(&self) -> PreviewUri {
        PreviewUri::new(
            self.advertise_host.clone(),
            self.local_addr.port(),
            self.state.token.clone(),
        )
    }

    pub fn connected_client_count(&self) -> usize {
        self.state.clients.lock().map(|c| c.len()).unwrap_or(0)
    }

    /// Returns the most recently reported viewport of any connected client.
    pub fn primary_viewport(&self) -> Option<ViewportMetrics> {
        self.state
            .clients
            .lock()
            .ok()
            .and_then(|c| c.values().next().map(|h| h.viewport.clone()))
    }

    /// Registers an image asset for deduplicated on-demand delivery.
    pub fn register_image(&self, id: ImageId, width: u32, height: u32, rgba: &[u8]) {
        if let Ok(mut reg) = self.state.assets.lock() {
            let _ = reg.register_image(id, width, height, rgba);
        }
    }

    /// Broadcasts a rendered scene frame and `.native()` control snapshot to all connected clients.
    /// Returns `(frame_seq, delivered_client_count)`.
    pub fn broadcast_frame(
        &self,
        kernel_revision: u64,
        scene: &RenderScene,
        native_controls: &[PreviewNativeControlItem],
    ) -> (u64, usize) {
        let _span = ironside_debug::enter_span(
            DebugLayer::Platform,
            DebugEventKind::Span,
            "preview.broadcast_frame",
            "broadcasting preview RenderScene",
            Vec::new(),
        );
        let frame_seq = self.state.next_frame_seq.fetch_add(1, Ordering::SeqCst);
        let required_assets = self
            .state
            .assets
            .lock()
            .map(|mut reg| reg.collect_scene_assets(scene))
            .unwrap_or_default();

        let msg = PreviewHostMsg::Frame {
            frame_seq,
            kernel_revision,
            scene: Box::new(scene.clone()),
            native_controls: native_controls.to_vec(),
            required_assets,
        };
        let (delivered, bytes) = self.broadcast_msg(&msg);
        ironside_debug::push_counter(DebugLayer::Platform, "preview.frame_bytes", bytes as f64);
        (frame_seq, delivered)
    }

    /// Notifies all connected clients that the host app is rebuilding while keeping TCP alive.
    pub fn broadcast_rebuilding(&self, reason: impl Into<String>) -> usize {
        let msg = PreviewHostMsg::Rebuilding {
            reason: reason.into(),
        };
        self.broadcast_msg(&msg).0
    }

    /// Drains pending client lifecycle and input events.
    pub fn drain_events(&self) -> Vec<PreviewClientEvent> {
        self.state
            .events
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    /// Returns a snapshot of client-forwarded debug trace records ingested into the Inspector sink.
    pub fn inspector_records(&self) -> Vec<TraceRecord> {
        self.state
            .inspector_trace
            .lock()
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Stops the server and closes all active sessions.
    pub fn stop(&mut self) {
        self.state.stop.store(true, Ordering::SeqCst);
        if let Ok(mut clients) = self.state.clients.lock() {
            for (_, client) in clients.drain() {
                if let Ok(stream) = client.writer.lock() {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
            }
        }
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }

    fn broadcast_msg(&self, msg: &PreviewHostMsg) -> (usize, usize) {
        let snapshot: Vec<(u64, Arc<Mutex<TcpStream>>, PreviewEncoding)> = self
            .state
            .clients
            .lock()
            .map(|clients| {
                clients
                    .iter()
                    .map(|(&id, h)| (id, Arc::clone(&h.writer), h.encoding))
                    .collect()
            })
            .unwrap_or_default();

        let mut delivered = 0usize;
        let mut last_bytes = 0usize;
        let mut dead = Vec::new();
        for (id, writer, encoding) in snapshot {
            let ok = writer
                .lock()
                .ok()
                .and_then(|mut stream| write_frame(&mut *stream, msg, encoding).ok());
            match ok {
                Some(n) => {
                    delivered += 1;
                    last_bytes = n;
                }
                None => dead.push(id),
            }
        }
        if !dead.is_empty()
            && let Ok(mut clients) = self.state.clients.lock()
        {
            for id in dead {
                clients.remove(&id);
            }
        }
        (delivered, last_bytes)
    }
}

impl Drop for PreviewServer {
    fn drop(&mut self) {
        self.stop();
    }
}
