//! JSON-RPC 2.0 message models, Content-Length / NDJSON framing, and transport abstractions.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Standard JSON-RPC protocol version tag.
pub const JSONRPC_VERSION: &str = "2.0";

/// JSON-RPC 2.0 standard error code: invalid JSON received.
pub const PARSE_ERROR: i64 = -32700;
/// JSON-RPC 2.0 standard error code: invalid Request object.
pub const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC 2.0 standard error code: method does not exist or is unavailable.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC 2.0 standard error code: invalid method parameters.
pub const INVALID_PARAMS: i64 = -32602;
/// JSON-RPC 2.0 standard error code: internal JSON-RPC error.
pub const INTERNAL_ERROR: i64 = -32603;

/// Request correlation identifier in JSON-RPC 2.0.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JsonRpcId {
    Number(i64),
    String(String),
}

impl From<i64> for JsonRpcId {
    fn from(value: i64) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for JsonRpcId {
    fn from(value: &str) -> Self {
        Self::String(value.to_string())
    }
}

impl From<String> for JsonRpcId {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

/// JSON-RPC 2.0 request or notification message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<JsonRpcId>,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcRequest {
    /// Creates a JSON-RPC 2.0 request expecting a response.
    #[must_use]
    pub fn new(id: impl Into<JsonRpcId>, method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: Some(id.into()),
            method: method.into(),
            params,
        }
    }

    /// Creates a JSON-RPC 2.0 notification (no `id`, no response expected).
    #[must_use]
    pub fn notification(method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: None,
            method: method.into(),
            params,
        }
    }

    /// Returns `true` when this message is a notification without an `id`.
    #[must_use]
    pub fn is_notification(&self) -> bool {
        self.id.is_none()
    }
}

/// JSON-RPC 2.0 error object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcError {
    /// Creates a JSON-RPC error without extra `data`.
    #[must_use]
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// Attaches structured error `data`.
    #[must_use]
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

/// JSON-RPC 2.0 response message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<JsonRpcId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    /// Creates a successful JSON-RPC 2.0 response.
    #[must_use]
    pub fn ok(id: Option<JsonRpcId>, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Creates an error JSON-RPC 2.0 response.
    #[must_use]
    pub fn err(id: Option<JsonRpcId>, error: JsonRpcError) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id,
            result: None,
            error: Some(error),
        }
    }

    /// Returns `true` when the response carries no error object.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.error.is_none()
    }

    /// Converts this response into a standard `Result<Value, JsonRpcError>`.
    pub fn into_result(self) -> Result<Value, JsonRpcError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        Ok(self.result.unwrap_or(Value::Null))
    }
}

/// Errors returned by framing codecs, protocol bridges, or out-of-process transports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Json(String),
    InvalidHeader(String),
    IncompleteFrame { expected: usize, actual: usize },
    InvalidFrame(String),
    Protocol(String),
    PermissionDenied(String),
    ApprovalRequired(String),
    NotFound(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(reason) => write!(f, "JSON codec error: {reason}"),
            Self::InvalidHeader(reason) => write!(f, "invalid Content-Length header: {reason}"),
            Self::IncompleteFrame { expected, actual } => {
                write!(
                    f,
                    "incomplete frame: expected {expected} bytes, got {actual}"
                )
            }
            Self::InvalidFrame(reason) => write!(f, "invalid transport frame: {reason}"),
            Self::Protocol(reason) => write!(f, "protocol error: {reason}"),
            Self::PermissionDenied(reason) => write!(f, "permission denied: {reason}"),
            Self::ApprovalRequired(reason) => write!(f, "approval required: {reason}"),
            Self::NotFound(reason) => write!(f, "not found: {reason}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Encodes any serializable JSON-RPC payload with LSP/MCP `Content-Length` framing.
pub fn encode_content_length_frame<T: Serialize>(payload: &T) -> Result<Vec<u8>, TransportError> {
    let body = serde_json::to_vec(payload).map_err(|err| TransportError::Json(err.to_string()))?;
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut frame = Vec::with_capacity(header.len() + body.len());
    frame.extend_from_slice(header.as_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// Decodes a single `Content-Length` framed payload from `bytes`.
///
/// Returns `(payload_bytes, total_bytes_consumed)`.
pub fn decode_content_length_frame(bytes: &[u8]) -> Result<(Vec<u8>, usize), TransportError> {
    let sep = b"\r\n\r\n";
    let header_end = bytes
        .windows(sep.len())
        .position(|w| w == sep)
        .ok_or_else(|| TransportError::InvalidHeader("missing CRLFCRLF terminator".to_string()))?;

    let header_str = std::str::from_utf8(&bytes[..header_end])
        .map_err(|err| TransportError::InvalidHeader(err.to_string()))?;

    let mut content_length: Option<usize> = None;
    for line in header_str.split("\r\n") {
        let Some((name, value)) = line.split_once(':') else {
            return Err(TransportError::InvalidHeader(format!(
                "malformed header line '{line}'"
            )));
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            let parsed = value.trim().parse::<usize>().map_err(|err| {
                TransportError::InvalidHeader(format!("invalid Content-Length value: {err}"))
            })?;
            content_length = Some(parsed);
        }
    }

    let body_len = content_length.ok_or_else(|| {
        TransportError::InvalidHeader("missing Content-Length header".to_string())
    })?;
    let body_start = header_end + sep.len();
    let frame_end = body_start
        .checked_add(body_len)
        .ok_or_else(|| TransportError::InvalidHeader("Content-Length overflow".to_string()))?;
    if bytes.len() < frame_end {
        return Err(TransportError::IncompleteFrame {
            expected: frame_end,
            actual: bytes.len(),
        });
    }

    Ok((bytes[body_start..frame_end].to_vec(), frame_end))
}

/// Encodes any serializable JSON-RPC payload as a single NDJSON line (`<json>\n`).
pub fn encode_ndjson_frame<T: Serialize>(payload: &T) -> Result<Vec<u8>, TransportError> {
    let mut bytes =
        serde_json::to_vec(payload).map_err(|err| TransportError::Json(err.to_string()))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Decodes a single newline-delimited JSON frame from `bytes`.
///
/// Returns `(payload_bytes, total_bytes_consumed)`.
pub fn decode_ndjson_frame(bytes: &[u8]) -> Result<(Vec<u8>, usize), TransportError> {
    let newline_pos = bytes
        .iter()
        .position(|&b| b == b'\n')
        .ok_or_else(|| TransportError::InvalidFrame("missing newline terminator".to_string()))?;
    let mut line = &bytes[..newline_pos];
    if let Some(stripped) = line.strip_suffix(b"\r") {
        line = stripped;
    }
    if line.is_empty() {
        return Err(TransportError::InvalidFrame(
            "empty NDJSON frame".to_string(),
        ));
    }
    Ok((line.to_vec(), newline_pos + 1))
}

/// Abstraction for communicating with an out-of-process JSON-RPC 2.0 plugin (MCP/LSP/IPC).
pub trait OutOfProcessTransport: Send {
    /// Sends a JSON-RPC request and awaits its correlated response.
    fn send_request(&mut self, request: JsonRpcRequest) -> Result<JsonRpcResponse, TransportError>;

    /// Sends a one-way JSON-RPC notification.
    fn send_notification(&mut self, notification: JsonRpcRequest) -> Result<(), TransportError>;
}

type LoopbackHandler = Box<dyn FnMut(Option<Value>) -> Result<Value, JsonRpcError> + Send>;

/// In-memory [`OutOfProcessTransport`] implementation for deterministic unit and CTK testing.
#[derive(Default)]
pub struct LoopbackTransport {
    handlers: BTreeMap<String, LoopbackHandler>,
    sent_requests: Vec<JsonRpcRequest>,
    sent_notifications: Vec<JsonRpcRequest>,
}

impl LoopbackTransport {
    /// Creates an empty loopback transport with no registered handlers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a handler closure for a specific JSON-RPC method name.
    pub fn register_handler<F>(&mut self, method: impl Into<String>, handler: F)
    where
        F: FnMut(Option<Value>) -> Result<Value, JsonRpcError> + Send + 'static,
    {
        self.handlers.insert(method.into(), Box::new(handler));
    }

    /// Returns all requests recorded by this transport.
    #[must_use]
    pub fn sent_requests(&self) -> &[JsonRpcRequest] {
        &self.sent_requests
    }

    /// Returns all notifications recorded by this transport.
    #[must_use]
    pub fn sent_notifications(&self) -> &[JsonRpcRequest] {
        &self.sent_notifications
    }
}

impl OutOfProcessTransport for LoopbackTransport {
    fn send_request(&mut self, request: JsonRpcRequest) -> Result<JsonRpcResponse, TransportError> {
        if request.is_notification() {
            return Err(TransportError::Protocol(
                "send_request requires a non-empty request id".to_string(),
            ));
        }
        let id = request.id.clone();
        let method = request.method.clone();
        let params = request.params.clone();
        self.sent_requests.push(request);

        let Some(handler) = self.handlers.get_mut(&method) else {
            return Ok(JsonRpcResponse::err(
                id,
                JsonRpcError::new(METHOD_NOT_FOUND, format!("method '{method}' not found")),
            ));
        };

        match handler(params) {
            Ok(value) => Ok(JsonRpcResponse::ok(id, value)),
            Err(error) => Ok(JsonRpcResponse::err(id, error)),
        }
    }

    fn send_notification(&mut self, notification: JsonRpcRequest) -> Result<(), TransportError> {
        if !notification.is_notification() {
            return Err(TransportError::Protocol(
                "send_notification must not carry a request id".to_string(),
            ));
        }
        self.sent_notifications.push(notification);
        Ok(())
    }
}
