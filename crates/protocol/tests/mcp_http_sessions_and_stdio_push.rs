#![cfg(feature = "mcp")]

#[cfg(not(target_arch = "wasm32"))]
use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{self, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Condvar, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, Actor, ActorKind, ActorSelector,
    CapabilityPolicy, CapabilityRule,
};
use ironside_core::semantic::{
    SemanticKey, SemanticNodeDraft, SemanticRole, SemanticTree, SemanticTreeBuilder,
    SemanticTreeError,
};
use ironside_kernel::{AgentKernel, KernelApp, KernelAppMetadata, KernelConfig, KernelHandle};
use ironside_protocol::jsonrpc::JsonRpcRequest;
#[cfg(not(target_arch = "wasm32"))]
use ironside_protocol::mcp::serve_stream_with_push;
use ironside_protocol::mcp::{McpActionCache, McpServerAdapter};
use ironside_protocol::telemetry::NoopProtocolTelemetry;
use serde_json::{Value, json};

struct CountedTaskApp {
    tasks: Vec<(u64, String)>,
    next_id: u64,
    actions_calls: Arc<AtomicUsize>,
}

impl CountedTaskApp {
    fn sample(actions_calls: Arc<AtomicUsize>) -> Self {
        Self {
            tasks: vec![(1, "Seed Task".into())],
            next_id: 2,
            actions_calls,
        }
    }
}

impl KernelApp for CountedTaskApp {
    fn metadata(&self) -> KernelAppMetadata {
        KernelAppMetadata::new("ironside.mcp.session.test", "Session Test App", "0.6.0")
    }

    fn actions(&self) -> Vec<ActionDescriptor> {
        self.actions_calls.fetch_add(1, Ordering::SeqCst);
        vec![ActionDescriptor::new(
            "task.create",
            "Create Task",
            "Create a new task item",
            ActionRisk::Write,
            json!({
                "type": "object",
                "properties": { "title": { "type": "string", "minLength": 1 } },
                "required": ["title"],
                "additionalProperties": false
            }),
        )]
    }

    fn execute(&mut self, request: &ActionRequest) -> Result<Value, ActionError> {
        match request.action.as_str() {
            "task.create" => {
                let title = request.params["title"].as_str().unwrap().to_string();
                let id = self.next_id;
                self.next_id += 1;
                self.tasks.push((id, title.clone()));
                Ok(json!({ "id": id, "title": title }))
            }
            other => Err(ActionError::UnknownAction {
                action: other.to_string(),
            }),
        }
    }

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
        let mut b = SemanticTreeBuilder::new();
        let root = b.set_root(
            SemanticNodeDraft::new(SemanticKey::new("board")?, SemanticRole::Document)
                .with_label("Session Test App"),
        )?;
        let list = b.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("board/tasks")?, SemanticRole::List),
        )?;
        for (id, title) in &self.tasks {
            b.add_child(
                list,
                SemanticNodeDraft::new(
                    SemanticKey::new(format!("board/tasks/item:{id}"))?,
                    SemanticRole::ListItem,
                )
                .with_label(title.clone()),
            )?;
        }
        b.build()
    }
}

fn permissive_kernel_config() -> KernelConfig {
    let policy = CapabilityPolicy::human_and_system_default().with_rule(
        CapabilityRule::allow(ActorSelector::Kind {
            kind: ActorKind::Agent,
        })
        .with_action_pattern("task.*")
        .with_max_risk(ActionRisk::Write),
    );
    KernelConfig::default().with_policy(policy)
}

#[test]
fn shared_action_cache_and_stateless_handler_reuse_validators_on_all_targets() {
    let calls = Arc::new(AtomicUsize::new(0));
    let kernel = AgentKernel::mount_with_config(
        CountedTaskApp::sample(Arc::clone(&calls)),
        permissive_kernel_config(),
    )
    .expect("mount");
    let handle = KernelHandle::local(kernel);
    let cache = Arc::new(McpActionCache::new());

    let stateless = McpServerAdapter::with_shared_cache(
        handle.clone(),
        Actor::system("stateless"),
        Arc::clone(&cache),
        Arc::new(NoopProtocolTelemetry),
    );
    let mut session = McpServerAdapter::with_shared_cache(
        handle,
        Actor::agent("session-agent"),
        cache,
        Arc::new(NoopProtocolTelemetry),
    );

    let baseline = calls.load(Ordering::SeqCst);
    for idx in 1..=3 {
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(idx)),
            method: "tools/call".into(),
            params: Some(json!({
                "name": "task.create",
                "arguments": { "title": "" }
            })),
        };
        let resp = stateless
            .handle_stateless_request(&Actor::agent(format!("a-{idx}")), req)
            .expect("response");
        assert_eq!(resp.error.as_ref().map(|e| e.code), Some(-32006));
    }
    assert_eq!(
        calls.load(Ordering::SeqCst) - baseline,
        1,
        "shared cache should load action schemas once across stateless calls"
    );

    let session_req = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(json!(99)),
        method: "tools/call".into(),
        params: Some(json!({
            "name": "task.create",
            "arguments": { "title": "" }
        })),
    };
    let resp = session.handle_request(session_req).expect("response");
    assert_eq!(resp.error.as_ref().map(|e| e.code), Some(-32006));
    assert_eq!(
        calls.load(Ordering::SeqCst) - baseline,
        1,
        "session adapter sharing McpActionCache should not reload schemas"
    );
}

#[cfg(not(target_arch = "wasm32"))]
struct PipeBuffer {
    bytes: VecDeque<u8>,
    closed: bool,
}

#[cfg(not(target_arch = "wasm32"))]
struct PipeChannel {
    state: Mutex<PipeBuffer>,
    ready: Condvar,
}

#[cfg(not(target_arch = "wasm32"))]
struct PipeReader {
    channel: Arc<PipeChannel>,
}

#[cfg(not(target_arch = "wasm32"))]
struct PipeWriter {
    channel: Arc<PipeChannel>,
}

#[cfg(not(target_arch = "wasm32"))]
fn blocking_pipe() -> (PipeWriter, PipeReader) {
    let channel = Arc::new(PipeChannel {
        state: Mutex::new(PipeBuffer {
            bytes: VecDeque::new(),
            closed: false,
        }),
        ready: Condvar::new(),
    });
    (
        PipeWriter {
            channel: Arc::clone(&channel),
        },
        PipeReader { channel },
    )
}

#[cfg(not(target_arch = "wasm32"))]
impl PipeReader {
    fn read_line_timeout(&self, timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.channel.state.lock().unwrap();
        loop {
            if let Some(pos) = guard.bytes.iter().position(|&b| b == b'\n') {
                let mut line = Vec::with_capacity(pos + 1);
                for _ in 0..=pos {
                    line.push(guard.bytes.pop_front().unwrap());
                }
                return Some(String::from_utf8(line).expect("utf-8 line"));
            }
            if guard.closed {
                if guard.bytes.is_empty() {
                    return None;
                }
                let rest: Vec<u8> = guard.bytes.drain(..).collect();
                return Some(String::from_utf8(rest).expect("utf-8 tail"));
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (new_guard, wait_res) = self
                .channel
                .ready
                .wait_timeout(guard, deadline - now)
                .unwrap();
            guard = new_guard;
            if wait_res.timed_out() && !guard.closed && !guard.bytes.iter().any(|&b| b == b'\n') {
                return None;
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Read for PipeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut guard = self.channel.state.lock().unwrap();
        while guard.bytes.is_empty() && !guard.closed {
            guard = self.channel.ready.wait(guard).unwrap();
        }
        if guard.bytes.is_empty() {
            return Ok(0);
        }
        let n = buf.len().min(guard.bytes.len());
        for slot in buf.iter_mut().take(n) {
            *slot = guard.bytes.pop_front().unwrap();
        }
        Ok(n)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Write for PipeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.channel.state.lock().unwrap();
        if guard.closed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe closed"));
        }
        guard.bytes.extend(buf);
        self.channel.ready.notify_all();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.channel.ready.notify_all();
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PipeWriter {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.channel.state.lock() {
            guard.closed = true;
            self.channel.ready.notify_all();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn stdio_push_flushes_resource_updates_while_client_is_idle_without_eof() {
    let calls = Arc::new(AtomicUsize::new(0));
    let kernel =
        AgentKernel::mount_with_config(CountedTaskApp::sample(calls), permissive_kernel_config())
            .expect("mount");
    let handle = KernelHandle::spawn(kernel);

    let (mut client_to_server_tx, server_rx) = blocking_pipe();
    let (server_tx, client_from_server_rx) = blocking_pipe();

    let server_handle = handle.clone();
    let server_thread = std::thread::spawn(move || {
        let mut adapter = McpServerAdapter::new(server_handle, Actor::agent("stdio-push-agent"));
        serve_stream_with_push(&mut adapter, BufReader::new(server_rx), server_tx)
    });

    // 1. Subscribe over the open pipe and wait for subscription acknowledgement.
    writeln!(
        client_to_server_tx,
        r#"{{"jsonrpc":"2.0","id":1,"method":"resources/subscribe","params":{{"uri":"ironside://semantic/summary"}}}}"#
    )
    .unwrap();
    client_to_server_tx.flush().unwrap();

    let sub_line = client_from_server_rx
        .read_line_timeout(Duration::from_secs(2))
        .expect("expected subscribe response");
    let sub_resp: Value = serde_json::from_str(&sub_line).unwrap();
    assert_eq!(sub_resp["id"], json!(1));
    assert!(sub_resp["error"].is_null());

    // 2. Keep client_to_server_tx OPEN and silent! Trigger external kernel mutation.
    let outcome = handle
        .dispatch(ActionRequest::new(
            Actor::human("alice"),
            "task.create",
            json!({ "title": "Async Push Task" }),
        ))
        .wait()
        .expect("external dispatch succeeds");
    assert!(matches!(
        outcome,
        ironside_core::agent::DispatchOutcome::Applied(_)
    ));

    // 3. Notification MUST arrive promptly while client is idle waiting (no second request, no EOF).
    let pushed_line = client_from_server_rx
        .read_line_timeout(Duration::from_secs(2))
        .expect("expected pushed notification while client stdin remains open and idle");
    let pushed: Value = serde_json::from_str(&pushed_line).unwrap();
    assert_eq!(
        pushed["method"].as_str(),
        Some("notifications/resources/updated")
    );
    assert_eq!(
        pushed["params"]["uri"].as_str(),
        Some("ironside://semantic/summary")
    );
    assert_eq!(pushed["params"]["_meta"]["revision"], json!(1));

    // 4. Unsubscribe over the same persistent stream and verify subsequent mutations are NOT pushed.
    writeln!(
        client_to_server_tx,
        r#"{{"jsonrpc":"2.0","id":2,"method":"resources/unsubscribe","params":{{"uri":"ironside://semantic/summary"}}}}"#
    )
    .unwrap();
    client_to_server_tx.flush().unwrap();
    let unsub_line = client_from_server_rx
        .read_line_timeout(Duration::from_secs(2))
        .expect("expected unsubscribe response");
    let unsub_resp: Value = serde_json::from_str(&unsub_line).unwrap();
    assert_eq!(unsub_resp["id"], json!(2));

    handle
        .dispatch(ActionRequest::new(
            Actor::human("alice"),
            "task.create",
            json!({ "title": "Silent After Unsubscribe" }),
        ))
        .wait()
        .expect("second external dispatch succeeds");
    assert!(
        client_from_server_rx
            .read_line_timeout(Duration::from_millis(120))
            .is_none(),
        "no notification should be pushed after unsubscribe"
    );

    // 5. Closing stdin triggers clean EOF shutdown.
    drop(client_to_server_tx);
    server_thread
        .join()
        .expect("server thread joined")
        .expect("serve_stream_with_push exited cleanly");
}

#[cfg(unix)]
#[test]
fn unix_socket_mcp_pushes_notifications_while_client_is_idle() {
    use ironside_protocol::mcp::serve_unix_socket;
    use std::io::BufRead;
    use std::os::unix::net::UnixStream;

    let calls = Arc::new(AtomicUsize::new(0));
    let kernel =
        AgentKernel::mount_with_config(CountedTaskApp::sample(calls), permissive_kernel_config())
            .expect("mount");
    let handle = KernelHandle::spawn(kernel);

    let sock_path = std::env::temp_dir().join(format!(
        "ironside-mcp-push-test-{}-{}.sock",
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    ));
    let server_sock = sock_path.clone();
    let server_handle = handle.clone();
    let server_thread = std::thread::spawn(move || {
        let mut adapter = McpServerAdapter::new(server_handle, Actor::agent("unix-push-agent"));
        serve_unix_socket(&mut adapter, &server_sock)
    });

    // Wait briefly until listener socket exists.
    let mut client = None;
    for _ in 0..50 {
        if let Ok(s) = UnixStream::connect(&sock_path) {
            client = Some(s);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut client = client.expect("connect to unix socket");
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::new(client.try_clone().unwrap());

    writeln!(
        client,
        r#"{{"jsonrpc":"2.0","id":1,"method":"resources/subscribe","params":{{"uri":"ironside://semantic/tree"}}}}"#
    )
    .unwrap();
    client.flush().unwrap();

    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let resp: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(resp["id"], json!(1));

    // Trigger mutation while socket stays open and silent.
    handle
        .dispatch(ActionRequest::new(
            Actor::human("alice"),
            "task.create",
            json!({ "title": "Unix Socket Push" }),
        ))
        .wait()
        .expect("dispatch ok");

    line.clear();
    reader
        .read_line(&mut line)
        .expect("expected pushed notification over unix socket");
    let note: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        note["method"].as_str(),
        Some("notifications/resources/updated")
    );
    assert_eq!(
        note["params"]["uri"].as_str(),
        Some("ironside://semantic/tree")
    );

    drop(reader);
    drop(client);
    server_thread.join().unwrap().expect("unix server clean");
    let _ = std::fs::remove_file(&sock_path);
}

#[cfg(all(feature = "http", feature = "mcp"))]
mod http_mcp_e2e {
    use super::*;
    use std::collections::HashMap;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use ironside_protocol::http::{
        HEADER_MCP_SESSION_ID, HttpGatewayConfig, HttpServerHandle, StaticTokenAuthenticator,
    };
    use tokio::net::TcpStream;

    const TOKEN_AGENT_A: &str = "tok-mcp-agent-a";
    const TOKEN_AGENT_B: &str = "tok-mcp-agent-b";

    fn mcp_auth() -> StaticTokenAuthenticator {
        StaticTokenAuthenticator::new()
            .with_token(TOKEN_AGENT_A, Actor::agent("mcp-agent-a"))
            .with_token(TOKEN_AGENT_B, Actor::agent("mcp-agent-b"))
    }

    async fn write_all_async(stream: &TcpStream, mut data: &[u8]) {
        while !data.is_empty() {
            stream.writable().await.expect("socket writable");
            match stream.try_write(data) {
                Ok(n) => data = &data[n..],
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => panic!("tcp write error: {e}"),
            }
        }
    }

    async fn read_some_async(stream: &TcpStream, timeout: Duration) -> Option<Vec<u8>> {
        let mut buf = [0u8; 4096];
        loop {
            tokio::time::timeout(timeout, stream.readable())
                .await
                .ok()?
                .ok()?;
            match stream.try_read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => return Some(buf[..n].to_vec()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(_) => return None,
            }
        }
    }

    fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack.windows(needle.len()).position(|w| w == needle)
    }

    fn decode_chunked(mut input: &str) -> String {
        let mut out = String::new();
        while let Some((size_hex, rest)) = input.split_once("\r\n") {
            let size = usize::from_str_radix(size_hex.trim(), 16).unwrap_or(0);
            if size == 0 {
                break;
            }
            out.push_str(&rest[..size]);
            input = &rest[size + 2..];
        }
        out
    }

    async fn raw_http(
        addr: SocketAddr,
        method: &str,
        path: &str,
        token: &str,
        extra_headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> (u16, HashMap<String, String>, String) {
        let stream = TcpStream::connect(addr).await.expect("connect loopback");
        let body_bytes = body.unwrap_or("").as_bytes();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n"
        );
        for &(k, v) in extra_headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if body.is_some() {
            req.push_str("Content-Type: application/json\r\n");
            req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
        }
        req.push_str("\r\n");
        write_all_async(&stream, req.as_bytes()).await;
        if !body_bytes.is_empty() {
            write_all_async(&stream, body_bytes).await;
        }

        let mut raw = Vec::new();
        while let Some(chunk) = read_some_async(&stream, Duration::from_secs(5)).await {
            raw.extend_from_slice(&chunk);
        }
        let text = String::from_utf8(raw).expect("valid utf-8 HTTP response");
        let (head, body_part) = text.split_once("\r\n\r\n").expect("HTTP head/body");
        let mut lines = head.lines();
        let status: u16 = lines
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let mut headers = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let decoded = if headers
            .get("transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
        {
            decode_chunked(body_part)
        } else {
            body_part.to_string()
        };
        (status, headers, decoded)
    }

    struct McpSseClient {
        stream: TcpStream,
        raw_buf: Vec<u8>,
        chunked: bool,
        pending_buf: String,
        eof: bool,
        status: u16,
        headers: HashMap<String, String>,
    }

    impl McpSseClient {
        async fn connect(
            addr: SocketAddr,
            path: &str,
            token: &str,
            extra_headers: &[(&str, &str)],
        ) -> Self {
            let stream = TcpStream::connect(addr).await.expect("connect loopback");
            let mut req = format!(
                "GET {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nAccept: text/event-stream\r\n"
            );
            for &(k, v) in extra_headers {
                req.push_str(&format!("{k}: {v}\r\n"));
            }
            req.push_str("\r\n");
            write_all_async(&stream, req.as_bytes()).await;

            let mut raw_buf = Vec::new();
            let header_end = loop {
                if let Some(pos) = find_bytes(&raw_buf, b"\r\n\r\n") {
                    break pos;
                }
                let chunk = read_some_async(&stream, Duration::from_secs(5))
                    .await
                    .expect("EOF before SSE response headers");
                raw_buf.extend_from_slice(&chunk);
            };

            let head = String::from_utf8(raw_buf[..header_end].to_vec()).unwrap();
            raw_buf.drain(..header_end + 4);
            let mut lines = head.lines();
            let status: u16 = lines
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap()
                .parse()
                .unwrap();
            let mut headers = HashMap::new();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let chunked = headers
                .get("transfer-encoding")
                .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
            let mut client = Self {
                stream,
                raw_buf,
                chunked,
                pending_buf: String::new(),
                eof: false,
                status,
                headers,
            };
            client.drain_raw();
            client
        }

        fn drain_raw(&mut self) -> bool {
            let mut progressed = false;
            if self.chunked {
                while let Some(line_end) = find_bytes(&self.raw_buf, b"\r\n") {
                    let size_str = std::str::from_utf8(&self.raw_buf[..line_end])
                        .unwrap()
                        .trim()
                        .split(';')
                        .next()
                        .unwrap_or("0");
                    let size = usize::from_str_radix(size_str, 16).unwrap();
                    if size == 0 {
                        if self.raw_buf.len() >= line_end + 4 {
                            self.raw_buf.drain(..line_end + 4);
                            self.eof = true;
                        }
                        break;
                    }
                    let needed = line_end + 2 + size + 2;
                    if self.raw_buf.len() < needed {
                        break;
                    }
                    let payload = &self.raw_buf[line_end + 2..line_end + 2 + size];
                    self.pending_buf.push_str(&String::from_utf8_lossy(payload));
                    self.raw_buf.drain(..needed);
                    progressed = true;
                }
            } else if !self.raw_buf.is_empty() {
                self.pending_buf
                    .push_str(&String::from_utf8_lossy(&self.raw_buf));
                self.raw_buf.clear();
                progressed = true;
            }
            progressed
        }

        async fn next_json_message(&mut self, timeout: Duration) -> Option<Value> {
            let deadline = Instant::now() + timeout;
            loop {
                while let Some((end, consume)) = find_double_newline(&self.pending_buf) {
                    let block = self.pending_buf[..end].to_string();
                    self.pending_buf.drain(..consume);
                    let mut data_lines = Vec::new();
                    for raw_line in block.lines() {
                        let line = raw_line.trim_end_matches('\r');
                        if let Some(rest) = line.strip_prefix("data:") {
                            data_lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                        }
                    }
                    if !data_lines.is_empty() {
                        let joined = data_lines.join("\n");
                        return Some(
                            serde_json::from_str(&joined).expect("valid JSON-RPC SSE data"),
                        );
                    }
                }
                if self.eof {
                    return None;
                }
                let now = Instant::now();
                if now >= deadline {
                    return None;
                }
                match read_some_async(&self.stream, deadline - now).await {
                    Some(bytes) => {
                        self.raw_buf.extend_from_slice(&bytes);
                        self.drain_raw();
                    }
                    None => {
                        self.eof = true;
                        return None;
                    }
                }
            }
        }
    }

    fn find_double_newline(s: &str) -> Option<(usize, usize)> {
        let lf = s.find("\n\n").map(|i| (i, i + 2));
        let crlf = s.find("\r\n\r\n").map(|i| (i, i + 4));
        match (lf, crlf) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        }
    }

    #[tokio::test]
    async fn http_mcp_persistent_session_subscribe_sse_push_unsubscribe_and_delete() {
        let calls = Arc::new(AtomicUsize::new(0));
        let kernel = AgentKernel::mount_with_config(
            CountedTaskApp::sample(calls),
            permissive_kernel_config(),
        )
        .unwrap();
        let handle = KernelHandle::spawn(kernel);
        let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let server = HttpServerHandle::bind(
            loopback,
            handle.clone(),
            HttpGatewayConfig::new()
                .with_authenticator(mcp_auth())
                .with_sse_keep_alive_interval(Duration::from_secs(10)),
        )
        .await
        .expect("bind server");
        let addr = server.local_addr();

        // 1. POST /mcp resources/subscribe without session header issues a new Mcp-Session-Id.
        let sub_body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "resources/subscribe",
            "params": { "uri": "ironside://semantic/summary" }
        })
        .to_string();
        let (st, hdrs, body) =
            raw_http(addr, "POST", "/mcp", TOKEN_AGENT_A, &[], Some(&sub_body)).await;
        assert_eq!(st, 200);
        assert_eq!(
            hdrs.get("cache-control").map(String::as_str),
            Some("no-store")
        );
        let session_id = hdrs
            .get(HEADER_MCP_SESSION_ID)
            .expect("expected Mcp-Session-Id header on subscribe")
            .clone();
        assert!(!session_id.is_empty());
        let sub_json: Value = serde_json::from_str(&body).unwrap();
        assert!(sub_json["error"].is_null());

        // 2. Open GET /mcp SSE stream bound to that session.
        let mut sse = McpSseClient::connect(
            addr,
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
        )
        .await;
        assert_eq!(sse.status, 200);
        assert_eq!(
            sse.headers.get("content-type").map(String::as_str),
            Some("text/event-stream; charset=utf-8")
        );
        assert_eq!(
            sse.headers.get(HEADER_MCP_SESSION_ID).map(String::as_str),
            Some(session_id.as_str())
        );

        // 3. Another actor / stateless POST mutates kernel -> SSE pushes JSON-RPC notification.
        let call_body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "task.create",
                "arguments": { "title": "Pushed Over SSE" }
            }
        })
        .to_string();
        let (st_call, _, _) =
            raw_http(addr, "POST", "/mcp", TOKEN_AGENT_B, &[], Some(&call_body)).await;
        assert_eq!(st_call, 200);

        let note1 = sse
            .next_json_message(Duration::from_secs(2))
            .await
            .expect("expected SSE resource update notification");
        assert_eq!(note1["jsonrpc"], json!("2.0"));
        assert_eq!(note1["method"], json!("notifications/resources/updated"));
        assert_eq!(note1["params"]["uri"], json!("ironside://semantic/summary"));
        assert_eq!(note1["params"]["_meta"]["revision"], json!(1));

        // 4. Add second subscription dynamically on same Mcp-Session-Id while SSE stays open.
        let sub_tree = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/subscribe",
            "params": { "uri": "ironside://semantic/tree" }
        })
        .to_string();
        let (st_sub2, hdrs_sub2, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
            Some(&sub_tree),
        )
        .await;
        assert_eq!(st_sub2, 200);
        assert_eq!(
            hdrs_sub2.get(HEADER_MCP_SESSION_ID).map(String::as_str),
            Some(session_id.as_str())
        );

        // Unsubscribe summary so only tree remains subscribed.
        let unsub_summary = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "resources/unsubscribe",
            "params": { "uri": "ironside://semantic/summary" }
        })
        .to_string();
        let (st_unsub, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
            Some(&unsub_summary),
        )
        .await;
        assert_eq!(st_unsub, 200);

        // Trigger rev 2 -> only tree notification arrives.
        handle
            .dispatch(ActionRequest::new(
                Actor::human("alice"),
                "task.create",
                json!({ "title": "Tree Only Task" }),
            ))
            .await
            .expect("dispatch ok");

        let note2 = sse
            .next_json_message(Duration::from_secs(2))
            .await
            .expect("expected tree notification");
        assert_eq!(note2["params"]["uri"], json!("ironside://semantic/tree"));
        assert_eq!(note2["params"]["_meta"]["revision"], json!(2));

        // 5. Different actor cannot hijack or delete Agent A's session (403 Forbidden).
        let (st_hijack, _, _) = raw_http(
            addr,
            "DELETE",
            "/mcp",
            TOKEN_AGENT_B,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
            None,
        )
        .await;
        assert_eq!(st_hijack, 403);

        // 6. Owner deletes session -> 204 No Content and active GET /mcp SSE closes promptly.
        let (st_del, _, del_body) = raw_http(
            addr,
            "DELETE",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
            None,
        )
        .await;
        assert_eq!(st_del, 204);
        assert!(del_body.is_empty());

        assert!(
            sse.next_json_message(Duration::from_secs(2))
                .await
                .is_none(),
            "active SSE stream must close when session is terminated via DELETE /mcp"
        );

        // 7. Subsequent POST / GET / DELETE with deleted session ID all return 404.
        let ping_body = json!({"jsonrpc":"2.0","id":5,"method":"ping","params":{}}).to_string();
        let (st_post_404, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
            Some(&ping_body),
        )
        .await;
        assert_eq!(st_post_404, 404);

        let (st_get_404, _, _) = raw_http(
            addr,
            "GET",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
            None,
        )
        .await;
        assert_eq!(st_get_404, 404);

        let (st_del_404, _, _) = raw_http(
            addr,
            "DELETE",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &session_id)],
            None,
        )
        .await;
        assert_eq!(st_del_404, 404);

        server.shutdown_async().await.expect("clean shutdown");
    }

    #[tokio::test]
    async fn http_mcp_stateless_requests_reuse_shared_compiled_schema_cache() {
        let calls = Arc::new(AtomicUsize::new(0));
        let kernel = AgentKernel::mount_with_config(
            CountedTaskApp::sample(Arc::clone(&calls)),
            permissive_kernel_config(),
        )
        .unwrap();
        let handle = KernelHandle::spawn(kernel);
        let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let server = HttpServerHandle::bind(
            loopback,
            handle,
            HttpGatewayConfig::new().with_authenticator(mcp_auth()),
        )
        .await
        .expect("bind server");
        let addr = server.local_addr();

        // Stateless server/discover without session ID stays cacheable and issues no session header.
        let discover = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {}
        })
        .to_string();
        let (st, hdrs, _) =
            raw_http(addr, "POST", "/mcp", TOKEN_AGENT_A, &[], Some(&discover)).await;
        assert_eq!(st, 200);
        assert_eq!(
            hdrs.get("cache-control").map(String::as_str),
            Some("public, max-age=3600")
        );
        assert!(!hdrs.contains_key(HEADER_MCP_SESSION_ID));

        let baseline_after_mount = calls.load(Ordering::SeqCst);

        // 1. Multiple schema-rejected stateless tools/call requests across different actors:
        // validation fails before kernel.dispatch(), so kernel.actions() is queried ONLY ONCE
        // to populate the shared compiled McpActionCache and 0 times thereafter.
        for idx in 1..=4 {
            let token = if idx % 2 == 0 {
                TOKEN_AGENT_B
            } else {
                TOKEN_AGENT_A
            };
            let bad = json!({
                "jsonrpc": "2.0",
                "id": idx,
                "method": "tools/call",
                "params": {
                    "name": "task.create",
                    "arguments": { "title": "" }
                }
            })
            .to_string();
            let (st_bad, hdrs_bad, raw_bad) =
                raw_http(addr, "POST", "/mcp", token, &[], Some(&bad)).await;
            assert_eq!(st_bad, 200);
            assert!(!hdrs_bad.contains_key(HEADER_MCP_SESSION_ID));
            let resp_bad: Value = serde_json::from_str(&raw_bad).unwrap();
            assert_eq!(resp_bad["error"]["code"], json!(-32006));
        }
        assert_eq!(
            calls.load(Ordering::SeqCst) - baseline_after_mount,
            1,
            "shared MCP schema cache should compile actions once across 4 stateless calls"
        );

        // 2. Valid stateless tools/call requests succeed without handshake and without reloading MCP cache.
        let before_valid_calls = calls.load(Ordering::SeqCst);
        for idx in 1..=3 {
            let token = if idx % 2 == 0 {
                TOKEN_AGENT_B
            } else {
                TOKEN_AGENT_A
            };
            let body = json!({
                "jsonrpc": "2.0",
                "id": idx + 10,
                "method": "tools/call",
                "params": {
                    "name": "task.create",
                    "arguments": { "title": format!("Stateless #{idx}") }
                }
            })
            .to_string();
            let (st, hdrs, raw_body) =
                raw_http(addr, "POST", "/mcp", token, &[], Some(&body)).await;
            assert_eq!(st, 200);
            assert!(!hdrs.contains_key(HEADER_MCP_SESSION_ID));
            let resp: Value = serde_json::from_str(&raw_body).unwrap();
            assert_eq!(
                resp["result"]["structuredContent"]["state"],
                json!("applied")
            );
        }
        // Each applied dispatch queries app.actions() once inside AgentKernel::dispatch;
        // the MCP layer adds zero extra action fetches or schema compilations.
        assert_eq!(
            calls.load(Ordering::SeqCst) - before_valid_calls,
            3,
            "stateless tools/call should hit cached validator without extra kernel.actions() reloads"
        );

        // 3. A newly created stateful session reuses the exact same shared action schema cache.
        let init = json!({"jsonrpc":"2.0","id":100,"method":"initialize","params":{}}).to_string();
        let (_, init_hdrs, _) =
            raw_http(addr, "POST", "/mcp", TOKEN_AGENT_A, &[], Some(&init)).await;
        let sid = init_hdrs.get(HEADER_MCP_SESSION_ID).unwrap().clone();
        let before_stateful_validation = calls.load(Ordering::SeqCst);
        let stateful_bad = json!({
            "jsonrpc": "2.0",
            "id": 101,
            "method": "tools/call",
            "params": { "name": "task.create", "arguments": { "title": "" } }
        })
        .to_string();
        let (st_sc, _, raw_sc) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &sid)],
            Some(&stateful_bad),
        )
        .await;
        assert_eq!(st_sc, 200);
        assert_eq!(
            serde_json::from_str::<Value>(&raw_sc).unwrap()["error"]["code"],
            json!(-32006)
        );
        assert_eq!(
            calls.load(Ordering::SeqCst) - before_stateful_validation,
            0,
            "stateful session should reuse the gateway's shared compiled action schema cache"
        );

        // 4. DELETE /mcp without Mcp-Session-Id returns 400 Bad Request; notification with session returns 202.
        let (st_missing_sid, _, _) =
            raw_http(addr, "DELETE", "/mcp", TOKEN_AGENT_A, &[], None).await;
        assert_eq!(st_missing_sid, 400);

        let notify_body =
            json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}}).to_string();
        let (st_notify, hdrs_notify, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &sid)],
            Some(&notify_body),
        )
        .await;
        assert_eq!(st_notify, 202);
        assert_eq!(
            hdrs_notify.get(HEADER_MCP_SESSION_ID).map(String::as_str),
            Some(sid.as_str())
        );

        server.shutdown_async().await.expect("clean shutdown");
    }

    #[tokio::test]
    async fn http_mcp_anonymous_get_sse_streams_updates_and_closes_on_shutdown() {
        let calls = Arc::new(AtomicUsize::new(0));
        let kernel = AgentKernel::mount_with_config(
            CountedTaskApp::sample(calls),
            permissive_kernel_config(),
        )
        .unwrap();
        let handle = KernelHandle::spawn(kernel);
        let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let server = HttpServerHandle::bind(
            loopback,
            handle.clone(),
            HttpGatewayConfig::new()
                .with_authenticator(mcp_auth())
                .with_sse_keep_alive_interval(Duration::from_secs(10)),
        )
        .await
        .expect("bind server");
        let addr = server.local_addr();

        // Invalid query parameter on anonymous GET /mcp returns 400 Bad Request.
        let (st_bad_q, _, _) = raw_http(addr, "GET", "/mcp?bad=1", TOKEN_AGENT_A, &[], None).await;
        assert_eq!(st_bad_q, 400);

        // Connect GET /mcp without Mcp-Session-Id (anonymous stream).
        let mut sse = McpSseClient::connect(addr, "/mcp", TOKEN_AGENT_A, &[]).await;
        assert_eq!(sse.status, 200);
        assert_eq!(
            sse.headers.get("content-type").map(String::as_str),
            Some("text/event-stream; charset=utf-8")
        );

        handle
            .dispatch(ActionRequest::new(
                Actor::human("alice"),
                "task.create",
                json!({ "title": "Anonymous Stream Update" }),
            ))
            .await
            .expect("dispatch ok");

        let note = sse
            .next_json_message(Duration::from_secs(2))
            .await
            .expect("expected update on anonymous GET /mcp SSE stream");
        assert_eq!(note["method"], json!("notifications/resources/updated"));
        assert_eq!(note["params"]["uri"], json!("ironside://semantic/summary"));

        server.shutdown_async().await.expect("clean shutdown");
        assert!(
            sse.next_json_message(Duration::from_secs(2))
                .await
                .is_none(),
            "anonymous SSE stream closes on server shutdown"
        );
    }

    #[tokio::test]
    async fn http_mcp_session_store_enforces_max_sessions_and_idle_ttl_eviction() {
        let calls = Arc::new(AtomicUsize::new(0));
        let kernel = AgentKernel::mount_with_config(
            CountedTaskApp::sample(calls),
            permissive_kernel_config(),
        )
        .unwrap();
        let handle = KernelHandle::spawn(kernel);
        let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let server = HttpServerHandle::bind(
            loopback,
            handle,
            HttpGatewayConfig::new()
                .with_authenticator(mcp_auth())
                .with_mcp_max_sessions(2)
                .with_mcp_session_idle_ttl(Duration::from_millis(80)),
        )
        .await
        .expect("bind server");
        let addr = server.local_addr();

        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}).to_string();
        let ping = json!({"jsonrpc":"2.0","id":2,"method":"ping","params":{}}).to_string();

        // Create session 1 and session 2 (fills max_sessions = 2).
        let (_, h1, _) = raw_http(addr, "POST", "/mcp", TOKEN_AGENT_A, &[], Some(&init)).await;
        let s1 = h1.get(HEADER_MCP_SESSION_ID).unwrap().clone();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let (_, h2, _) = raw_http(addr, "POST", "/mcp", TOKEN_AGENT_A, &[], Some(&init)).await;
        let s2 = h2.get(HEADER_MCP_SESSION_ID).unwrap().clone();
        assert_ne!(s1, s2);

        // Creating session 3 evicts the least-recently-used session (s1).
        tokio::time::sleep(Duration::from_millis(10)).await;
        let (_, h3, _) = raw_http(addr, "POST", "/mcp", TOKEN_AGENT_A, &[], Some(&init)).await;
        let s3 = h3.get(HEADER_MCP_SESSION_ID).unwrap().clone();

        let (st_s1, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &s1)],
            Some(&ping),
        )
        .await;
        assert_eq!(
            st_s1, 404,
            "LRU session s1 should be evicted at max_sessions=2"
        );

        let (st_s2, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &s2)],
            Some(&ping),
        )
        .await;
        assert_eq!(st_s2, 200);

        let (st_s3, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &s3)],
            Some(&ping),
        )
        .await;
        assert_eq!(st_s3, 200);

        // Wait past idle TTL (80ms) -> both s2 and s3 expire and return 404.
        tokio::time::sleep(Duration::from_millis(110)).await;
        let (st_s2_expired, _, _) = raw_http(
            addr,
            "POST",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &s2)],
            Some(&ping),
        )
        .await;
        assert_eq!(
            st_s2_expired, 404,
            "idle session s2 should expire after TTL"
        );

        let (st_s3_expired, _, _) = raw_http(
            addr,
            "DELETE",
            "/mcp",
            TOKEN_AGENT_A,
            &[(HEADER_MCP_SESSION_ID, &s3)],
            None,
        )
        .await;
        assert_eq!(
            st_s3_expired, 404,
            "idle session s3 should expire after TTL"
        );

        server.shutdown_async().await.expect("clean shutdown");
    }
}
