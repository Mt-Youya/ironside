use ironside_core::os_capabilities::{
    OsCapabilityError, OsNotificationAction, OsNotificationRequest,
};

use super::linux::encode_close_notification_body;
use super::{
    map_notification_error, notification_cancel, notification_request_push_token,
    notification_send, parse_numeric_notification_id,
};

#[test]
fn notification_validation_and_error_mapping_are_structured() {
    assert_eq!(
        notification_send(&OsNotificationRequest::new("  ", "")),
        Err(OsCapabilityError::InvalidInput)
    );
    let mut bad_action = OsNotificationRequest::new("Build", "Done");
    bad_action.actions.push(OsNotificationAction {
        id: "".into(),
        label: "Open".into(),
    });
    assert_eq!(
        notification_send(&bad_action),
        Err(OsCapabilityError::InvalidInput)
    );
    assert_eq!(
        notification_cancel("   "),
        Err(OsCapabilityError::InvalidInput)
    );
    assert_eq!(
        notification_request_push_token(),
        Err(OsCapabilityError::Unsupported)
    );

    assert_eq!(parse_numeric_notification_id("42"), Some(42));
    assert_eq!(
        parse_numeric_notification_id("ironside-notify-99"),
        Some(99)
    );
    assert_eq!(parse_numeric_notification_id("0"), None);
    assert_eq!(parse_numeric_notification_id("custom-id"), None);

    assert_eq!(
        map_notification_error(
            "native macOS UNUserNotificationCenter requires a bundled .app with CFBundleIdentifier"
        ),
        OsCapabilityError::Unavailable
    );
    assert_eq!(
        map_notification_error("macOS desktop notifications are denied by system authorization"),
        OsCapabilityError::Denied
    );
    assert_eq!(
        map_notification_error("DBUS_SESSION_BUS_ADDRESS is not set"),
        OsCapabilityError::Unavailable
    );
    assert_eq!(
        map_notification_error("desktop notifications are unsupported on wasm"),
        OsCapabilityError::Unsupported
    );

    assert_eq!(encode_close_notification_body(7), 7u32.to_le_bytes());
}
