//! Mockable platform toolchain adapter for `is doctor`, `is run`, `is dev`, and `is package`
//! across Desktop (macOS/Linux/Windows) and iOS (ADR-0034 / Tickets 07 & 08).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::cli::args::DevTarget;

/// Single diagnostic check entry reported by `is doctor --target`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DoctorCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix_hint: Option<String>,
}

/// Complete platform readiness report produced by [`TargetToolchainAdapter::probe_doctor`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TargetDoctorReport {
    pub target: String,
    pub ready: bool,
    pub checks: Vec<DoctorCheck>,
    pub detected_devices: Vec<String>,
}

/// Concrete command step executed by `is run`, `is dev`, or `is package`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandStep {
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Options governing build/run/package command plan generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunPlanOptions {
    pub target: DevTarget,
    pub device: Option<String>,
    pub release: bool,
    pub dev_reload_state: Option<PathBuf>,
    pub swift_only_fast_path: bool,
    pub package: Option<String>,
    pub bin: Option<String>,
    pub example: Option<String>,
}

/// Handle to a non-blocking spawned child process managed by the live dev loop.
pub trait RunningChildProcess {
    /// Returns `Ok(Some(exit_code))` once the process has exited, or `Ok(None)` while still running.
    fn try_wait(&mut self) -> Result<Option<i32>, String>;
    /// Terminates the running process cleanly and reaps its exit status.
    fn kill_and_wait(&mut self) -> Result<(), String>;
}

struct SystemChildProcess {
    program: String,
    child: std::process::Child,
}

impl RunningChildProcess for SystemChildProcess {
    fn try_wait(&mut self) -> Result<Option<i32>, String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Ok(Some(status.code().unwrap_or(1))),
            Ok(None) => Ok(None),
            Err(err) => Err(format!("failed to poll `{}`: {err}", self.program)),
        }
    }

    fn kill_and_wait(&mut self) -> Result<(), String> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        Ok(())
    }
}

struct ImmediateChildProcess(Option<i32>);

impl RunningChildProcess for ImmediateChildProcess {
    fn try_wait(&mut self) -> Result<Option<i32>, String> {
        Ok(self.0.take().or(Some(0)))
    }

    fn kill_and_wait(&mut self) -> Result<(), String> {
        self.0 = Some(0);
        Ok(())
    }
}

/// Pluggable toolchain boundary allowing full offline unit testing without physical devices.
pub trait TargetToolchainAdapter {
    fn probe_doctor(&self, target: DevTarget, workspace_root: &Path) -> TargetDoctorReport;
    fn plan_run(
        &self,
        opts: &RunPlanOptions,
        workspace_root: &Path,
    ) -> Result<Vec<CommandStep>, String>;
    fn plan_package(
        &self,
        target: DevTarget,
        workspace_root: &Path,
    ) -> Result<Vec<CommandStep>, String>;
    fn execute_step(&self, step: &CommandStep, workspace_root: &Path) -> Result<i32, String>;

    /// Launches a step without blocking so `is dev --qr` can pump Live Preview IPC and file
    /// watching concurrently while the child app process is alive.
    fn spawn_step(
        &self,
        step: &CommandStep,
        workspace_root: &Path,
    ) -> Result<Box<dyn RunningChildProcess>, String> {
        let code = self.execute_step(step, workspace_root)?;
        Ok(Box::new(ImmediateChildProcess(Some(code))))
    }
}

/// Production host adapter targeting local Cargo, Xcode/devicectl, and `ironside-xtask`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemToolchainAdapter;

impl SystemToolchainAdapter {
    fn detect_xcode_dev_dir() -> Option<String> {
        let xcode_app = Path::new("/Applications/Xcode.app/Contents/Developer");
        if xcode_app.exists() {
            return Some(xcode_app.display().to_string());
        }
        std::env::var("DEVELOPER_DIR").ok()
    }

    fn has_rust_target(triple: &str) -> bool {
        Command::new("rustup")
            .args(["target", "list", "--installed"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .any(|line| line.trim() == triple)
            })
            .unwrap_or(false)
    }

    fn local_signing_present(workspace_root: &Path) -> bool {
        let path = workspace_root.join("platform-shells/ios/LocalSigning.xcconfig");
        std::fs::read_to_string(path)
            .ok()
            .is_some_and(|s| s.contains("DEVELOPMENT_TEAM"))
    }
}

impl TargetToolchainAdapter for SystemToolchainAdapter {
    fn probe_doctor(&self, target: DevTarget, workspace_root: &Path) -> TargetDoctorReport {
        if matches!(target, DevTarget::Esp32 | DevTarget::Embedded) {
            return crate::commands::hardware::toolchain::probe_embedded_doctor(
                target,
                workspace_root,
            );
        }
        let mut checks = Vec::new();
        let cargo_ok = Command::new("cargo")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        checks.push(DoctorCheck {
            name: "rust_cargo".into(),
            ok: cargo_ok,
            detail: if cargo_ok {
                "cargo toolchain available".into()
            } else {
                "cargo not found on PATH".into()
            },
            fix_hint: (!cargo_ok).then(|| "Install Rust toolchain via https://rustup.rs".into()),
        });

        let mut detected_devices = Vec::new();
        if matches!(target, DevTarget::Ios) {
            let xcode_dir = Self::detect_xcode_dev_dir();
            checks.push(DoctorCheck {
                name: "xcode_developer_dir".into(),
                ok: xcode_dir.is_some(),
                detail: xcode_dir
                    .clone()
                    .unwrap_or_else(|| "Full Xcode.app not detected".into()),
                fix_hint: xcode_dir
                    .is_none()
                    .then(|| "Install Xcode.app and run xcode-select --switch /Applications/Xcode.app/Contents/Developer".into()),
            });

            let has_ios_target = Self::has_rust_target("aarch64-apple-ios");
            checks.push(DoctorCheck {
                name: "rust_target_aarch64_apple_ios".into(),
                ok: has_ios_target,
                detail: if has_ios_target {
                    "aarch64-apple-ios installed".into()
                } else {
                    "aarch64-apple-ios missing".into()
                },
                fix_hint: (!has_ios_target)
                    .then(|| "rustup target add aarch64-apple-ios aarch64-apple-ios-sim".into()),
            });

            let signing_ok = Self::local_signing_present(workspace_root);
            checks.push(DoctorCheck {
                name: "ios_local_signing_xcconfig".into(),
                ok: signing_ok,
                detail: if signing_ok {
                    "Untracked platform-shells/ios/LocalSigning.xcconfig configured".into()
                } else {
                    "LocalSigning.xcconfig missing DEVELOPMENT_TEAM".into()
                },
                fix_hint: (!signing_ok).then(|| {
                    "Create untracked platform-shells/ios/LocalSigning.xcconfig with `DEVELOPMENT_TEAM = <YOUR_TEAM_ID>`".into()
                }),
            });

            if let Some(dev_dir) = xcode_dir
                && let Ok(out) = Command::new("xcrun")
                    .env("DEVELOPER_DIR", &dev_dir)
                    .args(["devicectl", "list", "devices"])
                    .output()
                && out.status.success()
            {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    if line.contains("iPhone") || line.contains("iPad") {
                        detected_devices.push(line.trim().to_string());
                    }
                }
            }
        }

        let ready = checks.iter().all(|c| c.ok);
        TargetDoctorReport {
            target: target.as_str().into(),
            ready,
            checks,
            detected_devices,
        }
    }

    fn plan_run(
        &self,
        opts: &RunPlanOptions,
        workspace_root: &Path,
    ) -> Result<Vec<CommandStep>, String> {
        let mut steps = Vec::new();
        match opts.target {
            DevTarget::Desktop | DevTarget::Macos | DevTarget::Linux | DevTarget::Windows => {
                let mut args = vec!["run".into()];
                let pkg = opts.package.as_deref().unwrap_or("ironside-ui");
                args.extend(["-p".into(), pkg.into()]);
                if let Some(bin) = &opts.bin {
                    args.extend(["--bin".into(), bin.clone()]);
                } else {
                    let example = opts.example.as_deref().unwrap_or("daypulse");
                    args.extend(["--example".into(), example.into()]);
                }
                if opts.release {
                    args.push("--release".into());
                } else {
                    args.extend(["--features".into(), "debug".into()]);
                }
                let mut env = Vec::new();
                if let Some(state_path) = &opts.dev_reload_state
                    && !opts.release
                {
                    env.push((
                        "IRONSIDE_DEV_RELOAD_STATE".into(),
                        state_path.display().to_string(),
                    ));
                }
                steps.push(CommandStep {
                    label: "Build & run native desktop app (zero Web DOM)".into(),
                    program: "cargo".into(),
                    args,
                    env,
                });
            }
            DevTarget::Ios => {
                let dev_dir = Self::detect_xcode_dev_dir()
                    .unwrap_or_else(|| "/Applications/Xcode.app/Contents/Developer".into());
                if !opts.swift_only_fast_path {
                    let mut build_args = vec![
                        "platform-shells/scripts/build-ios.sh".into(),
                        "--device".into(),
                    ];
                    if opts.release {
                        build_args.push("--release".into());
                    } else {
                        build_args.push("--debug".into());
                    }
                    steps.push(CommandStep {
                        label: "Cross-compile zero-winit/zero-Web-DOM Rust core & XCFramework"
                            .into(),
                        program: "bash".into(),
                        args: build_args,
                        env: vec![("DEVELOPER_DIR".into(), dev_dir.clone())],
                    });
                }

                let config = if opts.release { "Release" } else { "Debug" };
                let dest = opts
                    .device
                    .as_deref()
                    .map(|id| format!("id={id}"))
                    .unwrap_or_else(|| "generic/platform=iOS".into());
                let derived = "/tmp/ironside-device-dd";
                steps.push(CommandStep {
                    label: format!(
                        "Build & sign IronsideDemoApp ({config}) via LocalSigning.xcconfig"
                    ),
                    program: "xcodebuild".into(),
                    args: vec![
                        "-project".into(),
                        "platform-shells/ios/IronsideDemoApp.xcodeproj".into(),
                        "-scheme".into(),
                        "IronsideDemoApp".into(),
                        "-configuration".into(),
                        config.into(),
                        "-destination".into(),
                        dest,
                        "-derivedDataPath".into(),
                        derived.into(),
                        "-allowProvisioningUpdates".into(),
                        "build".into(),
                    ],
                    env: vec![("DEVELOPER_DIR".into(), dev_dir.clone())],
                });

                if let Some(device_id) = &opts.device {
                    let app_path =
                        format!("{derived}/Build/Products/{config}-iphoneos/IronsideDemoApp.app");
                    steps.push(CommandStep {
                        label: "Install signed .app onto physical iOS device".into(),
                        program: "xcrun".into(),
                        args: vec![
                            "devicectl".into(),
                            "device".into(),
                            "install".into(),
                            "app".into(),
                            "--device".into(),
                            device_id.clone(),
                            app_path,
                        ],
                        env: vec![("DEVELOPER_DIR".into(), dev_dir.clone())],
                    });
                    steps.push(CommandStep {
                        label: "Launch app on physical iOS device".into(),
                        program: "xcrun".into(),
                        args: vec![
                            "devicectl".into(),
                            "device".into(),
                            "process".into(),
                            "launch".into(),
                            "--device".into(),
                            device_id.clone(),
                            "--terminate-existing".into(),
                            "ai.yundu.ironside.demo".into(),
                        ],
                        env: vec![("DEVELOPER_DIR".into(), dev_dir)],
                    });
                }
                let _ = workspace_root;
            }
            DevTarget::Android => {
                let mut build_args = vec![
                    "platform-shells/scripts/build-android.sh".into(),
                    "--sim".into(),
                ];
                if opts.release {
                    build_args.push("--release".into());
                }
                steps.push(CommandStep {
                    label: "Cross-compile pure-native Android Slice & AAR".into(),
                    program: "bash".into(),
                    args: build_args,
                    env: Vec::new(),
                });
            }
            DevTarget::Harmonyos => {
                let mut build_args = vec!["platform-shells/scripts/build-harmonyos.sh".into()];
                if opts.release {
                    build_args.push("--release".into());
                }
                steps.push(CommandStep {
                    label: "Cross-compile pure-native HarmonyOS Slice & HAR".into(),
                    program: "bash".into(),
                    args: build_args,
                    env: Vec::new(),
                });
            }
            DevTarget::Esp32 | DevTarget::Embedded => {
                steps.extend(crate::commands::hardware::toolchain::plan_embedded_run(
                    opts,
                ));
            }
        }
        Ok(steps)
    }

    fn plan_package(
        &self,
        target: DevTarget,
        _workspace_root: &Path,
    ) -> Result<Vec<CommandStep>, String> {
        if matches!(target, DevTarget::Esp32 | DevTarget::Embedded) {
            return Ok(crate::commands::hardware::toolchain::plan_embedded_package(
                target,
            ));
        }
        let pkg_target = match target {
            DevTarget::Desktop | DevTarget::Macos => "macos-app",
            DevTarget::Linux => "linux-appdir",
            DevTarget::Windows => "windows-wix",
            DevTarget::Ios => "ios-xcframework",
            DevTarget::Android => "android-aar",
            DevTarget::Harmonyos => "harmonyos-har",
            DevTarget::Esp32 | DevTarget::Embedded => unreachable!(),
        };
        Ok(vec![
            CommandStep {
                label: format!("Package {pkg_target} (target-exclusive native bundle)"),
                program: "cargo".into(),
                args: vec![
                    "run".into(),
                    "-p".into(),
                    "ironside-xtask".into(),
                    "--".into(),
                    "package".into(),
                    pkg_target.into(),
                ],
                env: Vec::new(),
            },
            CommandStep {
                label: format!(
                    "Audit {pkg_target} for six-platform slice & zero-Web/Preview residue"
                ),
                program: "cargo".into(),
                args: vec![
                    "run".into(),
                    "-p".into(),
                    "ironside-xtask".into(),
                    "--".into(),
                    "audit".into(),
                ],
                env: Vec::new(),
            },
        ])
    }

    fn execute_step(&self, step: &CommandStep, workspace_root: &Path) -> Result<i32, String> {
        let mut cmd = Command::new(&step.program);
        cmd.args(&step.args).current_dir(workspace_root);
        for (k, v) in &step.env {
            cmd.env(k, v);
        }
        let status = cmd
            .status()
            .map_err(|e| format!("failed to launch `{}`: {e}", step.program))?;
        Ok(status.code().unwrap_or(1))
    }

    fn spawn_step(
        &self,
        step: &CommandStep,
        workspace_root: &Path,
    ) -> Result<Box<dyn RunningChildProcess>, String> {
        let mut cmd = Command::new(&step.program);
        cmd.args(&step.args).current_dir(workspace_root);
        for (k, v) in &step.env {
            cmd.env(k, v);
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn `{}`: {e}", step.program))?;
        Ok(Box::new(SystemChildProcess {
            program: step.program.clone(),
            child,
        }))
    }
}
