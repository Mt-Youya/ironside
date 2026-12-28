use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use ironside_core::geometry::{Point, Rect};
use ironside_core::scene::{DrawCall, RenderScene};
use ironside_core::style::Color;
use ironside_devtools::preview::{
    AppToRelayMsg, ENV_PREVIEW_IPC_ADDR, ENV_PREVIEW_IPC_SECRET, PreviewClient,
    PreviewClientConfig, PreviewHostMsg, PreviewInputEvent, PreviewIpcClient, PreviewPointerKind,
    PreviewUri, RelayToAppMsg, ViewportMetrics,
};
use ironside_protocol::cli::EXIT_OK;

use crate::cli::args::DevTarget;
use crate::cli::output::IoContext;

use super::super::adapter::{
    CommandStep, DoctorCheck, RunPlanOptions, RunningChildProcess, SystemToolchainAdapter,
    TargetDoctorReport, TargetToolchainAdapter,
};
use super::super::{DevCommandOptions, dev_app_with};

struct ThreadChild {
    done: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RunningChildProcess for ThreadChild {
    fn try_wait(&mut self) -> Result<Option<i32>, String> {
        if self.done.load(Ordering::SeqCst) {
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
            Ok(Some(0))
        } else {
            Ok(None)
        }
    }

    fn kill_and_wait(&mut self) -> Result<(), String> {
        self.done.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        Ok(())
    }
}

struct LiveLoopAdapter {
    received_inputs: Arc<AtomicUsize>,
    uri_holder: Arc<Mutex<Option<String>>>,
}

impl TargetToolchainAdapter for LiveLoopAdapter {
    fn probe_doctor(&self, target: DevTarget, _root: &Path) -> TargetDoctorReport {
        TargetDoctorReport {
            target: target.as_str().into(),
            ready: true,
            checks: vec![DoctorCheck {
                name: "ok".into(),
                ok: true,
                detail: "ok".into(),
                fix_hint: None,
            }],
            detected_devices: Vec::new(),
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

    fn spawn_step(
        &self,
        step: &CommandStep,
        _workspace_root: &Path,
    ) -> Result<Box<dyn RunningChildProcess>, String> {
        let addr = step
            .env
            .iter()
            .find(|(k, _)| k == ENV_PREVIEW_IPC_ADDR)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| "missing IRONSIDE_PREVIEW_IPC_ADDR".to_string())?;
        let secret = step
            .env
            .iter()
            .find(|(k, _)| k == ENV_PREVIEW_IPC_SECRET)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| "missing IRONSIDE_PREVIEW_IPC_SECRET".to_string())?;
        let done = Arc::new(AtomicBool::new(false));
        let done_bg = Arc::clone(&done);
        let received_inputs = Arc::clone(&self.received_inputs);
        let _ = &self.uri_holder;

        let handle = std::thread::spawn(move || {
            let mut ipc = PreviewIpcClient::connect(&addr, &secret).expect("child connect IPC");
            let mut clicks = 0usize;
            while !done_bg.load(Ordering::SeqCst) {
                match ipc.recv_timeout(Duration::from_millis(50)) {
                    Ok(Some(RelayToAppMsg::SessionConnected { session_id, .. })) => {
                        let mut scene = RenderScene::new();
                        scene.draw_calls.push(DrawCall::Rectangle {
                            rect: Rect::new(0.0, 0.0, 393.0, 852.0),
                            color: Color::rgb(20, 24, 34),
                            corner_radius: 0.0,
                            border: None,
                        });
                        scene.draw_calls.push(DrawCall::Text {
                            position: Point::new(16.0, 20.0),
                            text: "live-initial".into(),
                            color: Color::white(),
                            font_size: 16.0,
                        });
                        let _ = ipc.send(&AppToRelayMsg::SessionFrame {
                            session_id,
                            kernel_revision: 1,
                            scene: Box::new(scene),
                            native_controls: Vec::new(),
                        });
                    }
                    Ok(Some(RelayToAppMsg::InputBatch { session_id, events })) => {
                        clicks += events.len();
                        received_inputs.fetch_add(events.len(), Ordering::SeqCst);
                        let mut scene = RenderScene::new();
                        scene.draw_calls.push(DrawCall::Text {
                            position: Point::new(16.0, 20.0),
                            text: format!("live-clicked-{clicks}"),
                            color: Color::white(),
                            font_size: 16.0,
                        });
                        let _ = ipc.send(&AppToRelayMsg::SessionFrame {
                            session_id,
                            kernel_revision: 2,
                            scene: Box::new(scene),
                            native_controls: Vec::new(),
                        });
                        done_bg.store(true, Ordering::SeqCst);
                        break;
                    }
                    Ok(Some(RelayToAppMsg::Shutdown)) => {
                        done_bg.store(true, Ordering::SeqCst);
                        break;
                    }
                    Ok(Some(_)) | Ok(None) => {}
                    Err(_) => break,
                }
            }
            done_bg.store(true, Ordering::SeqCst);
        });

        Ok(Box::new(ThreadChild {
            done,
            handle: Some(handle),
        }))
    }
}

/// Shared writer capturing `is dev --qr` banner output so the test client can parse the live URI.
#[derive(Clone)]
struct SharedVecWriter(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for SharedVecWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn qr_dev_loop_streams_non_empty_scene_and_routes_remote_input_while_child_runs() {
    let root =
        std::env::temp_dir().join(format!("ironside-dev-qr-live-loop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let out_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let out_writer = SharedVecWriter(Arc::clone(&out_buf));
    let received_inputs = Arc::new(AtomicUsize::new(0));
    let inputs_for_adapter = Arc::clone(&received_inputs);
    let root_bg = root.clone();

    let dev_thread = std::thread::spawn(move || {
        let mut out = out_writer;
        let mut err = Vec::new();
        let mut ctx = IoContext::new(false, &mut out, &mut err);
        let adapter = LiveLoopAdapter {
            received_inputs: inputs_for_adapter,
            uri_holder: Arc::new(Mutex::new(None)),
        };
        dev_app_with(
            &mut ctx,
            DevCommandOptions {
                target: DevTarget::Desktop,
                device: None,
                state_file: Some(root_bg.join("state.json")),
                once: false,
                qr: true,
                host: Some("127.0.0.1".into()),
                port: 0,
                usb: true,
                hotpatch: false,
                package: None,
                bin: None,
                example: Some("daypulse".into()),
                allow_wildcard_bind: false,
                transport: None,
                baud: None,
                display: None,
                watch: Some(root_bg.clone()),
            },
            &adapter,
            &root_bg,
        )
    });

    // Wait for `is dev --qr` to print its live `ironside-dev://` banner while the child is alive.
    let mut uri_str = None;
    for _ in 0..100 {
        let text = String::from_utf8_lossy(&out_buf.lock().unwrap()).to_string();
        if let Some(line) = text.lines().find(|l| l.contains("ironside-dev://"))
            && let Some(idx) = line.find("ironside-dev://")
        {
            uri_str = Some(line[idx..].trim().to_string());
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let uri_str = uri_str.expect("relay printed ironside-dev:// URI while child is running");
    let parsed = PreviewUri::parse(&uri_str).expect("parse live relay URI");

    // Connect a real mobile PreviewClient over TCP while the child app is running.
    let mut client = PreviewClient::connect(PreviewClientConfig {
        addr: format!("{}:{}", parsed.host, parsed.port),
        token: parsed.token,
        viewport: ViewportMetrics::default(),
        asset_cache_capacity: 16,
    })
    .expect("connect mobile preview client");

    // First live frame (skipping initial Rebuilding notice if present) must be non-empty.
    let mut got_initial = false;
    for _ in 0..5 {
        match client.recv_next().expect("recv message from live relay") {
            PreviewHostMsg::Rebuilding { .. } => continue,
            PreviewHostMsg::Frame { scene, .. } => {
                assert!(
                    !scene.draw_calls.is_empty(),
                    "live frame must carry non-empty RenderScene"
                );
                let has_initial_text = scene
                    .draw_calls
                    .iter()
                    .any(|dc| matches!(dc, DrawCall::Text { text, .. } if text == "live-initial"));
                assert!(has_initial_text, "expected live-initial scene text");
                got_initial = true;
                break;
            }
            other => panic!("unexpected preview message: {other:?}"),
        }
    }
    assert!(got_initial, "did not receive live initial frame");

    // Send a remote touch input event while the child process is still running.
    client
        .send_inputs(&[PreviewInputEvent::Pointer {
            pointer_id: 1,
            kind: PreviewPointerKind::Down,
            position: Point::new(40.0, 40.0),
        }])
        .expect("send remote pointer input");

    // Expect second frame reflecting the processed input event.
    match client.recv_next().expect("recv post-input live frame") {
        PreviewHostMsg::Frame {
            kernel_revision,
            scene,
            ..
        } => {
            assert_eq!(kernel_revision, 2);
            let has_clicked = scene
                .draw_calls
                .iter()
                .any(|dc| matches!(dc, DrawCall::Text { text, .. } if text == "live-clicked-1"));
            assert!(has_clicked, "expected live-clicked-1 after remote input");
        }
        other => panic!("expected updated Frame after input, got {other:?}"),
    }

    let exit_code = dev_thread.join().expect("dev loop finished cleanly");
    assert_eq!(exit_code, EXIT_OK);
    assert_eq!(received_inputs.load(Ordering::SeqCst), 1);

    let _ = std::fs::remove_dir_all(&root);
}
