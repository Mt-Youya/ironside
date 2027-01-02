//! Out-of-process / cross-platform plugin runtime policy and JSON-RPC 2.0 / MCP `2026-07-28` transport.

mod stdio;
#[cfg(test)]
mod tests;

use std::fmt;

pub use stdio::{InMemoryJsonRpcTransport, StdioJsonRpcTransport, StdioSpawnConfig};

use ironside_plugin_spec::abi::PluginRuntimeType;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Target MCP protocol version negotiated by [`McpClient::initialize`].
pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";

const DESKTOP_CLI_RUNTIMES: &[PluginRuntimeType] = &[
    PluginRuntimeType::Wasm,
    PluginRuntimeType::McpStdio,
    PluginRuntimeType::McpHttp,
    PluginRuntimeType::Declarative,
    PluginRuntimeType::Static,
];

const IOS_APP_STORE_RUNTIMES: &[PluginRuntimeType] = &[
    PluginRuntimeType::Declarative,
    PluginRuntimeType::McpHttp,
    PluginRuntimeType::Static,
];

/// Host platform category governing which [`PluginRuntimeType`] variants are permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformKind {
    Desktop,
    Cli,
    IosAppStore,
    Android,
    HarmonyOs,
    Web,
}

/// Platform-specific allowlist policy for plugin execution runtimes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformRuntimePolicy {
    pub platform: PlatformKind,
    allowed_runtimes: Vec<PluginRuntimeType>,
}

impl PlatformRuntimePolicy {
    /// Desktop policy: allows `Wasm`, `McpStdio`, `McpHttp`, `Declarative`, and `Static`.
    pub fn desktop() -> Self {
        Self {
            platform: PlatformKind::Desktop,
            allowed_runtimes: DESKTOP_CLI_RUNTIMES.to_vec(),
        }
    }

    /// CLI policy: allows `Wasm`, `McpStdio`, `McpHttp`, `Declarative`, and `Static`.
    pub fn cli() -> Self {
        Self {
            platform: PlatformKind::Cli,
            allowed_runtimes: DESKTOP_CLI_RUNTIMES.to_vec(),
        }
    }

    /// Strict iOS / App Store policy (Apple 2.5.2 compliant): strictly allows only
    /// `Declarative`, `McpHttp`, and `Static`, rejecting `Wasm`, `McpStdio`, and `Native`.
    pub fn ios_app_store() -> Self {
        Self {
            platform: PlatformKind::IosAppStore,
            allowed_runtimes: IOS_APP_STORE_RUNTIMES.to_vec(),
        }
    }

    /// Returns the default policy for the current compile target.
    pub fn for_current_platform() -> Self {
        if cfg!(target_os = "ios") {
            Self::ios_app_store()
        } else {
            Self::desktop()
        }
    }

    pub fn allowed_runtimes(&self) -> &[PluginRuntimeType] {
        &self.allowed_runtimes
    }

    pub fn is_allowed(&self, runtime: PluginRuntimeType) -> bool {
        self.allowed_runtimes.contains(&runtime)
    }

    pub fn check_runtime(
        &self,
        plugin_id: &str,
        runtime: PluginRuntimeType,
    ) -> Result<(), IpcError> {
        if !self.is_allowed(runtime) {
            return Err(IpcError::RuntimeDisallowedOnPlatform {
                plugin_id: plugin_id.to_string(),
                runtime,
                platform: self.platform,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl JsonRpcRequest {
    pub fn new(id: u64, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.into(),
            params,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    pub fn ok(id: u64, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: u64, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// MCP tool descriptor returned by `tools/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpToolDescriptor {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, rename = "inputSchema")]
    pub input_schema: Value,
}

/// Parsed MCP `initialize` handshake result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpInitializeResult {
    pub protocol_version: String,
    pub server_name: String,
    pub server_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcError {
    RuntimeDisallowedOnPlatform {
        plugin_id: String,
        runtime: PluginRuntimeType,
        platform: PlatformKind,
    },
    SpawnFailed(String),
    Io(String),
    Serialization(String),
    ProtocolViolation(String),
    ResponseIdMismatch {
        expected: u64,
        actual: u64,
    },
    RemoteRpcError {
        code: i64,
        message: String,
    },
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeDisallowedOnPlatform {
                plugin_id,
                runtime,
                platform,
            } => write!(
                f,
                "plugin `{plugin_id}` runtime `{runtime:?}` is disallowed on platform `{platform:?}`"
            ),
            Self::SpawnFailed(reason) => write!(f, "failed to spawn plugin sidecar: {reason}"),
            Self::Io(reason) => write!(f, "IPC transport I/O error: {reason}"),
            Self::Serialization(reason) => write!(f, "JSON-RPC serialization error: {reason}"),
            Self::ProtocolViolation(reason) => write!(f, "MCP/JSON-RPC protocol error: {reason}"),
            Self::ResponseIdMismatch { expected, actual } => {
                write!(
                    f,
                    "JSON-RPC response id mismatch: expected {expected}, got {actual}"
                )
            }
            Self::RemoteRpcError { code, message } => {
                write!(f, "remote JSON-RPC error ({code}): {message}")
            }
        }
    }
}

impl std::error::Error for IpcError {}

/// Transport boundary for out-of-process JSON-RPC 2.0 / MCP plugin adapters.
pub trait OutOfProcessTransport: Send {
    fn send_request(&mut self, request: &JsonRpcRequest) -> Result<JsonRpcResponse, IpcError>;

    fn shutdown(&mut self) -> Result<(), IpcError> {
        Ok(())
    }
}

/// High-level MCP `2026-07-28` JSON-RPC 2.0 client built over any [`OutOfProcessTransport`].
pub struct McpClient<T> {
    transport: T,
    next_id: u64,
}

impl<T: OutOfProcessTransport> McpClient<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            next_id: 1,
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Performs the MCP `2026-07-28` `initialize` handshake.
    pub fn initialize(
        &mut self,
        client_name: &str,
        client_version: &str,
    ) -> Result<McpInitializeResult, IpcError> {
        let result = self.call_raw(
            "initialize",
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": client_name, "version": client_version }
            }),
        )?;
        let protocol_version = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                IpcError::ProtocolViolation("initialize response missing `protocolVersion`".into())
            })?
            .to_string();
        let server_info = result.get("serverInfo");
        let server_name = server_info
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let server_version = server_info
            .and_then(|v| v.get("version"))
            .and_then(Value::as_str)
            .unwrap_or("0.0.0")
            .to_string();
        Ok(McpInitializeResult {
            protocol_version,
            server_name,
            server_version,
        })
    }

    /// Invokes MCP `tools/list` and parses returned [`McpToolDescriptor`] entries.
    pub fn list_tools(&mut self) -> Result<Vec<McpToolDescriptor>, IpcError> {
        let result = self.call_raw("tools/list", json!({}))?;
        let tools_val = result.get("tools").cloned().ok_or_else(|| {
            IpcError::ProtocolViolation("tools/list response missing `tools` array".into())
        })?;
        serde_json::from_value(tools_val).map_err(|err| IpcError::Serialization(err.to_string()))
    }

    /// Invokes MCP `tools/call` for `name` with JSON `arguments`.
    pub fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value, IpcError> {
        self.call_raw(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    pub fn shutdown(&mut self) -> Result<(), IpcError> {
        self.transport.shutdown()
    }

    fn call_raw(&mut self, method: &str, params: Value) -> Result<Value, IpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let req = JsonRpcRequest::new(id, method, params);
        let resp = self.transport.send_request(&req)?;
        if resp.id != id {
            return Err(IpcError::ResponseIdMismatch {
                expected: id,
                actual: resp.id,
            });
        }
        if let Some(err) = resp.error {
            return Err(IpcError::RemoteRpcError {
                code: err.code,
                message: err.message,
            });
        }
        resp.result.ok_or_else(|| {
            IpcError::ProtocolViolation(
                "JSON-RPC response contained neither result nor error".into(),
            )
        })
    }
}
