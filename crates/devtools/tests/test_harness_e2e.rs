//! End-to-end integration suite for ADR-0037 Ticket 04: semantic-first headless UI
//! `TestHarness` and deterministic trace record/replay.

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, Actor, ActorSelector,
    ApprovalDecision, CapabilityPolicy, CapabilityRule, DispatchOutcome, Revision,
};
use ironside_core::component::{
    BuildContext, Clipboard, Component, Event, EventPropagation, GestureKind, Key, Modifiers,
    PointerEventKind, ScrollDelta, WidgetNode, WidgetSemantics,
};
use ironside_core::geometry::{Insets, Point, Size};
use ironside_core::os_capabilities::{
    FilePickerRequest, MemoryOsCapabilities, OsCapabilityHost, OsNotificationRequest, OsPermission,
    PermissionRequest, PermissionStatus, PickedItem, SecureStorageEntry, SecureStorageKey,
    ShareRequest, ShareResult,
};
use ironside_core::scene::DrawCall;
use ironside_core::semantic::{
    ActionBinding, SemanticKey, SemanticNodeDraft, SemanticRole, SemanticTree, SemanticTreeBuilder,
    SemanticTreeError,
};
use ironside_core::style::{
    Border, BorderStyle, Color, FlexDirection, FlexLayout, LayoutMode, Overflow, Style,
    StyleTransition, TransitionEasing,
};
use ironside_core::text::TextEditor;
use ironside_devtools::{
    HarnessConfig, Locator, TestHarness, TraceAction, UI_TRACE_FORMAT_VERSION, UiInteractionTrace,
};
use ironside_engine::runtime::{DisplayRefreshRate, MemoryClipboard, SpringConfig};
use ironside_kernel::{KernelApp, KernelAppMetadata, KernelConfig};
use ironside_reactivity::{Signal, signal};
use ironside_widget::{ACTION_PRESS, ACTION_SET_VALUE, Button, Checkbox, TextInput};
use serde_json::{Value, json};

static TEMP_TRACE_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_trace_path(name: &str) -> PathBuf {
    let seq = TEMP_TRACE_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("ironside-harness-e2e-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp trace dir");
    dir.join(format!("{name}.json"))
}

// ===========================================================================
// Fixture 1: Rich interactive pure-Component app (TextInput + Button + Checkbox
//            + scrollable list + double-click / drag / pinch canvas)
// ===========================================================================

#[derive(Clone, Default)]
struct PlaygroundTelemetry {
    double_clicks: usize,
    drag_moves: usize,
    drag_completed: bool,
    last_pinch_scale: Option<f32>,
    button_clicks: usize,
}

#[derive(Clone)]
struct PlaygroundState {
    editor: Signal<TextEditor>,
    checked: Signal<bool>,
    submitted: Signal<String>,
    clipboard: Arc<MemoryClipboard>,
    telemetry: Rc<RefCell<PlaygroundTelemetry>>,
}

impl PlaygroundState {
    fn new(clipboard: Arc<MemoryClipboard>) -> Self {
        Self {
            editor: signal(TextEditor::new()),
            checked: signal(false),
            submitted: signal(String::new()),
            clipboard,
            telemetry: Rc::new(RefCell::new(PlaygroundTelemetry::default())),
        }
    }
}

struct InteractiveCanvas {
    telemetry: Rc<RefCell<PlaygroundTelemetry>>,
}

impl Component for InteractiveCanvas {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        ctx.set_focusable(true);
        let tel = Rc::clone(&self.telemetry);
        ctx.on_event(move |event| match event {
            Event::Pointer(p) => match p.kind {
                PointerEventKind::Down if p.click_count >= 2 => {
                    tel.borrow_mut().double_clicks += 1;
                    EventPropagation::Stop
                }
                PointerEventKind::Move => {
                    tel.borrow_mut().drag_moves += 1;
                    EventPropagation::Stop
                }
                PointerEventKind::Up => {
                    let mut t = tel.borrow_mut();
                    if t.drag_moves > 0 {
                        t.drag_completed = true;
                    }
                    EventPropagation::Stop
                }
                _ => EventPropagation::Continue,
            },
            Event::Gesture(g) => {
                if let GestureKind::Pinch { scale, .. } = g.kind {
                    tel.borrow_mut().last_pinch_scale = Some(scale);
                    EventPropagation::Stop
                } else {
                    EventPropagation::Continue
                }
            }
            _ => EventPropagation::Continue,
        });

        WidgetNode::container(vec![WidgetNode::text("Interactive Canvas")])
            .with_style(Style {
                width: Some(260.0),
                height: Some(80.0),
                background_color: Some(Color::rgb(32, 48, 72)),
                border: Some(Border {
                    width: 1.0,
                    color: Color::rgb(90, 140, 210),
                    style: BorderStyle::Solid,
                }),
                ..Style::empty()
            })
            .semantics(
                WidgetSemantics::new(
                    SemanticKey::new("play/canvas").expect("valid key"),
                    SemanticRole::Region,
                )
                .with_label("Canvas"),
            )
    }
}

struct PlaygroundApp {
    state: PlaygroundState,
}

impl Component for PlaygroundApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let submitted_text = self.state.submitted.get();
        let checked_val = self.state.checked.get();
        let editor_for_submit = self.state.editor.clone();
        let submitted_for_btn = self.state.submitted.clone();
        let tel_for_btn = Rc::clone(&self.state.telemetry);

        let input = TextInput::new(self.state.editor.clone())
            .semantic_key(SemanticKey::new("play/input").expect("valid key"))
            .label("Search Query")
            .placeholder("Type here...")
            .width(260.0)
            .clipboard(Arc::clone(&self.state.clipboard) as Arc<dyn Clipboard>);

        let submit_btn = Button::new("Submit")
            .semantic_key(SemanticKey::new("play/submit").expect("valid key"))
            .on_click(move || {
                tel_for_btn.borrow_mut().button_clicks += 1;
                let text = editor_for_submit.with(|e| e.text.clone());
                submitted_for_btn.set(text);
            });

        let agree_cb = Checkbox::new("Accept Terms", self.state.checked.clone());

        let scroll_items: Vec<WidgetNode> = (0..12)
            .map(|i| {
                WidgetNode::container(vec![WidgetNode::text(format!("Row #{i}"))])
                    .with_style(Style {
                        height: Some(36.0),
                        background_color: Some(Color::rgb(28, 32, 40)),
                        ..Style::empty()
                    })
                    .semantics(
                        WidgetSemantics::new(
                            SemanticKey::new(format!("play/row/{i}")).expect("valid key"),
                            SemanticRole::ListItem,
                        )
                        .with_label(format!("Row #{i}")),
                    )
            })
            .collect();

        let scroll_list = WidgetNode::container(scroll_items)
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Column,
                    gap: 4.0,
                    ..FlexLayout::default()
                })),
                width: Some(260.0),
                height: Some(120.0),
                overflow: Some(Overflow::Scroll),
                background_color: Some(Color::rgb(18, 22, 28)),
                ..Style::empty()
            })
            .semantics(
                WidgetSemantics::new(
                    SemanticKey::new("play/list").expect("valid key"),
                    SemanticRole::List,
                )
                .with_label("Item List"),
            );

        let status = WidgetNode::text(format!(
            "Submitted: {submitted_text} | Checked: {checked_val}"
        ))
        .semantics(
            WidgetSemantics::new(
                SemanticKey::new("play/status").expect("valid key"),
                SemanticRole::Status,
            )
            .with_label("Status")
            .with_value(format!("{submitted_text}|{checked_val}")),
        );

        WidgetNode::container(vec![
            WidgetNode::component(input),
            WidgetNode::component(submit_btn),
            WidgetNode::component(agree_cb),
            WidgetNode::component(InteractiveCanvas {
                telemetry: Rc::clone(&self.state.telemetry),
            }),
            scroll_list,
            status,
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 8.0,
                ..FlexLayout::default()
            })),
            padding: Some(Insets::all(12.0)),
            background_color: Some(Color::rgb(14, 17, 23)),
            ..Style::empty()
        })
    }
}

#[test]
fn e2e_semantic_locators_inputs_clipboard_and_cjk_ime() {
    let clipboard = Arc::new(MemoryClipboard::new());
    let state = PlaygroundState::new(Arc::clone(&clipboard));
    let mut harness = TestHarness::mount_with_config(
        PlaygroundApp {
            state: state.clone(),
        },
        HarnessConfig::desktop(640.0, 520.0).with_clipboard(Arc::clone(&clipboard)),
    );

    // 1. Semantic-first locators: by SemanticKey, SemanticRole, and label.
    let input_by_key = harness
        .find_by_key("play/input")
        .expect("find input by key");
    assert_eq!(input_by_key.role, Some(SemanticRole::TextInput));
    assert_eq!(input_by_key.label.as_deref(), Some("Search Query"));
    assert!(input_by_key.bounds.width > 100.0 && input_by_key.bounds.height > 10.0);

    let buttons = harness.find_by_role(SemanticRole::Button);
    assert_eq!(buttons.len(), 1);
    assert_eq!(
        buttons[0].semantic_key.as_ref().map(SemanticKey::as_str),
        Some("play/submit")
    );

    let by_label = harness
        .find_first_by_label("Submit")
        .expect("find Submit button by label");
    assert_eq!(by_label.widget_id, buttons[0].widget_id);

    let input_geom = harness
        .geometry_of("play/input")
        .expect("computed geometry for input");
    assert_eq!(input_geom, input_by_key.geometry);

    // 2. Click input, type ASCII, paste via virtual MemoryClipboard shortcut.
    harness.click("play/input").expect("click input");
    harness.assert_focused_key("play/input");
    harness.type_text("Hi ").expect("type ASCII");

    harness.set_clipboard_text("Ironside ");
    let paste_mods = Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    };
    harness
        .press_key(Key::Character("v".into()), paste_mods)
        .expect("paste from MemoryClipboard");
    assert_eq!(state.editor.with(|e| e.text.clone()), "Hi Ironside ");

    // 3. Full Chinese IME composition: Preedit -> snapshot -> Cancel -> Compose (Preedit + Commit).
    harness
        .ime_preedit("nihao", Some((0, 5)))
        .expect("IME preedit");
    let snap_preedit = harness
        .ime_snapshot()
        .expect("ImeSnapshot while TextInput focused");
    assert_eq!(snap_preedit.composing_text(), Some("nihao"));

    harness.ime_cancel().expect("IME cancel");
    let snap_cancelled = harness.ime_snapshot().expect("ImeSnapshot after cancel");
    assert_eq!(snap_cancelled.composing_text(), None);
    assert_eq!(state.editor.with(|e| e.text.clone()), "Hi Ironside ");

    harness
        .ime_compose("shijie", "世界")
        .expect("IME compose CJK");
    assert_eq!(state.editor.with(|e| e.text.clone()), "Hi Ironside 世界");
    let snap_committed = harness.ime_snapshot().expect("ImeSnapshot after commit");
    assert_eq!(snap_committed.composing_text(), None);
    assert!(snap_committed.full_text().contains("世界"));

    // 4. Click Submit button by label and Checkbox by label.
    harness
        .click(Locator::label("Submit"))
        .expect("click Submit");
    assert_eq!(state.submitted.get(), "Hi Ironside 世界");
    assert_eq!(state.telemetry.borrow().button_clicks, 1);

    harness
        .click(Locator::label("Accept Terms"))
        .expect("toggle checkbox");
    assert!(state.checked.get());

    // 5. Double-click, drag, pinch on InteractiveCanvas, and wheel scroll on Scroll container.
    harness
        .double_click("play/canvas")
        .expect("double click canvas");
    assert_eq!(state.telemetry.borrow().double_clicks, 1);

    let canvas = harness.find_by_key("play/canvas").expect("canvas handle");
    let drag_from = Point::new(canvas.bounds.x + 12.0, canvas.center.y);
    let drag_to = Point::new(canvas.bounds.x + 180.0, canvas.center.y);
    harness
        .drag(drag_from, drag_to, 5)
        .expect("drag across canvas");
    assert!(state.telemetry.borrow().drag_moves >= 5);
    assert!(state.telemetry.borrow().drag_completed);

    harness.pinch("play/canvas", 0.35).expect("pinch canvas");
    let scale = state
        .telemetry
        .borrow()
        .last_pinch_scale
        .expect("pinch scale recorded");
    assert!((scale - 1.35).abs() < 1e-4);

    let row0_before = harness.find_by_key("play/row/0").expect("row 0 before");
    let list_handle = harness.find_by_key("play/list").expect("list handle");
    let scrolled = harness
        .scroll("play/list", ScrollDelta::Pixels(0.0, 96.0))
        .expect("scroll list");
    assert!(scrolled);
    assert!(harness.scroll_offset(list_handle.widget_id).y > 0.0);
    let row0_after = harness.find_by_key("play/row/0").expect("row 0 after");
    assert!(
        row0_after.bounds.y < row0_before.bounds.y,
        "viewport bounds must reflect ancestor scroll offset"
    );

    // 6. Offline RGBA framebuffer, custom renderer hook, and Terminal CellBuffer assertions.
    harness.assert_rendered_non_empty();
    let mem_frame = harness.render_memory_rgba();
    assert_eq!(mem_frame.width, 640);
    assert_eq!(mem_frame.height, 520);
    assert!(mem_frame.pixel(16, 16).is_some());

    let custom_draw_calls = harness.render_with(|scene, vp, scale| {
        assert_eq!(vp, Size::new(640.0, 520.0));
        assert!((scale - 1.0).abs() <= f32::EPSILON);
        scene.draw_calls.len()
    });
    assert!(custom_draw_calls > 0);

    let term = harness.render_terminal();
    assert!(term.contains_text("Submitted: Hi Ironside"));
    assert!(!term.ansi.is_empty());
}

// ===========================================================================
// Fixture 2: Virtual monotonic clock, transitions, reduced-motion, and idle
// ===========================================================================

struct AnimatedBoxApp {
    expanded: Signal<bool>,
    editor: Signal<TextEditor>,
}

impl Component for AnimatedBoxApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let expanded = self.expanded.get();
        let expanded_sig = self.expanded.clone();
        let toggle = Button::new("Toggle")
            .semantic_key(SemanticKey::new("anim/toggle").expect("valid key"))
            .on_click(move || {
                expanded_sig.set(!expanded_sig.get());
            });

        let panel = WidgetNode::container(vec![WidgetNode::text(if expanded {
            "Expanded"
        } else {
            "Collapsed"
        })])
        .with_style(Style {
            width: Some(200.0),
            height: Some(60.0),
            opacity: Some(if expanded { 1.0 } else { 0.25 }),
            background_color: Some(if expanded {
                Color::rgb(40, 180, 120)
            } else {
                Color::rgb(50, 60, 80)
            }),
            transition: Some(StyleTransition {
                duration_ms: 240,
                easing: TransitionEasing::EaseInOut,
            }),
            ..Style::empty()
        })
        .semantics(
            WidgetSemantics::new(
                SemanticKey::new("anim/panel").expect("valid key"),
                SemanticRole::Region,
            )
            .with_label("Animated Panel"),
        );

        let input = TextInput::new(self.editor.clone())
            .semantic_key(SemanticKey::new("anim/input").expect("valid key"))
            .label("Input");

        WidgetNode::container(vec![
            WidgetNode::component(toggle),
            panel,
            WidgetNode::component(input),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 8.0,
                ..FlexLayout::default()
            })),
            padding: Some(Insets::all(10.0)),
            ..Style::empty()
        })
    }
}

#[test]
fn e2e_virtual_clock_transitions_reduced_motion_and_idle() {
    let expanded = signal(false);
    let editor = signal(TextEditor::new());
    let mut harness = TestHarness::mount_with_config(
        AnimatedBoxApp {
            expanded: expanded.clone(),
            editor,
        },
        HarnessConfig::desktop(480.0, 320.0),
    );
    harness.set_display_refresh_rate(DisplayRefreshRate::Hz120);

    // Static initial screen must be completely idle (zero busy-loop wakeups).
    assert_eq!(harness.next_deadline(), None);
    let initial_idle = harness.run_until_idle(16);
    assert!(initial_idle.settled);
    assert_eq!(initial_idle.steps, 0);

    // Schedule a virtual timer + trigger a declarative style transition + a spring transition.
    let timer_fired = Rc::new(RefCell::new(false));
    let timer_flag = Rc::clone(&timer_fired);
    harness
        .runtime_mut()
        .schedule_timer(Duration::from_millis(120), move || {
            *timer_flag.borrow_mut() = true;
        });

    let panel_id = harness.find_by_key("anim/panel").expect("panel").widget_id;
    harness.click("anim/toggle").expect("toggle panel");
    harness.runtime_mut().start_spring_transition(
        panel_id,
        "offset_x",
        0.0,
        100.0,
        SpringConfig::snappy(),
    );

    assert!(harness.runtime().has_active_transitions());
    assert!(harness.next_deadline().is_some());

    // Mid-way step: timer not yet fired at 60ms, spring mid-flight.
    harness.advance(Duration::from_millis(60));
    assert!(!*timer_fired.borrow());
    let mid_spring = harness
        .runtime()
        .sample_scalar_transition(panel_id, "offset_x")
        .expect("spring mid-flight");
    assert!(mid_spring > 0.0 && mid_spring < 100.0);

    // Advance past 120ms timer.
    harness.advance_to(Duration::from_millis(130));
    assert!(*timer_fired.borrow());

    // Run until all animations and timers settle completely.
    let full_motion_report = harness.run_until_idle(500);
    assert!(full_motion_report.settled);
    assert!(full_motion_report.steps > 0);
    assert_eq!(harness.next_deadline(), None);
    assert!(!harness.runtime().has_active_transitions());

    // Focus TextInput (activates infinite caret blink), start a new transition, and verify
    // `run_until_transitions_idle` settles cleanly while caret blink remains active.
    harness.click("anim/input").expect("focus input");
    harness.runtime_mut().start_spring_transition(
        panel_id,
        "offset_y",
        0.0,
        48.0,
        SpringConfig::gentle(),
    );
    assert!(harness.runtime().has_active_transitions());
    let trans_idle = harness.run_until_transitions_idle(500);
    assert!(trans_idle.settled);
    assert!(!harness.runtime().has_active_transitions());

    // Enable prefers-reduced-motion: declarative transitions settle far faster / immediately.
    harness.set_reduced_motion(true);
    let before_rm = harness.now();
    harness
        .click("anim/toggle")
        .expect("toggle under reduced motion");
    let rm_report = harness.run_until_transitions_idle(100);
    assert!(rm_report.settled);
    assert!(
        harness.now().saturating_sub(before_rm) <= Duration::from_millis(100),
        "reduced motion must degrade long transitions promptly"
    );
}

// ===========================================================================
// Fixture 3: MemoryOsCapabilities shared double driving real component logic
// ===========================================================================

struct OsActionApp {
    os: Arc<MemoryOsCapabilities>,
    status: Signal<String>,
}

impl Component for OsActionApp {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let status_text = self.status.get();
        let os_notify = Arc::clone(&self.os);
        let status_notify = self.status.clone();
        let notify_btn = Button::new("Send Alert")
            .semantic_key(SemanticKey::new("os/notify_btn").expect("valid key"))
            .on_click(move || {
                let perm = os_notify
                    .permission_request(&PermissionRequest::new(OsPermission::Notifications))
                    .expect("permission_request");
                if perm == PermissionStatus::Granted {
                    let receipt = os_notify
                        .notification_send(&OsNotificationRequest::new(
                            "Build Green",
                            "Headless CI passed",
                        ))
                        .expect("notification_send");
                    let _ = os_notify.secure_storage_set(&SecureStorageEntry::from_utf8(
                        "ci",
                        "last_receipt",
                        &receipt.id,
                    ));
                    status_notify.set(format!("Notified: {}", receipt.id));
                } else {
                    status_notify.set("Denied".to_string());
                }
            });

        let os_share = Arc::clone(&self.os);
        let status_share = self.status.clone();
        let share_btn = Button::new("Pick & Share")
            .semantic_key(SemanticKey::new("os/share_btn").expect("valid key"))
            .on_click(move || {
                let items = os_share
                    .pick_files(&FilePickerRequest::default())
                    .expect("pick_files");
                let first_name = items
                    .first()
                    .and_then(|i| i.display_name.clone())
                    .unwrap_or_else(|| "none".into());
                let res = os_share
                    .share(&ShareRequest {
                        title: Some("Report".into()),
                        text: Some(format!("Attached {first_name}")),
                        ..ShareRequest::default()
                    })
                    .expect("share");
                status_share.set(format!("Shared:{first_name}:{}", res.completed));
            });

        WidgetNode::container(vec![
            WidgetNode::component(notify_btn),
            WidgetNode::component(share_btn),
            WidgetNode::text(status_text.clone()).semantics(
                WidgetSemantics::new(
                    SemanticKey::new("os/status").expect("valid key"),
                    SemanticRole::Status,
                )
                .with_label("OS Status")
                .with_value(status_text),
            ),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 8.0,
                ..FlexLayout::default()
            })),
            padding: Some(Insets::all(12.0)),
            ..Style::empty()
        })
    }
}

#[test]
fn e2e_memory_os_capabilities_double_drives_real_component() {
    let os = Arc::new(MemoryOsCapabilities::new());
    os.set_permission_request_outcome(OsPermission::Notifications, Ok(PermissionStatus::Granted));
    os.set_pick_files_outcome(Ok(vec![PickedItem {
        path_or_uri: "file:///tmp/trace.json".into(),
        display_name: Some("trace.json".into()),
        mime_type: Some("application/json".into()),
        size_bytes: Some(512),
    }]));
    os.set_share_outcome(Ok(ShareResult {
        completed: true,
        target_activity: Some("airdrop".into()),
    }));

    let status = signal("Idle".to_string());
    let mut harness = TestHarness::mount_with_config(
        OsActionApp {
            os: Arc::clone(&os),
            status: status.clone(),
        },
        HarnessConfig::desktop(480.0, 260.0).with_os_capabilities(Arc::clone(&os)),
    );

    harness.click("os/notify_btn").expect("click notify");
    assert!(status.get().starts_with("Notified: "));
    assert_eq!(harness.os_capabilities().sent_notifications().len(), 1);
    let stored = harness
        .os_capabilities()
        .secure_storage_get(&SecureStorageKey::new("ci", "last_receipt"))
        .expect("read secure storage");
    assert!(stored.is_some());

    harness.click("os/share_btn").expect("click share");
    harness.assert_semantic_value("os/status", "Shared:trace.json:true");
    assert_eq!(harness.os_capabilities().shared_requests().len(), 1);
    assert!(harness.os_capabilities().invocation_count() >= 5);
    harness.assert_terminal_contains("Shared:trace.json:true");
}

// ===========================================================================
// Fixture 4: Headless KernelApp with Approval + EditLease + ActionLog + A11y
// ===========================================================================

#[derive(Default)]
struct TaskKernelApp {
    tasks: Vec<String>,
}

impl KernelApp for TaskKernelApp {
    fn metadata(&self) -> KernelAppMetadata {
        KernelAppMetadata::new("task-board", "Task Board", "1.0.0")
    }

    fn actions(&self) -> Vec<ActionDescriptor> {
        vec![
            ActionDescriptor::new(
                "task.add",
                "Add Task",
                "Appends a new task item",
                ActionRisk::Write,
                json!({
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"]
                }),
            ),
            ActionDescriptor::new(
                "task.purge_all",
                "Purge All Tasks",
                "Destructively deletes all tasks (requires approval)",
                ActionRisk::Destructive,
                json!({ "type": "object" }),
            ),
        ]
    }

    fn execute(&mut self, request: &ActionRequest) -> Result<Value, ActionError> {
        match request.action.as_str() {
            "task.add" => {
                let text = request
                    .params
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| ActionError::InvalidParams {
                        reason: "non-empty `text` required".into(),
                    })?;
                self.tasks.push(text.to_string());
                Ok(json!({ "count": self.tasks.len() }))
            }
            "task.purge_all" => {
                let removed = self.tasks.len();
                self.tasks.clear();
                Ok(json!({ "removed": removed }))
            }
            other => Err(ActionError::UnknownAction {
                action: other.to_string(),
            }),
        }
    }

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
        let mut builder = SemanticTreeBuilder::new();
        let root = builder.set_root(
            SemanticNodeDraft::new(SemanticKey::new("tasks/root")?, SemanticRole::Document)
                .with_label("Task Board"),
        )?;
        builder.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("tasks/input")?, SemanticRole::TextInput)
                .with_label("New Task")
                .with_action(
                    ActionBinding::new("task.add")
                        .with_trigger("submit")
                        .with_default_params(json!({ "text": "" })),
                ),
        )?;
        builder.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("tasks/purge_btn")?, SemanticRole::Button)
                .with_label("Purge All")
                .with_action(ActionBinding::new("task.purge_all").with_trigger("press")),
        )?;
        builder.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("tasks/count")?, SemanticRole::Status)
                .with_label("Task Count")
                .with_value(self.tasks.len().to_string()),
        )?;
        let list = builder.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("tasks/list")?, SemanticRole::List)
                .with_label("Tasks"),
        )?;
        for (idx, task) in self.tasks.iter().enumerate() {
            builder.add_child(
                list,
                SemanticNodeDraft::new(
                    SemanticKey::new(format!("tasks/item/{idx}"))?,
                    SemanticRole::ListItem,
                )
                .with_label(task.clone())
                .with_value(task.clone()),
            )?;
        }
        builder.build()
    }
}

fn kernel_config_with_destructive_approval() -> KernelConfig {
    let policy = CapabilityPolicy::default()
        .with_rule(
            CapabilityRule::require_approval(ActorSelector::Any)
                .with_action_pattern("task.purge_all"),
        )
        .with_rule(CapabilityRule::allow(ActorSelector::Any));
    KernelConfig {
        policy,
        ..KernelConfig::default()
    }
}

#[test]
fn e2e_joint_kernel_app_approvals_leases_a11y_and_renderers() {
    let mut harness = TestHarness::mount_kernel_app(
        TaskKernelApp::default(),
        kernel_config_with_destructive_approval(),
        HarnessConfig::desktop(720.0, 480.0),
    )
    .expect("mount KernelApp");

    harness.assert_revision(Revision::initial());
    let initial_frame = harness.render_memory_rgba();
    assert!(initial_frame.non_zero_pixel_count() > 0);

    // 1. Focus input via SemanticKey -> verify EditLease acquired and focus reflected in A11y.
    harness.click("tasks/input").expect("click semantic input");
    harness.assert_focused_key("tasks/input");
    assert_eq!(harness.active_leases().len(), 1);
    assert_eq!(harness.active_leases()[0].target.as_str(), "tasks/input");

    let a11y_focused = harness.a11y_snapshot().expect("a11y snapshot");
    assert!(a11y_focused.focus_id.is_some());
    assert!(
        a11y_focused
            .nodes
            .iter()
            .any(|n| { n.semantic_key.as_ref().map(SemanticKey::as_str) == Some("tasks/input") })
    );

    // 2. Type English + CJK IME compose + Enter -> executes `task.add` through AgentKernel.
    harness.type_text("Ship ").expect("type ASCII");
    harness.ime_compose("ceshi", "测试").expect("CJK IME");
    harness
        .press_key(Key::Enter, Modifiers::default())
        .expect("submit task");
    harness.sync_kernel().expect("sync kernel");

    harness.assert_revision(Revision::new(1));
    harness.assert_semantic_value("tasks/count", "1");
    harness.assert_semantic_value("tasks/item/0", "Ship 测试");

    let log_after_add = harness.action_log().expect("action log");
    assert_eq!(log_after_add.len(), 1);
    assert_eq!(log_after_add[0].action, "task.add");

    // 3. Offline renderers jointly reflect the updated task item.
    let updated_frame = harness.render_memory_rgba();
    assert_ne!(
        updated_frame.fnv1a_hash(),
        initial_frame.fnv1a_hash(),
        "RGBA framebuffer must change after adding a task"
    );
    let rendered_texts = harness.rendered_texts();
    assert!(rendered_texts.iter().any(|t| t.contains("Ship 测试")));
    harness.assert_terminal_contains("Ship 测试");

    let has_text_draw_calls = harness.render_with(|scene, _, _| {
        scene
            .draw_calls
            .iter()
            .any(|dc| matches!(dc, DrawCall::Text { text, .. } if text.contains("Ship 测试")))
    });
    assert!(has_text_draw_calls);

    // 4. While human still holds EditLease on `tasks/input`, Agent destructive action is blocked
    //    with `LeaseConflict`; moving focus away releases the lease and lets the action reach
    //    `PendingApproval`.
    let conflict = harness.dispatch_kernel_action(ActionRequest::new(
        Actor::agent("assistant-1"),
        "task.purge_all",
        json!({}),
    ));
    assert!(matches!(
        conflict,
        Err(ironside_devtools::HarnessError::Kernel(
            ActionError::LeaseConflict { .. }
        ))
    ));

    harness
        .press_key(Key::Tab, Modifiers::default())
        .expect("Tab moves focus off input and releases EditLease");
    harness.assert_focused_key("tasks/purge_btn");
    assert!(harness.active_leases().is_empty());

    let outcome = harness
        .dispatch_kernel_action(ActionRequest::new(
            Actor::agent("assistant-1"),
            "task.purge_all",
            json!({}),
        ))
        .expect("dispatch destructive action after releasing lease");
    let approval_id = match outcome {
        DispatchOutcome::PendingApproval(record) => record.id,
        other => panic!("expected PendingApproval, got {other:?}"),
    };
    harness.assert_pending_approvals(1);
    harness.assert_semantic_value("tasks/count", "1");

    let a11y_pending = harness.a11y_tree().expect("a11y tree with approval");
    assert!(a11y_pending.nodes.len() > a11y_focused.nodes.len());

    // 5. Approve -> executes destructive action, clears approval, advances Revision & ActionLog.
    harness
        .decide_approval(
            approval_id,
            Actor::human("reviewer"),
            ApprovalDecision::Approve {
                reason: Some("verified by reviewer".into()),
            },
        )
        .expect("approve purge");
    harness.assert_pending_approvals(0);
    harness.assert_revision(Revision::new(2));
    harness.assert_semantic_value("tasks/count", "0");

    let final_log = harness.action_log().expect("final action log");
    assert!(final_log.iter().any(|e| e.action == "task.purge_all"));

    // 6. Native Terminal mode (1.0 = 1 cell) end-to-end verification in a compact 80x24 CellBuffer.
    let mut tui = TestHarness::mount_kernel_app(
        TaskKernelApp::default(),
        kernel_config_with_destructive_approval(),
        HarnessConfig::terminal(80, 24),
    )
    .expect("mount KernelApp in terminal mode");
    tui.click("tasks/input").expect("focus input in TUI");
    tui.ime_compose("zhongduan", "终端任务")
        .expect("CJK IME in TUI");
    tui.press_key(Key::Enter, Modifiers::default())
        .expect("submit in TUI");
    tui.sync_kernel().expect("sync TUI kernel");
    let tui_frame = tui.render_terminal();
    assert_eq!(tui_frame.buffer.width(), 80);
    assert_eq!(tui_frame.buffer.height(), 24);
    assert!(tui_frame.contains_text("终端任务"));
    assert!(!tui_frame.ansi.is_empty());
}

// ===========================================================================
// Fixture 5: Component + WidgetSurfaceApp bidirectional AgentKernel bridge
// ===========================================================================

struct CounterComponent {
    count: Signal<i32>,
}

impl Component for CounterComponent {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let current = self.count.get();
        let count_sig = self.count.clone();
        let inc = Button::new("Increment")
            .semantic_key(SemanticKey::new("counter/inc").expect("valid key"))
            .on_click(move || {
                count_sig.set(count_sig.get() + 1);
            });
        WidgetNode::container(vec![
            WidgetNode::component(inc),
            WidgetNode::text(format!("Count: {current}")).semantics(
                WidgetSemantics::new(
                    SemanticKey::new("counter/value").expect("valid key"),
                    SemanticRole::Status,
                )
                .with_label("Count")
                .with_value(current.to_string()),
            ),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 8.0,
                ..FlexLayout::default()
            })),
            padding: Some(Insets::all(10.0)),
            ..Style::empty()
        })
    }
}

#[test]
fn e2e_widget_surface_app_bidirectional_sync_with_agent_kernel() {
    let count = signal(0);
    let kernel_cfg = KernelConfig {
        policy: CapabilityPolicy::default().with_rule(CapabilityRule::allow(ActorSelector::Any)),
        ..KernelConfig::default()
    };
    let mut harness = TestHarness::mount_component_with_kernel(
        CounterComponent {
            count: count.clone(),
        },
        kernel_cfg,
        HarnessConfig::desktop(420.0, 240.0).with_root_key(
            SemanticKey::new("counter/root").expect("valid key"),
            "Counter",
        ),
    )
    .expect("mount component with WidgetSurfaceApp");

    // Human clicks button -> projected SemanticTree automatically syncs into AgentKernel.
    harness.assert_semantic_value("counter/value", "0");
    harness.click("counter/inc").expect("human click inc");
    harness.assert_semantic_value("counter/value", "1");
    assert!(harness.revision().is_some_and(|r| r.value() >= 1));

    // AI Agent dispatches widget.press & widget.set_value -> UI drains queue and applies them.
    harness
        .dispatch_kernel_action(
            ActionRequest::new(Actor::agent("copilot"), ACTION_PRESS, json!({}))
                .with_target(SemanticKey::new("counter/inc").expect("valid key")),
        )
        .expect("agent press");
    harness
        .dispatch_kernel_action(
            ActionRequest::new(
                Actor::agent("copilot"),
                ACTION_SET_VALUE,
                json!({ "value": "42" }),
            )
            .with_target(SemanticKey::new("counter/value").expect("valid key")),
        )
        .expect("agent set_value");

    let commands = harness.drain_widget_actions();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].action, ACTION_PRESS);
    assert_eq!(commands[1].action, ACTION_SET_VALUE);

    // Apply drained Agent command to reactive state and sync back to Kernel.
    if let Some(v) = commands[1]
        .params
        .get("value")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i32>().ok())
    {
        count.set(v);
    }
    harness.sync_kernel().expect("sync updated component state");
    harness.assert_semantic_value("counter/value", "42");
    harness.assert_terminal_contains("Count: 42");
}

// ===========================================================================
// Fixture 6: Deterministic Trace Record, Disk Persistence & One-Call Replay
// ===========================================================================

#[test]
fn e2e_deterministic_trace_serialization_and_headless_replay() {
    // Part A: Pure-Component rich interaction trace record -> save -> replay -> exact digest match.
    let cb_a = Arc::new(MemoryClipboard::new());
    let state_a = PlaygroundState::new(Arc::clone(&cb_a));
    let mut harness_a = TestHarness::mount_with_config(
        PlaygroundApp {
            state: state_a.clone(),
        },
        HarnessConfig::desktop(640.0, 480.0).with_clipboard(cb_a),
    );

    harness_a.set_display_refresh_rate(DisplayRefreshRate::Hz120);
    harness_a.click("play/input").expect("click input");
    harness_a.type_text("Alpha ").expect("type text");
    harness_a
        .ime_preedit("linshi", Some((0, 6)))
        .expect("preedit");
    harness_a.ime_cancel().expect("cancel preedit");
    harness_a
        .ime_compose("zhongwen", "中文")
        .expect("commit CJK");
    harness_a.advance(Duration::from_millis(45));
    harness_a
        .click(Locator::label("Submit"))
        .expect("click submit");
    harness_a
        .click(Locator::label("Accept Terms"))
        .expect("toggle terms");
    harness_a.double_click("play/canvas").expect("double click");
    harness_a
        .drag_between("play/canvas", "play/submit", 4)
        .expect("drag between");
    harness_a
        .scroll("play/list", ScrollDelta::Pixels(0.0, 64.0))
        .expect("scroll list");
    harness_a.pinch("play/canvas", 0.2).expect("pinch");
    harness_a.resize(Size::new(700.0, 500.0));
    harness_a.advance(Duration::from_millis(30));

    let trace_path = temp_trace_path("playground_replay");
    harness_a.save_trace(&trace_path).expect("save trace file");
    let trace_json = harness_a.export_trace_json().expect("export json");

    let parsed = UiInteractionTrace::from_json(&trace_json).expect("parse trace json");
    assert_eq!(parsed.version, UI_TRACE_FORMAT_VERSION);
    assert!(
        parsed
            .actions
            .iter()
            .any(|a| matches!(a, TraceAction::ImeCommit { text } if text == "中文"))
    );

    // Replay from disk into fresh harness_b and from JSON into fresh harness_c.
    let cb_b = Arc::new(MemoryClipboard::new());
    let state_b = PlaygroundState::new(Arc::clone(&cb_b));
    let mut harness_b = TestHarness::mount_with_config(
        PlaygroundApp {
            state: state_b.clone(),
        },
        HarnessConfig::desktop(640.0, 480.0).with_clipboard(cb_b),
    );
    let report_b = harness_b
        .replay_trace_file(&trace_path)
        .expect("replay trace file");
    assert_eq!(report_b.actions_replayed, parsed.actions.len());
    assert_eq!(report_b.final_clock, harness_a.now());
    assert_eq!(
        harness_b.trace().actions.len(),
        0,
        "replay must not pollute recorder"
    );

    let cb_c = Arc::new(MemoryClipboard::new());
    let state_c = PlaygroundState::new(Arc::clone(&cb_c));
    let mut harness_c = TestHarness::mount_with_config(
        PlaygroundApp {
            state: state_c.clone(),
        },
        HarnessConfig::desktop(640.0, 480.0).with_clipboard(cb_c),
    );
    let report_c = harness_c
        .replay_trace_json(&trace_json)
        .expect("replay trace json");
    assert_eq!(report_c, report_b);

    let digest_a = harness_a.digest().expect("digest a");
    let digest_b = harness_b.digest().expect("digest b");
    let digest_c = harness_c.digest().expect("digest c");
    assert_eq!(
        digest_b, digest_a,
        "disk trace replay must match bit-for-bit"
    );
    assert_eq!(
        digest_c, digest_a,
        "JSON trace replay must match bit-for-bit"
    );
    assert_eq!(state_b.submitted.get(), "Alpha 中文");
    assert_eq!(state_c.submitted.get(), "Alpha 中文");
    assert_eq!(
        state_b.telemetry.borrow().double_clicks,
        state_a.telemetry.borrow().double_clicks
    );

    let _ = fs::remove_dir_all(trace_path.parent().expect("temp parent"));

    // Part B: KernelApp trace replay reproduces exact Revision, ActionLog, A11y, and pixels.
    let mut k_a = TestHarness::mount_kernel_app(
        TaskKernelApp::default(),
        kernel_config_with_destructive_approval(),
        HarnessConfig::desktop(680.0, 420.0),
    )
    .expect("mount kernel A");
    k_a.click("tasks/input").expect("focus input");
    k_a.type_text("Task One").expect("type first");
    k_a.press_key(Key::Enter, Modifiers::default())
        .expect("submit first");
    k_a.advance(Duration::from_millis(50));
    k_a.ime_compose("dier", "第二项").expect("commit second");
    k_a.press_key(Key::Enter, Modifiers::default())
        .expect("submit second");
    k_a.sync_kernel().expect("sync kernel A");

    let k_trace_json = k_a.export_trace_json().expect("export kernel trace");

    let mut k_b = TestHarness::mount_kernel_app(
        TaskKernelApp::default(),
        kernel_config_with_destructive_approval(),
        HarnessConfig::desktop(680.0, 420.0),
    )
    .expect("mount kernel B");
    let k_report = k_b
        .replay_trace_json(&k_trace_json)
        .expect("replay kernel trace");
    assert_eq!(k_report.final_clock, k_a.now());

    assert_eq!(
        k_b.digest().expect("k_b digest"),
        k_a.digest().expect("k_a digest")
    );
    let log_a: Vec<String> = k_a
        .action_log()
        .expect("log A")
        .into_iter()
        .map(|e| e.action)
        .collect();
    let log_b: Vec<String> = k_b
        .action_log()
        .expect("log B")
        .into_iter()
        .map(|e| e.action)
        .collect();
    assert_eq!(log_b, log_a);
    assert_eq!(log_b, vec!["task.add", "task.add"]);
}
