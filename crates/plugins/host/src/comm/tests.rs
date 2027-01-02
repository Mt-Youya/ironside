//! Unit tests for the OSGi-style service registry and capability-scoped event bus.

use semver::VersionReq;
use serde_json::json;

use super::{
    EventBusError, ScopedEventBus, ServiceRegistry, ServiceRegistryError, has_topic_capability,
};

#[test]
fn service_registry_discovers_by_semver_and_revokes_on_unload() {
    let mut registry = ServiceRegistry::new();

    let v1 = registry
        .register_service(
            "dev.ironside.search-v1",
            "ironside.search",
            "1.2.0",
            json!({"engine": "bm25"}),
        )
        .expect("register v1");
    let v2 = registry
        .register_service(
            "dev.ironside.search-v2",
            "ironside.search",
            "2.0.0",
            json!({"engine": "hybrid"}),
        )
        .expect("register v2");
    let _other = registry
        .register_service(
            "dev.ironside.search-v1",
            "ironside.index",
            "1.0.0",
            json!({}),
        )
        .expect("register index");

    let all = registry.discover_services("ironside.search", None);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].id, v2);
    assert_eq!(all[1].id, v1);

    let req = VersionReq::parse("^1.0.0").expect("parse req");
    let only_v1 = registry.discover_services("ironside.search", Some(&req));
    assert_eq!(only_v1.len(), 1);
    assert_eq!(only_v1[0].id, v1);

    // Non-owner cannot unregister.
    let err = registry
        .unregister_service("dev.ironside.intruder", v1)
        .unwrap_err();
    assert!(matches!(err, ServiceRegistryError::NotOwner { .. }));

    // Unloading plugin revokes all its services.
    let revoked = registry.revoke_all_for_plugin("dev.ironside.search-v1");
    assert_eq!(revoked.len(), 2);
    assert_eq!(registry.len(), 1);
    assert!(registry.get_service(v1).is_none());
    assert!(registry.get_service(v2).is_some());
}

#[test]
fn event_bus_enforces_capabilities_and_delivers_in_order() {
    let mut bus = ScopedEventBus::new();

    // Missing subscribe capability is rejected.
    let err = bus
        .subscribe(
            "dev.ironside.listener",
            "editor.saved",
            &["event.subscribe.terminal.output".to_string()],
        )
        .unwrap_err();
    assert!(matches!(err, EventBusError::PermissionDenied { .. }));

    // Prefix wildcard grants subscribe.
    bus.subscribe(
        "dev.ironside.listener",
        "editor.saved",
        &["event.subscribe.editor.*".to_string()],
    )
    .expect("wildcard subscribe");

    // Missing publish capability is rejected.
    let err = bus
        .publish(
            "dev.ironside.editor",
            "editor.saved",
            json!({"path": "main.rs"}),
            &["event.subscribe.editor.saved".to_string()],
        )
        .unwrap_err();
    assert!(matches!(err, EventBusError::PermissionDenied { .. }));

    // Authorized publish delivers to inbox.
    let delivered = bus
        .publish(
            "dev.ironside.editor",
            "editor.saved",
            json!({"path": "main.rs"}),
            &["event.publish.editor.saved".to_string()],
        )
        .expect("authorized publish");
    assert_eq!(delivered, 1);
    assert_eq!(bus.peek_inbox_len("dev.ironside.listener"), 1);

    let messages = bus.drain_inbox("dev.ironside.listener");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].sequence, 1);
    assert_eq!(messages[0].publisher, "dev.ironside.editor");
    assert_eq!(messages[0].payload, json!({"path": "main.rs"}));
    assert_eq!(bus.peek_inbox_len("dev.ironside.listener"), 0);
}

#[test]
fn event_bus_unsubscribe_all_cleans_subscriptions_and_inbox() {
    let mut bus = ScopedEventBus::new();
    let caps = vec!["event.*".to_string()];

    bus.subscribe("dev.ironside.sub", "a.one", &caps)
        .expect("sub a.one");
    bus.subscribe("dev.ironside.sub", "b.two", &caps)
        .expect("sub b.two");
    bus.publish("dev.ironside.pub", "a.one", json!(1), &caps)
        .expect("pub");

    let removed = bus.unsubscribe_all_for_plugin("dev.ironside.sub");
    assert_eq!(removed, 2);
    assert!(bus.subscribers_for("a.one").is_empty());
    assert_eq!(bus.peek_inbox_len("dev.ironside.sub"), 0);
    assert!(has_topic_capability(&caps, "publish", "a.one"));
    assert!(!has_topic_capability(
        &["event.subscribe.editor.*".to_string()],
        "subscribe",
        "editor2.saved"
    ));
}
