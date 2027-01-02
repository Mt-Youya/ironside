//! Out-of-process and remote protocol bridges (JSON-RPC 2.0, MCP, LSP, OpenAPI 3.1).

pub mod jsonrpc;
pub mod lsp;
pub mod mcp;
pub mod openapi;
#[cfg(test)]
mod tests;

pub use jsonrpc::{
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, JSONRPC_VERSION, JsonRpcError, JsonRpcId,
    JsonRpcRequest, JsonRpcResponse, LoopbackTransport, METHOD_NOT_FOUND, OutOfProcessTransport,
    PARSE_ERROR, TransportError, decode_content_length_frame, decode_ndjson_frame,
    encode_content_length_frame, encode_ndjson_frame,
};
pub use lsp::{LspContribution, LspRouter};
pub use mcp::{McpActionBinding, McpApprovalMode, McpPluginAdapter, McpToolContribution};
pub use openapi::{
    HttpMethod, OpenApiOperation, OpenApiSpecSummary, parse_openapi_document, parse_openapi_value,
};
