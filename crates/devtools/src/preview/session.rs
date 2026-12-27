//! Per-client TCP handshake, message dispatch, and Inspector debug event ingestion
//! for [`super::server::PreviewServer`].

use std::collections::{HashMap, VecDeque};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ironside_debug::{
    DebugEvent, DebugEventKind, DebugLayer, DebugSeverity, DebugValue, debug_counter,
};

use super::asset_cache::PreviewAssetRegistry;
use super::protocol::{
    PREVIEW_PROTOCOL_VERSION, PreviewClientDebugEvent, PreviewClientMsg, PreviewEncoding,
    PreviewErrorCode, PreviewHostMsg, ViewportMetrics, read_frame, write_frame,
};
use super::server::PreviewClientEvent;
use crate::trace::TraceRecord;

pub(crate) struct ClientHandle {
    pub(crate) writer: Arc<Mutex<TcpStream>>,
    pub(crate) encoding: PreviewEncoding,
    pub(crate) viewport: ViewportMetrics,
}

pub(crate) struct SharedServerState {
    pub(crate) token: String,
    pub(crate) next_session_id: AtomicU64,
    pub(crate) next_frame_seq: AtomicU64,
    pub(crate) clients: Mutex<HashMap<u64, ClientHandle>>,
    pub(crate) events: Mutex<VecDeque<PreviewClientEvent>>,
    pub(crate) assets: Mutex<PreviewAssetRegistry>,
    pub(crate) inspector_trace: Arc<Mutex<VecDeque<TraceRecord>>>,
    pub(crate) hello_timeout: Duration,
    pub(crate) heartbeat_interval: Duration,
    pub(crate) idle_timeout: Duration,
    pub(crate) last_tx_instant: Mutex<Option<Instant>>,
    pub(crate) stop: AtomicBool,
}

pub(crate) fn handle_client_connection(stream: TcpStream, state: Arc<SharedServerState>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = stream.set_nodelay(true);
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = stream;
    let writer = Arc::new(Mutex::new(writer_stream));

    let Some(hello) = read_hello_with_timeout(&mut reader, &state.stop, state.hello_timeout) else {
        return;
    };

    let (encoding, viewport) = match hello {
        PreviewClientMsg::Hello {
            protocol_version,
            supported_encodings,
            token,
            viewport,
        } => {
            if protocol_version != PREVIEW_PROTOCOL_VERSION {
                send_error(
                    &writer,
                    PreviewErrorCode::UnsupportedVersion,
                    format!("unsupported protocol version {protocol_version}"),
                );
                return;
            }
            if !constant_time_eq(token.as_bytes(), state.token.as_bytes()) {
                send_error(
                    &writer,
                    PreviewErrorCode::Unauthorized,
                    "invalid preview token".to_string(),
                );
                return;
            }
            let Some(&chosen) = supported_encodings
                .iter()
                .find(|e| matches!(e, PreviewEncoding::Json))
            else {
                send_error(
                    &writer,
                    PreviewErrorCode::UnsupportedEncoding,
                    "no mutually supported encoding".to_string(),
                );
                return;
            };
            (chosen, viewport)
        }
        _ => {
            send_error(
                &writer,
                PreviewErrorCode::MalformedFrame,
                "first message must be Hello".to_string(),
            );
            return;
        }
    };

    let session_id = state.next_session_id.fetch_add(1, Ordering::SeqCst);
    {
        let ack = PreviewHostMsg::HelloAck {
            protocol_version: PREVIEW_PROTOCOL_VERSION,
            encoding,
            session_id,
        };
        if let Ok(mut w) = writer.lock()
            && write_frame(&mut *w, &ack, encoding).is_err()
        {
            return;
        }
    }

    if let Ok(mut clients) = state.clients.lock() {
        clients.insert(
            session_id,
            ClientHandle {
                writer: Arc::clone(&writer),
                encoding,
                viewport: viewport.clone(),
            },
        );
    }
    push_event(
        &state,
        PreviewClientEvent::Connected {
            session_id,
            viewport,
        },
    );

    let mut last_activity = Instant::now();
    let mut last_ping = Instant::now();
    let mut ping_nonce: u64 = 1;

    while !state.stop.load(Ordering::SeqCst) {
        match read_frame::<_, PreviewClientMsg>(&mut reader) {
            Ok((msg, _)) => {
                last_activity = Instant::now();
                dispatch_client_msg(session_id, msg, encoding, &writer, &state);
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if last_activity.elapsed() >= state.idle_timeout {
                    break;
                }
                if last_ping.elapsed() >= state.heartbeat_interval {
                    last_ping = Instant::now();
                    let nonce = ping_nonce;
                    ping_nonce = ping_nonce.wrapping_add(1);
                    if let Ok(mut w) = writer.lock()
                        && write_frame(&mut *w, &PreviewHostMsg::Ping { nonce }, encoding).is_err()
                    {
                        break;
                    }
                }
                continue;
            }
            Err(_) => break,
        }
    }

    if let Ok(mut clients) = state.clients.lock() {
        clients.remove(&session_id);
    }
    push_event(&state, PreviewClientEvent::Disconnected { session_id });
}

fn read_hello_with_timeout(
    reader: &mut TcpStream,
    stop: &AtomicBool,
    timeout: Duration,
) -> Option<PreviewClientMsg> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        match read_frame::<_, PreviewClientMsg>(reader) {
            Ok((msg, _)) => return Some(msg),
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return None,
        }
    }
    None
}

fn dispatch_client_msg(
    session_id: u64,
    msg: PreviewClientMsg,
    encoding: PreviewEncoding,
    writer: &Arc<Mutex<TcpStream>>,
    state: &Arc<SharedServerState>,
) {
    match msg {
        PreviewClientMsg::ViewportChanged { viewport } => {
            if let Ok(mut clients) = state.clients.lock()
                && let Some(handle) = clients.get_mut(&session_id)
            {
                handle.viewport = viewport.clone();
            }
            push_event(
                state,
                PreviewClientEvent::ViewportChanged {
                    session_id,
                    viewport,
                },
            );
        }
        PreviewClientMsg::InputBatch { events } => {
            push_event(state, PreviewClientEvent::InputBatch { session_id, events });
        }
        PreviewClientMsg::RequestAsset { key } => {
            let payload = state
                .assets
                .lock()
                .ok()
                .and_then(|reg| reg.get(&key).cloned());
            let reply = match payload {
                Some(payload) => PreviewHostMsg::AssetData { key, payload },
                None => PreviewHostMsg::Error {
                    code: PreviewErrorCode::AssetNotFound,
                    message: "requested preview asset not found".to_string(),
                },
            };
            if let Ok(mut w) = writer.lock() {
                let _ = write_frame(&mut *w, &reply, encoding);
            }
        }
        PreviewClientMsg::DebugEvents { events } => {
            ingest_client_debug_events(session_id, events, &state.inspector_trace);
        }
        PreviewClientMsg::Ping { nonce } => {
            if let Ok(mut w) = writer.lock() {
                let _ = write_frame(&mut *w, &PreviewHostMsg::Pong { nonce }, encoding);
            }
        }
        PreviewClientMsg::Pong { .. } | PreviewClientMsg::Hello { .. } => {}
        PreviewClientMsg::ResetState => {
            push_event(state, PreviewClientEvent::ResetRequested { session_id });
        }
    }
}

fn ingest_client_debug_events(
    session_id: u64,
    events: Vec<PreviewClientDebugEvent>,
    sink: &Arc<Mutex<VecDeque<TraceRecord>>>,
) {
    let Ok(mut buffer) = sink.lock() else {
        return;
    };
    for ev in events {
        debug_counter!(
            DebugLayer::Platform,
            "preview.input_rtt_us",
            ev.rtt_us as f64
        );
        let mut debug_event = DebugEvent::new(
            ev.frame_seq,
            ev.timestamp_micros,
            DebugLayer::Render,
            DebugEventKind::FrameTiming,
            "preview.client.frame",
            ev.message,
            Some(ev.gpu_frame_us),
        )
        .with_severity(DebugSeverity::Info);
        debug_event.frame_id = ev.frame_seq;
        debug_event
            .fields
            .push(("session_id".to_string(), DebugValue::Int(session_id as i64)));
        debug_event.fields.push((
            "gpu_frame_us".to_string(),
            DebugValue::Int(ev.gpu_frame_us as i64),
        ));
        debug_event.fields.push((
            "dropped_frames".to_string(),
            DebugValue::Int(ev.dropped_frames as i64),
        ));
        debug_event
            .fields
            .push(("rtt_us".to_string(), DebugValue::Int(ev.rtt_us as i64)));
        if buffer.len() >= 2048 {
            buffer.pop_front();
        }
        buffer.push_back(TraceRecord::from(&debug_event));
    }
}

fn push_event(state: &SharedServerState, event: PreviewClientEvent) {
    if let Ok(mut q) = state.events.lock() {
        q.push_back(event);
    }
}

fn send_error(writer: &Arc<Mutex<TcpStream>>, code: PreviewErrorCode, message: String) {
    if let Ok(mut w) = writer.lock() {
        let _ = write_frame(
            &mut *w,
            &PreviewHostMsg::Error { code, message },
            PreviewEncoding::Json,
        );
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
