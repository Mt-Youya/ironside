use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use ironside_debug::{
    CacheMetric, NetworkProtocol, NetworkTraceEntry, ReactivityNodeKind, StorageEntry,
    StorageInspectorProvider, StorageScope, clear_cache_metrics, clear_network_traces,
    clear_reactivity_graph, clear_storage_providers, record_cache_metric, record_network_trace,
    record_reactivity_recompute, record_reactivity_write, register_storage_provider,
};
use serde_json::Value;

use super::ws::{compute_accept_key, read_ws_frame};
use super::{DEVTOOLS_PANELS, DevToolsWebConfig, DevToolsWebServer};

struct TestStorage;

impl StorageInspectorProvider for TestStorage {
    fn provider_name(&self) -> &str {
        "os-prefs"
    }

    fn list_entries(&self) -> Vec<StorageEntry> {
        vec![StorageEntry {
            provider: "os-prefs".to_string(),
            scope: StorageScope::Preferences,
            key: "ui.theme".to_string(),
            value_preview: "dark".to_string(),
            size_bytes: 4,
            redacted: false,
        }]
    }
}

fn http_exchange(port: u16, raw_req: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect loopback");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout");
    stream.write_all(raw_req.as_bytes()).expect("write req");
    stream.flush().expect("flush");
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    resp
}

#[test]
fn rejects_non_loopback_bind_address() {
    let err = DevToolsWebServer::start(DevToolsWebConfig {
        bind_addr: "0.0.0.0:0".to_string(),
        preview_uri: None,
    })
    .err()
    .expect("wildcard bind should be rejected");
    assert!(err.contains("loopback"));
}

#[test]
fn rfc6455_accept_key_matches_standard_vector() {
    assert_eq!(
        compute_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

#[test]
fn serves_html_7_panel_snapshot_actions_and_live_websocket_updates() {
    clear_reactivity_graph();
    clear_cache_metrics();
    clear_storage_providers();
    clear_network_traces();

    record_reactivity_write(42, 3);
    record_reactivity_recompute(ReactivityNodeKind::Memo, 43, &[42]);
    record_cache_metric(CacheMetric {
        name: "GlyphAtlas".to_string(),
        category: "gpu".to_string(),
        entries: 128,
        used_bytes: 1024 * 1024,
        capacity_bytes: 4 * 1024 * 1024,
        hits: 95,
        misses: 5,
        evictions: 0,
    });
    register_storage_provider(Arc::new(TestStorage));
    record_network_trace(NetworkTraceEntry {
        id: "sse-1".to_string(),
        method: "POST".to_string(),
        url: "https://api.example.com/stream".to_string(),
        protocol: NetworkProtocol::Sse,
        status: Some(200),
        duration_ms: 120.0,
        request_bytes: 128,
        response_bytes: 2048,
        streaming_chunks: 12,
        error: None,
        timestamp_us: 1000,
    });

    let mut server = DevToolsWebServer::start(DevToolsWebConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        preview_uri: Some("ironside-dev://127.0.0.1:9001?token=abc".to_string()),
    })
    .expect("start devtools server");
    let port = server.local_port();
    assert!(server.url().starts_with("http://127.0.0.1:"));

    // 1. HTML SPA endpoint
    let html_resp = http_exchange(port, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(html_resp.starts_with("HTTP/1.1 200 OK"));
    for panel in DEVTOOLS_PANELS {
        assert!(
            html_resp.contains(&format!("data-tab=\"{panel}\"")),
            "missing panel tab {panel}"
        );
    }

    // 2. REST 7-panel JSON snapshot
    let json_resp = http_exchange(
        port,
        "GET /api/snapshot HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    let body = json_resp.split("\r\n\r\n").nth(1).expect("http body");
    let parsed: Value = serde_json::from_str(body).expect("valid snapshot json");
    assert_eq!(parsed["reactivity"]["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["cache"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["storage"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["network"].as_array().unwrap().len(), 1);

    // 3. Real RFC 6455 WebSocket upgrade + initial push + live hot-reload push
    let mut ws = TcpStream::connect(("127.0.0.1", port)).expect("connect ws");
    ws.set_read_timeout(Some(Duration::from_secs(3)))
        .expect("ws timeout");
    let upgrade = "GET /ws HTTP/1.1\r\n\
                   Host: 127.0.0.1\r\n\
                   Upgrade: websocket\r\n\
                   Connection: Upgrade\r\n\
                   Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
                   Sec-WebSocket-Version: 13\r\n\r\n";
    ws.write_all(upgrade.as_bytes()).expect("write ws upgrade");
    ws.flush().expect("flush ws");

    let mut header_buf = Vec::new();
    let mut byte = [0u8; 1];
    while !header_buf.ends_with(b"\r\n\r\n") {
        ws.read_exact(&mut byte).expect("read upgrade header");
        header_buf.push(byte[0]);
    }
    let header_str = String::from_utf8(header_buf).expect("utf8 header");
    assert!(header_str.contains("101 Switching Protocols"));
    assert!(header_str.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));

    let first = read_ws_frame(&mut ws)
        .expect("read initial frame")
        .expect("frame present");
    let super::ws::WsFrame::Text(first_json) = first else {
        panic!("expected text frame");
    };
    let first_val: Value = serde_json::from_str(&first_json).expect("ws json");
    assert_eq!(first_val["reload_state"], "ready");

    server.notify_reload_status("rebuilding", "Compiling Rust changes...");
    let second = read_ws_frame(&mut ws)
        .expect("read reload frame")
        .expect("reload frame present");
    let super::ws::WsFrame::Text(second_json) = second else {
        panic!("expected reload text frame");
    };
    let second_val: Value = serde_json::from_str(&second_json).expect("ws reload json");
    assert_eq!(second_val["reload_state"], "rebuilding");
    assert_eq!(second_val["reload_message"], "Compiling Rust changes...");
    drop(ws);

    // 4. POST /api/action clears network traces
    let action_body = r#"{"action":"clear_network"}"#;
    let action_req = format!(
        "POST /api/action HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{action_body}",
        action_body.len()
    );
    let action_resp = http_exchange(port, &action_req);
    assert!(action_resp.contains("\"ok\":true"));

    server.stop();
    clear_reactivity_graph();
    clear_cache_metrics();
    clear_storage_providers();
    clear_network_traces();
}
