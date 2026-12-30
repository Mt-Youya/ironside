//! End-to-end headless verification suite for ADR-0041:
//! - Unified 6-control `.native()` opt-in vs default GPU rendering & inbound event round-trip
//! - Monotonic `sync_revision` echo suppression & external/Agent mutation propagation
//! - Real modal & non-modal `WidgetNode::overlay` occlusion hide/blur/restore
//! - `overflow-y: auto` / `overflow-x: auto` / `overflow: clip` exact `PushClip` bounds
//! - Mobile touch scroll routing preserving Safe Area & fixed bottom TabBar
//! - Daypulse `My shelf` / `In this collection` / `New session` `.native()` form + Layer B C-FFI

use std::ffi::CStr;
use std::ptr;
use std::time::Duration;

use ironside_core::component::{BuildContext, Component, OverlaySpec, WidgetNode};
use ironside_core::geometry::{Insets, Point, Rect};
use ironside_core::native_control::{
    KeyboardKind, NativeControlEvent, NativeControlKind, ReturnKeyKind,
};
use ironside_core::scene::DrawCall;
use ironside_core::style::{
    Color, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Overflow, Position, StackAlign,
    StackLayout, Style,
};
use ironside_core::text::TextEditor;
use ironside_core::types::WidgetId;
use ironside_engine::layout::SceneBuilder;
use ironside_platform::{
    MockNativeViewHost, NativeControlState, NativeHostCall, NativeIslandManager,
};
use ironside_reactivity::Signal;
use ironside_ui::app_controller::{AppController, SafeAreaInsets, TouchPhase};
use ironside_ui::flagship::{DaypulseApp, DaypulseTab};
use ironside_ui::mobile_bridge::{
    IronsideAppHandle, ironside_app_destroy, ironside_app_dispatch_native_control_event_json,
    ironside_app_export_native_controls_json, ironside_app_on_memory_warning,
    ironside_app_preferred_status_bar_style, ironside_app_set_dynamic_type_scale,
    ironside_app_set_reduce_motion, ironside_app_sync_if_dirty, ironside_string_free,
};
use ironside_widget::{
    DatePicker, NumberInput, Select, SelectOption, SimpleDate, Switch, TextInput, TextInputMode,
};

struct AllSixForm {
    use_native: bool,
    email: Signal<TextEditor>,
    submitted: Signal<String>,
    password: Signal<TextEditor>,
    amount: Signal<f64>,
    notes: Signal<TextEditor>,
    date: Signal<SimpleDate>,
    category: Signal<String>,
    remind: Signal<bool>,
}

impl Component for AllSixForm {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let sub_sig = self.submitted;
        let mut email = TextInput::new(self.email)
            .placeholder("Email")
            .keyboard_kind(KeyboardKind::Email)
            .return_key(ReturnKeyKind::Send)
            .on_submit(move |v| sub_sig.set(v.to_string()));
        let mut password = TextInput::new(self.password)
            .mode(TextInputMode::Password)
            .placeholder("Secret");
        let mut amount = NumberInput::new(self.amount, 5.0, 240.0)
            .step(5.0)
            .precision(1);
        let mut notes = TextInput::new(self.notes)
            .mode(TextInputMode::MultiLine)
            .placeholder("Notes");
        let mut date = DatePicker::new(self.date);
        let mut select = Select::new(
            vec![
                SelectOption::new("reading", "Reading"),
                SelectOption::new("music", "Music"),
            ],
            self.category,
        );
        let mut switch = Switch::new("Remind", self.remind);
        if self.use_native {
            email = email.native();
            password = password.native();
            amount = amount.native();
            notes = notes.native();
            date = date.native();
            select = select.native();
            switch = switch.native();
        }
        WidgetNode::container(vec![
            WidgetNode::component(email),
            WidgetNode::component(password),
            WidgetNode::component(amount),
            WidgetNode::component(notes),
            WidgetNode::component(date),
            WidgetNode::component(select),
            WidgetNode::component(switch),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 8.0,
                ..FlexLayout::default()
            })),
            width: Some(360.0),
            height: Some(520.0),
            ..Style::empty()
        })
    }
}

fn make_editor(text: &str) -> Signal<TextEditor> {
    let mut ed = TextEditor::new();
    ed.text = text.to_string();
    ed.cursor_position = ed.text.len();
    Signal::new(ed)
}

fn mount_headless(
    component: impl Component + 'static,
    w: u32,
    h: u32,
    scale: f32,
) -> AppController {
    let mut ctrl = AppController::new();
    ctrl.start(component);
    ctrl.attach_headless_surface(w, h, scale)
        .expect("attach headless surface");
    let _ = ctrl.render_frame();
    ctrl
}

fn collect_platform_states(ctrl: &AppController) -> Vec<NativeControlState> {
    ctrl.collect_native_controls()
        .into_iter()
        .map(|d| {
            NativeControlState::new(
                WidgetId::new(d.id),
                Rect::new(d.x, d.y, d.width, d.height),
                d.descriptor,
            )
            .with_visible(d.visible)
        })
        .collect()
}

#[test]
fn six_controls_opt_in_native_vs_gpu_and_bidirectional_event_roundtrip() {
    let email = make_editor("init@ironside.dev");
    let submitted = Signal::new(String::new());
    let password = make_editor("s3cr3t");
    let amount = Signal::new(30.0);
    let notes = make_editor("first line");
    let date = Signal::new(SimpleDate::new(2026, 12, 25));
    let category = Signal::new("reading".to_string());
    let remind = Signal::new(true);

    // Without `.native()`: zero native islands exported; GPU scene renders primitives.
    let gpu_ctrl = mount_headless(
        AllSixForm {
            use_native: false,
            email,
            submitted,
            password,
            amount,
            notes,
            date,
            category,
            remind,
        },
        400,
        600,
        1.0,
    );
    assert!(gpu_ctrl.collect_native_controls().is_empty());
    let gpu_scene = SceneBuilder::build_for_runtime(
        gpu_ctrl.app().unwrap().runtime(),
        gpu_ctrl.app().unwrap().layout(),
    )
    .expect("gpu scene");
    assert!(
        gpu_scene
            .draw_calls
            .iter()
            .any(|c| matches!(c, DrawCall::Rectangle { .. }))
            && gpu_scene
                .draw_calls
                .iter()
                .any(|c| matches!(c, DrawCall::Text { .. }))
    );

    // With `.native()`: all 6 control kinds + KeyboardKind::Password exported with Taffy rects.
    let mut native_ctrl = mount_headless(
        AllSixForm {
            use_native: true,
            email,
            submitted,
            password,
            amount,
            notes,
            date,
            category,
            remind,
        },
        400,
        600,
        1.0,
    );
    let exported = native_ctrl.collect_native_controls();
    assert_eq!(exported.len(), 7);
    assert!(exported.iter().all(|c| {
        c.visible && c.width > 0.0 && c.height > 0.0 && c.descriptor.corner_radius > 0.0
    }));

    let email_id = exported
        .iter()
        .find(|c| {
            matches!(
                c.descriptor.kind,
                NativeControlKind::TextInput {
                    keyboard: KeyboardKind::Email,
                    return_key: ReturnKeyKind::Send,
                    ..
                }
            )
        })
        .expect("email TextInput")
        .id;
    assert!(exported.iter().any(|c| matches!(
        c.descriptor.kind,
        NativeControlKind::TextInput {
            keyboard: KeyboardKind::Password,
            ..
        }
    )));
    let find_id = |tag: &str| {
        exported
            .iter()
            .find(|c| c.descriptor.kind.discriminant_name() == tag)
            .unwrap_or_else(|| panic!("missing {tag}"))
            .id
    };
    let (num_id, area_id, date_id, select_id, switch_id) = (
        find_id("number_input"),
        find_id("text_area"),
        find_id("date_picker"),
        find_id("select"),
        find_id("switch"),
    );

    for json in [
        format!(
            r#"{{"event":"text_changed","widget_id":{email_id},"value":"ada@ironside.dev","revision":1}}"#
        ),
        format!(r#"{{"event":"submitted","widget_id":{email_id},"value":"ada@ironside.dev"}}"#),
        format!(r#"{{"event":"number_changed","widget_id":{num_id},"value":999.0,"revision":1}}"#),
        format!(
            r#"{{"event":"text_changed","widget_id":{area_id},"value":"Line 1\nLine 2","revision":1}}"#
        ),
        format!(
            r#"{{"event":"date_changed","widget_id":{date_id},"year":2027,"month":1,"day":15,"revision":1}}"#
        ),
        format!(
            r#"{{"event":"selection_changed","widget_id":{select_id},"value":"music","revision":1}}"#
        ),
        format!(
            r#"{{"event":"switch_toggled","widget_id":{switch_id},"checked":false,"revision":1}}"#
        ),
    ] {
        assert!(native_ctrl.dispatch_native_control_event_json(&json));
    }

    assert_eq!(email.get().text, "ada@ironside.dev");
    assert_eq!(submitted.get(), "ada@ironside.dev");
    assert!((amount.get() - 240.0).abs() < 1e-6);
    assert_eq!(notes.get().text, "Line 1\nLine 2");
    assert_eq!(date.get(), SimpleDate::new(2027, 1, 15));
    assert_eq!(category.get(), "music");
    assert!(!remind.get());
}

#[test]
fn sync_revision_echo_suppression_and_external_agent_update_with_real_widgets() {
    let email = make_editor("start");
    let amount = Signal::new(30.0);
    let remind = Signal::new(true);
    let mut ctrl = mount_headless(
        AllSixForm {
            use_native: true,
            email,
            submitted: Signal::new(String::new()),
            password: make_editor("pw"),
            amount,
            notes: make_editor("notes"),
            date: Signal::new(SimpleDate::new(2026, 12, 25)),
            category: Signal::new("reading".to_string()),
            remind,
        },
        400,
        600,
        1.0,
    );

    let mut mgr = NativeIslandManager::new(MockNativeViewHost::new());
    let initial = collect_platform_states(&ctrl);
    mgr.sync_controls(&initial, false, &[]).expect("mount");
    assert_eq!(mgr.live_control_count(), 7);
    mgr.host_mut().clear_calls();

    // Native user edit -> manager mirrors + Rust Signal updates -> next sync emits 0 calls.
    let email_id = initial[0].id;
    mgr.host_mut()
        .push_control_event(NativeControlEvent::Focused {
            widget_id: email_id,
        });
    mgr.host_mut()
        .push_control_event(NativeControlEvent::TextChanged {
            widget_id: email_id,
            value: "typed-by-human".into(),
            revision: 2,
        });
    for ev in mgr.process_control_events() {
        let json = serde_json::to_string(&ev).expect("json");
        assert!(ctrl.dispatch_native_control_event_json(&json));
    }
    assert_eq!(email.get().text, "typed-by-human");
    let _ = ctrl.render_frame();
    mgr.sync_controls(&collect_platform_states(&ctrl), false, &[])
        .expect("echo suppressed");
    assert!(mgr.host().calls().is_empty());

    // External / AI Agent writes directly to Rust Signals -> bumps monotonic sync_revision.
    amount.set(90.0);
    remind.set(false);
    let _ = ctrl.sync_if_dirty();
    let _ = ctrl.render_frame();
    mgr.sync_controls(&collect_platform_states(&ctrl), false, &[])
        .expect("agent sync");
    assert_eq!(mgr.host().calls().len(), 2);
    assert!(mgr.host().calls().iter().all(|c| matches!(
        c,
        NativeHostCall::UpsertControl { state } if state.descriptor.sync_revision >= 2
    )));
}

struct NativeOverlayPage {
    show_modal: Signal<bool>,
    show_popover: Signal<bool>,
    text: Signal<TextEditor>,
    enabled: Signal<bool>,
}

impl Component for NativeOverlayPage {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let mut children = vec![
            WidgetNode::component(TextInput::new(self.text).width(220.0).native()),
            WidgetNode::container(Vec::new()).with_style(Style {
                height: Some(120.0),
                flex_shrink: Some(0.0),
                ..Style::empty()
            }),
            WidgetNode::component(Switch::new("Toggle", self.enabled).native()),
        ];
        if self.show_modal.get() {
            children.push(WidgetNode::overlay(
                OverlaySpec::modal(),
                WidgetNode::container(vec![WidgetNode::text("Approval")]).with_style(Style {
                    width: Some(240.0),
                    height: Some(120.0),
                    ..Style::empty()
                }),
            ));
        }
        if self.show_popover.get() {
            children.push(WidgetNode::overlay(
                OverlaySpec::menu(Point::new(10.0, 10.0)),
                WidgetNode::container(vec![WidgetNode::text("Menu")]).with_style(Style {
                    width: Some(120.0),
                    height: Some(40.0),
                    ..Style::empty()
                }),
            ));
        }
        WidgetNode::container(children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width: Some(400.0),
            height: Some(320.0),
            ..Style::empty()
        })
    }
}

#[test]
fn overlay_occlusion_hides_and_restores_native_controls_for_modal_and_non_modal() {
    let show_modal = Signal::new(false);
    let show_popover = Signal::new(false);
    let text = make_editor("preserve me");
    let mut ctrl = mount_headless(
        NativeOverlayPage {
            show_modal,
            show_popover,
            text,
            enabled: Signal::new(true),
        },
        400,
        320,
        1.0,
    );
    let mut mgr = NativeIslandManager::new(MockNativeViewHost::new());
    let base_states = collect_platform_states(&ctrl);
    assert_eq!(base_states.len(), 2);
    let (input_id, switch_id) = (base_states[0].id, base_states[1].id);
    mgr.sync_controls(&base_states, false, &[]).expect("mount");
    mgr.host_mut()
        .push_control_event(NativeControlEvent::Focused {
            widget_id: input_id,
        });
    let _ = mgr.process_control_events();
    mgr.host_mut().clear_calls();

    // Non-modal popover overlaps only top TextInput -> blurs & hides TextInput, keeps Switch visible.
    show_popover.set(true);
    let _ = ctrl.sync_if_dirty();
    let _ = ctrl.render_frame();
    let pop = ctrl.collect_native_controls();
    assert!(
        !pop.iter()
            .find(|c| c.id == input_id.as_u64())
            .unwrap()
            .visible
    );
    assert!(
        pop.iter()
            .find(|c| c.id == switch_id.as_u64())
            .unwrap()
            .visible
    );
    let app_ref = ctrl.app().unwrap();
    mgr.sync_controls(
        &base_states,
        app_ref.has_modal_overlay(),
        &app_ref.non_modal_overlay_rects(),
    )
    .expect("popover sync");
    assert_eq!(mgr.native_focused(), None);
    assert!(mgr.host().calls().iter().any(|c| matches!(
        c,
        NativeHostCall::Blur { id } if *id == input_id
    )));
    assert!(mgr.host().calls().iter().any(|c| matches!(
        c,
        NativeHostCall::UpsertControl { state } if state.id == input_id && !state.visible
    )));

    // Modal overlay hides ALL controls; dismissing restores both without destroying them.
    show_popover.set(false);
    show_modal.set(true);
    let _ = ctrl.sync_if_dirty();
    let _ = ctrl.render_frame();
    assert!(ctrl.collect_native_controls().iter().all(|c| !c.visible));

    show_modal.set(false);
    let _ = ctrl.sync_if_dirty();
    let _ = ctrl.render_frame();
    assert!(ctrl.collect_native_controls().iter().all(|c| c.visible));
    assert_eq!(text.get().text, "preserve me");
    assert_eq!(mgr.live_control_count(), 2);
}

struct ScrollAndTabBarScaffold;

impl Component for ScrollAndTabBarScaffold {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let rows: Vec<WidgetNode> = (0..24)
            .map(|i| {
                WidgetNode::container(vec![WidgetNode::text(format!("Row {i}"))]).with_style(
                    Style {
                        height: Some(56.0),
                        width_percent: Some(100.0),
                        flex_shrink: Some(0.0),
                        background_color: Some(Color::rgb(235, 238, 244)),
                        ..Style::empty()
                    },
                )
            })
            .collect();
        let scroll_y = WidgetNode::container(rows).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout::column())),
            width_percent: Some(100.0),
            height_percent: Some(100.0),
            min_height: Some(0.0),
            overflow_y: Some(Overflow::Auto),
            ..Style::empty()
        });
        let horiz_strip =
            WidgetNode::container(vec![WidgetNode::container(Vec::new()).with_style(Style {
                width: Some(600.0),
                height: Some(24.0),
                flex_shrink: Some(0.0),
                background_color: Some(Color::rgb(200, 120, 80)),
                ..Style::empty()
            })])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout::row())),
                width: Some(200.0),
                height: Some(24.0),
                overflow_x: Some(Overflow::Auto),
                ..Style::empty()
            });
        let clipped_box =
            WidgetNode::container(vec![WidgetNode::container(Vec::new()).with_style(Style {
                width: Some(240.0),
                height: Some(40.0),
                background_color: Some(Color::rgb(80, 160, 220)),
                ..Style::empty()
            })])
            .with_style(Style {
                width: Some(120.0),
                height: Some(32.0),
                overflow: Some(Overflow::Clip),
                ..Style::empty()
            });
        let fixed_tab_bar =
            WidgetNode::container(vec![WidgetNode::text("TabBar")]).with_style(Style {
                position: Some(Position::Absolute),
                inset: Some(Insets::new(None, Some(16.0), Some(20.0), Some(16.0))),
                height: Some(58.0),
                background_color: Some(Color::rgb(20, 24, 32)),
                ..Style::empty()
            });
        WidgetNode::container(vec![scroll_y, horiz_strip, clipped_box, fixed_tab_bar]).with_style(
            Style {
                layout: Some(LayoutMode::Stack(StackLayout {
                    align: StackAlign::TopStart,
                })),
                width_percent: Some(100.0),
                height_percent: Some(100.0),
                ..Style::empty()
            },
        )
    }
}

#[test]
fn scroll_overflow_axes_emit_exact_clip_bounds_and_touch_scroll_preserves_safe_area_and_tabbar() {
    let mut ctrl = mount_headless(ScrollAndTabBarScaffold, 1179, 2556, 3.0);
    ctrl.set_safe_area_insets(SafeAreaInsets::new(59.0, 0.0, 34.0, 0.0));
    let _ = ctrl.render_frame();

    let (scroll_id, tabbar_id, tabbar_rect_before) =
        {
            let app = ctrl.app().unwrap();
            let tree = app.runtime().widget_tree().unwrap();
            let layout = app.layout();
            let ch = tree.root().children();
            let scene = SceneBuilder::build_for_runtime(app.runtime(), layout).expect("scene");
            let clips: Vec<Rect<f32>> = scene
                .draw_calls
                .iter()
                .filter_map(|c| match c {
                    DrawCall::PushClip(clip) => Some(clip.rect),
                    _ => None,
                })
                .collect();
            let pops = scene
                .draw_calls
                .iter()
                .filter(|c| matches!(c, DrawCall::PopClip))
                .count();
            assert_eq!(clips.len(), pops);
            assert!(clips.len() >= 3);
            for (cid, exp_w) in [(ch[1], 200.0_f32), (ch[2], 120.0_f32)] {
                let g = layout.geometry(cid).unwrap().rect;
                assert!((g.width - exp_w).abs() < 1.0);
                assert!(clips.iter().any(|r| {
                    (r.width - g.width).abs() < 1.0 && (r.height - g.height).abs() < 1.0
                }));
            }
            (ch[0], ch[3], layout.geometry(ch[3]).unwrap().rect)
        };

    let _ = ctrl.on_touch_at(TouchPhase::Down, 600.0, 1500.0, Duration::from_millis(10));
    assert!(ctrl.on_touch_at(TouchPhase::Move, 600.0, 1200.0, Duration::from_millis(26)));
    assert!(ctrl.on_touch_at(TouchPhase::Move, 600.0, 900.0, Duration::from_millis(42)));
    let _ = ctrl.on_touch_at(TouchPhase::Up, 600.0, 900.0, Duration::from_millis(58));
    let _ = ctrl.render_frame();

    let app = ctrl.app().unwrap();
    assert!(app.runtime().scroll_offset(scroll_id).y > 80.0);
    assert!((app.runtime().viewport_offset().1 - 59.0).abs() < 1e-3);
    assert_eq!(
        app.layout().geometry(tabbar_id).unwrap().rect,
        tabbar_rect_before
    );
}

#[test]
fn daypulse_shelf_layout_native_session_form_and_layer_b_cffi_roundtrip() {
    let app = DaypulseApp::new();
    let state_sig = app.state_signal();
    let mut ctrl = mount_headless(app, 1179, 2556, 3.0);
    ctrl.set_safe_area_insets(SafeAreaInsets::new(59.0, 0.0, 34.0, 0.0));

    // Verify My shelf Coverflow side cards stay locked & In this collection rows span full width.
    state_sig.update(|s| s.switch_tab(DaypulseTab::MyShelf));
    let _ = ctrl.sync_if_dirty();
    let _ = ctrl.render_frame();
    {
        let app_ref = ctrl.app().unwrap();
        let tree = app_ref.runtime().widget_tree().unwrap();
        let layout = app_ref.layout();
        let (mut locked_cards, mut wide_rows) = (0usize, 0usize);
        let mut stack = vec![tree.root_id()];
        while let Some(id) = stack.pop() {
            let Some(w) = tree.get(id) else { continue };
            if let Some(s) = w.style() {
                if s.flex_shrink == Some(0.0)
                    && s.min_width.is_some_and(|mw| mw >= 150.0)
                    && let Some(g) = layout.geometry(id)
                {
                    assert!(g.rect.width + 0.5 >= s.min_width.unwrap());
                    locked_cards += 1;
                }
                if s.width_percent == Some(100.0)
                    && matches!(
                        s.layout,
                        Some(LayoutMode::Flex(FlexLayout {
                            direction: FlexDirection::Row,
                            main_align: FlexAlign::SpaceBetween,
                            ..
                        }))
                    )
                    && w.children().len() == 2
                    && let (Some(rg), Some(lg), Some(rrg)) = (
                        layout.geometry(id),
                        layout.geometry(w.children()[0]),
                        layout.geometry(w.children()[1]),
                    )
                    && rg.rect.width > 300.0
                    && rrg.rect.x > lg.rect.x + 120.0
                {
                    wide_rows += 1;
                }
            }
            stack.extend_from_slice(w.children());
        }
        assert!(locked_cards >= 3 && wide_rows >= 1);
    }

    // Open New session sheet and exercise all 6 ADR-0041 Layer B C-FFI symbols end-to-end.
    state_sig.update(|s| {
        s.switch_tab(DaypulseTab::Today);
        s.toggle_log_sheet();
        for _ in 0..8 {
            s.step_animations(100);
        }
    });
    let _ = ctrl.advance_time(Duration::from_millis(16));
    let _ = ctrl.render_frame();
    let sessions_before = state_sig.get().sessions.len();

    let handle = IronsideAppHandle::from_controller(ctrl);
    #[allow(unsafe_code)]
    unsafe {
        assert!(ironside_app_export_native_controls_json(ptr::null()).is_null());
        assert_eq!(
            ironside_app_dispatch_native_control_event_json(ptr::null_mut(), ptr::null(), 0),
            -1
        );
        assert_eq!(
            ironside_app_set_dynamic_type_scale(ptr::null_mut(), 1.2),
            -1
        );
        assert_eq!(ironside_app_set_dynamic_type_scale(handle, f32::NAN), -1);
        assert_eq!(ironside_app_set_reduce_motion(ptr::null_mut(), 1), -1);
        assert_eq!(ironside_app_on_memory_warning(ptr::null_mut()), -1);
        assert_eq!(ironside_app_preferred_status_bar_style(ptr::null()), -1);
        let bad: [u8; 2] = [0xff, 0xfe];
        assert_eq!(
            ironside_app_dispatch_native_control_event_json(handle, bad.as_ptr(), 2),
            -1
        );

        let raw = ironside_app_export_native_controls_json(handle);
        assert!(!raw.is_null());
        let parsed: Vec<serde_json::Value> =
            serde_json::from_str(CStr::from_ptr(raw).to_str().unwrap()).unwrap();
        ironside_string_free(raw);
        assert_eq!(parsed.len(), 4);
        let id_of = |k: &str| {
            parsed
                .iter()
                .find(|v| v["descriptor"]["kind"]["kind"].as_str() == Some(k))
                .unwrap()["id"]
                .as_u64()
                .unwrap()
        };
        let (tid, nid, did, sid) = (
            id_of("text_input"),
            id_of("number_input"),
            id_of("date_picker"),
            id_of("switch"),
        );
        for payload in [
            format!(
                r#"{{"event":"text_changed","widget_id":{tid},"value":"Vinyl Spin","revision":1}}"#
            ),
            format!(r#"{{"event":"number_changed","widget_id":{nid},"value":45.0,"revision":1}}"#),
            format!(
                r#"{{"event":"date_changed","widget_id":{did},"year":2026,"month":12,"day":26,"revision":1}}"#
            ),
            format!(
                r#"{{"event":"switch_toggled","widget_id":{sid},"checked":false,"revision":1}}"#
            ),
            format!(r#"{{"event":"submitted","widget_id":{tid},"value":"Vinyl Spin"}}"#),
        ] {
            assert_eq!(
                ironside_app_dispatch_native_control_event_json(
                    handle,
                    payload.as_ptr(),
                    payload.len()
                ),
                1
            );
        }
        assert_eq!(ironside_app_set_dynamic_type_scale(handle, 1.35), 1);
        assert_eq!(ironside_app_set_reduce_motion(handle, 1), 1);
        assert_eq!(ironside_app_on_memory_warning(handle), 1);
        assert!(matches!(
            ironside_app_preferred_status_bar_style(handle),
            1 | 2
        ));
        ironside_app_destroy(handle);
    }

    assert_eq!(state_sig.get().sessions.len(), sessions_before + 1);
    assert_eq!(state_sig.get().sessions[0].title, "Vinyl Spin");
    assert_eq!(state_sig.get().sessions[0].duration_min, 45);
}

#[allow(unsafe_code)]
unsafe fn export_controls_json(handle: *const IronsideAppHandle) -> Vec<serde_json::Value> {
    let raw = unsafe { ironside_app_export_native_controls_json(handle) };
    assert!(!raw.is_null());
    let text = unsafe { CStr::from_ptr(raw) }.to_str().unwrap().to_string();
    unsafe { ironside_string_free(raw) };
    serde_json::from_str(&text).unwrap()
}

#[test]
fn first_open_form_and_immediate_edit_export_fresh_native_control_snapshots_after_dirty_sync() {
    // 1. Daypulse first-open sheet + immediate host edits without an intervening `render_frame()`.
    let app = DaypulseApp::new();
    let state_sig = app.state_signal();
    let mut ctrl = mount_headless(app, 1179, 2556, 3.0);
    ctrl.set_safe_area_insets(SafeAreaInsets::new(59.0, 0.0, 34.0, 0.0));
    let _ = ctrl.render_frame();

    let handle = IronsideAppHandle::from_controller(ctrl);
    #[allow(unsafe_code)]
    unsafe {
        assert_eq!(ironside_app_sync_if_dirty(handle), 0);
        assert!(export_controls_json(handle).is_empty());

        // First open of the New Session form (dirty signal mutation, no render_frame yet).
        state_sig.update(|s| {
            s.switch_tab(DaypulseTab::Today);
            s.toggle_log_sheet();
            for _ in 0..8 {
                s.step_animations(100);
            }
        });

        // Without dirty sync, the exported snapshot is still stale/empty.
        assert!(export_controls_json(handle).is_empty());

        // Following the generated N-API order (`sync_if_dirty` -> `export_native_controls_json`)
        // immediately surfaces all 4 `.native()` form controls with valid layout rects.
        assert_eq!(ironside_app_sync_if_dirty(handle), 1);
        let opened = export_controls_json(handle);
        assert_eq!(opened.len(), 4);
        assert!(opened.iter().all(|c| {
            c["visible"].as_bool() == Some(true)
                && c["width"].as_f64().unwrap_or(0.0) > 0.0
                && c["height"].as_f64().unwrap_or(0.0) > 0.0
        }));

        let id_of = |items: &[serde_json::Value], kind: &str| {
            items
                .iter()
                .find(|v| v["descriptor"]["kind"]["kind"].as_str() == Some(kind))
                .unwrap_or_else(|| panic!("missing native control kind `{kind}`"))["id"]
                .as_u64()
                .unwrap()
        };
        let (tid, nid, did, sid) = (
            id_of(&opened, "text_input"),
            id_of(&opened, "number_input"),
            id_of(&opened, "date_picker"),
            id_of(&opened, "switch"),
        );

        // Immediately edit controls via C-FFI and read back snapshots without `render_frame()`.
        for payload in [
            format!(
                r#"{{"event":"text_changed","widget_id":{tid},"value":"Morning Pages","revision":1}}"#
            ),
            format!(r#"{{"event":"number_changed","widget_id":{nid},"value":55.0,"revision":1}}"#),
            format!(
                r#"{{"event":"date_changed","widget_id":{did},"year":2026,"month":12,"day":30,"revision":1}}"#
            ),
            format!(
                r#"{{"event":"switch_toggled","widget_id":{sid},"checked":false,"revision":1}}"#
            ),
        ] {
            assert_eq!(
                ironside_app_dispatch_native_control_event_json(
                    handle,
                    payload.as_ptr(),
                    payload.len()
                ),
                1
            );
        }

        let _ = ironside_app_sync_if_dirty(handle);
        let after_edit = export_controls_json(handle);
        assert_eq!(after_edit.len(), 4);
        let find_kind = |kind: &str| {
            &after_edit
                .iter()
                .find(|v| v["descriptor"]["kind"]["kind"].as_str() == Some(kind))
                .unwrap()["descriptor"]["kind"]
        };
        assert_eq!(
            find_kind("text_input")["value"].as_str(),
            Some("Morning Pages")
        );
        assert!((find_kind("number_input")["value"].as_f64().unwrap() - 55.0).abs() < 1e-6);
        assert_eq!(find_kind("date_picker")["year"].as_i64(), Some(2026));
        assert_eq!(find_kind("date_picker")["month"].as_u64(), Some(12));
        assert_eq!(find_kind("date_picker")["day"].as_u64(), Some(30));
        assert_eq!(find_kind("switch")["checked"].as_bool(), Some(false));

        ironside_app_destroy(handle);
    }

    // 2. External/Agent Signal mutation after mount -> immediate `sync_if_dirty` + export reflects
    //    updated values without calling `render_frame()`.
    let email = make_editor("before@ironside.dev");
    let amount = Signal::new(20.0);
    let remind = Signal::new(true);
    let form_ctrl = mount_headless(
        AllSixForm {
            use_native: true,
            email,
            submitted: Signal::new(String::new()),
            password: make_editor("pw"),
            amount,
            notes: make_editor("notes"),
            date: Signal::new(SimpleDate::new(2026, 12, 25)),
            category: Signal::new("reading".to_string()),
            remind,
        },
        400,
        600,
        1.0,
    );
    let form_handle = IronsideAppHandle::from_controller(form_ctrl);
    #[allow(unsafe_code)]
    unsafe {
        let before = export_controls_json(form_handle);
        assert_eq!(
            before[0]["descriptor"]["kind"]["value"].as_str(),
            Some("before@ironside.dev")
        );

        email.update(|ed| {
            ed.text = "after@ironside.dev".to_string();
            ed.cursor_position = ed.text.len();
        });
        amount.set(125.0);
        remind.set(false);

        // Before `sync_if_dirty`, the exported snapshot still reflects pre-mutation values.
        let stale = export_controls_json(form_handle);
        assert_eq!(
            stale[0]["descriptor"]["kind"]["value"].as_str(),
            Some("before@ironside.dev")
        );

        assert_eq!(ironside_app_sync_if_dirty(form_handle), 1);
        let updated = export_controls_json(form_handle);
        assert_eq!(
            updated[0]["descriptor"]["kind"]["value"].as_str(),
            Some("after@ironside.dev")
        );
        let updated_num = updated
            .iter()
            .find(|v| v["descriptor"]["kind"]["kind"].as_str() == Some("number_input"))
            .unwrap();
        assert!(
            (updated_num["descriptor"]["kind"]["value"].as_f64().unwrap() - 125.0).abs() < 1e-6
        );
        let updated_switch = updated
            .iter()
            .find(|v| v["descriptor"]["kind"]["kind"].as_str() == Some("switch"))
            .unwrap();
        assert_eq!(
            updated_switch["descriptor"]["kind"]["checked"].as_bool(),
            Some(false)
        );

        ironside_app_destroy(form_handle);
    }
}

#[test]
fn remount_same_semantic_key_rejects_stale_mount_instance_and_sequence_and_releases_edit_lease() {
    use ironside_core::agent::Actor;
    use ironside_core::semantic::SemanticKey;
    use ironside_kernel::{AgentKernel, KernelHandle};
    use ironside_ui::mobile_bridge::ironside_app_on_background;
    use ironside_ui::todo_app::{TodoKernelApp, todo_default_kernel_config};
    use ironside_widget::semantic_surface::{SemanticRenderMetrics, ViewOverrideRegistry};

    let kernel = AgentKernel::mount_with_config(
        TodoKernelApp::with_sample_items(),
        todo_default_kernel_config(),
    )
    .expect("mount todo kernel");
    let kernel_handle = KernelHandle::spawn(kernel);

    let mounted = Signal::new(true);
    let editor = make_editor("初始草稿");
    let input_key = SemanticKey::new("todo/input").expect("valid semantic key");

    let mut overrides = ViewOverrideRegistry::new();
    let mounted_sig = mounted;
    let editor_sig = editor;
    let key_for_override = input_key.clone();
    overrides.register(input_key.clone(), move |_node, _vctx| {
        if mounted_sig.get() {
            WidgetNode::component(
                TextInput::new(editor_sig)
                    .semantic_key(key_for_override.clone())
                    .width(260.0)
                    .native(),
            )
        } else {
            WidgetNode::container(vec![WidgetNode::text("Unmounted")]).with_style(Style {
                width: Some(260.0),
                height: Some(36.0),
                ..Style::empty()
            })
        }
    });

    let mut ctrl = AppController::new();
    ctrl.start_with_kernel(
        kernel_handle.clone(),
        Actor::human("mobile-user").with_session("mobile"),
        SemanticRenderMetrics::mobile(),
        overrides,
    );
    ctrl.attach_headless_surface(400, 640, 1.0)
        .expect("attach headless");
    let _ = ctrl.render_frame();

    let handle = IronsideAppHandle::from_controller(ctrl);
    #[allow(unsafe_code)]
    unsafe {
        // 1. First mount exports monotonic mount_instance_id >= 1.
        let mount1_snaps = export_controls_json(handle);
        assert_eq!(mount1_snaps.len(), 1);
        let wid1 = mount1_snaps[0]["id"].as_u64().unwrap();
        let mount1_id = mount1_snaps[0]["descriptor"]["mount_instance_id"]
            .as_u64()
            .unwrap();
        assert!(mount1_id >= 1);

        // Focus + sequence 1 & 2 edits acquire real EditLease and update editor.
        let dispatch = |payload: &str| {
            ironside_app_dispatch_native_control_event_json(handle, payload.as_ptr(), payload.len())
        };
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"focused","widget_id":{wid1},"mount_instance_id":{mount1_id},"event_sequence":1}}"#
            )),
            1
        );
        assert!(
            kernel_handle
                .snapshot()
                .wait()
                .active_leases
                .iter()
                .any(|l| l.target == input_key),
            "focusing .native() control bound to SemanticKey must acquire EditLease"
        );
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"text_changed","widget_id":{wid1},"value":"第一次输入","revision":2,"mount_instance_id":{mount1_id},"event_sequence":2}}"#
            )),
            1
        );
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"text_changed","widget_id":{wid1},"value":"最新输入","revision":3,"mount_instance_id":{mount1_id},"event_sequence":3}}"#
            )),
            1
        );
        assert_eq!(editor.get().text, "最新输入");

        // Replaying out-of-order stale sequence (seq=2 < latest=3) is silently dropped.
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"text_changed","widget_id":{wid1},"value":"迟到旧序号","revision":2,"mount_instance_id":{mount1_id},"event_sequence":2}}"#
            )),
            0
        );
        assert_eq!(editor.get().text, "最新输入");

        // Export acknowledges latest accepted event_sequence == 3.
        let acked = export_controls_json(handle);
        assert_eq!(acked[0]["descriptor"]["event_sequence"].as_u64(), Some(3));

        // 2. Unmount same SemanticKey control -> retires mount1_id and releases EditLease.
        mounted.set(false);
        assert_eq!(ironside_app_sync_if_dirty(handle), 1);
        assert!(export_controls_json(handle).is_empty());
        assert!(
            kernel_handle.snapshot().wait().active_leases.is_empty(),
            "unmounting .native() control must release its EditLease"
        );

        // Late callback arriving after unmount is rejected.
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"text_changed","widget_id":{wid1},"value":"卸载后回调","revision":4,"mount_instance_id":{mount1_id},"event_sequence":4}}"#
            )),
            0
        );
        assert_eq!(editor.get().text, "最新输入");

        // 3. Remount the exact same SemanticKey -> strictly incremented mount_instance_id.
        mounted.set(true);
        assert_eq!(ironside_app_sync_if_dirty(handle), 1);
        let mount2_snaps = export_controls_json(handle);
        assert_eq!(mount2_snaps.len(), 1);
        let wid2 = mount2_snaps[0]["id"].as_u64().unwrap();
        let mount2_id = mount2_snaps[0]["descriptor"]["mount_instance_id"]
            .as_u64()
            .unwrap();
        assert!(
            mount2_id > mount1_id,
            "remounting same SemanticKey must bump mount_instance_id ({mount2_id} > {mount1_id})"
        );

        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"focused","widget_id":{wid2},"mount_instance_id":{mount2_id},"event_sequence":1}}"#
            )),
            1
        );
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"text_changed","widget_id":{wid2},"value":"重挂载新内容","revision":2,"mount_instance_id":{mount2_id},"event_sequence":2}}"#
            )),
            1
        );
        assert_eq!(editor.get().text, "重挂载新内容");
        assert!(
            kernel_handle
                .snapshot()
                .wait()
                .active_leases
                .iter()
                .any(|l| l.target == input_key)
        );

        // Replay stale mount1_id callbacks (even with higher event_sequence=99): MUST be dropped.
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"text_changed","widget_id":{wid2},"value":"旧实例幽灵覆盖","revision":99,"mount_instance_id":{mount1_id},"event_sequence":99}}"#
            )),
            0
        );
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"blurred","widget_id":{wid2},"mount_instance_id":{mount1_id},"event_sequence":100}}"#
            )),
            0
        );
        assert_eq!(editor.get().text, "重挂载新内容");
        assert!(
            kernel_handle
                .snapshot()
                .wait()
                .active_leases
                .iter()
                .any(|l| l.target == input_key),
            "stale blur from old mount instance must not steal focus or release new EditLease"
        );

        // 4. Background transition releases EditLease and invalidates active mount_instance_id.
        assert_eq!(ironside_app_on_background(handle), 0);
        assert!(
            kernel_handle.snapshot().wait().active_leases.is_empty(),
            "backgrounding must release all active EditLeases"
        );
        assert_eq!(
            dispatch(&format!(
                r#"{{"event":"text_changed","widget_id":{wid2},"value":"后台迟到写回","revision":101,"mount_instance_id":{mount2_id},"event_sequence":101}}"#
            )),
            0
        );
        assert_eq!(editor.get().text, "重挂载新内容");

        ironside_app_destroy(handle);
    }
}
