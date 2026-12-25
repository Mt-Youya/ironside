use ironside_core::geometry::Rect;
use ironside_core::native_control::{
    DatePickerMode, KeyboardKind, NativeControlDescriptor, NativeControlEvent, NativeControlKind,
    NativeSelectOption, ReturnKeyKind,
};
use ironside_core::types::WidgetId;

use super::{MockNativeViewHost, NativeControlState, NativeHostCall, NativeIslandManager};

fn all_six_controls() -> Vec<NativeControlState> {
    vec![
        NativeControlState::new(
            WidgetId::new(1),
            Rect::new(10.0, 10.0, 220.0, 36.0),
            NativeControlDescriptor::new(NativeControlKind::TextInput {
                value: "hello".into(),
                placeholder: "Email".into(),
                keyboard: KeyboardKind::Email,
                return_key: ReturnKeyKind::Done,
                disabled: false,
            }),
        ),
        NativeControlState::new(
            WidgetId::new(2),
            Rect::new(10.0, 56.0, 140.0, 36.0),
            NativeControlDescriptor::new(NativeControlKind::NumberInput {
                value: 30.0,
                min: 5.0,
                max: 240.0,
                step: 5.0,
                precision: 0,
                disabled: false,
            }),
        ),
        NativeControlState::new(
            WidgetId::new(3),
            Rect::new(10.0, 102.0, 260.0, 88.0),
            NativeControlDescriptor::new(NativeControlKind::TextArea {
                value: "Notes".into(),
                placeholder: "Write notes...".into(),
                max_lines: Some(4),
                disabled: false,
            }),
        ),
        NativeControlState::new(
            WidgetId::new(4),
            Rect::new(10.0, 200.0, 180.0, 36.0),
            NativeControlDescriptor::new(NativeControlKind::DatePicker {
                year: 2026,
                month: 12,
                day: 25,
                mode: DatePickerMode::Date,
                disabled: false,
            }),
        ),
        NativeControlState::new(
            WidgetId::new(5),
            Rect::new(10.0, 246.0, 180.0, 36.0),
            NativeControlDescriptor::new(NativeControlKind::Select {
                options: vec![
                    NativeSelectOption::new("reading", "Reading"),
                    NativeSelectOption::new("music", "Music"),
                ],
                selected_value: "reading".into(),
                placeholder: "Category".into(),
                disabled: false,
            }),
        ),
        NativeControlState::new(
            WidgetId::new(6),
            Rect::new(10.0, 292.0, 60.0, 32.0),
            NativeControlDescriptor::new(NativeControlKind::Switch {
                checked: true,
                label: "Notify".into(),
                disabled: false,
            }),
        ),
    ]
}

#[test]
fn six_native_controls_sync_echo_suppress_and_reflect_agent_mutations() {
    let mut mgr = NativeIslandManager::new(MockNativeViewHost::new());
    let mut desired = all_six_controls();

    // 1. Initial mount emits 6 UpsertControl calls.
    mgr.sync_controls(&desired, false, &[]).expect("sync");
    assert_eq!(mgr.live_control_count(), 6);
    assert_eq!(mgr.host().calls().len(), 6);
    mgr.host_mut().clear_calls();

    // 2. Identical sync is a no-op (zero redundant host calls).
    mgr.sync_controls(&desired, false, &[]).expect("noop sync");
    assert!(mgr.host().calls().is_empty());

    // 3. Native user edits TextInput -> echo suppression prevents redundant upsert on next sync.
    mgr.host_mut()
        .push_control_event(NativeControlEvent::Focused {
            widget_id: WidgetId::new(1),
        });
    mgr.host_mut()
        .push_control_event(NativeControlEvent::TextChanged {
            widget_id: WidgetId::new(1),
            value: "hello@ironside.dev".into(),
            revision: 2,
        });
    let events = mgr.process_control_events();
    assert_eq!(events.len(), 2);
    assert_eq!(mgr.native_focused(), Some(WidgetId::new(1)));
    assert!(!mgr.should_route_keyboard_to_runtime());

    if let NativeControlKind::TextInput { value, .. } = &mut desired[0].descriptor.kind {
        *value = "hello@ironside.dev".into();
    }
    mgr.sync_controls(&desired, false, &[])
        .expect("echo suppressed");
    assert!(
        mgr.host().calls().is_empty(),
        "echo from native input must not trigger redundant UpsertControl"
    );

    // 4. External/AI Agent mutation updates Switch and bumps monotonic sync_revision.
    if let NativeControlKind::Switch { checked, .. } = &mut desired[5].descriptor.kind {
        *checked = false;
    }
    mgr.sync_controls(&desired, false, &[])
        .expect("agent update");
    assert_eq!(mgr.host().calls().len(), 1);
    match &mgr.host().calls()[0] {
        NativeHostCall::UpsertControl { state } => {
            assert_eq!(state.id, WidgetId::new(6));
            assert!(state.descriptor.sync_revision >= 2);
            assert!(matches!(
                state.descriptor.kind,
                NativeControlKind::Switch { checked: false, .. }
            ));
        }
        other => panic!("expected UpsertControl, got {other:?}"),
    }
}

#[test]
fn native_controls_hide_under_intersecting_overlay_and_restore_on_dismiss() {
    let mut mgr = NativeIslandManager::new(MockNativeViewHost::new());
    let desired = all_six_controls();
    mgr.sync_controls(&desired, false, &[]).expect("mount");
    mgr.host_mut()
        .push_control_event(NativeControlEvent::Focused {
            widget_id: WidgetId::new(1),
        });
    let _ = mgr.process_control_events();
    mgr.host_mut().clear_calls();

    // Non-modal popover overlaps TextInput (y=10..46) only.
    let popover = [Rect::new(0.0, 0.0, 300.0, 50.0)];
    mgr.sync_controls(&desired, false, &popover)
        .expect("occlude");
    assert_eq!(mgr.native_focused(), None);
    assert!(mgr.host().calls().iter().any(|c| matches!(
        c,
        NativeHostCall::Blur { id } if *id == WidgetId::new(1)
    )));
    assert!(mgr.host().calls().iter().any(|c| matches!(
        c,
        NativeHostCall::UpsertControl { state }
            if state.id == WidgetId::new(1) && !state.visible
    )));
    mgr.host_mut().clear_calls();

    // Dismissing popover restores visibility.
    mgr.sync_controls(&desired, false, &[]).expect("restore");
    assert!(mgr.host().calls().iter().any(|c| matches!(
        c,
        NativeHostCall::UpsertControl { state }
            if state.id == WidgetId::new(1) && state.visible
    )));

    // Unmounting all controls destroys every island deterministically.
    mgr.host_mut().clear_calls();
    mgr.sync_controls(&[], false, &[]).expect("unmount");
    assert_eq!(mgr.live_control_count(), 0);
    assert_eq!(mgr.host().calls().len(), 6);
}
