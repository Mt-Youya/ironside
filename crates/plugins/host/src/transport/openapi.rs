//! Declarative OpenAPI 3.1 document parser (pure JSON, zero HTTP client).
//!
//! Extracts server hosts, path operations, minimal `net.http:<host>` capability requirements,
//! and read/write/destructive risk classifications.

use std::collections::BTreeSet;

use ironside_core::agent::ActionRisk;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::jsonrpc::TransportError;

/// Supported OpenAPI path-item HTTP methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Head,
    Options,
    Post,
    Put,
    Patch,
    Delete,
    Trace,
}

impl HttpMethod {
    /// Parses a lowercase OpenAPI path-item method key.
    #[must_use]
    pub fn from_openapi_key(key: &str) -> Option<Self> {
        match key.to_ascii_lowercase().as_str() {
            "get" => Some(Self::Get),
            "head" => Some(Self::Head),
            "options" => Some(Self::Options),
            "post" => Some(Self::Post),
            "put" => Some(Self::Put),
            "patch" => Some(Self::Patch),
            "delete" => Some(Self::Delete),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }

    /// Returns `true` for safe, read-only HTTP methods.
    #[must_use]
    pub const fn is_read_only(self) -> bool {
        matches!(self, Self::Get | Self::Head | Self::Options | Self::Trace)
    }

    /// Maps the HTTP method to an Ironside [`ActionRisk`] tier.
    #[must_use]
    pub const fn risk_level(self) -> ActionRisk {
        match self {
            Self::Get | Self::Head | Self::Options | Self::Trace => ActionRisk::Read,
            Self::Post | Self::Put | Self::Patch => ActionRisk::Write,
            Self::Delete => ActionRisk::Destructive,
        }
    }
}

/// Single HTTP operation extracted from an OpenAPI `paths` object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenApiOperation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    pub method: HttpMethod,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub read_only: bool,
    pub risk: ActionRisk,
    pub required_capabilities: Vec<String>,
}

/// Parsed summary of a declarative OpenAPI 3.x remote plugin specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenApiSpecSummary {
    pub openapi_version: String,
    pub title: String,
    pub version: String,
    pub server_hosts: Vec<String>,
    pub operations: Vec<OpenApiOperation>,
    pub minimal_capabilities: Vec<String>,
    pub highest_risk: ActionRisk,
}

/// Parses an OpenAPI 3.x JSON document string without performing any network I/O.
pub fn parse_openapi_document(raw_json: &str) -> Result<OpenApiSpecSummary, TransportError> {
    let doc: Value =
        serde_json::from_str(raw_json).map_err(|err| TransportError::Json(err.to_string()))?;
    parse_openapi_value(&doc)
}

/// Parses an already-deserialized OpenAPI 3.x JSON [`Value`].
pub fn parse_openapi_value(doc: &Value) -> Result<OpenApiSpecSummary, TransportError> {
    let root = doc.as_object().ok_or_else(|| {
        TransportError::Protocol("OpenAPI document root must be a JSON object".to_string())
    })?;

    let openapi_version = root
        .get("openapi")
        .and_then(Value::as_str)
        .ok_or_else(|| TransportError::Protocol("missing 'openapi' version field".to_string()))?
        .to_string();
    if !openapi_version.starts_with("3.") {
        return Err(TransportError::Protocol(format!(
            "unsupported OpenAPI version '{openapi_version}'; expected 3.x"
        )));
    }

    let info = root
        .get("info")
        .and_then(Value::as_object)
        .ok_or_else(|| TransportError::Protocol("missing 'info' object".to_string()))?;
    let title = info
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Untitled API")
        .to_string();
    let version = info
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("0.0.0")
        .to_string();

    let server_hosts = extract_server_hosts(root.get("servers"))?;
    let minimal_capabilities: Vec<String> = server_hosts
        .iter()
        .map(|host| format!("net.http:{host}"))
        .collect();

    let mut operations = Vec::new();
    let mut highest_risk = ActionRisk::Read;

    if let Some(paths) = root.get("paths").and_then(Value::as_object) {
        for (path, path_item) in paths {
            let Some(item_obj) = path_item.as_object() else {
                continue;
            };
            for (method_key, op_val) in item_obj {
                let Some(method) = HttpMethod::from_openapi_key(method_key) else {
                    continue;
                };
                let op_obj = op_val.as_object();
                let operation_id = op_obj
                    .and_then(|o| o.get("operationId"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let summary = op_obj
                    .and_then(|o| o.get("summary"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let risk = method.risk_level();
                if risk > highest_risk {
                    highest_risk = risk;
                }
                operations.push(OpenApiOperation {
                    operation_id,
                    method,
                    path: path.clone(),
                    summary,
                    read_only: method.is_read_only(),
                    risk,
                    required_capabilities: minimal_capabilities.clone(),
                });
            }
        }
    }

    Ok(OpenApiSpecSummary {
        openapi_version,
        title,
        version,
        server_hosts,
        operations,
        minimal_capabilities,
        highest_risk,
    })
}

fn extract_server_hosts(servers: Option<&Value>) -> Result<Vec<String>, TransportError> {
    let mut hosts = BTreeSet::new();
    let Some(list) = servers.and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    for entry in list {
        let Some(url) = entry.get("url").and_then(Value::as_str) else {
            continue;
        };
        let host = extract_host_from_url(url).ok_or_else(|| {
            TransportError::Protocol(format!(
                "invalid server URL '{url}': unable to extract host"
            ))
        })?;
        hosts.insert(host);
    }
    Ok(hosts.into_iter().collect())
}

fn extract_host_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let after_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = if host_port.starts_with('[') {
        host_port.split(']').next().map(|h| format!("{h}]"))?
    } else {
        host_port.split(':').next()?.to_string()
    };
    let normalized = host.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }
    Some(normalized)
}
