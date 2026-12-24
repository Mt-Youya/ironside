use std::cell::Cell;
use std::rc::Rc;

use ironside_core::geometry::{Rect, Size};
use ironside_core::types::WidgetId;

use super::super::{
    NativeCustomViewState, NativeIslandCapability, NativeIslandEvent, NativeViewHost,
    NativeViewKind,
};
use super::{FakeMacOsBackend, FakeMacOsOp, MacOsHostCore, logical_to_cocoa_rect};

#[test]
fn logical_to_cocoa_rect_flips_y_axis_cleanly() {
    let (x, y, w, h) = logical_to_cocoa_rect(Rect::new(20.0, 50.0, 200.0, 36.0), 400.0);
    assert_eq!((x, y, w, h), (20.0, 314.0, 200.0, 36.0));
}

#[test]
fn delegate_events_enqueue_and_trigger_wake_immediately_without_echo() {
    let backend = FakeMacOsBackend::new();
    let state = backend.state();
    let mut core = MacOsHostCore::new(backend.clone(), 400.0);
    assert_eq!(core.capability(), NativeIslandCapability::full_native());
    assert!(core.capability().custom_views);

    let wakes = Rc::new(Cell::new(0usize));
    let wakes_cb = Rc::clone(&wakes);
    core.set_wake_callback(move || {
        wakes_cb.set(wakes_cb.get() + 1);
    });

    let id = WidgetId::new(11);
    core.create_text_input(id, Rect::new(10.0, 20.0, 180.0, 32.0), "初始", "输入");
    assert_eq!(state.borrow().suppressed_echo_count, 1);
    assert!(core.drain_events().is_empty());
    assert_eq!(wakes.get(), 0);

    // Rust write suppresses synchronous echo notifications.
    core.update_text(id, "Rust写回");
    assert_eq!(state.borrow().suppressed_echo_count, 2);
    assert!(core.drain_events().is_empty());
    assert_eq!(wakes.get(), 0);

    // AppKit delegate callbacks enqueue events and invoke wake_callback immediately before drain.
    backend.simulate_delegate_begin_editing(1);
    assert_eq!(wakes.get(), 1);
    backend.simulate_delegate_text_change(1, "你好 macOS");
    assert_eq!(wakes.get(), 2);
    backend.simulate_delegate_text_change(1, "你好 macOS");
    assert_eq!(wakes.get(), 3);
    backend.simulate_delegate_end_editing(1, Some("你好 macOS!"));
    assert_eq!(wakes.get(), 4);

    let drained = core.drain_events();
    assert_eq!(
        drained,
        vec![
            NativeIslandEvent::Focused { id },
            NativeIslandEvent::TextChanged {
                id,
                value: "你好 macOS".into(),
            },
            NativeIslandEvent::TextChanged {
                id,
                value: "你好 macOS!".into(),
            },
            NativeIslandEvent::Blurred { id },
        ]
    );
    // Consuming delegate events leaves no duplicate fallback events or extra wakes.
    assert_eq!(wakes.get(), 4);
    assert!(core.drain_events().is_empty());
    assert_eq!(wakes.get(), 4);
}

#[test]
fn drain_events_reconciles_offline_mutations_when_no_delegate_notification_arrives() {
    let backend = FakeMacOsBackend::new();
    let mut core = MacOsHostCore::new(backend.clone(), 300.0);
    let wakes = Rc::new(Cell::new(0usize));
    let wakes_cb = Rc::clone(&wakes);
    core.set_wake_callback(move || {
        wakes_cb.set(wakes_cb.get() + 1);
    });

    let id = WidgetId::new(12);
    core.create_text_input(id, Rect::new(0.0, 0.0, 120.0, 28.0), "a", "");
    assert!(core.drain_events().is_empty());

    // Direct offline mutation without delegate notification is reconciled by fallback check.
    backend.simulate_offline_field_state(1, true, "ab");
    assert_eq!(wakes.get(), 0);
    assert_eq!(
        core.drain_events(),
        vec![
            NativeIslandEvent::Focused { id },
            NativeIslandEvent::TextChanged {
                id,
                value: "ab".into(),
            },
        ]
    );
    assert_eq!(wakes.get(), 1);
    assert!(core.drain_events().is_empty());
}

#[test]
fn macos_custom_view_lifecycle_cocoa_y_flip_visibility_focus_and_drop() {
    let backend = FakeMacOsBackend::new();
    let state = backend.state();
    {
        let mut core = MacOsHostCore::new(backend.clone(), 400.0);
        let id = WidgetId::new(30);
        let spec = NativeCustomViewState::new(
            id,
            NativeViewKind::Custom {
                view_type: "metal-layer-host".into(),
            },
            Rect::new(20.0, 50.0, 200.0, 100.0),
        );
        core.create_custom_view(&spec)
            .expect("macos custom NSView creation succeeds");
        assert_eq!(core.custom_view_count(), 1);
        let handle = core.custom_view_handle(id).unwrap();
        assert_eq!(
            state.borrow().custom_views[&handle].rect,
            (20.0, 250.0, 200.0, 100.0)
        );
        assert!(state.borrow().custom_views[&handle].visible);

        // Viewport height change flips Cocoa Y origin for custom NSView as well as text fields.
        core.update_viewport(Size::new(600.0, 500.0), 2.0);
        assert_eq!(
            state.borrow().custom_views[&handle].rect,
            (20.0, 350.0, 200.0, 100.0)
        );

        // Generic update_frame, focus, hide-blur, update_custom_view, and destroy work seamlessly.
        core.update_frame(id, Rect::new(30.0, 60.0, 180.0, 90.0));
        assert_eq!(
            state.borrow().custom_views[&handle].rect,
            (30.0, 350.0, 180.0, 90.0)
        );

        backend.simulate_custom_focus(handle);
        assert_eq!(core.drain_events(), vec![NativeIslandEvent::Focused { id }]);

        core.set_visible(id, false);
        assert!(!state.borrow().custom_views[&handle].visible);
        assert!(!state.borrow().custom_views[&handle].focused);

        core.update_custom_view(id, Rect::new(40.0, 80.0, 160.0, 80.0), true);
        assert!(state.borrow().custom_views[&handle].visible);
        assert_eq!(
            state.borrow().custom_views[&handle].rect,
            (40.0, 340.0, 160.0, 80.0)
        );

        backend.simulate_custom_focus(handle);
        let _ = core.drain_events();
        core.blur(id);
        assert!(!state.borrow().custom_views[&handle].focused);

        // Generic destroy() tears down custom view cleanly.
        core.destroy(id);
        assert_eq!(core.custom_view_count(), 0);
        assert!(state.borrow().custom_views.is_empty());

        // Recreate focused custom view to verify deterministic Drop teardown.
        core.create_custom_view(&spec).unwrap();
        let h2 = core.custom_view_handle(id).unwrap();
        backend.simulate_custom_focus(h2);
        let _ = core.drain_events();
        state.borrow_mut().ops.clear();
    }

    let s = state.borrow();
    assert!(s.custom_views.is_empty());
    assert_eq!(
        s.ops,
        vec![FakeMacOsOp::Blur(2), FakeMacOsOp::DestroyView(2)]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn real_macos_host_rejects_null_parent_on_custom_view_gracefully() {
    // SAFETY: Null pointer is never dereferenced because `create_custom_view` rejects null/off-main-thread.
    #[allow(unsafe_code)]
    let mut host = unsafe { super::MacOsNativeViewHost::new(std::ptr::null_mut(), 400.0) };
    let res = host.create_custom_view(&NativeCustomViewState::new(
        WidgetId::new(1),
        NativeViewKind::Custom {
            view_type: "null-parent".into(),
        },
        Rect::new(0.0, 0.0, 100.0, 50.0),
    ));
    assert!(res.is_err());
    assert_eq!(host.custom_view_count(), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn real_macos_delegate_registers_appkit_control_text_editing_selectors() {
    use objc2::{ClassType, sel};

    let cls = super::delegate::MacOsFieldDelegate::class();
    assert!(cls.responds_to(sel!(controlTextDidBeginEditing:)));
    assert!(cls.responds_to(sel!(controlTextDidChange:)));
    assert!(cls.responds_to(sel!(controlTextDidEndEditing:)));
}
