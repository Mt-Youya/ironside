//! Unit tests for `ironside-plugin-pdk`.

use serde_json::json;

use crate::{
    ActivationEvent, CAP_CONFIG_READ, CAP_EVENT_PUBLISH, CAP_EVENT_SUBSCRIBE, CAP_KV_READ,
    CAP_KV_WRITE, CAP_SECRET_READ, EventEnvelope, HostErrorCode, LogLevel, MockHostContext,
    PluginContext, PluginGuest, PluginManifestBuilder, PluginRuntimeType, WIT_EXT_V1_SOURCE,
};

#[test]
fn manifest_builder_builds_core_and_lazy_manifests() {
    let builder = PluginManifestBuilder::new("acme.formatter", "Acme Formatter")
        .version("1.2.3")
        .api("^0.8")
        .license("MIT OR Apache-2.0")
        .entry("target/wasm32-wasip2/release/acme_formatter.wasm")
        .runtime(PluginRuntimeType::Wasm)
        .target("macos")
        .description("Formats documents cleanly")
        .author("Acme Corp")
        .capability(CAP_CONFIG_READ)
        .capability(CAP_KV_READ)
        .dependency("acme.core", "^1.0")
        .contribute("editor.commands", json!({ "id": "acme.format" }))
        .activation_event(ActivationEvent::OnCommand("acme.format".to_string()))
        .config_schema(json!({
            "type": "object",
            "properties": { "indent": { "type": "integer" } }
        }))
        .secret_key("api_token")
        .provides_service("formatter@1.0.0");

    let core = builder.clone().build_manifest();
    assert_eq!(core.plugin.id, "acme.formatter");
    assert_eq!(core.plugin.name, "Acme Formatter");
    assert_eq!(core.plugin.version, "1.2.3");
    assert_eq!(core.plugin.api, "^0.8");
    assert_eq!(core.plugin.license, "MIT OR Apache-2.0");
    assert_eq!(
        core.plugin.entry,
        "target/wasm32-wasip2/release/acme_formatter.wasm"
    );
    assert_eq!(core.plugin.runtime, PluginRuntimeType::Wasm);
    assert_eq!(core.plugin.targets, vec!["macos"]);
    assert_eq!(
        core.plugin.description.as_deref(),
        Some("Formats documents cleanly")
    );
    assert_eq!(core.plugin.author.as_deref(), Some("Acme Corp"));
    assert_eq!(core.capabilities, vec![CAP_CONFIG_READ, CAP_KV_READ]);
    assert_eq!(core.dependencies.len(), 1);
    assert_eq!(core.dependencies[0].name, "acme.core");
    assert_eq!(core.contributes.len(), 1);
    assert_eq!(core.contributes[0].extension_point, "editor.commands");

    let lazy = builder.build_lazy_manifest();
    assert_eq!(lazy.manifest, core);
    assert!(!lazy.should_activate_eagerly());
    assert!(lazy.matches_event(&ActivationEvent::OnCommand("acme.format".to_string())));
    assert!(lazy.config_schema.is_some());
    assert_eq!(lazy.secret_keys, vec!["api_token"]);
    assert_eq!(lazy.provides_services, vec!["formatter@1.0.0"]);

    let roundtrip: crate::LazyPluginManifest =
        serde_json::from_value(serde_json::to_value(&lazy).expect("serialize lazy manifest"))
            .expect("deserialize lazy manifest");
    assert_eq!(roundtrip, lazy);
    assert!(WIT_EXT_V1_SOURCE.contains("package ironside:ext@1.0.0;"));
}

#[test]
fn mock_host_enforces_default_deny_and_wildcard_capabilities() {
    let mut host = MockHostContext::new("acme.secure")
        .with_config(json!({ "theme": "solarized" }))
        .with_secret("token", "s3cr3t");

    let err = host
        .get_config_json()
        .expect_err("config.read denied by default");
    assert_eq!(err.code, HostErrorCode::PermissionDenied);

    let err = host
        .get_secret("token")
        .expect_err("secret.read denied by default");
    assert_eq!(err.code, HostErrorCode::PermissionDenied);

    let err = host.kv_get("k").expect_err("kv.read denied by default");
    assert_eq!(err.code, HostErrorCode::PermissionDenied);

    let err = host
        .publish_event("doc.saved", r#"{"ok":true}"#)
        .expect_err("event.publish denied by default");
    assert_eq!(err.code, HostErrorCode::PermissionDenied);

    host.grant_capability("kv.*");
    assert!(host.has_capability(CAP_KV_READ));
    assert!(host.has_capability(CAP_KV_WRITE));
    assert!(!host.has_capability(CAP_CONFIG_READ));

    assert!(host.revoke_capability("kv.*"));
    assert!(!host.has_capability(CAP_KV_READ));

    host.grant_capability("*");
    assert!(host.has_capability(CAP_CONFIG_READ));
    assert!(host.has_capability(CAP_SECRET_READ));
    assert_eq!(
        host.get_config_json()
            .expect("config readable with wildcard"),
        r#"{"theme":"solarized"}"#
    );
    assert_eq!(
        host.get_secret("token")
            .expect("secret readable with wildcard"),
        Some("s3cr3t".to_string())
    );
}

#[test]
fn mock_host_kv_store_supports_crud_and_prefix_listing() {
    let mut host = MockHostContext::new("acme.kv").with_capabilities([CAP_KV_READ, CAP_KV_WRITE]);

    host.kv_set("cache/a", b"alpha".to_vec()).expect("set a");
    host.kv_set("cache/b", b"beta".to_vec()).expect("set b");
    host.kv_set("prefs/lang", b"zh-CN".to_vec())
        .expect("set lang");

    assert_eq!(
        host.kv_get("cache/a").expect("get a"),
        Some(b"alpha".to_vec())
    );
    assert_eq!(host.kv_get("missing").expect("get missing"), None);
    assert_eq!(
        host.kv_list_keys(Some("cache/")).expect("list prefix"),
        vec!["cache/a".to_string(), "cache/b".to_string()]
    );
    assert_eq!(
        host.kv_list_keys(None).expect("list all"),
        vec![
            "cache/a".to_string(),
            "cache/b".to_string(),
            "prefs/lang".to_string()
        ]
    );

    assert!(host.kv_delete("cache/a").expect("delete existing"));
    assert!(!host.kv_delete("cache/a").expect("delete missing"));
    assert_eq!(
        host.kv_set("", b"x".to_vec())
            .expect_err("empty key rejected")
            .code,
        HostErrorCode::InvalidArgument
    );
}

#[test]
fn mock_host_event_bus_and_diagnostics_work_end_to_end() {
    let mut host = MockHostContext::new("acme.events")
        .with_capabilities([CAP_EVENT_PUBLISH, CAP_EVENT_SUBSCRIBE]);

    let invalid = host
        .publish_event("notes.updated", "{not-json")
        .expect_err("invalid JSON rejected");
    assert_eq!(invalid.code, HostErrorCode::InvalidArgument);

    host.publish_event("notes.updated", r#"{"id":1}"#)
        .expect("publish first");
    host.inject_event(EventEnvelope {
        topic: "notes.updated".to_string(),
        source_plugin: "other.plugin".to_string(),
        payload_json: r#"{"id":2}"#.to_string(),
    });
    assert_eq!(host.queued_events("notes.updated").len(), 2);

    let batch = host.poll_events("notes.updated", 1).expect("poll first");
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].source_plugin, "acme.events");
    assert_eq!(batch[0].payload_json, r#"{"id":1}"#);

    let rest = host.poll_events("notes.updated", 10).expect("poll rest");
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].source_plugin, "other.plugin");
    assert!(
        host.poll_events("notes.updated", 10)
            .expect("poll empty")
            .is_empty()
    );

    host.log(LogLevel::Info, "plugin ready");
    host.log(LogLevel::Warn, "cache warm-up skipped");
    assert_eq!(host.logs().len(), 2);
    assert_eq!(host.logs()[0].level, LogLevel::Info);
    assert_eq!(host.logs()[0].message, "plugin ready");
    host.clear_logs();
    assert!(host.logs().is_empty());
}

struct SampleGuest {
    states: Vec<&'static str>,
    initialized_id: Option<String>,
    fail_on_activate: bool,
}

impl SampleGuest {
    fn new(fail_on_activate: bool) -> Self {
        Self {
            states: Vec::new(),
            initialized_id: None,
            fail_on_activate,
        }
    }
}

impl PluginGuest for SampleGuest {
    fn on_init(&mut self, ctx: &PluginContext) -> Result<(), String> {
        self.initialized_id = Some(ctx.plugin_id.clone());
        self.states.push("init");
        Ok(())
    }

    fn on_activate(&mut self) -> Result<(), String> {
        if self.fail_on_activate {
            return Err("activation failed".to_string());
        }
        self.states.push("activate");
        Ok(())
    }

    fn on_deactivate(&mut self) -> Result<(), String> {
        self.states.push("deactivate");
        Ok(())
    }

    fn on_unload(&mut self) {
        self.states.push("unload");
    }
}

#[test]
fn plugin_guest_lifecycle_transitions_cleanly() {
    let host = MockHostContext::new("acme.guest")
        .with_version("2.0.0")
        .with_capability(CAP_CONFIG_READ);
    let ctx = host.plugin_context();
    assert_eq!(ctx.plugin_id, "acme.guest");
    assert_eq!(ctx.plugin_version, "2.0.0");
    assert_eq!(ctx.granted_capabilities, vec![CAP_CONFIG_READ]);

    let mut guest = SampleGuest::new(false);
    guest.on_init(&ctx).expect("on_init succeeds");
    guest.on_activate().expect("on_activate succeeds");
    guest.on_deactivate().expect("on_deactivate succeeds");
    guest.on_unload();

    assert_eq!(guest.initialized_id.as_deref(), Some("acme.guest"));
    assert_eq!(
        guest.states,
        vec!["init", "activate", "deactivate", "unload"]
    );

    let mut failing = SampleGuest::new(true);
    failing.on_init(&ctx).expect("on_init succeeds");
    assert_eq!(
        failing
            .on_activate()
            .expect_err("activation error propagated"),
        "activation failed"
    );
}
