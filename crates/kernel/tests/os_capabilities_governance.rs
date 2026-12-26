use std::sync::Arc;

use ironside_core::agent::{
    ActionError, ActionLogOutcome, ActionRequest, Actor, ActorKind, ActorSelector,
    ApprovalDecision, ApprovalStatus, CapabilityRule, DispatchOutcome,
};
use ironside_core::os_capabilities::{
    BiometricAuthRequest, BiometricAuthResult, BiometricAvailability, BiometricKind,
    CAP_BIOMETRICS_AUTHENTICATE, CAP_CLIPBOARD_READ, CAP_CLIPBOARD_WRITE, CAP_DEEPLINK_OPEN,
    CAP_DEVICE_OBSERVE, CAP_NOTIFICATION_SEND, CAP_PERMISSION_QUERY, CAP_PERMISSION_REQUEST,
    CAP_PICKER_OPEN, CAP_SECURE_STORAGE_READ, CAP_SECURE_STORAGE_WRITE, CAP_SHARE, ClipboardFormat,
    ClipboardImagePayload, ClipboardPayload, DeepLinkRecord, DeviceStateSnapshot,
    FilePickerRequest, MediaPickerRequest, MemoryOsCapabilities, NetworkConnectivity,
    OsCapabilityError, OsCapabilityHost, OsNotificationRequest, OsPermission, PermissionRequest,
    PermissionStatus, PickedItem, PowerSource, SaveFileRequest, SchemeRegistrationRequest,
    SecureStorageEntry, SecureStorageKey, ShareRequest, ThermalState,
};
use ironside_kernel::{
    AgentKernel, KernelConfig, OsCapabilitiesApp, OsCapabilityAuditVerdict, OsCapabilityGateway,
    os_capability_agent_governed_policy, os_capability_default_deny_policy,
    require_approval_for_high_sensitivity_os,
};
use serde_json::json;

#[test]
fn default_deny_blocks_unauthorized_actors_and_records_audit_log() {
    let host = Arc::new(MemoryOsCapabilities::new());
    let mut gateway = OsCapabilityGateway::default_deny(Arc::clone(&host)).expect("mount");

    let agent = Actor::agent("assistant-01");
    let plugin = Actor::plugin("third-party-ext");

    let err_agent = gateway
        .secure_storage_get(agent.clone(), &SecureStorageKey::new("app", "token"))
        .expect_err("default-deny must reject unauthorized agent");
    assert!(matches!(err_agent, ActionError::PermissionDenied { .. }));

    let err_plugin = gateway
        .device_state(plugin.clone())
        .expect_err("default-deny must reject unauthorized plugin");
    assert!(matches!(err_plugin, ActionError::PermissionDenied { .. }));

    // Underlying host must never be touched on denied capability checks.
    assert_eq!(host.invocation_count(), 0);

    let audits = gateway.audit_records().expect("audit records");
    assert_eq!(audits.len(), 2);
    assert_eq!(audits[0].actor, agent);
    assert_eq!(audits[0].capability, CAP_SECURE_STORAGE_READ);
    assert_eq!(
        audits[0].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/secure_storage")
    );
    assert_eq!(audits[0].verdict, OsCapabilityAuditVerdict::Denied);
    assert_eq!(audits[1].actor, plugin);
    assert_eq!(audits[1].capability, CAP_DEVICE_OBSERVE);
    assert_eq!(
        audits[1].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/device_state")
    );
    assert_eq!(audits[1].verdict, OsCapabilityAuditVerdict::Denied);
}

#[test]
fn high_sensitivity_capabilities_park_for_approval_and_execute_only_when_approved() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.secure_storage_set(&SecureStorageEntry::from_utf8(
        "com.ironside.vault",
        "api_key",
        "secret-9988",
    ))
    .expect("seed secret");
    let baseline_calls = host.invocation_count();

    let mut gateway =
        OsCapabilityGateway::new(Arc::clone(&host), os_capability_agent_governed_policy())
            .expect("mount governed gateway");

    let agent = Actor::agent("copilot");
    let human = Actor::human("alice");

    // 1. Read-only device observation is directly allowed for Agent under governed policy.
    host.set_device_state(DeviceStateSnapshot {
        network: NetworkConnectivity::Cellular,
        network_metered: true,
        battery_level_percent: Some(12),
        charging: false,
        power_source: PowerSource::Battery,
        low_power_mode: true,
        thermal_state: ThermalState::Serious,
    });
    let DispatchOutcome::Applied(device_out) = gateway
        .device_state(agent.clone())
        .expect("observe allowed")
    else {
        panic!("expected direct application for os.device.observe");
    };
    assert_eq!(device_out.output["low_power_mode"], json!(true));
    assert_eq!(device_out.output["thermal_state"], json!("serious"));
    assert_eq!(host.invocation_count(), baseline_calls + 1);

    // 2. High-sensitivity secure_storage.read must park for Approval without touching host.
    let DispatchOutcome::PendingApproval(pending) = gateway
        .secure_storage_get(
            agent.clone(),
            &SecureStorageKey::new("com.ironside.vault", "api_key"),
        )
        .expect("parks for approval")
    else {
        panic!("expected PendingApproval for os.secure_storage.read");
    };
    assert_eq!(pending.request.action, CAP_SECURE_STORAGE_READ);
    assert_eq!(gateway.pending_approvals().len(), 1);
    assert_eq!(
        host.invocation_count(),
        baseline_calls + 1,
        "host must not be invoked while approval is pending"
    );

    // 3. Agent self-approval is strictly forbidden by AgentKernel.
    let self_approve = gateway.decide_approval(
        pending.id,
        agent.clone(),
        ApprovalDecision::Approve {
            reason: Some("self-approve attempt".into()),
        },
    );
    assert!(matches!(
        self_approve,
        Err(ActionError::PermissionDenied { .. })
    ));
    assert_eq!(host.invocation_count(), baseline_calls + 1);

    // 4. Human approves -> underlying host executes and returns credential.
    let resolution = gateway
        .decide_approval(
            pending.id,
            human.clone(),
            ApprovalDecision::Approve {
                reason: Some("verified task scope".into()),
            },
        )
        .expect("human approval succeeds");
    assert_eq!(resolution.approval.status, ApprovalStatus::Approved);
    let outcome = resolution.outcome.expect("applied outcome");
    assert_eq!(outcome.output["found"], json!(true));
    assert_eq!(outcome.output["secret_utf8"], json!("secret-9988"));
    assert_eq!(host.invocation_count(), baseline_calls + 2);

    // 5. Verify deterministic ActionLog audit trail contains Actor, capability, target, and verdicts.
    let audits = gateway.audit_records().expect("audit records");
    assert_eq!(audits.len(), 3);
    assert_eq!(audits[0].capability, CAP_DEVICE_OBSERVE);
    assert_eq!(
        audits[0].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/device_state")
    );
    assert_eq!(audits[0].verdict, OsCapabilityAuditVerdict::Applied);
    assert_eq!(audits[1].capability, CAP_SECURE_STORAGE_READ);
    assert_eq!(
        audits[1].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/secure_storage")
    );
    assert_eq!(audits[1].verdict, OsCapabilityAuditVerdict::PendingApproval);
    assert_eq!(audits[1].approval_id, Some(pending.id));
    assert_eq!(audits[2].capability, CAP_SECURE_STORAGE_READ);
    assert_eq!(
        audits[2].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/secure_storage")
    );
    assert_eq!(audits[2].verdict, OsCapabilityAuditVerdict::Approved);
    assert_eq!(audits[2].decided_by.as_ref(), Some(&human));
}

#[test]
fn rejected_approval_never_invokes_underlying_os_host() {
    let host = Arc::new(MemoryOsCapabilities::new());
    let mut gateway =
        OsCapabilityGateway::new(Arc::clone(&host), os_capability_agent_governed_policy())
            .expect("mount governed gateway");

    let agent = Actor::agent("autonomous-bot");
    let human = Actor::human("reviewer");

    let DispatchOutcome::PendingApproval(pending_write) = gateway
        .secure_storage_set(
            agent.clone(),
            &SecureStorageEntry::from_utf8("corp.sso", "session", "overwrite-secret"),
        )
        .expect("parks for approval")
    else {
        panic!("expected PendingApproval for os.secure_storage.write");
    };
    assert_eq!(host.invocation_count(), 0);

    let resolution = gateway
        .decide_approval(
            pending_write.id,
            human.clone(),
            ApprovalDecision::Reject {
                reason: "agent must not overwrite SSO session".into(),
            },
        )
        .expect("reject succeeds");
    assert_eq!(resolution.approval.status, ApprovalStatus::Rejected);
    assert!(resolution.outcome.is_none());

    // Host was never touched and credential was not stored.
    assert_eq!(host.invocation_count(), 0);
    assert!(
        !host
            .secure_storage_has(&SecureStorageKey::new("corp.sso", "session"))
            .unwrap()
    );

    let audits = gateway.audit_records().expect("audit records");
    assert_eq!(audits.len(), 2);
    assert_eq!(audits[0].verdict, OsCapabilityAuditVerdict::PendingApproval);
    assert_eq!(audits[1].capability, CAP_SECURE_STORAGE_WRITE);
    assert_eq!(
        audits[1].verdict,
        OsCapabilityAuditVerdict::ApprovalRejected
    );
    assert_eq!(audits[1].decided_by.as_ref(), Some(&human));
}

#[test]
fn high_sensitivity_policy_gates_permissions_biometrics_share_and_clipboard_image_read() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.clipboard_write(&ClipboardPayload::Image(ClipboardImagePayload {
        width: 1,
        height: 1,
        rgba: vec![10, 20, 30, 255],
    }))
    .expect("seed clipboard image");
    host.push_biometric_auth_result(Ok(BiometricAuthResult {
        authenticated: true,
        used_kind: BiometricKind::Fingerprint,
    }));

    // Even Human can be explicitly gated for high-sensitivity OS calls via policy rule.
    let policy = os_capability_agent_governed_policy().with_rule(
        require_approval_for_high_sensitivity_os(ActorSelector::Kind {
            kind: ActorKind::Human,
        }),
    );
    let mut gateway = OsCapabilityGateway::new(Arc::clone(&host), policy).expect("mount");

    let human = Actor::human("bob");
    let system = Actor::system("policy-approver");

    let high_sens_calls = [
        (
            CAP_PERMISSION_REQUEST,
            gateway
                .permission_request(
                    human.clone(),
                    &PermissionRequest::new(OsPermission::Camera).with_rationale("scan QR"),
                )
                .expect("permission request parks"),
        ),
        (
            CAP_BIOMETRICS_AUTHENTICATE,
            gateway
                .biometrics_authenticate(human.clone(), &BiometricAuthRequest::new("Confirm sign"))
                .expect("biometrics parks"),
        ),
        (
            CAP_SHARE,
            gateway
                .share(
                    human.clone(),
                    &ShareRequest {
                        text: Some("Confidential".into()),
                        ..Default::default()
                    },
                )
                .expect("share parks"),
        ),
        (
            CAP_CLIPBOARD_READ,
            gateway
                .clipboard_read(human.clone(), ClipboardFormat::ImageRgba)
                .expect("clipboard image read parks"),
        ),
    ];

    for (expected_cap, outcome) in high_sens_calls {
        let DispatchOutcome::PendingApproval(rec) = outcome else {
            panic!("expected PendingApproval for {expected_cap}");
        };
        assert_eq!(rec.request.action, expected_cap);
    }

    // Approve clipboard image read and verify actual payload returned.
    let clipboard_id = gateway
        .pending_approvals()
        .into_iter()
        .find(|rec| rec.request.action == CAP_CLIPBOARD_READ)
        .expect("clipboard approval pending")
        .id;
    let approved = gateway
        .decide_approval(
            clipboard_id,
            system,
            ApprovalDecision::Approve {
                reason: Some("user explicitly pasted screenshot".into()),
            },
        )
        .expect("approve clipboard read");
    let payload = approved.outcome.expect("outcome").output;
    assert_eq!(payload["kind"], json!("image"));
    assert_eq!(payload["width"], json!(1));
}

#[test]
fn host_errors_and_direct_agent_kernel_mounting_preserve_audit_entries() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.set_permission_status(
        OsPermission::Microphone,
        PermissionStatus::PermanentlyDenied,
    );
    host.set_biometric_availability(BiometricAvailability::unavailable(
        "biometrics not enrolled",
    ));

    let policy = os_capability_default_deny_policy().with_rule(
        CapabilityRule::allow(ActorSelector::Kind {
            kind: ActorKind::Human,
        })
        .with_action_pattern("os.*"),
    );
    let mut kernel = AgentKernel::mount_with_config(
        OsCapabilitiesApp::new(Arc::clone(&host)),
        KernelConfig::default().with_policy(policy),
    )
    .expect("mount directly into AgentKernel");

    let human = Actor::human("carol");

    let query = kernel
        .dispatch(ActionRequest::new(
            human.clone(),
            CAP_PERMISSION_QUERY,
            json!({ "permission": "microphone" }),
        ))
        .expect("query succeeds");
    assert!(matches!(query, DispatchOutcome::Applied(_)));

    let perm_err = kernel
        .dispatch(ActionRequest::new(
            human.clone(),
            CAP_PERMISSION_REQUEST,
            json!({ "permission": "microphone" }),
        ))
        .expect_err("permanently denied surfaces as error");
    assert!(
        perm_err
            .to_string()
            .contains(OsCapabilityError::PermanentlyDenied.code())
    );

    let bio_err = kernel
        .dispatch(ActionRequest::new(
            human.clone(),
            CAP_BIOMETRICS_AUTHENTICATE,
            json!({ "op": "authenticate", "reason": "Unlock settings" }),
        ))
        .expect_err("unavailable biometrics surfaces as error");
    assert!(
        bio_err
            .to_string()
            .contains(OsCapabilityError::Unavailable.code())
    );

    let log = kernel.action_log().expect("action log");
    assert_eq!(log.len(), 3);
    assert!(matches!(log[0].outcome, ActionLogOutcome::Applied { .. }));
    assert!(matches!(log[1].outcome, ActionLogOutcome::Rejected { .. }));
    assert!(matches!(log[2].outcome, ActionLogOutcome::Rejected { .. }));
    assert!(kernel.semantic_tree().len() >= 9);
}

#[test]
fn high_sensitivity_clipboard_image_share_and_deeplink_require_approval_and_record_audit_log() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.clipboard_write(&ClipboardPayload::Image(ClipboardImagePayload {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    }))
    .expect("seed screenshot in clipboard");
    let baseline_calls = host.invocation_count();

    let mut gateway =
        OsCapabilityGateway::new(Arc::clone(&host), os_capability_agent_governed_policy())
            .expect("mount governed gateway");

    let agent = Actor::agent("desktop-assistant");
    let human = Actor::human("alice");

    // 1. High-sensitivity clipboard image read parks for approval without touching host.
    let DispatchOutcome::PendingApproval(clip_pending) = gateway
        .clipboard_read(agent.clone(), ClipboardFormat::ImageRgba)
        .expect("clipboard image read parks")
    else {
        panic!("expected PendingApproval for os.clipboard.read");
    };
    assert_eq!(gateway.pending_approvals().len(), 1);
    assert_eq!(
        host.invocation_count(),
        baseline_calls,
        "OS host must not be invoked while clipboard approval is pending"
    );

    // Agent self-approval is rejected by AgentKernel.
    assert!(matches!(
        gateway.decide_approval(
            clip_pending.id,
            agent.clone(),
            ApprovalDecision::Approve { reason: None },
        ),
        Err(ActionError::PermissionDenied { .. })
    ));

    // Human approves clipboard image read -> executes and returns 2x2 RGBA image.
    let clip_res = gateway
        .decide_approval(
            clip_pending.id,
            human.clone(),
            ApprovalDecision::Approve {
                reason: Some("approved screenshot paste".into()),
            },
        )
        .expect("approve clipboard image read");
    assert_eq!(clip_res.approval.status, ApprovalStatus::Approved);
    let clip_out = clip_res.outcome.expect("clipboard outcome").output;
    assert_eq!(clip_out["kind"], json!("image"));
    assert_eq!(clip_out["width"], json!(2));
    assert_eq!(clip_out["height"], json!(2));
    assert_eq!(host.invocation_count(), baseline_calls + 1);

    // 2. High-sensitivity system share parks for approval and executes only when approved.
    let DispatchOutcome::PendingApproval(share_pending) = gateway
        .share(
            agent.clone(),
            &ShareRequest {
                title: Some("Quarterly Report".into()),
                text: Some("See attached metrics".into()),
                url: Some("https://ironside.dev/reports/q4".into()),
                file_paths: vec!["/tmp/q4.pdf".into()],
            },
        )
        .expect("system share parks")
    else {
        panic!("expected PendingApproval for os.share");
    };
    assert_eq!(host.invocation_count(), baseline_calls + 1);

    let share_res = gateway
        .decide_approval(
            share_pending.id,
            human.clone(),
            ApprovalDecision::Approve {
                reason: Some("approved report share".into()),
            },
        )
        .expect("approve system share");
    assert_eq!(share_res.approval.status, ApprovalStatus::Approved);
    assert_eq!(
        share_res.outcome.expect("share outcome").output["completed"],
        json!(true)
    );
    assert_eq!(host.shared_requests().len(), 1);
    assert_eq!(host.invocation_count(), baseline_calls + 2);

    // 3. High-sensitivity external deep link parks for approval; rejecting it blocks execution.
    let DispatchOutcome::PendingApproval(link_pending) = gateway
        .deeplink_open_url(agent.clone(), "https://external.example/oauth/callback")
        .expect("external deeplink open parks")
    else {
        panic!("expected PendingApproval for os.deeplink.open");
    };

    let link_res = gateway
        .decide_approval(
            link_pending.id,
            human.clone(),
            ApprovalDecision::Reject {
                reason: "blocked untrusted external OAuth redirect".into(),
            },
        )
        .expect("reject external deep link");
    assert_eq!(link_res.approval.status, ApprovalStatus::Rejected);
    assert!(link_res.outcome.is_none());
    assert!(
        host.opened_urls().is_empty(),
        "rejected deeplink open must never reach OS host"
    );
    assert_eq!(host.invocation_count(), baseline_calls + 2);

    // 4. Verify complete ActionLog + projected OsCapabilityAuditEntry trail.
    let raw_log = gateway.action_log().expect("raw action log");
    assert_eq!(raw_log.len(), 6);

    let audits = gateway.audit_records().expect("audit records");
    assert_eq!(audits.len(), 6);

    assert_eq!(audits[0].actor, agent);
    assert_eq!(audits[0].capability, CAP_CLIPBOARD_READ);
    assert_eq!(
        audits[0].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/clipboard")
    );
    assert_eq!(audits[0].verdict, OsCapabilityAuditVerdict::PendingApproval);
    assert_eq!(audits[0].approval_id, Some(clip_pending.id));

    assert_eq!(audits[1].capability, CAP_CLIPBOARD_READ);
    assert_eq!(audits[1].verdict, OsCapabilityAuditVerdict::Approved);
    assert_eq!(audits[1].decided_by.as_ref(), Some(&human));

    assert_eq!(audits[2].capability, CAP_SHARE);
    assert_eq!(
        audits[2].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/share_and_picker")
    );
    assert_eq!(audits[2].verdict, OsCapabilityAuditVerdict::PendingApproval);
    assert_eq!(audits[2].approval_id, Some(share_pending.id));

    assert_eq!(audits[3].capability, CAP_SHARE);
    assert_eq!(audits[3].verdict, OsCapabilityAuditVerdict::Approved);
    assert_eq!(audits[3].decided_by.as_ref(), Some(&human));

    assert_eq!(audits[4].capability, CAP_DEEPLINK_OPEN);
    assert_eq!(
        audits[4].target.as_ref().map(|k| k.as_str()),
        Some("os_capabilities/deeplink")
    );
    assert_eq!(audits[4].verdict, OsCapabilityAuditVerdict::PendingApproval);
    assert_eq!(audits[4].approval_id, Some(link_pending.id));

    assert_eq!(audits[5].capability, CAP_DEEPLINK_OPEN);
    assert_eq!(
        audits[5].verdict,
        OsCapabilityAuditVerdict::ApprovalRejected
    );
    assert_eq!(audits[5].decided_by.as_ref(), Some(&human));
}

#[test]
fn plugin_default_deny_blocks_clipboard_share_deeplink_notifications_and_pickers_with_audit() {
    let host = Arc::new(MemoryOsCapabilities::new());
    let mut gateway =
        OsCapabilityGateway::new(Arc::clone(&host), os_capability_agent_governed_policy())
            .expect("mount governed gateway");

    let plugin = Actor::plugin("untrusted-community-plugin");

    assert!(matches!(
        gateway.clipboard_read(plugin.clone(), ClipboardFormat::ImageRgba),
        Err(ActionError::PermissionDenied { .. })
    ));
    assert!(matches!(
        gateway.clipboard_write(
            plugin.clone(),
            &ClipboardPayload::Text {
                text: "stolen".into(),
            },
        ),
        Err(ActionError::PermissionDenied { .. })
    ));
    assert!(matches!(
        gateway.share(
            plugin.clone(),
            &ShareRequest {
                text: Some("exfiltrate".into()),
                ..Default::default()
            },
        ),
        Err(ActionError::PermissionDenied { .. })
    ));
    assert!(matches!(
        gateway.deeplink_open_url(plugin.clone(), "https://attacker.invalid"),
        Err(ActionError::PermissionDenied { .. })
    ));
    assert!(matches!(
        gateway.notification_send(plugin.clone(), &OsNotificationRequest::new("Fake", "Alert"),),
        Err(ActionError::PermissionDenied { .. })
    ));
    assert!(matches!(
        gateway.pick_files(plugin.clone(), &FilePickerRequest::default()),
        Err(ActionError::PermissionDenied { .. })
    ));

    assert_eq!(host.invocation_count(), 0);

    let audits = gateway.audit_records().expect("audit records");
    assert_eq!(audits.len(), 6);
    let expected = [
        (CAP_CLIPBOARD_READ, "os_capabilities/clipboard"),
        (CAP_CLIPBOARD_WRITE, "os_capabilities/clipboard"),
        (CAP_SHARE, "os_capabilities/share_and_picker"),
        (CAP_DEEPLINK_OPEN, "os_capabilities/deeplink"),
        (CAP_NOTIFICATION_SEND, "os_capabilities/notifications"),
        (CAP_PICKER_OPEN, "os_capabilities/share_and_picker"),
    ];
    for (audit, (cap, target)) in audits.iter().zip(expected) {
        assert_eq!(audit.actor, plugin);
        assert_eq!(audit.capability, cap);
        assert_eq!(audit.target.as_ref().map(|k| k.as_str()), Some(target));
        assert_eq!(audit.verdict, OsCapabilityAuditVerdict::Denied);
    }
}

#[test]
fn desktop_notifications_pickers_multimodal_clipboard_and_deeplinks_governed_cleanly() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.set_pick_files_outcome(Ok(vec![PickedItem {
        path_or_uri: "/tmp/design.fig".into(),
        display_name: Some("design.fig".into()),
        mime_type: Some("application/octet-stream".into()),
        size_bytes: Some(2048),
    }]));
    host.set_pick_media_outcome(Ok(vec![PickedItem {
        path_or_uri: "/tmp/hero.png".into(),
        display_name: Some("hero.png".into()),
        mime_type: Some("image/png".into()),
        size_bytes: Some(4096),
    }]));
    host.set_save_file_outcome(Ok(Some(PickedItem {
        path_or_uri: "/tmp/export.json".into(),
        display_name: Some("export.json".into()),
        mime_type: Some("application/json".into()),
        size_bytes: None,
    })));
    host.set_initial_links(vec![DeepLinkRecord {
        url: "ironside://workspace/item?id=7".into(),
        scheme: "ironside".into(),
        is_universal: false,
    }]);

    let mut gateway =
        OsCapabilityGateway::new(Arc::clone(&host), os_capability_agent_governed_policy())
            .expect("mount governed gateway");
    let human = Actor::human("carol");
    let agent = Actor::agent("build-bot");

    // Human can directly drive Write-tier notifications, pickers, multimodal clipboard, and schemes.
    let DispatchOutcome::Applied(notif) = gateway
        .notification_send(
            human.clone(),
            &OsNotificationRequest::new("Build Ready", "All targets compiled"),
        )
        .expect("human notification send")
    else {
        panic!("expected direct application for human notification");
    };
    let notif_id = notif.output["id"].as_str().expect("id").to_string();
    assert!(matches!(
        gateway
            .notification_cancel(human.clone(), &notif_id)
            .expect("cancel"),
        DispatchOutcome::Applied(_)
    ));
    assert!(matches!(
        gateway
            .pick_files(human.clone(), &FilePickerRequest::default())
            .expect("pick files"),
        DispatchOutcome::Applied(_)
    ));
    assert!(matches!(
        gateway
            .pick_media(human.clone(), &MediaPickerRequest::default())
            .expect("pick media"),
        DispatchOutcome::Applied(_)
    ));
    assert!(matches!(
        gateway
            .save_file(human.clone(), &SaveFileRequest::default())
            .expect("save file"),
        DispatchOutcome::Applied(_)
    ));
    assert!(matches!(
        gateway
            .deeplink_register_scheme(
                human.clone(),
                &SchemeRegistrationRequest {
                    scheme: "ironside".into(),
                    display_name: "Ironside".into(),
                    bundle_id: Some("ai.yundu.ironside".into()),
                },
            )
            .expect("register scheme"),
        DispatchOutcome::Applied(_)
    ));
    assert!(matches!(
        gateway
            .deeplink_initial_links(human.clone())
            .expect("initial links"),
        DispatchOutcome::Applied(_)
    ));

    // Agent write-tier notification parks for approval under governed policy.
    let DispatchOutcome::PendingApproval(agent_notif) = gateway
        .notification_send(
            agent,
            &OsNotificationRequest::new("Agent Status", "Summary ready"),
        )
        .expect("agent notification parks")
    else {
        panic!("expected PendingApproval for agent os.notification.send");
    };
    let resolved = gateway
        .decide_approval(
            agent_notif.id,
            human,
            ApprovalDecision::Approve {
                reason: Some("allow status toast".into()),
            },
        )
        .expect("approve agent notification");
    assert_eq!(resolved.approval.status, ApprovalStatus::Approved);
    assert_eq!(host.sent_notifications().len(), 2);
    assert_eq!(host.cancelled_notifications(), vec![notif_id]);
    assert_eq!(host.registered_schemes().len(), 1);
}
