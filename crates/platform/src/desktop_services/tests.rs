use super::*;

#[test]
fn app_menu_spec_collects_nested_ids_and_preserves_structure() {
    let spec = AppMenuSpec::new()
        .submenu(
            "File",
            vec![
                MenuEntrySpec::item("file.new", "New Window"),
                MenuEntrySpec::separator(),
                MenuEntrySpec::disabled_item("file.export", "Export"),
                MenuEntrySpec::submenu(
                    "Recent",
                    vec![MenuEntrySpec::item("file.recent.1", "project.rs")],
                ),
            ],
        )
        .separator()
        .item("app.quit", "Quit", true);

    assert!(!spec.is_empty());
    assert_eq!(
        spec.item_ids(),
        vec!["file.new", "file.export", "file.recent.1", "app.quit"]
    );
}

#[test]
fn tray_config_builder_sets_tooltip_and_optional_menu() {
    let menu = AppMenuSpec::new()
        .item("tray.show", "Show Window", true)
        .separator()
        .item("tray.quit", "Quit", true);
    let tray = TrayConfig::new("Ironside Host").with_menu(menu.clone());
    assert_eq!(tray.tooltip, "Ironside Host");
    assert_eq!(tray.menu, Some(menu));
}

#[cfg(all(
    feature = "desktop-menus",
    any(target_os = "macos", target_os = "windows")
))]
#[test]
fn build_muda_menu_constructs_nested_menu_items_and_separators() {
    let spec = AppMenuSpec::new()
        .item("tray.show", "Show Window", true)
        .separator()
        .submenu(
            "Actions",
            vec![
                MenuEntrySpec::item("act.sync", "Sync Now"),
                MenuEntrySpec::disabled_item("act.locked", "Locked"),
            ],
        );

    match build_muda_menu(&spec) {
        Ok(menu) => {
            let items = menu.items();
            assert_eq!(items.len(), 3);
            assert!(matches!(items[0], muda::MenuItemKind::MenuItem(_)));
            assert!(matches!(items[1], muda::MenuItemKind::Predefined(_)));
            assert!(matches!(items[2], muda::MenuItemKind::Submenu(_)));
        }
        Err(err) => {
            #[cfg(target_os = "macos")]
            assert!(
                err.contains("main thread"),
                "unexpected macOS menu error: {err}"
            );
            #[cfg(not(target_os = "macos"))]
            panic!("build_muda_menu failed unexpectedly: {err}");
        }
    }
}

#[cfg(all(
    feature = "desktop-tray",
    any(target_os = "macos", target_os = "windows")
))]
#[test]
fn build_tray_icon_builder_attaches_tooltip_and_menu_without_spawning_os_tray() {
    let tray_no_menu = TrayConfig::new("Ironside Tray Only");
    assert!(build_tray_icon_builder(&tray_no_menu).is_ok());

    let tray = TrayConfig::new("Ironside Tray").with_menu(
        AppMenuSpec::new()
            .item("tray.open", "Open", true)
            .separator()
            .item("tray.quit", "Quit", true),
    );
    match build_tray_icon_builder(&tray) {
        Ok(_builder) => {}
        Err(err) => {
            #[cfg(target_os = "macos")]
            assert!(
                err.contains("main thread"),
                "unexpected macOS tray menu error: {err}"
            );
            #[cfg(not(target_os = "macos"))]
            panic!("build_tray_icon_builder failed unexpectedly: {err}");
        }
    }
}

#[test]
fn applescript_escaping_neutralizes_quotes_backslashes_and_control_chars() {
    let raw = "Hello \"World\" \\ C:\\tmp\nLine2\r\t\0\x07中文";
    let escaped = escape_applescript_string(raw);
    assert_eq!(escaped, r#"Hello \"World\" \\ C:\\tmp\nLine2\r\t中文"#);

    let spec =
        NotificationSpec::new("Build \"Done\"", "Path: C:\\out\nOK").with_subtitle("Sub \"title\"");
    let script = build_macos_osascript(&spec);
    assert_eq!(
        script,
        r#"display notification "Path: C:\\out\nOK" with title "Build \"Done\"" subtitle "Sub \"title\"""#
    );

    let no_sub = NotificationSpec::new("Alert", "Ready");
    assert_eq!(
        build_macos_osascript(&no_sub),
        r#"display notification "Ready" with title "Alert""#
    );
}

#[test]
fn linux_notify_send_args_guard_against_leading_dash_and_combine_subtitle() {
    let spec = NotificationSpec::new("-u critical", "Done\0!").with_subtitle("Sub\x07");
    let args = build_linux_notify_send_args(&spec);
    assert_eq!(args, vec!["--", "-u critical", "Sub\nDone!"]);

    let title_only = NotificationSpec::new("Ping", "");
    assert_eq!(
        build_linux_notify_send_args(&title_only),
        vec!["--", "Ping"]
    );
}

#[test]
fn windows_powershell_toast_escaping_neutralizes_xml_and_powershell_quotes() {
    let payload = "O'Reilly <script>&\"test\" $(calc)\nLine2\r\0";
    let escaped = escape_windows_toast_text(payload);
    assert_eq!(
        escaped,
        "O&apos;Reilly &lt;script&gt;&amp;&quot;test&quot; $(calc)&#10;Line2"
    );
    assert!(!escaped.contains('\''));
    assert!(!escaped.contains('<'));
    assert!(!escaped.contains('\n'));

    let spec = NotificationSpec::new("Job 'A' & B", "<ok>").with_subtitle("Sub");
    let ps = build_windows_powershell_script(&spec);
    assert!(ps.contains("<text>Job &apos;A&apos; &amp; B</text>"));
    assert!(ps.contains("<text>Sub</text>"));
    assert!(ps.contains("<text>&lt;ok&gt;</text>"));
    assert!(!ps.contains('\n'));
}

#[test]
fn notification_validation_rejects_empty_payload_without_spawning_os_alert() {
    let empty = NotificationSpec::new("   ", "");
    let err = send_desktop_notification(&empty).expect_err("empty notification must error");
    assert!(!err.is_empty());
}

#[test]
fn notification_actions_xml_and_activation_callback_dispatch() {
    use std::sync::{Arc, Mutex};

    let spec = NotificationSpec::new("Download Ready", "report.pdf")
        .with_action("open", "Open File")
        .with_action("reveal", "Show in Folder");
    let xml = build_windows_toast_xml(&spec);
    assert!(xml.contains("<actions>"));
    assert!(xml.contains("arguments=\"open\""));
    assert!(xml.contains("content=\"Show in Folder\""));

    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&captured);
    set_notification_activation_handler(move |ev| {
        sink.lock().unwrap().push(ev);
    });
    let event = NotificationActivationEvent {
        notification_id: 99,
        action_id: Some("open".into()),
    };
    assert!(dispatch_notification_activation(event.clone()));
    clear_notification_activation_handler();
    assert!(!dispatch_notification_activation(event.clone()));
    assert_eq!(*captured.lock().unwrap(), vec![event]);
}

#[test]
fn linux_dbus_menu_model_flattens_nested_items_and_resolves_command_ids() {
    let spec = AppMenuSpec::new()
        .item("tray.show", "Show", true)
        .separator()
        .submenu(
            "Tools",
            vec![
                MenuEntrySpec::item("tools.sync", "Sync"),
                MenuEntrySpec::disabled_item("tools.locked", "Locked"),
            ],
        );
    let model = LinuxMenuModel::from_spec(&spec);
    assert_eq!(model.items.len(), 5);
    assert_eq!(model.command_id_for(1), Some("tray.show"));
    assert!(model.items[1].is_separator);
    assert_eq!(model.items[2].label, "Tools");
    assert_eq!(model.items[3].parent_id, model.items[2].numeric_id);
    assert_eq!(
        model.command_id_for(model.items[3].numeric_id),
        Some("tools.sync")
    );
    // Disabled items must not resolve as clickable commands.
    assert_eq!(model.command_id_for(model.items[4].numeric_id), None);

    let tray_cfg = TrayConfig::new("Ironside Linux Tray").with_menu(spec);
    let item = LinuxTrayItem::from_config("ai.yundu.ironside.tray", &tray_cfg);
    assert_eq!(item.tooltip, "Ironside Linux Tray");
    assert_eq!(item.menu.items.len(), 5);
    assert!(!item.registered_with_watcher);

    #[cfg(not(target_os = "linux"))]
    assert!(register_linux_status_notifier_item("ai.yundu.ironside.tray", &tray_cfg).is_err());
}

#[test]
fn dbus_session_address_parser_and_wire_codec_produce_valid_frames() {
    use super::dbus::{
        DbusSocketAddress, decode_plain_u32, decode_variant_u32, encode_freedesktop_notify_body,
        encode_method_call, parse_dbus_session_address,
    };

    assert_eq!(
        parse_dbus_session_address("unix:path=/run/user/1000/bus"),
        Some(DbusSocketAddress::Path("/run/user/1000/bus".into()))
    );
    assert_eq!(
        parse_dbus_session_address("unix:path=/tmp/my%20bus,guid=abc"),
        Some(DbusSocketAddress::Path("/tmp/my bus".into()))
    );
    assert_eq!(
        parse_dbus_session_address("tcp:host=127.0.0.1;unix:abstract=/tmp/dbus-123"),
        Some(DbusSocketAddress::Abstract("/tmp/dbus-123".into()))
    );
    assert_eq!(parse_dbus_session_address("tcp:host=127.0.0.1"), None);

    let notify_body =
        encode_freedesktop_notify_body("Ironside", 0, "", "Title", "Body", &["open", "Open"], 5000);
    let frame = encode_method_call(
        7,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        "susssasa{sv}i",
        &notify_body,
    );
    assert_eq!(frame[0], b'l');
    assert_eq!(frame[1], 1);
    assert_eq!(u32::from_le_bytes(frame[8..12].try_into().unwrap()), 7);
    assert_eq!(
        u32::from_le_bytes(frame[4..8].try_into().unwrap()) as usize,
        notify_body.len()
    );

    let nested_variant = [1, b'v', 0, 1, b'u', 0, 0, 0, 1, 0, 0, 0];
    assert_eq!(decode_variant_u32(&nested_variant), Some(1));
    assert_eq!(decode_plain_u32(&42u32.to_le_bytes()), Some(42));
}
