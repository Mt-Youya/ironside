//! Unit tests for out-of-process transport bridges (JSON-RPC 2.0, MCP, LSP, OpenAPI 3.1).

use ironside_core::agent::{
    ActionRisk, ActorKind, ActorSelector, CapabilityPolicy, CapabilityRule,
};
use serde_json::json;

use crate::api::CapabilityHandle;

use super::{
    HttpMethod, JsonRpcError, JsonRpcId, JsonRpcRequest, LoopbackTransport, LspContribution,
    LspRouter, METHOD_NOT_FOUND, McpApprovalMode, McpPluginAdapter, McpToolContribution,
    OutOfProcessTransport, TransportError, decode_content_length_frame, decode_ndjson_frame,
    encode_content_length_frame, encode_ndjson_frame, parse_openapi_document,
};

#[test]
fn content_length_and_ndjson_framing_roundtrip() {
    let req = JsonRpcRequest::new(1, "tools/list", Some(json!({"cursor": null})));
    let framed = encode_content_length_frame(&req).expect("encode content-length");
    let (body, consumed) = decode_content_length_frame(&framed).expect("decode content-length");
    assert_eq!(consumed, framed.len());
    let decoded: JsonRpcRequest = serde_json::from_slice(&body).expect("deserialize jsonrpc");
    assert_eq!(decoded, req);

    let ndjson = encode_ndjson_frame(&req).expect("encode ndjson");
    let (line, line_consumed) = decode_ndjson_frame(&ndjson).expect("decode ndjson");
    assert_eq!(line_consumed, ndjson.len());
    let decoded_nd: JsonRpcRequest = serde_json::from_slice(&line).expect("deserialize ndjson");
    assert_eq!(decoded_nd, req);
}

#[test]
fn loopback_transport_dispatches_requests_and_records_notifications() {
    let mut transport = LoopbackTransport::new();
    transport.register_handler("ping", |params| Ok(json!({ "pong": params })));

    let resp = transport
        .send_request(JsonRpcRequest::new(7, "ping", Some(json!("hello"))))
        .expect("send ping");
    assert!(resp.is_ok());
    assert_eq!(resp.into_result().unwrap(), json!({ "pong": "hello" }));

    let missing = transport
        .send_request(JsonRpcRequest::new("req-2", "unknown", None))
        .expect("send unknown");
    assert_eq!(
        missing.error.as_ref().map(|e| e.code),
        Some(METHOD_NOT_FOUND)
    );

    transport
        .send_notification(JsonRpcRequest::notification("initialized", None))
        .expect("send notification");
    assert_eq!(transport.sent_requests().len(), 2);
    assert_eq!(transport.sent_notifications().len(), 1);
}

#[test]
fn mcp_adapter_enforces_capabilities_and_approval_before_calling_transport() {
    let mut adapter = McpPluginAdapter::new("dev.ironside.github");
    adapter.register_tool(McpToolContribution {
        tool_name: "list_issues".to_string(),
        title: "List Issues".to_string(),
        description: "Lists GitHub issues".to_string(),
        input_schema: json!({"type": "object"}),
        required_capability: "net.http.api.github.com".to_string(),
        risk: ActionRisk::Read,
        approval: McpApprovalMode::PolicyDefault,
    });
    adapter.register_tool(McpToolContribution {
        tool_name: "close_issue".to_string(),
        title: "Close Issue".to_string(),
        description: "Closes a GitHub issue".to_string(),
        input_schema: json!({"type": "object"}),
        required_capability: "net.http.api.github.com".to_string(),
        risk: ActionRisk::Write,
        approval: McpApprovalMode::AlwaysAsk,
    });

    let bindings = adapter.action_bindings();
    assert_eq!(bindings.len(), 2);
    assert!(
        bindings
            .iter()
            .any(|b| b.action_name == "mcp.dev.ironside.github.list_issues")
    );

    let mut policy = CapabilityPolicy::default_deny();
    policy.rules.push(
        CapabilityRule::allow(ActorSelector::Kind {
            kind: ActorKind::Plugin,
        })
        .with_action_pattern("net.http.api.github.com")
        .with_max_risk(ActionRisk::Write),
    );
    let caps = CapabilityHandle::for_plugin_with_grants(
        "dev.ironside.github",
        policy,
        ["net.http.api.github.com".to_string()],
    );

    let mut transport = LoopbackTransport::new();
    transport.register_handler("tools/call", |params| {
        let name = params
            .as_ref()
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| JsonRpcError::new(-32602, "missing tool name"))?;
        Ok(json!({ "called": name }))
    });

    let output = adapter
        .invoke_tool(
            &mut transport,
            "list_issues",
            json!({"repo": "ironside"}),
            &caps,
        )
        .expect("list_issues allowed");
    assert_eq!(output, json!({ "called": "list_issues" }));

    let approval_err = adapter
        .invoke_tool(&mut transport, "close_issue", json!({"number": 42}), &caps)
        .expect_err("close_issue requires approval");
    assert!(matches!(approval_err, TransportError::ApprovalRequired(_)));
}

#[test]
fn lsp_router_matches_language_extension_and_builds_initialize_request() {
    let mut router = LspRouter::new();
    let contrib = LspContribution {
        plugin_id: "dev.ironside.rust".to_string(),
        language_ids: vec!["rust".to_string()],
        file_extensions: vec![".rs".to_string()],
        command: vec!["rust-analyzer".to_string()],
        initialization_options: Some(json!({"checkOnSave": true})),
    };
    router.register(contrib);

    let by_lang = router.route_by_language("Rust").expect("match by lang");
    assert_eq!(by_lang.plugin_id, "dev.ironside.rust");

    let by_path = router.route_by_path("/src/main.rs").expect("match by path");
    assert_eq!(by_path.command, vec!["rust-analyzer"]);

    let init = LspRouter::build_initialize_request(
        JsonRpcId::Number(1),
        Some("file:///workspace"),
        Some(1234),
        by_path,
    );
    assert_eq!(init.method, "initialize");
    let params = init.params.expect("initialize params");
    assert_eq!(params["rootUri"], json!("file:///workspace"));
    assert_eq!(params["initializationOptions"]["checkOnSave"], json!(true));
}

#[test]
fn openapi_parser_extracts_hosts_minimal_capabilities_and_risk_levels() {
    let raw = r#"{
        "openapi": "3.1.0",
        "info": { "title": "Issue Tracker", "version": "1.2.0" },
        "servers": [
            { "url": "https://api.example.com/v1" },
            { "url": "https://uploads.example.com:8443/files" }
        ],
        "paths": {
            "/issues": {
                "get": { "operationId": "listIssues", "summary": "List issues" },
                "post": { "operationId": "createIssue", "summary": "Create issue" }
            },
            "/issues/{id}": {
                "delete": { "operationId": "deleteIssue", "summary": "Delete issue" }
            }
        }
    }"#;

    let summary = parse_openapi_document(raw).expect("parse openapi");
    assert_eq!(summary.openapi_version, "3.1.0");
    assert_eq!(
        summary.server_hosts,
        vec!["api.example.com", "uploads.example.com"]
    );
    assert_eq!(
        summary.minimal_capabilities,
        vec!["net.http:api.example.com", "net.http:uploads.example.com"]
    );
    assert_eq!(summary.operations.len(), 3);
    assert_eq!(summary.highest_risk, ActionRisk::Destructive);

    let get_op = summary
        .operations
        .iter()
        .find(|op| op.method == HttpMethod::Get)
        .expect("get op");
    assert!(get_op.read_only);
    assert_eq!(get_op.risk, ActionRisk::Read);
}
