//! WHATWG WebUSB Living Standard conformance tests.
//!
//! Specification: <https://usb.spec.whatwg.org/>
//!
//! Active tests exercise shipped Ironside production APIs (`ironside_core::hardware`,
//! `ironside_core::os_capabilities`, and `ironside_kernel::os_capabilities::OsCapabilityGateway`)
//! for USB VID/PID device descriptor invariants, USB power-source device state & throttling,
//! pixel-tile transfer sizing across bridge modes, and governed device-state observation.
//!
//! Ignored tests (`#[ignore = "spec gap: ..."]`) capture WPT-grade normative requirements from
//! WHATWG WebUSB not yet implemented in Ironside (`USBDeviceFilter` hierarchical dependency
//! rules, §7 USB Blocklist protected interface classes `0x01/0x03/0x08/0x0B/0x0E/0xE0`, and
//! `USBDevice` configuration/interface/endpoint state machine).

use ironside_core::agent::{ActionError, Actor, DispatchOutcome};
use ironside_core::hardware::{
    DisplayTarget, HardwareBridgeMode, HardwareDeviceDescriptor, HardwareTransportKind, PixelFormat,
};
use ironside_core::os_capabilities::{
    DeviceStateSnapshot, MemoryOsCapabilities, NetworkConnectivity, OsCapabilityError, PowerSource,
    ThermalState,
};
use ironside_kernel::os_capabilities::{
    OsCapabilityAuditVerdict, OsCapabilityGateway, os_capability_agent_governed_policy,
};
use serde_json::Value;

// ---------------------------------------------------------------------------
// Active tests against shipped Ironside production APIs
// ---------------------------------------------------------------------------

#[test]
fn usb_device_descriptor_vid_pid_and_vendor_invariants() {
    let cases = [
        (None, None, None),
        (Some(0x0000), Some(0x0000), Some("Test Zero".into())),
        (Some(0x303A), Some(0x1001), Some("Espressif Systems".into())),
        (
            Some(u16::MAX),
            Some(u16::MAX),
            Some("Boundary Vendor".into()),
        ),
    ];

    for (idx, (usb_vid, usb_pid, usb_vendor)) in cases.into_iter().enumerate() {
        let desc = HardwareDeviceDescriptor {
            id: format!("usb-dev-{idx}"),
            name: format!("USB Bridge #{idx}"),
            transport: HardwareTransportKind::Serial,
            endpoint: format!("usb://dev/{idx}"),
            chip_family: Some("esp32s3".into()),
            usb_vid,
            usb_pid,
            usb_vendor,
            display: DisplayTarget::ili9341_320x240(),
            protocol_version: 1,
            supported_modes: vec![HardwareBridgeMode::DirtyTileStream],
            config_source: "probe".into(),
        };

        let val: Value = serde_json::to_value(&desc).unwrap();
        assert_eq!(val.get("usb_vid").is_some(), usb_vid.is_some());
        assert_eq!(val.get("usb_pid").is_some(), usb_pid.is_some());
        assert_eq!(val.get("usb_vendor").is_some(), desc.usb_vendor.is_some());

        let rt: HardwareDeviceDescriptor = serde_json::from_value(val).unwrap();
        assert_eq!(rt, desc);
    }

    // Unknown USB metadata fields are rejected by `#[serde(deny_unknown_fields)]`.
    let raw = r#"{
        "id":"usb-esp32",
        "name":"ESP32",
        "transport":"serial",
        "endpoint":"usb://303a:1001",
        "usb_vid":12346,
        "usb_pid":4097,
        "usb_interface_class":255,
        "display":{"width":320,"height":240,"pixel_format":"rgb565_be","max_tile_bytes":8192},
        "protocol_version":1,
        "supported_modes":["dirty_tile_stream"],
        "config_source":"probe"
    }"#;
    assert!(serde_json::from_str::<HardwareDeviceDescriptor>(raw).is_err());
}

#[test]
fn usb_power_source_and_device_state_throttling_contract() {
    let power_sources = [
        (PowerSource::Battery, "\"battery\""),
        (PowerSource::Ac, "\"ac\""),
        (PowerSource::Usb, "\"usb\""),
        (PowerSource::Unknown, "\"unknown\""),
    ];
    for (src, expected_json) in power_sources {
        let json = serde_json::to_string(&src).unwrap();
        assert_eq!(json, expected_json);
        let rt: PowerSource = serde_json::from_str(&json).unwrap();
        assert_eq!(rt, src);
    }

    // Verify `should_throttle()` boundary matrix under USB power.
    let throttle_cases = [
        // USB charging at 10% battery -> not throttled
        (Some(10), true, false, ThermalState::Nominal, false),
        // USB non-charging at 15% battery -> throttled (inclusive <= 15 threshold)
        (Some(15), false, false, ThermalState::Nominal, true),
        // USB non-charging at 16% battery -> not throttled
        (Some(16), false, false, ThermalState::Fair, false),
        // Low-power mode forces throttling even when charging at 100%
        (Some(100), true, true, ThermalState::Nominal, true),
        // Serious / Critical thermal states force throttling
        (Some(100), true, false, ThermalState::Serious, true),
        (Some(100), true, false, ThermalState::Critical, true),
        // Unknown battery level without thermal/low-power pressure -> not throttled
        (None, false, false, ThermalState::Nominal, false),
    ];

    for (battery_level_percent, charging, low_power_mode, thermal_state, expected_throttle) in
        throttle_cases
    {
        let snap = DeviceStateSnapshot {
            network: NetworkConnectivity::Ethernet,
            network_metered: false,
            battery_level_percent,
            charging,
            power_source: PowerSource::Usb,
            low_power_mode,
            thermal_state,
        };
        assert_eq!(snap.should_throttle(), expected_throttle, "snap={snap:?}");
        let rt: DeviceStateSnapshot =
            serde_json::from_str(&serde_json::to_string(&snap).unwrap()).unwrap();
        assert_eq!(rt, snap);
    }
}

#[test]
fn usb_bridge_mode_pixel_format_and_tile_byte_length_matrix() {
    assert_eq!(
        HardwareBridgeMode::default(),
        HardwareBridgeMode::DirtyTileStream
    );
    for (mode, expected_json) in [
        (HardwareBridgeMode::DirtyTileStream, "\"dirty_tile_stream\""),
        (HardwareBridgeMode::SceneBinary, "\"scene_binary\""),
    ] {
        let json = serde_json::to_string(&mode).unwrap();
        assert_eq!(json, expected_json);
        let rt: HardwareBridgeMode = serde_json::from_str(&json).unwrap();
        assert_eq!(rt, mode);
    }

    // Tile byte sizing for packed 1-bit, 8-bit, and 16-bit formats including non-8-aligned tiles.
    let size_vectors = [
        (PixelFormat::Rgb565Be, 16_u8, 0_u16, 0_u16, 0_usize),
        (PixelFormat::Rgb565Le, 16, 1, 1, 2),
        (PixelFormat::Gray8, 8, 13, 9, 117),
        (PixelFormat::Mono1Msb, 1, 9, 4, 8), // ceil(9/8) * 4
        (PixelFormat::Mono1VerticalPage, 1, 13, 9, 26), // 13 * ceil(9/8)
        (PixelFormat::Rgb565Be, 16, 4096, 4096, 33_554_432),
    ];
    for (fmt, expected_bpp, w, h, expected_bytes) in size_vectors {
        assert_eq!(fmt.bits_per_pixel(), expected_bpp);
        assert_eq!(fmt.tile_byte_len(w, h), expected_bytes);
    }

    let cli_aliases = [
        ("rgb565", Some(PixelFormat::Rgb565Be)),
        ("rgb565_be", Some(PixelFormat::Rgb565Be)),
        ("rgb565le", Some(PixelFormat::Rgb565Le)),
        ("l8", Some(PixelFormat::Gray8)),
        ("mono1", Some(PixelFormat::Mono1Msb)),
        ("mono1-ssd1306", Some(PixelFormat::Mono1VerticalPage)),
        ("bgr888", None),
    ];
    for (raw, expected) in cli_aliases {
        assert_eq!(PixelFormat::parse_cli(raw), expected, "raw={raw}");
    }
}

#[test]
fn usb_device_state_gateway_governance_and_error_propagation() {
    let host = MemoryOsCapabilities::new();
    let usb_snap = DeviceStateSnapshot {
        network: NetworkConnectivity::Wifi,
        network_metered: false,
        battery_level_percent: Some(85),
        charging: true,
        power_source: PowerSource::Usb,
        low_power_mode: false,
        thermal_state: ThermalState::Nominal,
    };
    host.set_device_state(usb_snap.clone());

    let mut gw = OsCapabilityGateway::new(host, os_capability_agent_governed_policy()).unwrap();
    let agent = Actor::agent("usb-monitor");
    let plugin = Actor::plugin("untrusted-usb-plugin");

    // Agent can observe USB power/thermal state; Plugin is denied by Default-Deny.
    match gw.device_state(agent.clone()).unwrap() {
        DispatchOutcome::Applied(res) => {
            let observed: DeviceStateSnapshot = serde_json::from_value(res.output).unwrap();
            assert_eq!(observed, usb_snap);
        }
        other => panic!("expected Applied, got {other:?}"),
    }

    let denied = gw.device_state(plugin).unwrap_err();
    assert!(matches!(denied, ActionError::PermissionDenied { .. }));

    // Injected host error propagates as ExecutionFailed and records Failed audit verdict.
    gw.host()
        .set_device_state_error(Some(OsCapabilityError::Unavailable));
    let failed = gw.device_state(agent).unwrap_err();
    assert!(matches!(failed, ActionError::ExecutionFailed { .. }));

    let verdicts: Vec<OsCapabilityAuditVerdict> = gw
        .audit_records()
        .unwrap()
        .into_iter()
        .map(|entry| entry.verdict)
        .collect();
    assert_eq!(
        verdicts,
        vec![
            OsCapabilityAuditVerdict::Applied,
            OsCapabilityAuditVerdict::Denied,
            OsCapabilityAuditVerdict::Failed,
        ]
    );
}

// ---------------------------------------------------------------------------
// Option A spec-gap acceptance tests (WHATWG WebUSB Living Standard)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "spec gap: WHATWG WebUSB §5 USBDeviceFilter hierarchical dependency rules not implemented"]
fn spec_gap_usb_device_filter_hierarchy_rules() {
    // §5: (vendorId, productId, classCode, subclassCode, protocolCode, expected_valid).
    // productId requires vendorId; subclassCode requires classCode; protocolCode requires subclassCode.
    type UsbFilterVector = (
        Option<u16>,
        Option<u16>,
        Option<u8>,
        Option<u8>,
        Option<u8>,
        bool,
    );
    let _filter_vectors: &[UsbFilterVector] = &[
        (None, None, None, None, None, true),
        (Some(0x303A), None, None, None, None, true),
        (Some(0x303A), Some(0x1001), None, None, None, true),
        (None, Some(0x1001), None, None, None, false), // productId without vendorId
        (None, None, Some(0xFF), None, None, true),
        (None, None, None, Some(0x01), None, false), // subclassCode without classCode
        (None, None, Some(0xFF), Some(0x01), None, true),
        (None, None, Some(0xFF), None, Some(0x02), false), // protocolCode without subclassCode
        (
            Some(0x303A),
            Some(0x1001),
            Some(0xFF),
            Some(0x01),
            Some(0x02),
            true,
        ),
    ];
    unimplemented!("WHATWG WebUSB §5 USBDeviceFilter hierarchy validation not yet implemented");
}

#[test]
#[ignore = "spec gap: WHATWG WebUSB §7 protected USB interface class blocklist not implemented"]
fn spec_gap_usb_protected_interface_classes_blocklist() {
    // §7: (interface_class_code, class_name, is_protected).
    let _blocklist_vectors: &[(u8, &str, bool)] = &[
        (0x01, "Audio", true),
        (0x03, "HID", true),
        (0x08, "Mass Storage", true),
        (0x0B, "Smart Card", true),
        (0x0E, "Video", true),
        (0xE0, "Wireless Controller", true),
        (0x02, "Communications and CDC Control", false),
        (0x0A, "CDC-Data", false),
        (0xFF, "Vendor Specific", false),
    ];
    unimplemented!("WHATWG WebUSB §7 USB protected interface class blocklist not yet implemented");
}

#[test]
#[ignore = "spec gap: WHATWG WebUSB §6.1-§6.6 USBDevice configuration/interface/endpoint state machine not implemented"]
fn spec_gap_usb_device_configuration_interface_and_endpoint_lifecycle() {
    // §6.1: (opened, config_selected, interface_class, operation, expected_dom_exception).
    let _device_lifecycle_vectors: &[(bool, bool, u8, &str, Option<&str>)] = &[
        (
            false,
            false,
            0xFF,
            "selectConfiguration",
            Some("InvalidStateError"),
        ),
        (
            false,
            false,
            0xFF,
            "claimInterface",
            Some("InvalidStateError"),
        ),
        (false, false, 0xFF, "close", Some("InvalidStateError")),
        (false, false, 0xFF, "open", None),
        (true, false, 0xFF, "open", Some("InvalidStateError")),
        (
            true,
            false,
            0xFF,
            "claimInterface",
            Some("InvalidStateError"),
        ),
        (true, true, 0x08, "claimInterface", Some("SecurityError")),
        (true, true, 0xFF, "claimInterface", None),
        (true, true, 0xFF, "releaseInterface", None),
        (true, true, 0xFF, "close", None),
    ];
    // §6.6: USBEndpoint validation: endpointNumber MUST be in 1..=15 and packetSize > 0.
    let _endpoint_vectors: &[(u8, u16, bool)] = &[
        (0, 64, false),  // endpoint 0 is default control pipe
        (1, 64, true),   // valid Bulk/Interrupt/Isochronous endpoint
        (15, 512, true), // max valid endpoint number
        (16, 64, false), // > 15 invalid
        (1, 0, false),   // zero packetSize invalid
    ];
    unimplemented!(
        "WHATWG WebUSB §6.1-§6.6 USBDevice configuration/interface/endpoint API not yet implemented"
    );
}
