//! WHATWG Web Bluetooth Living Standard conformance tests.
//!
//! Specification: <https://bluetooth.spec.whatwg.org/>
//!
//! Active tests exercise shipped Ironside production APIs (`ironside_core::os_capabilities`,
//! `ironside_core::agent`, and `ironside_kernel::os_capabilities::OsCapabilityGateway`) for
//! Bluetooth permission state machines, Default-Deny capability governance, approval workflows,
//! and host device-state observation.
//!
//! Ignored tests (`#[ignore = "spec gap: ..."]`) capture WPT-grade normative requirements from
//! WHATWG Web Bluetooth not yet implemented in Ironside (16/32->128-bit Base UUID normalization,
//! GATT assigned numbers, `requestDevice` filter validation, and the GATT Blocklist).

use ironside_core::agent::{ActionError, ActionRisk, Actor, ApprovalDecision, DispatchOutcome};
use ironside_core::os_capabilities::{
    CAP_DEVICE_OBSERVE, CAP_PERMISSION_QUERY, CAP_PERMISSION_REQUEST, DeviceStateSnapshot,
    MemoryOsCapabilities, NetworkConnectivity, OsCapabilityDomain, OsCapabilityError,
    OsCapabilityHost, OsPermission, PermissionRequest, PermissionStatus, PowerSource, ThermalState,
    capability_domain, default_capability_risk, is_high_sensitivity_capability,
};
use ironside_kernel::os_capabilities::{
    OsCapabilityAuditVerdict, OsCapabilityGateway, domain_semantic_key,
    os_capability_agent_governed_policy,
};

// ---------------------------------------------------------------------------
// Active tests against shipped Ironside production APIs
// ---------------------------------------------------------------------------

#[test]
fn bluetooth_permission_status_usability_and_serde_matrix() {
    let encoded = serde_json::to_string(&OsPermission::Bluetooth).unwrap();
    assert_eq!(encoded, "\"bluetooth\"");
    let decoded: OsPermission = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, OsPermission::Bluetooth);

    let matrix = [
        (PermissionStatus::Granted, true, "\"granted\""),
        (PermissionStatus::Limited, true, "\"limited\""),
        (PermissionStatus::NotDetermined, false, "\"not_determined\""),
        (PermissionStatus::Denied, false, "\"denied\""),
        (PermissionStatus::Restricted, false, "\"restricted\""),
        (
            PermissionStatus::PermanentlyDenied,
            false,
            "\"permanently_denied\"",
        ),
        (PermissionStatus::Unsupported, false, "\"unsupported\""),
    ];

    for (status, expected_usable, expected_json) in matrix {
        assert_eq!(status.is_usable(), expected_usable, "status={status:?}");
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, expected_json);
        let roundtrip: PermissionStatus = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, status);
    }

    let req = PermissionRequest::new(OsPermission::Bluetooth)
        .with_rationale("Discover nearby BLE peripherals");
    let req_json = serde_json::to_string(&req).unwrap();
    let req_rt: PermissionRequest = serde_json::from_str(&req_json).unwrap();
    assert_eq!(req_rt, req);

    // `PermissionRequest` enforces `#[serde(deny_unknown_fields)]`.
    let unknown_field = r#"{"permission":"bluetooth","unexpected":true}"#;
    assert!(serde_json::from_str::<PermissionRequest>(unknown_field).is_err());
}

#[test]
fn bluetooth_permission_state_machine_via_memory_os_capabilities() {
    let host = MemoryOsCapabilities::new();

    // Default state before any user decision is NotDetermined (not usable).
    let initial = host.permission_query(OsPermission::Bluetooth).unwrap();
    assert_eq!(initial, PermissionStatus::NotDetermined);
    assert!(!initial.is_usable());

    // First request transitions NotDetermined -> Granted; repeat requests stay Granted.
    let req = PermissionRequest::new(OsPermission::Bluetooth)
        .with_rationale("Connect to heart-rate monitor");
    assert_eq!(host.permission_request(&req), Ok(PermissionStatus::Granted));
    assert_eq!(host.permission_request(&req), Ok(PermissionStatus::Granted));
    assert_eq!(
        host.permission_query(OsPermission::Bluetooth),
        Ok(PermissionStatus::Granted)
    );

    // Limited authorization remains usable without re-prompting.
    host.set_permission_status(OsPermission::Bluetooth, PermissionStatus::Limited);
    assert_eq!(host.permission_request(&req), Ok(PermissionStatus::Limited));

    // Terminal / negative states map deterministically to structured OsCapabilityError variants.
    let failure_states = [
        (
            PermissionStatus::Denied,
            OsCapabilityError::Denied,
            "denied",
        ),
        (
            PermissionStatus::Restricted,
            OsCapabilityError::Restricted,
            "restricted",
        ),
        (
            PermissionStatus::PermanentlyDenied,
            OsCapabilityError::PermanentlyDenied,
            "permanently_denied",
        ),
        (
            PermissionStatus::Unsupported,
            OsCapabilityError::Unsupported,
            "unsupported",
        ),
    ];
    for (status, expected_err, expected_code) in failure_states {
        host.set_permission_status(OsPermission::Bluetooth, status);
        let err = host.permission_request(&req).unwrap_err();
        assert_eq!(err, expected_err);
        assert_eq!(err.code(), expected_code);
    }

    // Scripted query error and request override take precedence over cached state.
    host.set_permission_query_error(Some(OsCapabilityError::Unavailable));
    assert_eq!(
        host.permission_query(OsPermission::Bluetooth),
        Err(OsCapabilityError::Unavailable)
    );
    host.set_permission_query_error(None);

    host.set_permission_request_outcome(OsPermission::Bluetooth, Err(OsCapabilityError::Cancelled));
    assert_eq!(
        host.permission_request(&req),
        Err(OsCapabilityError::Cancelled)
    );
    assert!(host.invocation_count() >= 10);
}

#[test]
fn bluetooth_permission_default_deny_and_agent_approval_governance() {
    // Capability metadata & risk tier classification for permission queries/requests.
    assert_eq!(
        capability_domain(CAP_PERMISSION_QUERY),
        Some(OsCapabilityDomain::Permissions)
    );
    assert_eq!(
        capability_domain(CAP_PERMISSION_REQUEST),
        Some(OsCapabilityDomain::Permissions)
    );
    assert_eq!(
        default_capability_risk(CAP_PERMISSION_QUERY),
        Some(ActionRisk::Read)
    );
    assert_eq!(
        default_capability_risk(CAP_PERMISSION_REQUEST),
        Some(ActionRisk::External)
    );
    assert!(!is_high_sensitivity_capability(CAP_PERMISSION_QUERY));
    assert!(is_high_sensitivity_capability(CAP_PERMISSION_REQUEST));
    assert_eq!(
        domain_semantic_key(CAP_PERMISSION_REQUEST)
            .unwrap()
            .as_str(),
        "os_capabilities/permissions"
    );

    // Default-Deny gateway blocks every actor from querying or requesting Bluetooth permission.
    let mut deny_gw = OsCapabilityGateway::default_deny(MemoryOsCapabilities::new()).unwrap();
    let human = Actor::human("user-1");
    let agent = Actor::agent("assistant-1");
    let plugin = Actor::plugin("ble-ext");

    for actor in [&human, &agent, &plugin] {
        let err = deny_gw
            .permission_query(actor.clone(), OsPermission::Bluetooth)
            .unwrap_err();
        assert!(matches!(err, ActionError::PermissionDenied { .. }));
    }
    let denied_audits = deny_gw.audit_records().unwrap();
    assert_eq!(denied_audits.len(), 3);
    assert!(
        denied_audits
            .iter()
            .all(|entry| entry.verdict == OsCapabilityAuditVerdict::Denied)
    );

    // Agent-governed policy: Agent can query Bluetooth state directly, must obtain Human approval
    // to prompt for Bluetooth permission, while Plugin remains Default-Deny.
    let mut gov_gw = OsCapabilityGateway::new(
        MemoryOsCapabilities::new(),
        os_capability_agent_governed_policy(),
    )
    .unwrap();

    let query_outcome = gov_gw
        .permission_query(agent.clone(), OsPermission::Bluetooth)
        .unwrap();
    match query_outcome {
        DispatchOutcome::Applied(res) => {
            assert_eq!(res.output["permission"], "bluetooth");
            assert_eq!(res.output["status"], "not_determined");
        }
        other => panic!("expected Applied for agent permission query, got {other:?}"),
    }

    let req = PermissionRequest::new(OsPermission::Bluetooth)
        .with_rationale("Scan for BLE telemetry sensors");
    let plugin_err = gov_gw.permission_request(plugin, &req).unwrap_err();
    assert!(matches!(plugin_err, ActionError::PermissionDenied { .. }));

    let pending = gov_gw.permission_request(agent.clone(), &req).unwrap();
    let approval_id = match pending {
        DispatchOutcome::PendingApproval(record) => record.id,
        other => panic!("expected PendingApproval for agent permission request, got {other:?}"),
    };
    assert_eq!(gov_gw.pending_approvals().len(), 1);

    // Rejecting the approval leaves Bluetooth permission NotDetermined.
    gov_gw
        .decide_approval(
            approval_id,
            human.clone(),
            ApprovalDecision::Reject {
                reason: "user declined BLE scan".into(),
            },
        )
        .unwrap();
    assert_eq!(
        gov_gw
            .host()
            .permission_query(OsPermission::Bluetooth)
            .unwrap(),
        PermissionStatus::NotDetermined
    );

    // Re-requesting and approving transitions Bluetooth permission to Granted.
    let pending2 = gov_gw.permission_request(agent, &req).unwrap();
    let approval_id2 = match pending2 {
        DispatchOutcome::PendingApproval(record) => record.id,
        other => panic!("expected PendingApproval on second request, got {other:?}"),
    };
    gov_gw
        .decide_approval(
            approval_id2,
            human,
            ApprovalDecision::Approve {
                reason: Some("approved BLE telemetry".into()),
            },
        )
        .unwrap();
    assert_eq!(
        gov_gw
            .host()
            .permission_query(OsPermission::Bluetooth)
            .unwrap(),
        PermissionStatus::Granted
    );

    let verdicts: Vec<OsCapabilityAuditVerdict> = gov_gw
        .audit_records()
        .unwrap()
        .into_iter()
        .map(|entry| entry.verdict)
        .collect();
    assert!(verdicts.contains(&OsCapabilityAuditVerdict::Applied));
    assert!(verdicts.contains(&OsCapabilityAuditVerdict::Denied));
    assert!(verdicts.contains(&OsCapabilityAuditVerdict::ApprovalRejected));
    assert!(verdicts.contains(&OsCapabilityAuditVerdict::Approved));
}

#[test]
fn bluetooth_host_device_state_and_power_throttling_contract() {
    assert_eq!(
        default_capability_risk(CAP_DEVICE_OBSERVE),
        Some(ActionRisk::Read)
    );
    let host = MemoryOsCapabilities::new();
    let low_battery = DeviceStateSnapshot {
        network: NetworkConnectivity::Offline,
        network_metered: false,
        battery_level_percent: Some(12),
        charging: false,
        power_source: PowerSource::Battery,
        low_power_mode: false,
        thermal_state: ThermalState::Fair,
    };
    assert!(low_battery.should_throttle());
    host.set_device_state(low_battery.clone());

    let mut gw = OsCapabilityGateway::new(host, os_capability_agent_governed_policy()).unwrap();
    let outcome = gw.device_state(Actor::agent("ble-scanner")).unwrap();
    match outcome {
        DispatchOutcome::Applied(res) => {
            let observed: DeviceStateSnapshot = serde_json::from_value(res.output).unwrap();
            assert_eq!(observed, low_battery);
            assert!(observed.should_throttle());
        }
        other => panic!("expected Applied for device_state, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Option A spec-gap acceptance tests (WHATWG Web Bluetooth Living Standard)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "spec gap: WHATWG Web Bluetooth §7.1-§7.2 BluetoothUUID.canonicalUUID and GATT assigned numbers not implemented"]
fn spec_gap_bluetooth_canonical_uuid_and_gatt_assigned_numbers() {
    // §7.1: 16-bit and 32-bit aliases expand against Base UUID `00000000-0000-1000-8000-00805f9b34fb`.
    let _canonical_alias_vectors: &[(u32, &str)] = &[
        (0x0000, "00000000-0000-1000-8000-00805f9b34fb"),
        (0x1800, "00001800-0000-1000-8000-00805f9b34fb"),
        (0x180D, "0000180d-0000-1000-8000-00805f9b34fb"),
        (0x180F, "0000180f-0000-1000-8000-00805f9b34fb"),
        (0x1234_5678, "12345678-0000-1000-8000-00805f9b34fb"),
        (0xFFFF_FFFF, "ffffffff-0000-1000-8000-00805f9b34fb"),
    ];
    // §7.1: Only lowercase canonical 128-bit UUIDs match `^[0-9a-f]{8}-...-[0-9a-f]{12}$`.
    let _uuid_validity_vectors: &[(&str, bool)] = &[
        ("0000180f-0000-1000-8000-00805f9b34fb", true),
        ("0000180F-0000-1000-8000-00805f9b34fb", false), // uppercase rejected
        ("180f", false),                                 // raw 16-bit string rejected
        ("0000180f00001000800000805f9b34fb", false),     // missing hyphens
        ("0000180g-0000-1000-8000-00805f9b34fb", false), // non-hex character
    ];
    // §7.2: Standard GATT service name aliases -> canonical 128-bit UUID.
    let _service_alias_vectors: &[(&str, Option<&str>)] = &[
        (
            "generic_access",
            Some("00001800-0000-1000-8000-00805f9b34fb"),
        ),
        (
            "generic_attribute",
            Some("00001801-0000-1000-8000-00805f9b34fb"),
        ),
        (
            "device_information",
            Some("0000180a-0000-1000-8000-00805f9b34fb"),
        ),
        ("heart_rate", Some("0000180d-0000-1000-8000-00805f9b34fb")),
        (
            "battery_service",
            Some("0000180f-0000-1000-8000-00805f9b34fb"),
        ),
        ("unknown_service_alias", None),
    ];
    unimplemented!(
        "WHATWG Web Bluetooth §7.1-§7.2 BluetoothUUID.canonicalUUID / getService API not yet implemented"
    );
}

#[test]
#[ignore = "spec gap: WHATWG Web Bluetooth §4 requestDevice filter validation and LE scan matching not implemented"]
fn spec_gap_bluetooth_request_device_filters_and_options_validation() {
    // §4: RequestDeviceOptions validation matrix (acceptAllDevices, filters_present, filter_count,
    // name_prefix, expected_error).
    type RequestOptionsVector<'a> = (bool, bool, usize, Option<&'a str>, Option<&'a str>);
    let _options_vectors: &[RequestOptionsVector<'_>] = &[
        // acceptAllDevices=true with filters present -> TypeError
        (true, true, 1, None, Some("TypeError")),
        // acceptAllDevices=false with no filters -> TypeError
        (false, false, 0, None, Some("TypeError")),
        // acceptAllDevices=false with empty filters array -> TypeError
        (false, true, 0, None, Some("TypeError")),
        // Empty namePrefix in BluetoothLEScanFilterInit -> TypeError
        (false, true, 1, Some(""), Some("TypeError")),
        // acceptAllDevices=true without filters -> valid
        (true, false, 0, None, None),
        // Non-empty namePrefix -> valid
        (false, true, 1, Some("Polar"), None),
    ];
    unimplemented!(
        "WHATWG Web Bluetooth §4 navigator.bluetooth.requestDevice() not yet implemented"
    );
}

#[test]
#[ignore = "spec gap: WHATWG Web Bluetooth §6.2 BluetoothRemoteGATTServer and §9 GATT Blocklist not implemented"]
fn spec_gap_bluetooth_gatt_server_lifecycle_and_blocklist() {
    // §6.2 & §9: (connected, uuid_alias, operation, expected_dom_exception).
    // Standard GATT blocklist:
    // - 0x1812 (Human Interface Device): exclude (read & write -> SecurityError)
    // - 0x2A02 (Peripheral Privacy Flag): exclude-writes (write -> SecurityError, read -> Ok)
    // - 0x2A03 (Reconnection Address): exclude (read & write -> SecurityError)
    // - 0x2A25 (Serial Number String): exclude-reads (read -> SecurityError, write -> Ok)
    // - 0x2A19 (Battery Level): allowed when connected; NetworkError when disconnected.
    let _gatt_vectors: &[(bool, u32, &str, Option<&str>)] = &[
        (false, 0x2A19, "read", Some("NetworkError")),
        (false, 0x2A19, "write", Some("NetworkError")),
        (true, 0x2A19, "read", None),
        (true, 0x2A19, "write", None),
        (true, 0x1812, "read", Some("SecurityError")),
        (true, 0x1812, "write", Some("SecurityError")),
        (true, 0x2A02, "read", None),
        (true, 0x2A02, "write", Some("SecurityError")),
        (true, 0x2A03, "read", Some("SecurityError")),
        (true, 0x2A03, "write", Some("SecurityError")),
        (true, 0x2A25, "read", Some("SecurityError")),
        (true, 0x2A25, "write", None),
    ];
    unimplemented!(
        "WHATWG Web Bluetooth §6.2 BluetoothRemoteGATTServer & §9 GATT Blocklist not yet implemented"
    );
}
