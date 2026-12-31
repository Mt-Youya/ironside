//! Minimal HTTP/1.1 router and WebSocket upgrade handler for the local DevTools web server.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ironside_debug::{clear_network_traces, clear_reactivity_graph};
use serde_json::{Value, json};

use crate::attach::set_highlighted_widget;

use super::DevToolsSharedState;
use super::ui_html::DEVTOOLS_HTML;
use super::ws::{
    WsFrame, compute_accept_key, read_ws_frame, write_ws_pong_frame, write_ws_text_frame,
};

const MAX_HTTP_BODY_BYTES: usize = 64 * 1024;
const WS_POLL_INTERVAL: Duration = Duration::from_millis(40);

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

/// Handles a single incoming TCP client (either HTTP REST/HTML or upgraded WebSocket session).
pub(super) fn handle_connection(mut stream: TcpStream, state: Arc<DevToolsSharedState>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let Ok(Some(req)) = read_http_request(&mut stream) else {
        return;
    };

    let path_only = req.path.split('?').next().unwrap_or("/");
    if req.method == "GET" && path_only == "/ws" {
        if let Some(ws_key) = req.headers.get("sec-websocket-key") {
            let accept = compute_accept_key(ws_key);
            let upgrade = format!(
                "HTTP/1.1 101 Switching Protocols\r\n\
                 Upgrade: websocket\r\n\
                 Connection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            if stream.write_all(upgrade.as_bytes()).is_ok() && stream.flush().is_ok() {
                run_websocket_session(stream, state);
            }
        } else {
            let _ = write_http_response(
                &mut stream,
                400,
                "Bad Request",
                "text/plain; charset=utf-8",
                b"Missing Sec-WebSocket-Key header",
            );
        }
        return;
    }

    match (req.method.as_str(), path_only) {
        ("GET", "/") | ("GET", "/index.html") => {
            let _ = write_http_response(
                &mut stream,
                200,
                "OK",
                "text/html; charset=utf-8",
                DEVTOOLS_HTML.as_bytes(),
            );
        }
        ("GET", "/api/snapshot") => {
            let body = state.snapshot_json();
            let _ = write_http_response(
                &mut stream,
                200,
                "OK",
                "application/json; charset=utf-8",
                body.as_bytes(),
            );
        }
        ("POST", "/api/action") => {
            let result = apply_client_action(&req.body, &state);
            let payload = serde_json::to_string(&result).unwrap_or_else(|_| "{}".to_string());
            let _ = write_http_response(
                &mut stream,
                200,
                "OK",
                "application/json; charset=utf-8",
                payload.as_bytes(),
            );
        }
        _ => {
            let _ = write_http_response(
                &mut stream,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                b"Not Found",
            );
        }
    }
}

fn run_websocket_session(mut stream: TcpStream, state: Arc<DevToolsSharedState>) {
    state.connected_clients.fetch_add(1, Ordering::SeqCst);
    state.bump_revision();
    let _ = stream.set_read_timeout(Some(WS_POLL_INTERVAL));

    let mut last_sent_rev = u64::MAX;
    while !state.shutdown.load(Ordering::Relaxed) {
        let current_rev = state.revision.load(Ordering::Acquire);
        if current_rev != last_sent_rev {
            let payload = state.snapshot_json();
            if write_ws_text_frame(&mut stream, &payload).is_err() {
                break;
            }
            last_sent_rev = current_rev;
        }

        match read_ws_frame(&mut stream) {
            Ok(Some(WsFrame::Text(text))) => {
                let _ = apply_client_action(text.as_bytes(), &state);
            }
            Ok(Some(WsFrame::Ping(data))) => {
                if write_ws_pong_frame(&mut stream, &data).is_err() {
                    break;
                }
            }
            Ok(Some(WsFrame::Close)) => break,
            Ok(Some(WsFrame::Pong(_))) | Ok(None) => {}
            Err(_) => break,
        }
    }

    state.connected_clients.fetch_sub(1, Ordering::SeqCst);
    state.bump_revision();
}

fn apply_client_action(body: &[u8], state: &DevToolsSharedState) -> Value {
    let parsed: Value = serde_json::from_slice(body).unwrap_or_else(|_| json!({}));
    let action = parsed.get("action").and_then(Value::as_str).unwrap_or("");
    match action {
        "clear_network" => {
            clear_network_traces();
            state.refresh_from_live_probes();
            json!({ "ok": true, "action": "clear_network" })
        }
        "clear_reactivity" => {
            clear_reactivity_graph();
            state.refresh_from_live_probes();
            json!({ "ok": true, "action": "clear_reactivity" })
        }
        "highlight" => {
            let widget_id = parsed.get("widget_id").and_then(Value::as_u64);
            set_highlighted_widget(widget_id);
            state.refresh_from_live_probes();
            json!({ "ok": true, "action": "highlight", "widget_id": widget_id })
        }
        "refresh" => {
            state.refresh_from_live_probes();
            json!({ "ok": true, "action": "refresh" })
        }
        other => json!({ "ok": false, "error": format!("unknown action `{other}`") }),
    }
}

fn read_http_request(stream: &mut TcpStream) -> io::Result<Option<HttpRequest>> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(None);
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(None);
    }
    let method = parts[0].to_string();
    let path = parts[1].to_string();

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(MAX_HTTP_BODY_BYTES);
    let mut body = vec![0u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut body)?;
    }

    Ok(Some(HttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}
