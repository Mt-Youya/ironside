use ironside_plugin_spec::abi::PluginRuntimeType;
use serde_json::json;

use super::*;

#[test]
fn desktop_and_ios_platform_runtime_policies_enforce_boundaries() {
    let desktop = PlatformRuntimePolicy::desktop();
    assert!(desktop.is_allowed(PluginRuntimeType::Wasm));
    assert!(desktop.is_allowed(PluginRuntimeType::McpStdio));
    assert!(desktop.is_allowed(PluginRuntimeType::McpHttp));
    assert!(desktop.is_allowed(PluginRuntimeType::Declarative));
    assert!(desktop.is_allowed(PluginRuntimeType::Static));
    assert!(!desktop.is_allowed(PluginRuntimeType::Native));

    let ios = PlatformRuntimePolicy::ios_app_store();
    assert!(ios.is_allowed(PluginRuntimeType::Declarative));
    assert!(ios.is_allowed(PluginRuntimeType::McpHttp));
    assert!(ios.is_allowed(PluginRuntimeType::Static));
    assert!(!ios.is_allowed(PluginRuntimeType::Wasm));
    assert!(!ios.is_allowed(PluginRuntimeType::McpStdio));
    assert!(!ios.is_allowed(PluginRuntimeType::Native));

    assert!(matches!(
        ios.check_runtime("org.example.wasm", PluginRuntimeType::Wasm),
        Err(IpcError::RuntimeDisallowedOnPlatform {
            platform: PlatformKind::IosAppStore,
            runtime: PluginRuntimeType::Wasm,
            ..
        })
    ));
}

#[test]
fn mcp_client_completes_initialize_list_and_call_over_in_memory_transport() {
    let transport = InMemoryJsonRpcTransport::new(|req| match req.method.as_str() {
        "initialize" => JsonRpcResponse::ok(
            req.id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "serverInfo": {
                    "name": "mock-plugin-server",
                    "version": "1.0.0"
                }
            }),
        ),
        "tools/list" => JsonRpcResponse::ok(
            req.id,
            json!({
                "tools": [
                    {
                        "name": "weather.forecast",
                        "description": "Fetches 7-day weather forecast",
                        "inputSchema": { "type": "object" }
                    }
                ]
            }),
        ),
        "tools/call" => {
            let tool = req
                .params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if tool == "weather.forecast" {
                JsonRpcResponse::ok(
                    req.id,
                    json!({ "content": [{ "type": "text", "text": "sunny" }] }),
                )
            } else {
                JsonRpcResponse::err(req.id, -32601, "unknown tool")
            }
        }
        other => JsonRpcResponse::err(req.id, -32601, format!("unknown method `{other}`")),
    });

    let mut client = McpClient::new(transport);
    let init = client
        .initialize("ironside-host", "0.8.1")
        .expect("initialize handshake");
    assert_eq!(init.protocol_version, MCP_PROTOCOL_VERSION);
    assert_eq!(init.server_name, "mock-plugin-server");

    let tools = client.list_tools().expect("list tools");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "weather.forecast");

    let output = client
        .call_tool("weather.forecast", json!({ "city": "Tokyo" }))
        .expect("call tool");
    assert_eq!(output["content"][0]["text"], "sunny");

    assert!(matches!(
        client.call_tool("missing.tool", json!({})),
        Err(IpcError::RemoteRpcError { code: -32601, .. })
    ));

    client.shutdown().expect("shutdown transport");
    assert!(client.transport().is_shutdown());
    assert_eq!(client.transport().recorded_requests().len(), 4);
}

#[test]
fn stdio_spawn_config_clears_inherited_environment() {
    let config = StdioSpawnConfig::new("my-mcp-plugin")
        .with_args(["--stdio"])
        .with_env("PLUGIN_LOCALE", "en-US");
    let cmd = config.build_command();
    let envs: Vec<(&std::ffi::OsStr, Option<&std::ffi::OsStr>)> = cmd.get_envs().collect();
    assert_eq!(envs.len(), 1);
    assert_eq!(envs[0].0, "PLUGIN_LOCALE");
    assert_eq!(envs[0].1.and_then(|v| v.to_str()), Some("en-US"));
}
