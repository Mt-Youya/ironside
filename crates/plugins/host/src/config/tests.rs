//! Unit tests for four-layer config merging, JSON Schema subset validation, and change events.

use serde_json::json;

use super::{ConfigError, ConfigLayer, PluginConfigStore, deep_merge};

#[test]
fn four_layer_deep_merge_respects_precedence_and_emits_versioned_events() {
    let mut store = PluginConfigStore::new();
    let id = "dev.ironside.editor";

    let v1 = store
        .set_layer(
            id,
            ConfigLayer::Defaults,
            json!({
                "theme": "light",
                "format": { "tab_size": 4, "trim": true },
                "telemetry": true
            }),
        )
        .expect("set defaults");
    let v2 = store
        .set_layer(
            id,
            ConfigLayer::User,
            json!({
                "theme": "dark",
                "format": { "tab_size": 2 }
            }),
        )
        .expect("set user");
    let v3 = store
        .set_layer(
            id,
            ConfigLayer::Workspace,
            json!({
                "format": { "trim": false }
            }),
        )
        .expect("set workspace");
    let v4 = store
        .set_layer(
            id,
            ConfigLayer::Managed,
            json!({
                "telemetry": false
            }),
        )
        .expect("set managed");

    assert_eq!((v1, v2, v3, v4), (1, 2, 3, 4));
    assert_eq!(store.version(id), 4);
    assert_eq!(
        store.effective_config(id),
        json!({
            "theme": "dark",
            "format": { "tab_size": 2, "trim": false },
            "telemetry": false
        })
    );

    let events = store.drain_change_events();
    assert_eq!(events.len(), 4);
    assert_eq!(events[3].layer, Some(ConfigLayer::Managed));
    assert_eq!(events[3].version, 4);
}

#[test]
fn schema_validation_rejects_invalid_updates_without_mutating_state() {
    let mut store = PluginConfigStore::new();
    let id = "dev.ironside.linter";

    let schema = json!({
        "type": "object",
        "required": ["mode", "max_warnings"],
        "properties": {
            "mode": { "type": "string", "enum": ["strict", "relaxed"] },
            "max_warnings": { "type": "integer", "minimum": 0, "maximum": 100 }
        }
    });
    store.register_schema(id, schema).expect("register schema");

    store
        .set_layer(
            id,
            ConfigLayer::Defaults,
            json!({ "mode": "strict", "max_warnings": 10 }),
        )
        .expect("valid defaults");

    // Out-of-range maximum and invalid enum value.
    let err = store
        .set_layer(
            id,
            ConfigLayer::User,
            json!({ "mode": "chaos", "max_warnings": 500 }),
        )
        .unwrap_err();
    match err {
        ConfigError::ValidationFailed { errors, .. } => {
            assert_eq!(errors.len(), 2);
        }
        other => panic!("unexpected error: {other:?}"),
    }

    // State and version remain unchanged after failed update.
    assert_eq!(store.version(id), 1);
    assert_eq!(
        store.effective_config(id),
        json!({ "mode": "strict", "max_warnings": 10 })
    );
}

#[test]
fn clear_plugin_isolates_plugins_and_deep_merge_replaces_scalars() {
    let mut store = PluginConfigStore::new();
    store
        .set_layer("plugin.a", ConfigLayer::Defaults, json!({ "x": 1 }))
        .expect("set a");
    store
        .set_layer("plugin.b", ConfigLayer::Defaults, json!({ "x": 2 }))
        .expect("set b");

    assert!(store.clear_plugin("plugin.a"));
    assert!(!store.clear_plugin("plugin.a"));
    assert_eq!(store.effective_config("plugin.a"), json!({}));
    assert_eq!(store.effective_config("plugin.b"), json!({ "x": 2 }));

    let merged = deep_merge(&json!({"a": [1, 2], "b": 1}), &json!({"a": [3]}));
    assert_eq!(merged, json!({"a": [3], "b": 1}));
}
