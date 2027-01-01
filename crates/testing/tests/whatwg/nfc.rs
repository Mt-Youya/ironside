//! WHATWG / W3C Web NFC Living Standard conformance tests.
//!
//! Specification: <https://nfc.spec.whatwg.org/> (tracks upstream Web NFC specification at
//! <https://w3c-cg.github.io/web-nfc/>).
//!
//! Active tests exercise shipped Ironside production APIs (`ironside_core::os_capabilities`,
//! `ironside_core::hardware`, and `ironside_kernel::os_capabilities::OsCapabilityGateway`) for
//! deterministic unsupported/unavailable capability error codes, Default-Deny & approval
//! governance of external radio permissions, and structured peripheral sensor telemetry.
//!
//! Ignored tests (`#[ignore = "spec gap: ..."]`) capture WPT-grade normative requirements from
//! Web NFC not yet implemented in Ironside (NDEF TNF 0..=5 record classification and validation,
//! external/local record type syntax, and `NDEFReader` scan/write/makeReadOnly + `AbortSignal`).

use ironside_core::agent::{ActionError, Actor, ApprovalDecision, DispatchOutcome};
use ironside_core::hardware::{HardwareInputEvent, HardwareSensorValue};
use ironside_core::os_capabilities::{
    DeviceStateSnapshot, MemoryOsCapabilities, NetworkConnectivity, OsCapabilityError,
    OsCapabilityHost, OsPermission, PermissionRequest, PermissionStatus, PowerSource, ThermalState,
};
use ironside_kernel::os_capabilities::{
    OsCapabilityAuditVerdict, OsCapabilityGateway, os_capability_agent_governed_policy,
};

// ---------------------------------------------------------------------------
// Active tests against shipped Ironside production APIs
// ---------------------------------------------------------------------------

#[test]
fn nfc_os_capability_error_code_and_serde_contract() {
    let errors = [
        (OsCapabilityError::Denied, "denied"),
        (OsCapabilityError::Restricted, "restricted"),
        (OsCapabilityError::PermanentlyDenied, "permanently_denied"),
        (OsCapabilityError::Cancelled, "cancelled"),
        (OsCapabilityError::Unavailable, "unavailable"),
        (OsCapabilityError::Unsupported, "unsupported"),
        (OsCapabilityError::InvalidInput, "invalid_input"),
        (
            OsCapabilityError::Internal("nfc controller reset".into()),
            "internal",
        ),
    ];

    for (err, expected_code) in errors {
        assert_eq!(err.code(), expected_code);
        assert!(!err.to_string().is_empty());

        let json = serde_json::to_string(&err).unwrap();
        let rt: OsCapabilityError = serde_json::from_str(&json).unwrap();
        assert_eq!(rt, err);
    }

    // Platforms without NFC/radio hardware report Unsupported deterministically.
    let host = MemoryOsCapabilities::new();
    host.set_permission_status(OsPermission::Bluetooth, PermissionStatus::Unsupported);
    let err = host
        .permission_request(&PermissionRequest::new(OsPermission::Bluetooth))
        .unwrap_err();
    assert_eq!(err, OsCapabilityError::Unsupported);
    assert_eq!(err.code(), "unsupported");
}

#[test]
fn nfc_radio_permission_approval_cancellation_and_offline_device_state() {
    let host = MemoryOsCapabilities::new();
    host.set_device_state(DeviceStateSnapshot {
        network: NetworkConnectivity::Offline,
        network_metered: false,
        battery_level_percent: Some(50),
        charging: false,
        power_source: PowerSource::Battery,
        low_power_mode: false,
        thermal_state: ThermalState::Nominal,
    });

    let mut gw = OsCapabilityGateway::new(host, os_capability_agent_governed_policy()).unwrap();
    let human = Actor::human("operator-1");
    let agent = Actor::agent("nfc-agent");
    let plugin = Actor::plugin("tag-reader");

    // Offline NFC/tag workflows can still observe host device state via read-only capability.
    let dev_outcome = gw.device_state(agent.clone()).unwrap();
    match dev_outcome {
        DispatchOutcome::Applied(res) => {
            let snap: DeviceStateSnapshot = serde_json::from_value(res.output).unwrap();
            assert_eq!(snap.network, NetworkConnectivity::Offline);
            assert!(!snap.should_throttle());
        }
        other => panic!("expected Applied for device_state, got {other:?}"),
    }

    // Plugin is blocked by Default-Deny from requesting radio permissions.
    let req =
        PermissionRequest::new(OsPermission::Bluetooth).with_rationale("Pair proximity tag reader");
    let plugin_err = gw.permission_request(plugin, &req).unwrap_err();
    assert!(matches!(plugin_err, ActionError::PermissionDenied { .. }));

    // Agent request parks for approval; cancelling leaves permission unchanged and logs audit.
    let pending = gw.permission_request(agent, &req).unwrap();
    let approval_id = match pending {
        DispatchOutcome::PendingApproval(record) => record.id,
        other => panic!("expected PendingApproval, got {other:?}"),
    };
    gw.decide_approval(
        approval_id,
        human,
        ApprovalDecision::Cancel {
            reason: "aborted before tag tap".into(),
        },
    )
    .unwrap();

    assert_eq!(
        gw.host().permission_query(OsPermission::Bluetooth).unwrap(),
        PermissionStatus::NotDetermined
    );
    let verdicts: Vec<OsCapabilityAuditVerdict> = gw
        .audit_records()
        .unwrap()
        .into_iter()
        .map(|entry| entry.verdict)
        .collect();
    assert!(verdicts.contains(&OsCapabilityAuditVerdict::ApprovalCancelled));
}

#[test]
fn nfc_tag_telemetry_payloads_via_hardware_sensor_event() {
    let events = [
        HardwareInputEvent::Sensor {
            channel: "nfc.tag.uid".into(),
            value: HardwareSensorValue::Text("04:A1:B2:C3:D4:E5:F6".into()),
            timestamp_ms: 1_024,
        },
        HardwareInputEvent::Sensor {
            channel: "nfc.tag.read_only".into(),
            value: HardwareSensorValue::Bool(false),
            timestamp_ms: 1_025,
        },
        HardwareInputEvent::Sensor {
            channel: "nfc.ndef.record_count".into(),
            value: HardwareSensorValue::Int(3),
            timestamp_ms: 1_026,
        },
    ];

    let encoded = serde_json::to_string(&events).unwrap();
    let decoded: Vec<HardwareInputEvent> = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, events);
}

// ---------------------------------------------------------------------------
// Option A spec-gap acceptance tests (WHATWG / W3C Web NFC Living Standard)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "spec gap: WHATWG Web NFC NDEF record TNF 0..=5 classification and payload validation not implemented"]
fn spec_gap_nfc_ndef_record_tnf_classification_and_validation() {
    // (record_type, media_type, encoding, lang, has_data, expected_tnf_or_error)
    // TNF values: 0=Empty, 1=WellKnown, 2=MimeMedia, 3=AbsoluteUri, 4=External, 5=Unknown.
    type NdefRecordVector<'a> = (
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        bool,
        Result<u8, &'a str>,
    );
    let _record_vectors: &[NdefRecordVector<'_>] = &[
        ("empty", None, None, None, false, Ok(0)),
        ("empty", None, None, None, true, Err("TypeError")), // empty MUST NOT carry data
        ("text", None, Some("utf-8"), Some("zh-CN"), true, Ok(1)),
        ("text", None, Some("utf-16le"), Some("en"), true, Ok(1)),
        (
            "text",
            None,
            Some("latin1"),
            Some("en"),
            true,
            Err("TypeError"),
        ), // unsupported encoding
        (
            "text",
            Some("text/plain"),
            Some("utf-8"),
            None,
            true,
            Err("TypeError"),
        ), // mediaType forbidden
        ("url", None, None, None, true, Ok(1)),
        ("smart-poster", None, None, None, true, Ok(1)),
        ("absolute-url", None, None, None, true, Ok(3)),
        ("mime", Some("application/json"), None, None, true, Ok(2)),
        (
            "mime",
            Some("not-a-mime"),
            None,
            None,
            true,
            Err("TypeError"),
        ),
        ("mime", None, None, None, true, Err("TypeError")), // mediaType required
        ("unknown", None, None, None, true, Ok(5)),
        (
            "unknown",
            Some("application/octet-stream"),
            None,
            None,
            true,
            Err("TypeError"),
        ),
        (":act", None, None, None, true, Ok(1)),
        ("example.com:sensor", None, None, None, true, Ok(4)),
    ];
    unimplemented!(
        "WHATWG / W3C Web NFC NDEFRecord TNF 0..=5 classification & validation not yet implemented"
    );
}

#[test]
#[ignore = "spec gap: WHATWG Web NFC external type and local type syntax validation not implemented"]
fn spec_gap_nfc_external_and_local_record_type_syntax() {
    // External type: `<domain>:<type>`, ASCII, <= 255 bytes.
    let _external_type_vectors: &[(&str, bool)] = &[
        ("example.com:sensor", true),
        ("sub.example-1.org:v1_read.out", true),
        ("NoDomain:foo", false),
        ("example.com:", false),
        (":missing_domain", false),
        ("-bad.com:foo", false),
        ("bad-.com:foo", false),
        ("example.com:non ascii", false),
    ];
    // Local type: `:<name>`, 1..=255 ASCII printable chars without whitespace/control chars.
    let _local_type_vectors: &[(&str, bool)] = &[
        (":act", true),
        (":custom-1_2.3", true),
        (":", false),
        (":bad space", false),
        ("missing_colon", false),
    ];
    unimplemented!(
        "WHATWG / W3C Web NFC external/local NDEF record type validators not yet implemented"
    );
}

#[test]
#[ignore = "spec gap: WHATWG Web NFC NDEFReader scan/write/makeReadOnly and AbortSignal semantics not implemented"]
fn spec_gap_nfc_ndef_reader_scan_write_readonly_and_abort_signal() {
    // (operation, signal_aborted, tag_read_only, record_count, expected_dom_exception)
    let _reader_vectors: &[(&str, bool, bool, usize, Option<&str>)] = &[
        ("scan", true, false, 0, Some("AbortError")),
        ("write", true, false, 1, Some("AbortError")),
        ("makeReadOnly", true, false, 0, Some("AbortError")),
        ("write", false, false, 0, Some("TypeError")), // NDEFMessage MUST have >= 1 record
        ("scan", false, false, 0, None),
        ("write", false, false, 1, None),
        ("makeReadOnly", false, false, 0, None),
        ("write", false, true, 1, Some("NotSupportedError")), // tag is permanently read-only
    ];
    unimplemented!("WHATWG / W3C Web NFC NDEFReader (scan/write/makeReadOnly) not yet implemented");
}
