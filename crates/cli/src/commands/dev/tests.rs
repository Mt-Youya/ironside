use std::path::Path;

use ironside_protocol::cli::EXIT_OK;
use serde_json::json;

use crate::cli::args::DevTarget;
use crate::cli::output::IoContext;

use super::adapter::{
    CommandStep, DoctorCheck, RunPlanOptions, SystemToolchainAdapter, TargetDoctorReport,
    TargetToolchainAdapter,
};
use super::reload::{DevReloadSnapshot, load_reload_snapshot, save_reload_snapshot};
use super::{execute_plan_with, package_app_with, run_target_doctor_with};

struct MockToolchainAdapter {
    ready: bool,
}

impl TargetToolchainAdapter for MockToolchainAdapter {
    fn probe_doctor(&self, target: DevTarget, _root: &Path) -> TargetDoctorReport {
        TargetDoctorReport {
            target: target.as_str().into(),
            ready: self.ready,
            checks: vec![DoctorCheck {
                name: "ios_local_signing_xcconfig".into(),
                ok: self.ready,
                detail: if self.ready {
                    "LocalSigning.xcconfig ok".into()
                } else {
                    "missing LocalSigning.xcconfig".into()
                },
                fix_hint: (!self.ready).then(|| "create LocalSigning.xcconfig".into()),
            }],
            detected_devices: vec!["iPhone 17 Pro".into()],
        }
    }

    fn plan_run(&self, opts: &RunPlanOptions, root: &Path) -> Result<Vec<CommandStep>, String> {
        SystemToolchainAdapter.plan_run(opts, root)
    }

    fn plan_package(&self, target: DevTarget, root: &Path) -> Result<Vec<CommandStep>, String> {
        SystemToolchainAdapter.plan_package(target, root)
    }

    fn execute_step(&self, _step: &CommandStep, _root: &Path) -> Result<i32, String> {
        Ok(0)
    }
}

#[test]
fn doctor_reports_actionable_fix_when_signing_missing() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut ctx = IoContext::new(true, &mut out, &mut err);
    let code = run_target_doctor_with(
        &mut ctx,
        DevTarget::Ios,
        &MockToolchainAdapter { ready: false },
        Path::new("."),
    );
    assert_eq!(code, 1);
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("create LocalSigning.xcconfig"));
}

#[test]
fn ios_run_plan_includes_zero_web_dom_build_sign_install_and_launch() {
    let opts = RunPlanOptions {
        target: DevTarget::Ios,
        device: Some("00008150-001870C80CA1401C".into()),
        release: false,
        dev_reload_state: None,
        swift_only_fast_path: false,
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut ctx = IoContext::new(true, &mut out, &mut err);
    let code = execute_plan_with(
        &mut ctx,
        "run",
        &opts,
        true,
        &MockToolchainAdapter { ready: true },
        Path::new("."),
    );
    assert_eq!(code, EXIT_OK);
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("build-ios.sh"));
    assert!(text.contains("xcodebuild"));
    assert!(text.contains("devicectl"));
}

#[test]
fn dev_reload_snapshot_roundtrips_action_log_and_view_state() {
    let dir = std::env::temp_dir().join("ironside-dev-reload-test");
    let path = dir.join("state.json");
    let snap = DevReloadSnapshot {
        schema_version: 1,
        kernel_revision: 42,
        active_route: "my_shelf".into(),
        scroll_offset_y: 312.5,
        draft_text: "Piranesi 阅读笔记".into(),
        action_log_tail: vec![json!({ "action": "daypulse.log_session", "rev": 42 })],
    };
    save_reload_snapshot(&path, &snap).expect("save snapshot");
    let loaded = load_reload_snapshot(&path)
        .expect("load snapshot")
        .expect("snapshot exists");
    assert_eq!(loaded, snap);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn package_plan_delegates_to_xtask_zero_residue_audit() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut ctx = IoContext::new(true, &mut out, &mut err);
    let code = package_app_with(
        &mut ctx,
        DevTarget::Macos,
        true,
        &MockToolchainAdapter { ready: true },
        Path::new("."),
    );
    assert_eq!(code, EXIT_OK);
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("ironside-xtask"));
    assert!(text.contains("macos-app"));
}
