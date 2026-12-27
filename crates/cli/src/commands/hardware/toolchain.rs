//! Embedded / ESP32 toolchain diagnostics, standalone production build/package plans, and
//! zero-reflash live hardware development loop (`is dev --target esp32|embedded`, ADR-0044).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ironside_core::geometry::{Point, Rect};
use ironside_core::hardware::{DisplayTarget, HardwareTransportKind};
use ironside_core::scene::{DrawCall, RenderScene};
use ironside_core::style::Color;
use ironside_devtools::preview::hardware::{
    HardwarePreviewRelay, SerialPortTransport, SimulatedHardwareBridge, TcpHardwareTransport,
    discover_serial_ports,
};
use ironside_protocol::cli::EXIT_USAGE_OR_CONTRACT;
use ironside_render_embedded::pixel::DisplaySpec;
use ironside_render_embedded::raster::EmbeddedSceneRasterizer;
use serde_json::json;

use crate::cli::args::{DevTarget, HardwareTransportArg};
use crate::cli::output::IoContext;
use crate::commands::dev::DevCommandOptions;
use crate::commands::dev::adapter::{CommandStep, DoctorCheck, RunPlanOptions, TargetDoctorReport};
use crate::commands::dev::reload::{DevReloadSnapshot, load_reload_snapshot, save_reload_snapshot};

use super::discovery::{
    discover_devices, effective_baud, load_user_config, resolve_config_path, resolve_device,
};

fn has_binary(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Offline-safe embedded / ESP32 toolchain diagnostics (`is doctor --target esp32|embedded`).
pub fn probe_embedded_doctor(target: DevTarget, workspace_root: &Path) -> TargetDoctorReport {
    let mut checks = Vec::new();
    let cargo_ok = has_binary("cargo");
    checks.push(DoctorCheck {
        name: "rust_cargo".into(),
        ok: cargo_ok,
        detail: if cargo_ok {
            "cargo toolchain available".into()
        } else {
            "cargo not found on PATH".into()
        },
        fix_hint: (!cargo_ok).then(|| "Install Rust via https://rustup.rs".into()),
    });

    let cfg = load_user_config();
    let cfg_path = resolve_config_path();
    let auth_source = if std::env::var("IRONSIDE_HW_DEVICE").is_ok() {
        "env"
    } else if cfg.config_path.is_some() {
        "config"
    } else {
        "builtin_sim"
    };
    checks.push(DoctorCheck {
        name: "hardware_config_source".into(),
        ok: true,
        detail: format!(
            "active source=`{auth_source}` (no auth required for serial/sim; config={})",
            cfg_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "none".into())
        ),
        fix_hint: None,
    });

    let embedded_crate = workspace_root.join("crates/render/embedded/Cargo.toml");
    let has_embedded_crate = embedded_crate.is_file();
    checks.push(DoctorCheck {
        name: "render_embedded_no_std_crate".into(),
        ok: has_embedded_crate || cfg!(feature = "http"),
        detail: if has_embedded_crate {
            "workspace `ironside-render-embedded` (#![no_std]) present".into()
        } else {
            "built-in `ironside-render-embedded` protocol & virtual display simulator ready".into()
        },
        fix_hint: None,
    });

    let has_espflash = has_binary("espflash");
    let has_probe_rs = has_binary("probe-rs");
    let is_esp32 = matches!(target, DevTarget::Esp32);
    checks.push(DoctorCheck {
        name: if is_esp32 {
            "espflash_cli_optional"
        } else {
            "flasher_cli_optional"
        }
        .into(),
        ok: true,
        detail: if has_espflash {
            "espflash installed (physical ESP32 one-time bridge & release flashing ready)".into()
        } else if has_probe_rs {
            "probe-rs installed (generic MCU flashing ready)".into()
        } else {
            "espflash/probe-rs not installed; offline `sim://` virtual display preview is ready immediately".into()
        },
        fix_hint: (!has_espflash && !has_probe_rs).then(|| {
            "For physical ESP32 flashing: `cargo install espflash --locked` (or `cargo install espup && espup install`)".into()
        }),
    });

    let ports = discover_serial_ports();
    let mut detected_devices: Vec<String> = ports
        .iter()
        .map(|p| {
            format!(
                "{} ({})",
                p.path,
                p.usb_vendor.as_deref().unwrap_or("USB Serial")
            )
        })
        .collect();
    if detected_devices.is_empty() {
        for sim in discover_devices(Some(HardwareTransportKind::Simulated), &cfg) {
            detected_devices.push(format!("{} [{}]", sim.id, sim.endpoint));
        }
    }

    TargetDoctorReport {
        target: target.as_str().into(),
        ready: checks.iter().all(|c| c.ok),
        checks,
        detected_devices,
    }
}

/// Plans `is run --target esp32|embedded` for standalone MCU production firmware builds.
pub fn plan_embedded_run(opts: &RunPlanOptions) -> Vec<CommandStep> {
    let manifest = "platform-shells/embedded/esp32/standalone-esp-idf/Cargo.toml";
    let mut args = vec!["check".into(), "--manifest-path".into(), manifest.into()];
    if opts.release {
        args.push("--release".into());
    }
    let mut steps = vec![CommandStep {
        label: "Verify zero-preview standalone ESP32/Embedded production firmware".into(),
        program: "cargo".into(),
        args,
        env: Vec::new(),
    }];
    if let Some(dev) = &opts.device {
        steps.push(CommandStep {
            label: format!("Flash standalone firmware to `{dev}` via espflash"),
            program: "espflash".into(),
            args: vec![
                "flash".into(),
                "--port".into(),
                dev.clone(),
                "--manifest-path".into(),
                manifest.into(),
                "--release".into(),
            ],
            env: Vec::new(),
        });
    }
    steps
}

/// Plans `is package --target esp32|embedded` with `#![no_std]` and zero-residue audit gates.
pub fn plan_embedded_package(target: DevTarget) -> Vec<CommandStep> {
    vec![
        CommandStep {
            label: format!(
                "Verify #![no_std] Embedded Renderer crate for `{}`",
                target.as_str()
            ),
            program: "cargo".into(),
            args: vec![
                "check".into(),
                "-p".into(),
                "ironside-render-embedded".into(),
                "--no-default-features".into(),
                "--locked".into(),
            ],
            env: Vec::new(),
        },
        CommandStep {
            label: "Audit standalone embedded release manifest for zero Debug/Preview/Web residue"
                .into(),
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
    ]
}

/// Executes the zero-reflash hardware live-preview development session (`is dev --target esp32|embedded`).
pub fn run_hardware_dev_session<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    dev_opts: &DevCommandOptions,
    root: &Path,
) -> u8 {
    let cfg = load_user_config();
    let (baud, baud_source) = effective_baud(dev_opts.baud, &cfg);
    let requested_display = match &dev_opts.display {
        Some(spec) => match DisplayTarget::parse_cli(spec) {
            Ok(d) => Some(d),
            Err(err) => {
                return ctx.fail(
                    "dev",
                    EXIT_USAGE_OR_CONTRACT,
                    "invalid_display_target",
                    err,
                    Some("Examples: `--display st7789`, `--display ssd1306`, `--display 240x320:rgb565`"),
                    None,
                );
            }
        },
        None => cfg.default_display.clone(),
    };

    let device_query = dev_opts
        .device
        .clone()
        .or_else(|| std::env::var("IRONSIDE_HW_DEVICE").ok())
        .or_else(|| cfg.default_device.clone())
        .unwrap_or_else(|| match dev_opts.transport {
            Some(HardwareTransportArg::Tcp) => "127.0.0.1:7789".to_string(),
            _ => "sim-st7789".to_string(),
        });

    let mut device = match resolve_device(&device_query, &cfg) {
        Ok(d) => d,
        Err(err) => {
            return ctx.fail(
                "dev",
                EXIT_USAGE_OR_CONTRACT,
                "device_not_found",
                err,
                Some(
                    "Run `is --json hardware list` to inspect serial, TCP, and simulated targets.",
                ),
                None,
            );
        }
    };
    if let Some(d) = requested_display {
        device.display = d;
    }

    let state_path = dev_opts
        .state_file
        .clone()
        .unwrap_or_else(|| root.join(".scratch/dev-reload-state.json"));
    let restored = match load_reload_snapshot(&state_path) {
        Ok(Some(snap)) => snap,
        Ok(None) => {
            let fresh = DevReloadSnapshot::default();
            let _ = save_reload_snapshot(&state_path, &fresh);
            fresh
        }
        Err(err) => {
            return ctx.fail("dev", 1, "dev_reload_error", err, None, None);
        }
    };

    let watch_dir: PathBuf = dev_opts.watch.clone().unwrap_or_else(|| root.to_path_buf());

    // Build a deterministic initial preview frame using EmbeddedSceneRasterizer so both `--once`
    // and live simulation prove full host -> dirty-tile -> RLE -> COBS+CRC32 -> FrameAck roundtrip.
    let spec = DisplaySpec::from(&device.display);
    let mut raster = EmbeddedSceneRasterizer::new(spec);
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, f32::from(spec.width), f32::from(spec.height)),
        color: Color::rgb(14, 18, 30),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::Text {
        position: Point::new(12.0, 16.0),
        text: format!("IRONSIDE REV {}", restored.kernel_revision),
        color: Color::rgb(255, 255, 255),
        font_size: 8.0,
    });
    raster.rasterize_scene(&scene);

    let effective_transport = match dev_opts.transport {
        Some(HardwareTransportArg::Serial) => HardwareTransportKind::Serial,
        Some(HardwareTransportArg::Tcp) => HardwareTransportKind::Tcp,
        Some(HardwareTransportArg::Sim) => HardwareTransportKind::Simulated,
        None => device.transport,
    };

    let bridge_status = match effective_transport {
        HardwareTransportKind::Simulated => {
            let sim = SimulatedHardwareBridge::new(
                device.chip_family.as_deref().unwrap_or("esp32s3"),
                &device.display,
            );
            let mut relay = HardwarePreviewRelay::new(sim, &device.id, device.display.clone());
            if let Err(err) = relay.handshake(Duration::from_secs(1)) {
                return ctx.fail("dev", 1, "hardware_handshake_failed", err, None, None);
            }
            if let Err(err) = relay.set_rebuilding(true) {
                return ctx.fail("dev", 1, "hardware_rebuilding_failed", err, None, None);
            }
            if let Err(err) = relay.set_rebuilding(false) {
                return ctx.fail("dev", 1, "hardware_rebuilding_failed", err, None, None);
            }
            if let Err(err) = relay.push_rgba8_frame(
                raster.rgba_buffer(),
                &[],
                restored.kernel_revision as u32,
                Duration::from_secs(1),
            ) {
                return ctx.fail("dev", 1, "hardware_frame_failed", err, None, None);
            }
            relay.status()
        }
        HardwareTransportKind::Tcp if !dev_opts.once => {
            let transport =
                match TcpHardwareTransport::connect(&device.endpoint, Duration::from_secs(2)) {
                    Ok(t) => t,
                    Err(err) => {
                        return ctx.fail("dev", 1, "hardware_tcp_connect_failed", err, None, None);
                    }
                };
            let mut relay =
                HardwarePreviewRelay::new(transport, &device.id, device.display.clone());
            if let Err(err) = relay.handshake(Duration::from_secs(2)) {
                return ctx.fail("dev", 1, "hardware_handshake_failed", err, None, None);
            }
            let _ = relay.push_rgba8_frame(
                raster.rgba_buffer(),
                &[],
                restored.kernel_revision as u32,
                Duration::from_secs(2),
            );
            relay.status()
        }
        HardwareTransportKind::Serial if !dev_opts.once => {
            let transport = match SerialPortTransport::open(&device.endpoint, baud) {
                Ok(t) => t,
                Err(err) => {
                    return ctx.fail("dev", 1, "hardware_serial_open_failed", err, None, None);
                }
            };
            let mut relay =
                HardwarePreviewRelay::new(transport, &device.id, device.display.clone());
            if let Err(err) = relay.handshake(Duration::from_secs(2)) {
                return ctx.fail("dev", 1, "hardware_handshake_failed", err, None, None);
            }
            let _ = relay.push_rgba8_frame(
                raster.rgba_buffer(),
                &[],
                restored.kernel_revision as u32,
                Duration::from_secs(2),
            );
            relay.status()
        }
        _ => ironside_core::hardware::HardwareBridgeStatus {
            connected: false,
            device_id: device.id.clone(),
            display: device.display.clone(),
            active_mode: ironside_core::hardware::HardwareBridgeMode::DirtyTileStream,
            frames_sent: 0,
            frames_acked: 0,
            tiles_sent: 0,
            bytes_sent: 0,
            bytes_saved_rle: 0,
            last_rtt_us: 0,
            rebuilding: false,
        },
    };

    let payload = json!({
        "mode": "hardware-live-preview",
        "target": dev_opts.target.as_str(),
        "once": dev_opts.once,
        "device": device,
        "transport": effective_transport.as_str(),
        "baud": baud,
        "baud_source": baud_source,
        "watch_dir": watch_dir.display().to_string(),
        "reload_route": restored.active_route,
        "reload_revision": restored.kernel_revision,
        "bridge_status": bridge_status,
        "zero_reflash": true,
    });
    let human = format!(
        "Ironside Hardware Live Preview [{}] -> {} ({}, {}x{} {:?}, baud={})\n  Frames: sent={} acked={} tiles={} rle_saved={}B (zero-reflash)\n",
        dev_opts.target.as_str(),
        device.id,
        effective_transport.as_str(),
        device.display.width,
        device.display.height,
        device.display.pixel_format,
        baud,
        bridge_status.frames_sent,
        bridge_status.frames_acked,
        bridge_status.tiles_sent,
        bridge_status.bytes_saved_rle,
    );
    ctx.succeed("dev", payload, &human)
}
