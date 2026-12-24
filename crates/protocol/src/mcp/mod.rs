//! Model Context Protocol (MCP) server adapter pinned to specification version `2026-07-28`
//! (stateless `_meta` negotiation, `server/discover`, `resultType`, with legacy `2025-*` fallback).

mod resources;
mod server;
mod tools;
mod transport;

pub use server::{
    ERR_UNSUPPORTED_PROTOCOL_VERSION, MCP_LEGACY_PROTOCOL_VERSION, MCP_PROTOCOL_VERSION,
    MCP_SUPPORTED_VERSIONS, META_PROTOCOL_VERSION, META_SERVER_INFO, McpServerAdapter,
    validate_mcp_protocol_version,
};
#[cfg(unix)]
pub use transport::serve_unix_socket;
pub use transport::{serve_stdio, serve_stream};
