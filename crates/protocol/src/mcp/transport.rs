use std::io::{self, BufRead, BufReader, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use ironside_kernel::KernelChangeEvent;
use serde_json::Value;

use crate::jsonrpc::{
    ERR_INVALID_REQUEST, ERR_PARSE_ERROR, JsonRpcRequest, JsonRpcResponse, read_json_line,
    write_json_line,
};

use super::server::McpServerAdapter;

#[cfg(not(target_arch = "wasm32"))]
const PUSH_POLL_INTERVAL: Duration = Duration::from_millis(20);

#[cfg(not(target_arch = "wasm32"))]
enum WakeSignal {
    Line(io::Result<Option<String>>),
    KernelEvent,
}

fn dispatch_raw_line(adapter: &mut McpServerAdapter, raw_line: &str) -> Option<JsonRpcResponse> {
    match serde_json::from_str::<Value>(raw_line) {
        Err(err) => Some(JsonRpcResponse::err(
            Value::Null,
            ERR_PARSE_ERROR,
            format!("JSON-RPC parse error: {err}"),
            None,
        )),
        Ok(raw_val) => {
            let raw_id = raw_val.get("id").cloned().unwrap_or(Value::Null);
            match serde_json::from_value::<JsonRpcRequest>(raw_val) {
                Ok(req) => adapter.handle_request(req),
                Err(err) => Some(JsonRpcResponse::err(
                    raw_id,
                    ERR_INVALID_REQUEST,
                    format!("invalid JSON-RPC 2.0 request object: {err}"),
                    None,
                )),
            }
        }
    }
}

/// Runs the MCP JSON-RPC 2.0 server loop synchronously over an abstract duplex stream, flushing
/// subscribed resource-update notifications between frames. Works on all targets including `wasm32`.
pub fn serve_stream<R, W>(
    adapter: &mut McpServerAdapter,
    mut reader: R,
    writer: W,
) -> io::Result<()>
where
    R: BufRead,
    W: Write + Send + 'static,
{
    let shared_writer = Arc::new(Mutex::new(writer));
    let pending_events: Arc<Mutex<Vec<KernelChangeEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let event_sink = Arc::clone(&pending_events);

    let _sub = adapter.kernel().subscribe(move |event| {
        if let Ok(mut queue) = event_sink.lock() {
            queue.push(event.clone());
        }
    });

    while let Some(raw_line) = read_json_line(&mut reader)? {
        flush_pending_notifications(adapter, &pending_events, &shared_writer)?;

        if let Some(resp) = dispatch_raw_line(adapter, &raw_line) {
            let mut guard = shared_writer
                .lock()
                .map_err(|_| io::Error::other("writer mutex poisoned"))?;
            write_json_line(&mut *guard, &resp)?;
        }

        flush_pending_notifications(adapter, &pending_events, &shared_writer)?;
    }

    flush_pending_notifications(adapter, &pending_events, &shared_writer)?;
    Ok(())
}

/// Runs the MCP JSON-RPC 2.0 server loop with a dedicated reader thread so subscribed
/// `notifications/resources/updated` frames are flushed promptly to `writer` even while the
/// client stays idle waiting on the stream without sending another request or EOF.
#[cfg(not(target_arch = "wasm32"))]
pub fn serve_stream_with_push<R, W>(
    adapter: &mut McpServerAdapter,
    mut reader: R,
    mut writer: W,
) -> io::Result<()>
where
    R: BufRead + Send + 'static,
    W: Write,
{
    let pending_events: Arc<Mutex<Vec<KernelChangeEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let (wake_tx, wake_rx) = mpsc::channel::<WakeSignal>();

    let event_sink = Arc::clone(&pending_events);
    let kernel_wake = wake_tx.clone();
    let _sub = adapter.kernel().subscribe(move |event| {
        if let Ok(mut queue) = event_sink.lock() {
            queue.push(event.clone());
        }
        let _ = kernel_wake.send(WakeSignal::KernelEvent);
    });

    let reader_wake = wake_tx;
    let reader_thread = std::thread::Builder::new()
        .name("ironside-mcp-reader".to_string())
        .spawn(move || {
            loop {
                match read_json_line(&mut reader) {
                    Ok(Some(line)) => {
                        if reader_wake.send(WakeSignal::Line(Ok(Some(line)))).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {
                        let _ = reader_wake.send(WakeSignal::Line(Ok(None)));
                        break;
                    }
                    Err(err) => {
                        let _ = reader_wake.send(WakeSignal::Line(Err(err)));
                        break;
                    }
                }
            }
        })?;

    loop {
        match wake_rx.recv_timeout(PUSH_POLL_INTERVAL) {
            Ok(WakeSignal::KernelEvent) | Err(mpsc::RecvTimeoutError::Timeout) => {
                flush_pending_to_writer(adapter, &pending_events, &mut writer)?;
            }
            Ok(WakeSignal::Line(Ok(Some(raw_line)))) => {
                flush_pending_to_writer(adapter, &pending_events, &mut writer)?;
                if let Some(resp) = dispatch_raw_line(adapter, &raw_line) {
                    write_json_line(&mut writer, &resp)?;
                }
                flush_pending_to_writer(adapter, &pending_events, &mut writer)?;
            }
            Ok(WakeSignal::Line(Ok(None))) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                flush_pending_to_writer(adapter, &pending_events, &mut writer)?;
                break;
            }
            Ok(WakeSignal::Line(Err(err))) => {
                let _ = reader_thread.join();
                return Err(err);
            }
        }
    }

    let _ = reader_thread.join();
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn flush_pending_to_writer<W: Write>(
    adapter: &McpServerAdapter,
    pending_events: &Arc<Mutex<Vec<KernelChangeEvent>>>,
    writer: &mut W,
) -> io::Result<()> {
    let drained: Vec<_> = {
        let mut queue = pending_events
            .lock()
            .map_err(|_| io::Error::other("event queue mutex poisoned"))?;
        if queue.is_empty() {
            return Ok(());
        }
        std::mem::take(&mut *queue)
    };
    for event in &drained {
        for note in adapter.notifications_for_change(event) {
            write_json_line(writer, &note)?;
        }
    }
    Ok(())
}

fn flush_pending_notifications<W: Write>(
    adapter: &McpServerAdapter,
    pending_events: &Arc<Mutex<Vec<KernelChangeEvent>>>,
    shared_writer: &Arc<Mutex<W>>,
) -> io::Result<()> {
    let drained: Vec<_> = {
        let mut queue = pending_events
            .lock()
            .map_err(|_| io::Error::other("event queue mutex poisoned"))?;
        if queue.is_empty() {
            return Ok(());
        }
        std::mem::take(&mut *queue)
    };
    let mut guard = shared_writer
        .lock()
        .map_err(|_| io::Error::other("writer mutex poisoned"))?;
    for event in &drained {
        for note in adapter.notifications_for_change(event) {
            write_json_line(&mut *guard, &note)?;
        }
    }
    Ok(())
}

pub fn serve_stdio(adapter: &mut McpServerAdapter) -> io::Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        serve_stream_with_push(adapter, BufReader::new(io::stdin()), io::stdout())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let stdin = io::stdin();
        let stdout = io::stdout();
        serve_stream(adapter, BufReader::new(stdin.lock()), stdout)
    }
}

/// Binds a Unix domain socket at `socket_path` (replacing any existing file), accepts a single connection, and serves MCP over it.
#[cfg(unix)]
pub fn serve_unix_socket(
    adapter: &mut McpServerAdapter,
    socket_path: impl AsRef<std::path::Path>,
) -> io::Result<()> {
    use std::os::unix::net::UnixListener;

    let path = socket_path.as_ref();
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    let listener = UnixListener::bind(path)?;
    let (stream, _) = listener.accept()?;
    let reader = BufReader::new(stream.try_clone()?);
    serve_stream_with_push(adapter, reader, stream)
}
