//! Zero-platform-branch desktop E2E integration tests proving a single unified business workflow
//! drives all 8 ADR-0035 native OS capability domains through [`OsCapabilityHost`] and
//! [`OsCapabilityGateway`] without any `#[cfg(target_os = ...)]` platform branching.

use std::sync::Arc;

use ironside_core::agent::{ActionError, Actor, ApprovalDecision, ApprovalStatus, DispatchOutcome};
use ironside_core::os_capabilities::{
    BiometricAuthRequest, BiometricAvailability, BiometricKind, CAP_CLIPBOARD_READ,
    CAP_DEEPLINK_OPEN, CAP_DEVICE_OBSERVE, CAP_SECURE_STORAGE_READ, CAP_SHARE, ClipboardFormat,
    ClipboardImagePayload, ClipboardPayload, DeepLinkRecord, DeviceStateSnapshot,
    FilePickerRequest, MediaKind, MediaPickerRequest, MemoryOsCapabilities, NetworkConnectivity,
    OsCapabilityError, OsCapabilityHost, OsNotificationAction, OsNotificationRequest, OsPermission,
    PermissionRequest, PermissionStatus, PickedItem, PowerSource, SaveFileRequest,
    SchemeRegistrationRequest, SecureStorageEntry, SecureStorageKey, ShareRequest, ThermalState,
};
use ironside_kernel::{
    OsCapabilityAuditVerdict, OsCapabilityGateway, os_capability_agent_governed_policy,
};
use ironside_platform::DesktopOsCapabilityHost;
use serde_json::{Value, json};

/// Structured, platform-agnostic outcome produced by business code consuming governed OS calls.
#[derive(Debug, Clone, PartialEq, Eq)]
enum WorkflowOutcome {
    Applied(Value),
    PendingApproval,
    Denied(String),
    Unavailable(String),
    Unsupported(String),
    InvalidInput(String),
    OtherError(String),
}

impl WorkflowOutcome {
    fn from_dispatch(result: Result<DispatchOutcome, ActionError>) -> Self {
        match result {
            Ok(DispatchOutcome::Applied(out)) => Self::Applied(out.output),
            Ok(DispatchOutcome::PendingApproval(_)) => Self::PendingApproval,
            Err(ActionError::PermissionDenied { reason, .. }) => Self::Denied(reason),
            Err(ActionError::InvalidParams { reason }) => Self::InvalidInput(reason),
            Err(ActionError::ExecutionFailed { reason }) => {
                if reason.contains("[denied]") || reason.contains("[permanently_denied]") {
                    Self::Denied(reason)
                } else if reason.contains("[unavailable]") {
                    Self::Unavailable(reason)
                } else if reason.contains("[unsupported]") {
                    Self::Unsupported(reason)
                } else {
                    Self::OtherError(reason)
                }
            }
            Err(other) => Self::OtherError(other.to_string()),
        }
    }

    fn is_applied(&self) -> bool {
        matches!(self, Self::Applied(_))
    }

    fn is_structured_error_or_applied(&self) -> bool {
        matches!(
            self,
            Self::Applied(_)
                | Self::Denied(_)
                | Self::Unavailable(_)
                | Self::Unsupported(_)
                | Self::InvalidInput(_)
        )
    }
}

/// Summary report returned by executing all 8 OS capability domains via zero-platform-branch
/// business logic.
#[derive(Debug)]
struct AllEightCapabilitiesReport {
    secure_storage_roundtrip: WorkflowOutcome,
    permission_query: WorkflowOutcome,
    permission_request: WorkflowOutcome,
    biometrics_availability: WorkflowOutcome,
    biometrics_auth: WorkflowOutcome,
    notification_send: WorkflowOutcome,
    notification_cancel: WorkflowOutcome,
    notification_push_token: WorkflowOutcome,
    share: WorkflowOutcome,
    pick_files: WorkflowOutcome,
    pick_media: WorkflowOutcome,
    save_file: WorkflowOutcome,
    deeplink_register: WorkflowOutcome,
    deeplink_initial: WorkflowOutcome,
    deeplink_open: WorkflowOutcome,
    clipboard_text: WorkflowOutcome,
    clipboard_html: WorkflowOutcome,
    clipboard_image: WorkflowOutcome,
    clipboard_files: WorkflowOutcome,
    device_state: WorkflowOutcome,
}

/// Zero-platform-branch business service consuming all 8 native OS capabilities strictly through
/// [`OsCapabilityGateway`] and the unified [`OsCapabilityHost`] protocol.
struct WorkspaceOsWorkflow<H: OsCapabilityHost> {
    gateway: OsCapabilityGateway<H>,
}

impl<H: OsCapabilityHost> WorkspaceOsWorkflow<H> {
    fn new(host: H) -> Self {
        let gateway = OsCapabilityGateway::new(host, os_capability_agent_governed_policy())
            .expect("mount governed OS capability gateway");
        Self { gateway }
    }

    fn run_all_eight_domains(&mut self, actor: &Actor) -> AllEightCapabilitiesReport {
        // 1. SecureStorage
        let key = SecureStorageKey::new("com.ironside.workspace", "sync_token");
        let entry = SecureStorageEntry::from_utf8(
            "com.ironside.workspace",
            "sync_token",
            "tok_live_987654",
        );
        let secure_storage_roundtrip = match WorkflowOutcome::from_dispatch(
            self.gateway.secure_storage_set(actor.clone(), &entry),
        ) {
            WorkflowOutcome::Applied(_) => {
                let got = WorkflowOutcome::from_dispatch(
                    self.gateway.secure_storage_get(actor.clone(), &key),
                );
                let _ = self.gateway.secure_storage_delete(actor.clone(), &key);
                got
            }
            other => other,
        };

        // 2. Permissions
        let permission_query = WorkflowOutcome::from_dispatch(
            self.gateway
                .permission_query(actor.clone(), OsPermission::Camera),
        );
        let permission_request = WorkflowOutcome::from_dispatch(self.gateway.permission_request(
            actor.clone(),
            &PermissionRequest::new(OsPermission::Camera).with_rationale("Capture document scans"),
        ));

        // 3. Biometrics
        let biometrics_availability =
            WorkflowOutcome::from_dispatch(self.gateway.biometrics_availability(actor.clone()));
        let biometrics_auth = WorkflowOutcome::from_dispatch(
            self.gateway.biometrics_authenticate(
                actor.clone(),
                &BiometricAuthRequest::new("Confirm workspace secret export")
                    .with_device_credential_fallback(true),
            ),
        );

        // 4. Notifications
        let mut notif_req =
            OsNotificationRequest::new("Workspace Sync", "All documents synchronized");
        notif_req.subtitle = Some("Ironside Desktop".into());
        notif_req.actions.push(OsNotificationAction {
            id: "open".into(),
            label: "Open Workspace".into(),
        });
        let notification_send = WorkflowOutcome::from_dispatch(
            self.gateway.notification_send(actor.clone(), &notif_req),
        );
        let cancel_id = match &notification_send {
            WorkflowOutcome::Applied(val) => val["id"].as_str().unwrap_or("1").to_string(),
            _ => "1".to_string(),
        };
        let notification_cancel = WorkflowOutcome::from_dispatch(
            self.gateway.notification_cancel(actor.clone(), &cancel_id),
        );
        let notification_push_token = WorkflowOutcome::from_dispatch(
            self.gateway.notification_request_push_token(actor.clone()),
        );

        // 5. Share & Pickers
        let share = WorkflowOutcome::from_dispatch(self.gateway.share(
            actor.clone(),
            &ShareRequest {
                title: Some("Ironside Architecture Brief".into()),
                text: Some("Six-platform native parity summary".into()),
                url: Some("https://ironside.dev/docs/os-capabilities".into()),
                file_paths: vec!["/tmp/brief.pdf".into()],
            },
        ));
        let pick_files = WorkflowOutcome::from_dispatch(self.gateway.pick_files(
            actor.clone(),
            &FilePickerRequest {
                title: Some("Attach project files".into()),
                multiple: true,
                directory: false,
                filters: vec![],
                default_directory: None,
            },
        ));
        let pick_media = WorkflowOutcome::from_dispatch(self.gateway.pick_media(
            actor.clone(),
            &MediaPickerRequest {
                title: Some("Insert image".into()),
                kind: MediaKind::Image,
                multiple: true,
                max_items: Some(4),
            },
        ));
        let save_file = WorkflowOutcome::from_dispatch(self.gateway.save_file(
            actor.clone(),
            &SaveFileRequest {
                title: Some("Export workspace snapshot".into()),
                suggested_name: Some("workspace.json".into()),
                filters: vec![],
                default_directory: None,
            },
        ));

        // 6. DeepLink
        let deeplink_register =
            WorkflowOutcome::from_dispatch(self.gateway.deeplink_register_scheme(
                actor.clone(),
                &SchemeRegistrationRequest {
                    scheme: "ironside".into(),
                    display_name: "Ironside".into(),
                    bundle_id: Some("ai.yundu.ironside".into()),
                },
            ));
        let deeplink_initial =
            WorkflowOutcome::from_dispatch(self.gateway.deeplink_initial_links(actor.clone()));
        let deeplink_open = WorkflowOutcome::from_dispatch(
            self.gateway
                .deeplink_open_url(actor.clone(), "https://ironside.dev/welcome"),
        );

        // 7. Multimodal Clipboard (Text / HTML / RGBA8 Image / Files)
        let clipboard_text = self.write_then_read_clipboard(
            actor,
            &ClipboardPayload::Text {
                text: "Ironside unified clipboard".into(),
            },
        );
        let clipboard_html = self.write_then_read_clipboard(
            actor,
            &ClipboardPayload::Html {
                html: "<strong>Ironside</strong>".into(),
                alt_text: Some("Ironside".into()),
            },
        );
        let clipboard_image = self.write_then_read_clipboard(
            actor,
            &ClipboardPayload::Image(ClipboardImagePayload {
                width: 2,
                height: 1,
                rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
            }),
        );
        let clipboard_files = self.write_then_read_clipboard(
            actor,
            &ClipboardPayload::Files {
                paths: vec!["/tmp/a.txt".into(), "/tmp/b.png".into()],
            },
        );

        // 8. DeviceState
        let device_state = WorkflowOutcome::from_dispatch(self.gateway.device_state(actor.clone()));

        AllEightCapabilitiesReport {
            secure_storage_roundtrip,
            permission_query,
            permission_request,
            biometrics_availability,
            biometrics_auth,
            notification_send,
            notification_cancel,
            notification_push_token,
            share,
            pick_files,
            pick_media,
            save_file,
            deeplink_register,
            deeplink_initial,
            deeplink_open,
            clipboard_text,
            clipboard_html,
            clipboard_image,
            clipboard_files,
            device_state,
        }
    }

    fn write_then_read_clipboard(
        &mut self,
        actor: &Actor,
        payload: &ClipboardPayload,
    ) -> WorkflowOutcome {
        match WorkflowOutcome::from_dispatch(self.gateway.clipboard_write(actor.clone(), payload)) {
            WorkflowOutcome::Applied(_) => WorkflowOutcome::from_dispatch(
                self.gateway.clipboard_read(actor.clone(), payload.format()),
            ),
            other => other,
        }
    }
}

#[test]
fn zero_platform_branch_workflow_drives_all_eight_capabilities_end_to_end() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.set_pick_files_outcome(Ok(vec![PickedItem {
        path_or_uri: "/workspace/spec.md".into(),
        display_name: Some("spec.md".into()),
        mime_type: Some("text/markdown".into()),
        size_bytes: Some(1024),
    }]));
    host.set_pick_media_outcome(Ok(vec![PickedItem {
        path_or_uri: "/workspace/preview.png".into(),
        display_name: Some("preview.png".into()),
        mime_type: Some("image/png".into()),
        size_bytes: Some(8192),
    }]));
    host.set_save_file_outcome(Ok(Some(PickedItem {
        path_or_uri: "/workspace/workspace.json".into(),
        display_name: Some("workspace.json".into()),
        mime_type: Some("application/json".into()),
        size_bytes: None,
    })));
    host.set_initial_links(vec![DeepLinkRecord {
        url: "ironside://workspace/doc?id=42".into(),
        scheme: "ironside".into(),
        is_universal: false,
    }]);
    host.set_device_state(DeviceStateSnapshot {
        network: NetworkConnectivity::Wifi,
        network_metered: false,
        battery_level_percent: Some(87),
        charging: true,
        power_source: PowerSource::Ac,
        low_power_mode: false,
        thermal_state: ThermalState::Nominal,
    });

    let mut workflow = WorkspaceOsWorkflow::new(Arc::clone(&host));
    let human = Actor::human("desktop-user");
    let report = workflow.run_all_eight_domains(&human);

    assert!(report.secure_storage_roundtrip.is_applied());
    if let WorkflowOutcome::Applied(val) = report.secure_storage_roundtrip {
        assert_eq!(val["found"], json!(true));
        assert_eq!(val["secret_utf8"], json!("tok_live_987654"));
    }
    assert!(report.permission_query.is_applied());
    assert!(report.permission_request.is_applied());
    assert!(report.biometrics_availability.is_applied());
    assert!(report.biometrics_auth.is_applied());
    assert!(report.notification_send.is_applied());
    assert!(report.notification_cancel.is_applied());
    assert!(report.notification_push_token.is_applied());
    assert!(report.share.is_applied());
    assert!(report.pick_files.is_applied());
    assert!(report.pick_media.is_applied());
    assert!(report.save_file.is_applied());
    assert!(report.deeplink_register.is_applied());
    assert!(report.deeplink_initial.is_applied());
    assert!(report.deeplink_open.is_applied());
    assert_eq!(
        report.clipboard_text,
        WorkflowOutcome::Applied(json!({ "kind": "text", "text": "Ironside unified clipboard" }))
    );
    assert_eq!(
        report.clipboard_html,
        WorkflowOutcome::Applied(json!({
            "kind": "html",
            "html": "<strong>Ironside</strong>",
            "alt_text": "Ironside"
        }))
    );
    assert_eq!(
        report.clipboard_image,
        WorkflowOutcome::Applied(json!({
            "kind": "image",
            "width": 2,
            "height": 1,
            "rgba": [255, 0, 0, 255, 0, 255, 0, 255]
        }))
    );
    assert_eq!(
        report.clipboard_files,
        WorkflowOutcome::Applied(json!({
            "kind": "files",
            "paths": ["/tmp/a.txt", "/tmp/b.png"]
        }))
    );
    assert_eq!(
        report.device_state,
        WorkflowOutcome::Applied(json!({
            "network": "wifi",
            "network_metered": false,
            "battery_level_percent": 87,
            "charging": true,
            "power_source": "ac",
            "low_power_mode": false,
            "thermal_state": "nominal"
        }))
    );

    // Semantic tree projects root + all 8 OS capability domains without leaking secrets.
    let tree = workflow.gateway.kernel().semantic_tree();
    assert_eq!(tree.len(), 9);
    let audits = workflow.gateway.audit_records().expect("audit records");
    assert!(audits.len() >= 25);
    assert!(
        audits
            .iter()
            .all(|entry| entry.verdict == OsCapabilityAuditVerdict::Applied)
    );
}

#[test]
fn zero_platform_branch_workflow_governs_agent_high_sensitivity_calls_with_approvals() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.secure_storage_set(&SecureStorageEntry::from_utf8("vault", "api", "s3cr3t"))
        .expect("seed secret");
    host.clipboard_write(&ClipboardPayload::Image(ClipboardImagePayload {
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 255],
    }))
    .expect("seed image");

    let mut workflow = WorkspaceOsWorkflow::new(Arc::clone(&host));
    let agent = Actor::agent("copilot");
    let human = Actor::human("reviewer");

    // Read-only device observation executes directly for Agent.
    let device = WorkflowOutcome::from_dispatch(workflow.gateway.device_state(agent.clone()));
    assert!(device.is_applied());

    // High-sensitivity calls park for Approval and execute only after human approval.
    let DispatchOutcome::PendingApproval(sec_rec) = workflow
        .gateway
        .secure_storage_get(agent.clone(), &SecureStorageKey::new("vault", "api"))
        .expect("parks")
    else {
        panic!("expected PendingApproval");
    };
    let sec_res = workflow
        .gateway
        .decide_approval(
            sec_rec.id,
            human.clone(),
            ApprovalDecision::Approve { reason: None },
        )
        .expect("approve secure storage");
    assert_eq!(sec_res.approval.status, ApprovalStatus::Approved);

    let DispatchOutcome::PendingApproval(clip_rec) = workflow
        .gateway
        .clipboard_read(agent.clone(), ClipboardFormat::ImageRgba)
        .expect("parks")
    else {
        panic!("expected PendingApproval");
    };
    let clip_res = workflow
        .gateway
        .decide_approval(
            clip_rec.id,
            human.clone(),
            ApprovalDecision::Approve { reason: None },
        )
        .expect("approve clipboard image read");
    assert_eq!(clip_res.approval.status, ApprovalStatus::Approved);

    let DispatchOutcome::PendingApproval(share_rec) = workflow
        .gateway
        .share(
            agent.clone(),
            &ShareRequest {
                text: Some("Export summary".into()),
                ..Default::default()
            },
        )
        .expect("parks")
    else {
        panic!("expected PendingApproval");
    };
    let share_res = workflow
        .gateway
        .decide_approval(
            share_rec.id,
            human.clone(),
            ApprovalDecision::Approve { reason: None },
        )
        .expect("approve share");
    assert_eq!(share_res.approval.status, ApprovalStatus::Approved);

    let DispatchOutcome::PendingApproval(link_rec) = workflow
        .gateway
        .deeplink_open_url(agent.clone(), "https://ironside.dev/approval-test")
        .expect("parks")
    else {
        panic!("expected PendingApproval");
    };
    let rej = workflow
        .gateway
        .decide_approval(
            link_rec.id,
            human.clone(),
            ApprovalDecision::Reject {
                reason: "disallowed external navigation".into(),
            },
        )
        .expect("reject");
    assert_eq!(rej.approval.status, ApprovalStatus::Rejected);
    assert!(host.opened_urls().is_empty());

    let audits = workflow.gateway.audit_records().expect("audits");
    let caps: Vec<&str> = audits.iter().map(|a| a.capability.as_str()).collect();
    assert!(caps.contains(&CAP_DEVICE_OBSERVE));
    assert!(caps.contains(&CAP_SECURE_STORAGE_READ));
    assert!(caps.contains(&CAP_CLIPBOARD_READ));
    assert!(caps.contains(&CAP_SHARE));
    assert!(caps.contains(&CAP_DEEPLINK_OPEN));
}

#[test]
fn zero_platform_branch_workflow_handles_denied_and_unavailable_without_panicking() {
    let host = Arc::new(MemoryOsCapabilities::new());
    host.set_secure_storage_error(Some(OsCapabilityError::Denied));
    host.set_permission_status(OsPermission::Camera, PermissionStatus::PermanentlyDenied);
    host.set_biometric_availability(BiometricAvailability {
        available: false,
        enrolled: false,
        kind: BiometricKind::None,
        fallback_available: false,
        reason: Some("no biometric hardware".into()),
    });
    host.set_notification_error(Some(OsCapabilityError::Unavailable));
    host.set_push_token(Err(OsCapabilityError::Unsupported));
    host.set_share_outcome(Err(OsCapabilityError::Unavailable));
    host.set_pick_files_outcome(Err(OsCapabilityError::Unavailable));
    host.set_pick_media_outcome(Err(OsCapabilityError::Unsupported));
    host.set_save_file_outcome(Err(OsCapabilityError::Unavailable));
    host.set_open_url_outcome(Err(OsCapabilityError::Denied));
    host.set_clipboard_error(Some(OsCapabilityError::Unavailable));
    host.set_device_state_error(Some(OsCapabilityError::Unavailable));

    let mut workflow = WorkspaceOsWorkflow::new(Arc::clone(&host));

    // 1. Human invoking degraded/denied OS capabilities receives structured errors with zero panics.
    let human = Actor::human("alice");
    let report = workflow.run_all_eight_domains(&human);
    assert!(matches!(
        report.secure_storage_roundtrip,
        WorkflowOutcome::Denied(_)
    ));
    assert!(matches!(
        report.permission_request,
        WorkflowOutcome::Denied(_)
    ));
    assert!(matches!(
        report.biometrics_auth,
        WorkflowOutcome::Unavailable(_)
    ));
    assert!(matches!(
        report.notification_send,
        WorkflowOutcome::Unavailable(_)
    ));
    assert!(matches!(
        report.notification_push_token,
        WorkflowOutcome::Unsupported(_)
    ));
    assert!(matches!(report.share, WorkflowOutcome::Unavailable(_)));
    assert!(matches!(report.pick_files, WorkflowOutcome::Unavailable(_)));
    assert!(matches!(report.pick_media, WorkflowOutcome::Unsupported(_)));
    assert!(matches!(report.save_file, WorkflowOutcome::Unavailable(_)));
    assert!(matches!(report.deeplink_open, WorkflowOutcome::Denied(_)));
    assert!(matches!(
        report.clipboard_text,
        WorkflowOutcome::Unavailable(_)
    ));
    assert!(matches!(
        report.clipboard_image,
        WorkflowOutcome::Unavailable(_)
    ));
    assert!(matches!(
        report.device_state,
        WorkflowOutcome::Unavailable(_)
    ));

    // 2. Unauthorized Plugin receives structured Capability PermissionDenied across all domains.
    let plugin = Actor::plugin("sandboxed-ext");
    let plugin_report = workflow.run_all_eight_domains(&plugin);
    assert!(matches!(
        plugin_report.secure_storage_roundtrip,
        WorkflowOutcome::Denied(_)
    ));
    assert!(matches!(plugin_report.share, WorkflowOutcome::Denied(_)));
    assert!(matches!(
        plugin_report.deeplink_open,
        WorkflowOutcome::Denied(_)
    ));
    assert!(matches!(
        plugin_report.clipboard_image,
        WorkflowOutcome::Denied(_)
    ));
    assert!(matches!(
        plugin_report.device_state,
        WorkflowOutcome::Denied(_)
    ));
}

#[test]
fn zero_platform_branch_workflow_runs_against_live_desktop_os_capability_host() {
    let desktop_host = Arc::new(DesktopOsCapabilityHost::new());

    // Simulate runtime OS-delivered deep link entering the unified inbound queue.
    let enqueued = desktop_host
        .enqueue_inbound_deep_link("ironside://workspace/live-e2e?tab=overview")
        .expect("enqueue allowed inbound deep link");
    assert_eq!(enqueued.scheme, "ironside");
    assert!(!enqueued.is_universal);

    let mut workflow = WorkspaceOsWorkflow::new(Arc::clone(&desktop_host));
    let human = Actor::human("desktop-operator");
    let plugin = Actor::plugin("denied-plugin");

    // 1. SecureStorage: invalid input rejected cleanly without mutating user keychain/vault.
    let bad_sec = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .secure_storage_get(human.clone(), &SecureStorageKey::new("", "acct")),
    );
    assert!(matches!(bad_sec, WorkflowOutcome::InvalidInput(_)));

    // 2. Permissions: live non-prompting query across OS permissions.
    for perm in [
        OsPermission::Files,
        OsPermission::Camera,
        OsPermission::Notifications,
    ] {
        let out =
            WorkflowOutcome::from_dispatch(workflow.gateway.permission_query(human.clone(), perm));
        assert!(
            out.is_applied(),
            "permission_query({perm:?}) failed: {out:?}"
        );
    }

    // 3. Biometrics: live non-interactive availability probe + invalid-input auth validation.
    let bio_avail =
        WorkflowOutcome::from_dispatch(workflow.gateway.biometrics_availability(human.clone()));
    assert!(bio_avail.is_applied());
    let bio_bad = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .biometrics_authenticate(human.clone(), &BiometricAuthRequest::new("   ")),
    );
    assert!(matches!(bio_bad, WorkflowOutcome::InvalidInput(_)));

    // 4. Notifications: live push token + non-blocking cancel/validation without panicking.
    let push_tok = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .notification_request_push_token(human.clone()),
    );
    assert!(matches!(push_tok, WorkflowOutcome::Unsupported(_)));
    let bad_notif = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .notification_send(human.clone(), &OsNotificationRequest::new("", "")),
    );
    assert!(matches!(bad_notif, WorkflowOutcome::InvalidInput(_)));
    let cancel_out = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .notification_cancel(human.clone(), "999999"),
    );
    assert!(cancel_out.is_structured_error_or_applied());

    // 5. Share & Pickers: empty share rejected cleanly; non-empty share gracefully degrades to
    // Unavailable when headless (no active desktop GUI window).
    let empty_share = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .share(human.clone(), &ShareRequest::default()),
    );
    assert!(matches!(empty_share, WorkflowOutcome::InvalidInput(_)));
    let headless_share = WorkflowOutcome::from_dispatch(workflow.gateway.share(
        human.clone(),
        &ShareRequest {
            text: Some("Headless share probe".into()),
            ..Default::default()
        },
    ));
    assert!(headless_share.is_structured_error_or_applied());
    let bad_picker = WorkflowOutcome::from_dispatch(workflow.gateway.pick_files(
        human.clone(),
        &FilePickerRequest {
            default_directory: Some("   ".into()),
            ..Default::default()
        },
    ));
    assert!(matches!(bad_picker, WorkflowOutcome::InvalidInput(_)));

    // 6. DeepLink: scheme registration, inbound queue consumption, and unsafe URL denial.
    let reg = WorkflowOutcome::from_dispatch(workflow.gateway.deeplink_register_scheme(
        human.clone(),
        &SchemeRegistrationRequest {
            scheme: "ironside".into(),
            display_name: "Ironside".into(),
            bundle_id: Some("ai.yundu.ironside".into()),
        },
    ));
    assert!(reg.is_structured_error_or_applied());
    let initial =
        WorkflowOutcome::from_dispatch(workflow.gateway.deeplink_initial_links(human.clone()));
    let WorkflowOutcome::Applied(links_json) = initial else {
        panic!("expected initial deep links to apply, got {initial:?}");
    };
    let links = links_json.as_array().expect("links array");
    assert!(
        links
            .iter()
            .any(|v| v["url"] == json!("ironside://workspace/live-e2e?tab=overview")),
        "queued inbound deep link must be delivered via unified deeplink_initial_links"
    );
    let unsafe_url = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .deeplink_open_url(human.clone(), "javascript:alert(1)"),
    );
    assert!(matches!(unsafe_url, WorkflowOutcome::Denied(_)));

    // 7. Multimodal Clipboard: non-destructive read across all 4 formats + invalid image guard.
    for fmt in [
        ClipboardFormat::Text,
        ClipboardFormat::Html,
        ClipboardFormat::ImageRgba,
        ClipboardFormat::Files,
    ] {
        let read_out =
            WorkflowOutcome::from_dispatch(workflow.gateway.clipboard_read(human.clone(), fmt));
        assert!(
            read_out.is_structured_error_or_applied(),
            "clipboard_read({fmt:?}) returned unexpected outcome: {read_out:?}"
        );
    }
    let bad_img = WorkflowOutcome::from_dispatch(workflow.gateway.clipboard_write(
        human.clone(),
        &ClipboardPayload::Image(ClipboardImagePayload {
            width: 4,
            height: 4,
            rgba: vec![0; 4], // invalid RGBA byte count
        }),
    ));
    assert!(matches!(bad_img, WorkflowOutcome::InvalidInput(_)));

    // 8. DeviceState: live host network, battery/power, low-power, thermal + watcher probe.
    let dev = WorkflowOutcome::from_dispatch(workflow.gateway.device_state(human.clone()));
    let WorkflowOutcome::Applied(dev_json) = dev else {
        panic!("live device_state should succeed, got {dev:?}");
    };
    let snap: DeviceStateSnapshot =
        serde_json::from_value(dev_json).expect("valid DeviceStateSnapshot JSON");
    assert!(snap.battery_level_percent.is_none_or(|pct| pct <= 100));
    let mut watcher = desktop_host.device_state_watcher();
    assert!(watcher.poll_changed().is_ok());

    // Governance gate still blocks unauthorized plugin on live DesktopOsCapabilityHost.
    let blocked = WorkflowOutcome::from_dispatch(
        workflow
            .gateway
            .clipboard_read(plugin, ClipboardFormat::ImageRgba),
    );
    assert!(matches!(blocked, WorkflowOutcome::Denied(_)));
    let audits = workflow.gateway.audit_records().expect("audit records");
    assert!(audits.iter().any(
        |a| a.capability == CAP_CLIPBOARD_READ && a.verdict == OsCapabilityAuditVerdict::Denied
    ));
}
