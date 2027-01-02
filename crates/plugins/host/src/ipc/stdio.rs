//! In-memory and restricted child-process stdio JSON-RPC 2.0 transports.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use super::{IpcError, JsonRpcRequest, JsonRpcResponse, OutOfProcessTransport};

type RpcHandler = Box<dyn FnMut(&JsonRpcRequest) -> JsonRpcResponse + Send>;

/// In-memory [`OutOfProcessTransport`] for deterministic headless unit tests.
pub struct InMemoryJsonRpcTransport {
    handler: RpcHandler,
    recorded_requests: Vec<JsonRpcRequest>,
    shutdown_called: bool,
}

impl InMemoryJsonRpcTransport {
    pub fn new<F>(handler: F) -> Self
    where
        F: FnMut(&JsonRpcRequest) -> JsonRpcResponse + Send + 'static,
    {
        Self {
            handler: Box::new(handler),
            recorded_requests: Vec::new(),
            shutdown_called: false,
        }
    }

    pub fn recorded_requests(&self) -> &[JsonRpcRequest] {
        &self.recorded_requests
    }

    pub fn is_shutdown(&self) -> bool {
        self.shutdown_called
    }
}

impl OutOfProcessTransport for InMemoryJsonRpcTransport {
    fn send_request(&mut self, request: &JsonRpcRequest) -> Result<JsonRpcResponse, IpcError> {
        self.recorded_requests.push(request.clone());
        Ok((self.handler)(request))
    }

    fn shutdown(&mut self) -> Result<(), IpcError> {
        self.shutdown_called = true;
        Ok(())
    }
}

/// Configuration for launching a restricted local `mcp-stdio` child process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdioSpawnConfig {
    pub program: String,
    pub args: Vec<String>,
    /// Explicit environment variable allowlist; parent environment is always cleared via `env_clear()`.
    pub allowed_env: BTreeMap<String, String>,
}

impl StdioSpawnConfig {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            allowed_env: BTreeMap::new(),
        }
    }

    pub fn with_args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.allowed_env.insert(key.into(), value.into());
        self
    }

    /// Builds a `std::process::Command` with `env_clear()` to prevent leaking sensitive host
    /// credentials (`AWS_*`, `GITHUB_TOKEN`, API keys, SSH sockets) into plugin sidecars.
    pub fn build_command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (key, value) in &self.allowed_env {
            cmd.env(key, value);
        }
        cmd
    }
}

/// Line-delimited JSON-RPC 2.0 over stdio backed by a restricted child process.
pub struct StdioJsonRpcTransport {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl StdioJsonRpcTransport {
    /// Spawns a restricted child process using [`StdioSpawnConfig::build_command`].
    pub fn spawn(config: &StdioSpawnConfig) -> Result<Self, IpcError> {
        let mut child = config
            .build_command()
            .spawn()
            .map_err(|err| IpcError::SpawnFailed(err.to_string()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| IpcError::SpawnFailed("child stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| IpcError::SpawnFailed("child stdout unavailable".into()))?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }
}

impl OutOfProcessTransport for StdioJsonRpcTransport {
    fn send_request(&mut self, request: &JsonRpcRequest) -> Result<JsonRpcResponse, IpcError> {
        let encoded = serde_json::to_string(request)
            .map_err(|err| IpcError::Serialization(err.to_string()))?;
        self.stdin
            .write_all(encoded.as_bytes())
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush())
            .map_err(|err| IpcError::Io(err.to_string()))?;

        let mut line = String::new();
        let read = self
            .stdout
            .read_line(&mut line)
            .map_err(|err| IpcError::Io(err.to_string()))?;
        if read == 0 {
            return Err(IpcError::Io(
                "plugin sidecar closed stdout before replying".into(),
            ));
        }
        serde_json::from_str(line.trim()).map_err(|err| IpcError::Serialization(err.to_string()))
    }

    fn shutdown(&mut self) -> Result<(), IpcError> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        Ok(())
    }
}

impl Drop for StdioJsonRpcTransport {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
