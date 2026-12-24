//! Stateless Streamable HTTP `/mcp` handler aligned with MCP `2026-07-28`.

use axum::body::Body;
use axum::extract::{Extension, State};
use axum::response::{IntoResponse, Response};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use serde_json::{Value, json};

use crate::jsonrpc::{ERR_INVALID_PARAMS, JsonRpcRequest, JsonRpcResponse};
use crate::mcp::{
    ERR_UNSUPPORTED_PROTOCOL_VERSION, MCP_PROTOCOL_VERSION, MCP_SUPPORTED_VERSIONS,
    META_PROTOCOL_VERSION, McpServerAdapter,
};

use super::super::GatewayState;
use super::{RequestContext, authenticate_request, extract_json_body};

pub const HEADER_MCP_PROTOCOL_VERSION: &str = "mcp-protocol-version";
pub const HEADER_MCP_METHOD: &str = "mcp-method";
pub const HEADER_MCP_NAME: &str = "mcp-name";

fn jsonrpc_http_response(resp: &JsonRpcResponse, cache_control: &'static str) -> Response {
    let body = serde_json::to_vec(resp).unwrap_or_else(|_| b"{}".to_vec());
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, cache_control)
        .header(HEADER_MCP_PROTOCOL_VERSION, MCP_PROTOCOL_VERSION);
    if let Some(headers) = builder.headers_mut() {
        headers.insert(
            header::HeaderName::from_static("vary"),
            HeaderValue::from_static("MCP-Protocol-Version, Authorization"),
        );
    }
    builder.body(Body::from(body)).unwrap()
}

fn is_cacheable_method(method: &str) -> bool {
    matches!(method, "server/discover" | "tools/list" | "resources/list")
}

pub(super) async fn handle_mcp(
    State(state): State<GatewayState>,
    Extension(ctx): Extension<RequestContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let actor = match authenticate_request(&state, &headers, &ctx) {
        Ok(actor) => actor,
        Err(problem) => return problem.into_response(),
    };

    let mut req: JsonRpcRequest = match extract_json_body(&state, &headers, body, &ctx).await {
        Ok(parsed) => parsed,
        Err(problem) => return problem.into_response(),
    };

    let req_id = req.id.clone().unwrap_or(Value::Null);

    // 1. Validate MCP-Protocol-Version HTTP header if provided.
    if let Some(raw_ver) = headers
        .get(HEADER_MCP_PROTOCOL_VERSION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !MCP_SUPPORTED_VERSIONS.contains(&raw_ver) {
            let err = JsonRpcResponse::err(
                req_id,
                ERR_UNSUPPORTED_PROTOCOL_VERSION,
                format!("unsupported MCP-Protocol-Version header `{raw_ver}`"),
                Some(json!({
                    "supported": MCP_SUPPORTED_VERSIONS,
                    "supportedVersions": MCP_SUPPORTED_VERSIONS,
                    "requested": raw_ver,
                })),
            );
            return jsonrpc_http_response(&err, "no-store");
        }
        // Mirror header version into params._meta if not explicitly supplied in body.
        let params = req.params.get_or_insert_with(|| json!({}));
        if let Some(obj) = params.as_object_mut() {
            let meta = obj.entry("_meta".to_string()).or_insert_with(|| json!({}));
            if let Some(meta_obj) = meta.as_object_mut() {
                meta_obj
                    .entry(META_PROTOCOL_VERSION.to_string())
                    .or_insert_with(|| Value::String(raw_ver.to_string()));
            }
        }
    }

    // 2. Validate optional routing headers (Mcp-Method / Mcp-Name).
    if let Some(hdr_method) = headers
        .get(HEADER_MCP_METHOD)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && hdr_method != req.method
    {
        let err = JsonRpcResponse::err(
            req_id,
            ERR_INVALID_PARAMS,
            format!(
                "Mcp-Method header `{hdr_method}` does not match JSON-RPC method `{}`",
                req.method
            ),
            None,
        );
        return jsonrpc_http_response(&err, "no-store");
    }

    if let Some(hdr_name) = headers
        .get(HEADER_MCP_NAME)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && req.method == "tools/call"
    {
        let body_name = req
            .params
            .as_ref()
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str);
        if body_name != Some(hdr_name) {
            let err = JsonRpcResponse::err(
                req_id,
                ERR_INVALID_PARAMS,
                format!(
                    "Mcp-Name header `{hdr_name}` does not match tools/call params.name `{}`",
                    body_name.unwrap_or("<missing>")
                ),
                None,
            );
            return jsonrpc_http_response(&err, "no-store");
        }
    }

    let method = req.method.clone();
    let mut adapter = McpServerAdapter::new(state.kernel.clone(), actor);
    match adapter.handle_request(req) {
        Some(resp) => {
            let cache_control = if resp.error.is_none() && is_cacheable_method(&method) {
                "public, max-age=3600"
            } else {
                "no-store"
            };
            jsonrpc_http_response(&resp, cache_control)
        }
        None => Response::builder()
            .status(StatusCode::ACCEPTED)
            .header(HEADER_MCP_PROTOCOL_VERSION, MCP_PROTOCOL_VERSION)
            .body(Body::empty())
            .unwrap(),
    }
}
