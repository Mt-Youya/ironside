//! User-facing Debug Mode session assembler (`DebugModeGuard`), live UI snapshot & highlight hooks,
//! and read-only local MCP `2026-07-28` + JSON-RPC 2.0 attach server (ADR-0019 §§4, 5, 6, 8).

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use ironside_debug::{DebugEvent, DebugSink, LayerMask, parse_filter};
use serde_json::{Value, json};

use crate::discovery::{DiscoveryEntry, DiscoveryRegistry};
use crate::doctor::UiDebugSnapshot;
#[cfg(unix)]
use crate::mcp_inspector::{InspectorRpcState, handle_inspector_jsonrpc};
use crate::sink::TerminalPrettySink;
use crate::trace::TraceRecord;

const LIVE_BUFFER_CAP: usize = 4_096;

static LIVE_UI_SNAPSHOT: OnceLock<Arc<Mutex<Option<UiDebugSnapshot>>>> = OnceLock::new();
static HIGHLIGHTED_WIDGET: OnceLock<Arc<Mutex<Option<u64>>>> = OnceLock::new();

fn shared_snapshot_slot() -> Arc<Mutex<Option<UiDebugSnapshot>>> {
    Arc::clone(LIVE_UI_SNAPSHOT.get_or_init(|| Arc::new(Mutex::new(None))))
}

fn shared_highlight_slot() -> Arc<Mutex<Option<u64>>> {
    Arc::clone(HIGHLIGHTED_WIDGET.get_or_init(|| Arc::new(Mutex::new(None))))
}

/// Publishes the latest per-frame [`UiDebugSnapshot`] for live local & MCP inspector queries.
pub fn publish_ui_snapshot(snapshot: UiDebugSnapshot) {
    if let Ok(mut guard) = shared_snapshot_slot().lock() {
        *guard = Some(snapshot);
    }
}

/// Returns the most recently published [`UiDebugSnapshot`], if any.
pub fn latest_ui_snapshot() -> Option<UiDebugSnapshot> {
    shared_snapshot_slot()
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns the widget ID currently highlighted by `ironside-inspector` or an MCP AI Agent.
pub fn highlighted_widget() -> Option<u64> {
    shared_highlight_slot().lock().ok().and_then(|guard| *guard)
}

/// Sets or clears the process-wide debug highlight overlay target without mutating app state.
pub fn set_highlighted_widget(widget_id: Option<u64>) {
    if let Ok(mut guard) = shared_highlight_slot().lock() {
        *guard = widget_id;
    }
}

/// Configuration for [`DebugModeGuard::start`].
#[derive(Debug, Clone)]
pub struct DebugModeConfig {
    pub app_name: String,
    pub filter: Option<String>,
    pub trace_output: Option<PathBuf>,
    pub discovery_dir: Option<PathBuf>,
    pub pretty_stderr: bool,
    pub enable_local_socket: bool,
}

impl DebugModeConfig {
    pub fn new(app_name: impl Into<String>) -> Self {
        Self {
            app_name: app_name.into(),
            filter: None,
            trace_output: None,
            discovery_dir: None,
            pretty_stderr: true,
            enable_local_socket: true,
        }
    }
}

struct SharedLiveSink {
    buffer: Arc<Mutex<VecDeque<TraceRecord>>>,
    trace_file: Option<Arc<Mutex<File>>>,
}

impl DebugSink for SharedLiveSink {
    fn on_events(&mut self, events: &[DebugEvent]) {
        if let Ok(mut buf) = self.buffer.lock() {
            for ev in events {
                let rec = TraceRecord::from(ev);
                if let Some(file) = &self.trace_file
                    && let Ok(mut f) = file.lock()
                    && let Ok(line) = serde_json::to_string(&rec)
                {
                    let _ = writeln!(f, "{line}");
                }
                if buf.len() >= LIVE_BUFFER_CAP {
                    buf.pop_front();
                }
                buf.push_back(rec);
            }
        }
    }
}

/// Active Debug Mode guard managing `DebugSink` registration, `.ironside-trace` recording,
/// discovery advertisement, and the optional read-only local MCP + JSON-RPC attach endpoint.
///
/// Automatically cleans up the discovery file, local socket, and thread on `Drop`.
pub struct DebugModeGuard {
    registry: DiscoveryRegistry,
    pid: u32,
    endpoint: String,
    live_buffer: Arc<Mutex<VecDeque<TraceRecord>>>,
    stop_flag: Arc<AtomicBool>,
    #[cfg(unix)]
    socket_path: Option<PathBuf>,
    #[cfg(unix)]
    listener_thread: Option<std::thread::JoinHandle<()>>,
}

impl DebugModeGuard {
    /// Activates Debug Mode when `IRONSIDE_DEBUG` is set to a truthy filter (`1`, `all`, or
    /// comma-separated layer names like `layout,render`). Optionally records `.ironside-trace`
    /// NDJSON when `IRONSIDE_TRACE=<path>` is also set.
    pub fn from_env(app_name: impl Into<String>) -> Option<Self> {
        let raw = std::env::var("IRONSIDE_DEBUG").ok()?;
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed == "0"
            || trimmed.eq_ignore_ascii_case("false")
            || trimmed.eq_ignore_ascii_case("off")
        {
            return None;
        }
        let mut cfg = DebugModeConfig::new(app_name);
        cfg.filter = Some(trimmed.to_string());
        cfg.trace_output = std::env::var("IRONSIDE_TRACE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        Self::start(cfg).ok()
    }

    /// Starts Debug Mode unconditionally with explicit [`DebugModeConfig`].
    pub fn start(config: DebugModeConfig) -> Result<Self, String> {
        let mask = match &config.filter {
            Some(spec) => parse_filter(spec),
            None => LayerMask::ALL,
        };
        ironside_debug::set_layer_mask(mask);

        if config.pretty_stderr {
            ironside_debug::register_sink(TerminalPrettySink::stderr());
        }

        let live_buffer = Arc::new(Mutex::new(VecDeque::with_capacity(256)));
        let trace_file = match &config.trace_output {
            Some(path) => {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = fs::create_dir_all(parent);
                }
                let file = File::create(path)
                    .map_err(|e| format!("failed to create trace file {}: {e}", path.display()))?;
                Some(Arc::new(Mutex::new(file)))
            }
            None => None,
        };

        ironside_debug::register_sink(SharedLiveSink {
            buffer: Arc::clone(&live_buffer),
            trace_file,
        });

        let registry = match config.discovery_dir {
            Some(dir) => DiscoveryRegistry::new(dir),
            None => DiscoveryRegistry::default(),
        };
        let pid = std::process::id();
        let entry = DiscoveryEntry::for_current_process(&config.app_name, registry.dir());
        let endpoint = entry.endpoint.clone();
        let stop_flag = Arc::new(AtomicBool::new(false));

        #[cfg(unix)]
        let (socket_path, listener_thread) = if config.enable_local_socket {
            spawn_unix_inspector_server(&endpoint, Arc::clone(&live_buffer), Arc::clone(&stop_flag))
        } else {
            (None, None)
        };

        let _ = registry.register(&entry);

        Ok(Self {
            registry,
            pid,
            endpoint,
            live_buffer,
            stop_flag,
            #[cfg(unix)]
            socket_path,
            #[cfg(unix)]
            listener_thread,
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Snapshots all events currently retained in the live ring buffer.
    pub fn snapshot_records(&self) -> Vec<TraceRecord> {
        self.live_buffer
            .lock()
            .map(|buf| buf.iter().cloned().collect())
            .unwrap_or_default()
    }
}

impl Drop for DebugModeGuard {
    fn drop(&mut self) {
        let _ = ironside_debug::flush_to_sinks();
        self.stop_flag.store(true, Ordering::SeqCst);
        #[cfg(unix)]
        {
            if let Some(path) = self.socket_path.take() {
                // Wake accept cleanly, then remove socket file.
                let _ = std::os::unix::net::UnixStream::connect(&path);
                let _ = fs::remove_file(&path);
            }
            if let Some(handle) = self.listener_thread.take() {
                let _ = handle.join();
            }
        }
        let _ = self.registry.unregister(self.pid);
    }
}

/// Drains the thread-local `ironside-debug` ring buffer into all registered `DebugSink`s.
///
/// Hosts call this once per rendered frame when the `debug` feature is enabled.
pub fn flush_frame() -> usize {
    ironside_debug::flush_to_sinks()
}

/// Sends a raw JSON-RPC 2.0 / MCP `2026-07-28` request line to a live local Debug Mode endpoint
/// and returns the full JSON-RPC response object.
pub fn send_raw_jsonrpc_to_endpoint(endpoint: &str, request_line: &str) -> Result<Value, String> {
    #[cfg(unix)]
    {
        use std::io::{BufRead, BufReader};
        use std::os::unix::net::UnixStream;
        use std::time::Duration;

        let mut stream = UnixStream::connect(endpoint)
            .map_err(|e| format!("failed to connect to {endpoint}: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        writeln!(stream, "{}", request_line.trim())
            .map_err(|e| format!("failed to send request: {e}"))?;
        let _ = stream.flush();

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("failed to read response: {e}"))?;
        serde_json::from_str(&line).map_err(|e| format!("invalid JSON response: {e}"))
    }
    #[cfg(not(unix))]
    {
        let _ = (endpoint, request_line);
        Err("local Unix socket attach is only supported on macOS/Linux".to_string())
    }
}

/// Queries a live read-only local Debug Mode endpoint with explicit JSON-RPC `params`.
pub fn query_live_endpoint_with_params(
    endpoint: &str,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
    });
    let line =
        serde_json::to_string(&req).map_err(|e| format!("failed to serialize request: {e}"))?;
    let resp = send_raw_jsonrpc_to_endpoint(endpoint, &line)?;
    if let Some(err) = resp.get("error") {
        return Err(format!("inspector RPC error: {err}"));
    }
    Ok(resp.get("result").cloned().unwrap_or(Value::Null))
}

/// Queries a live read-only local Debug Mode endpoint with empty JSON-RPC parameters.
pub fn query_live_endpoint(endpoint: &str, method: &str) -> Result<Value, String> {
    query_live_endpoint_with_params(endpoint, method, json!({}))
}

#[cfg(unix)]
fn spawn_unix_inspector_server(
    endpoint: &str,
    live_buffer: Arc<Mutex<VecDeque<TraceRecord>>>,
    stop_flag: Arc<AtomicBool>,
) -> (Option<PathBuf>, Option<std::thread::JoinHandle<()>>) {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;

    let path = PathBuf::from(endpoint);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else {
        return (None, None);
    };

    let snapshot_slot = shared_snapshot_slot();
    let highlight_slot = shared_highlight_slot();

    let handle = std::thread::spawn(move || {
        for incoming in listener.incoming() {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut stream) = incoming else {
                continue;
            };
            let mut line = String::new();
            let mut reader = BufReader::new(&stream);
            if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                continue;
            }
            let records: Vec<TraceRecord> = live_buffer
                .lock()
                .map(|b| b.iter().cloned().collect())
                .unwrap_or_default();
            let state = InspectorRpcState::with_shared_slots(
                records,
                Arc::clone(&snapshot_slot),
                Arc::clone(&highlight_slot),
            );
            let resp = handle_inspector_jsonrpc(&state, &line);
            let _ = writeln!(stream, "{resp}");
            let _ = stream.flush();
        }
    });

    (Some(path), Some(handle))
}
