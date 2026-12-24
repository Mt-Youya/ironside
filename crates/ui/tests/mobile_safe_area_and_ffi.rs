use std::cell::Cell;
use std::rc::Rc;

use ironside_ui::mobile_bridge::{
    ironside_app_create_registered, ironside_app_destroy, ironside_app_state,
    register_mobile_app_factory,
};
use ironside_ui::widget::Button;
use ironside_ui::*;

struct SafeAreaButtonPage {
    clicks: Rc<Cell<usize>>,
}

impl Component for SafeAreaButtonPage {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let clicks = Rc::clone(&self.clicks);
        WidgetNode::container(vec![WidgetNode::component(
            Button::new("Tap Me")
                .on_click(move || clicks.set(clicks.get() + 1))
                .style(Style::empty().size(120.0, 44.0))
                .semantic_key(SemanticKey::new("page/tap").unwrap()),
        )])
        .with_style(
            Style::empty()
                .flex_col()
                .width_percent(100.0)
                .height_percent(100.0),
        )
    }
}

#[test]
fn safe_area_insets_shrink_root_layout_and_viewport_offset_aligns_hit_test_1_to_1() {
    let clicks = Rc::new(Cell::new(0usize));
    let mut ctrl = AppController::new();
    ctrl.start(SafeAreaButtonPage {
        clicks: Rc::clone(&clicks),
    });
    ctrl.attach_headless_surface(800, 1200, 2.0)
        .expect("attach headless");

    // Apply four-sided safe area (logical viewport 400x600 -> safe layout 340x510).
    ctrl.set_safe_area_insets(SafeAreaInsets::new(50.0, 20.0, 40.0, 40.0));
    let app = ctrl.app().unwrap();
    let root_id = app.runtime().widget_tree().unwrap().root().id();
    let root_rect = app.layout().geometry(root_id).unwrap().rect;
    assert!(
        (root_rect.width - 340.0).abs() < 1.0,
        "got {}",
        root_rect.width
    );
    assert!(
        (root_rect.height - 510.0).abs() < 1.0,
        "got {}",
        root_rect.height
    );

    // Button is at layout (0, 0, 120, 44), rendered at screen logical (40, 50, 120, 44) due to
    // viewport_offset = (40, 50). Tapping at physical (120, 130) => screen logical (60, 65)
    // must hit the button 1:1!
    assert!(ctrl.on_touch(TouchPhase::Down, 120.0, 130.0));
    assert_eq!(clicks.get(), 1);

    // Tapping at physical (10, 10) => screen logical (5, 5) is inside top/left safe-area inset
    // (above/left of rendered button) and must NOT hit the button.
    let _ = ctrl.on_touch(TouchPhase::Up, 120.0, 130.0);
    let _ = ctrl.on_touch(TouchPhase::Down, 10.0, 10.0);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn generic_mobile_ffi_factory_creates_custom_registered_app() {
    struct CustomApp;
    impl Component for CustomApp {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::text("Custom Business App")
        }
    }

    register_mobile_app_factory("acme_business_app", || {
        let mut ctrl = AppController::new();
        ctrl.start(CustomApp);
        ctrl
    });

    #[allow(unsafe_code)]
    unsafe {
        let missing = b"unknown_factory";
        assert!(ironside_app_create_registered(missing.as_ptr(), missing.len()).is_null());

        let name = b"acme_business_app";
        let handle = ironside_app_create_registered(name.as_ptr(), name.len());
        assert!(!handle.is_null());
        assert_eq!(ironside_app_state(handle), 1); // StartedNoSurface
        ironside_app_destroy(handle);
    }
}
