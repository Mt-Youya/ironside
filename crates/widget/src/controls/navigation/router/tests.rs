//! Unit tests for [`RouterView`], [`LazyRoute`], [`LazyRouteRegistry`], and [`UnmountPolicy`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::geometry::Size;
use ironside_reactivity::{Effect, Memo, Signal, on_cleanup};

use crate::test_seam::UiTestHarness;

use super::{
    LazyRoute, LazyRouteMetrics, LazyRouteRegistry, NavigationStack, RouteEntry, RouterView,
    UnmountPolicy,
};

struct PageComponent {
    label: String,
    counter: Signal<i32>,
    doubled: Memo<i32>,
}

impl Component for PageComponent {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::text(format!(
            "{}: {} (x2={})",
            self.label,
            self.counter.get(),
            self.doubled.get()
        ))
    }
}

fn viewport() -> Size<f32> {
    Size::new(640.0, 480.0)
}

#[test]
fn unvisited_lazy_routes_have_zero_factory_invocations_and_zero_state() {
    let home_calls = Rc::new(Cell::new(0usize));
    let heavy_calls = Rc::new(Cell::new(0usize));
    let settings_calls = Rc::new(Cell::new(0usize));

    let hc = Rc::clone(&home_calls);
    let hvc = Rc::clone(&heavy_calls);
    let sc = Rc::clone(&settings_calls);

    let stack = NavigationStack::new(RouteEntry::new("/home", "Home"));
    let router = RouterView::lazy_empty(stack)
        .lazy_route("/home", UnmountPolicy::KeepAlive, move |_, _, scope| {
            hc.set(hc.get() + 1);
            let counter = scope.create_signal(1);
            let doubled = scope.create_memo(move || counter.get() * 2);
            PageComponent {
                label: "Home".into(),
                counter,
                doubled,
            }
        })
        .lazy_route("/heavy", UnmountPolicy::DestroyOnPop, move |_, _, scope| {
            hvc.set(hvc.get() + 1);
            let counter = scope.create_signal(100);
            let doubled = scope.create_memo(move || counter.get() * 2);
            PageComponent {
                label: "Heavy".into(),
                counter,
                doubled,
            }
        })
        .lazy_route("/settings", UnmountPolicy::KeepAlive, move |_, _, scope| {
            sc.set(sc.get() + 1);
            let counter = scope.create_signal(7);
            let doubled = scope.create_memo(move || counter.get() * 2);
            PageComponent {
                label: "Settings".into(),
                counter,
                doubled,
            }
        });

    // Before mount, ZERO routes have been instantiated.
    assert_eq!(home_calls.get(), 0);
    assert_eq!(heavy_calls.get(), 0);
    assert_eq!(settings_calls.get(), 0);
    assert_eq!(
        router.lazy_metrics(),
        LazyRouteMetrics {
            registered_routes: 3,
            mounted_routes: 0,
            mount_count: 0,
            dispose_count: 0,
        }
    );

    let metrics = router.metrics_handle();
    let harness = UiTestHarness::mount(router, viewport());

    // After mounting `/home`, only `/home` is instantiated; `/heavy` and `/settings` remain untouched.
    assert_eq!(home_calls.get(), 1);
    assert_eq!(heavy_calls.get(), 0);
    assert_eq!(settings_calls.get(), 0);
    assert_eq!(
        metrics.snapshot(),
        LazyRouteMetrics {
            registered_routes: 3,
            mounted_routes: 1,
            mount_count: 1,
            dispose_count: 0,
        }
    );
    assert!(
        harness
            .rendered_texts()
            .iter()
            .any(|t| t.contains("Home: 1 (x2=2)"))
    );
}

#[test]
fn destroy_on_pop_disposes_scope_effects_and_recreates_on_reentry() {
    let external_tick = Signal::new(0i32);
    let effect_runs = Rc::new(Cell::new(0usize));
    let factory_calls = Rc::new(Cell::new(0usize));
    let cleanup_calls = Rc::new(Cell::new(0usize));
    let last_signal: Rc<RefCell<Option<Signal<i32>>>> = Rc::new(RefCell::new(None));

    let ef = Rc::clone(&effect_runs);
    let fc = Rc::clone(&factory_calls);
    let cc = Rc::clone(&cleanup_calls);
    let ls = Rc::clone(&last_signal);

    let registry = LazyRouteRegistry::new()
        .route("/home", UnmountPolicy::KeepAlive, |_, _, scope| {
            let counter = scope.create_signal(0);
            let doubled = scope.create_memo(move || counter.get() * 2);
            PageComponent {
                label: "Home".into(),
                counter,
                doubled,
            }
        })
        .route(
            "/details",
            UnmountPolicy::DestroyOnPop,
            move |_, _, scope| {
                let run_idx = fc.get() + 1;
                fc.set(run_idx);

                let cc_inner = Rc::clone(&cc);
                on_cleanup(move || {
                    cc_inner.set(cc_inner.get() + 1);
                });

                let ef_inner = Rc::clone(&ef);
                let _effect = Effect::new(move || {
                    let _ = external_tick.get();
                    ef_inner.set(ef_inner.get() + 1);
                });

                let counter = scope.create_signal(10 * run_idx as i32);
                *ls.borrow_mut() = Some(counter);
                let doubled = scope.create_memo(move || counter.get() * 2);
                PageComponent {
                    label: format!("Details#{run_idx}"),
                    counter,
                    doubled,
                }
            },
        );

    let stack = NavigationStack::new(RouteEntry::new("/home", "Home"));
    let router = RouterView::from_registry(stack.clone(), registry);
    let metrics = router.metrics_handle();
    let mut harness = UiTestHarness::mount(router, viewport());

    // Enter `/details`: factory runs once, effect runs once on mount.
    stack.push(RouteEntry::new("/details", "Details"));
    harness.update();
    assert_eq!(factory_calls.get(), 1);
    assert_eq!(cleanup_calls.get(), 0);
    assert_eq!(effect_runs.get(), 1);
    assert_eq!(metrics.snapshot().mounted_routes, 2);
    assert_eq!(metrics.snapshot().mount_count, 2);
    assert_eq!(metrics.snapshot().dispose_count, 0);

    // Mutate route state and external signal while mounted -> effect fires.
    last_signal.borrow().unwrap().set(77);
    external_tick.set(1);
    harness.update();
    assert_eq!(effect_runs.get(), 2);
    assert!(
        harness
            .rendered_texts()
            .iter()
            .any(|t| t.contains("Details#1: 77 (x2=154)"))
    );

    // Pop `/details`: Scope must be disposed immediately, stopping its Effect and running on_cleanup.
    assert!(stack.pop().is_some());
    harness.update();
    assert_eq!(cleanup_calls.get(), 1);
    assert_eq!(metrics.snapshot().mounted_routes, 1);
    assert_eq!(metrics.snapshot().dispose_count, 1);

    let runs_after_dispose = effect_runs.get();
    external_tick.set(2);
    assert_eq!(
        effect_runs.get(),
        runs_after_dispose,
        "disposed route Effect must no longer react to upstream signals"
    );

    // Re-enter `/details`: fresh instance created with reset state (`Details#2: 20`).
    stack.push(RouteEntry::new("/details", "Details"));
    harness.update();
    assert_eq!(factory_calls.get(), 2);
    assert_eq!(metrics.snapshot().mount_count, 3);
    assert_eq!(metrics.snapshot().mounted_routes, 2);
    assert!(
        harness
            .rendered_texts()
            .iter()
            .any(|t| t.contains("Details#2: 20 (x2=40)"))
    );
}

#[test]
fn keep_alive_preserves_state_across_switches_without_rerunning_factory() {
    let tab_a_calls = Rc::new(Cell::new(0usize));
    let tab_a_cleanups = Rc::new(Cell::new(0usize));
    let tab_a_signal: Rc<RefCell<Option<Signal<i32>>>> = Rc::new(RefCell::new(None));

    let ac = Rc::clone(&tab_a_calls);
    let acl = Rc::clone(&tab_a_cleanups);
    let asig = Rc::clone(&tab_a_signal);

    let stack = NavigationStack::new(RouteEntry::new("/tab-a", "Tab A"));
    let router = RouterView::lazy(
        stack.clone(),
        vec![
            LazyRoute::new("/tab-a", move |_, _, scope| {
                ac.set(ac.get() + 1);
                let acl_inner = Rc::clone(&acl);
                scope.on_cleanup(move || acl_inner.set(acl_inner.get() + 1));
                let counter = scope.create_signal(5);
                *asig.borrow_mut() = Some(counter);
                let doubled = scope.create_memo(move || counter.get() * 2);
                PageComponent {
                    label: "TabA".into(),
                    counter,
                    doubled,
                }
            })
            .keep_alive(),
            LazyRoute::new("/tab-b", |_, _, scope| {
                let counter = scope.create_signal(9);
                let doubled = scope.create_memo(move || counter.get() * 2);
                PageComponent {
                    label: "TabB".into(),
                    counter,
                    doubled,
                }
            })
            .keep_alive(),
        ],
    );
    let metrics = router.metrics_handle();
    let mut harness = UiTestHarness::mount(router, viewport());

    assert_eq!(tab_a_calls.get(), 1);
    tab_a_signal.borrow().unwrap().set(42);
    harness.update();

    // Switch to `/tab-b` and back to `/tab-a`.
    stack.replace(RouteEntry::new("/tab-b", "Tab B"));
    harness.update();
    assert_eq!(tab_a_cleanups.get(), 0);
    assert_eq!(metrics.snapshot().mounted_routes, 2);
    assert_eq!(metrics.snapshot().dispose_count, 0);

    stack.replace(RouteEntry::new("/tab-a", "Tab A"));
    harness.update();
    assert_eq!(
        tab_a_calls.get(),
        1,
        "KeepAlive route must not re-run factory"
    );
    assert_eq!(metrics.snapshot().mount_count, 2);
    assert!(
        harness
            .rendered_texts()
            .iter()
            .any(|t| t.contains("TabA: 42 (x2=84)"))
    );
}

#[test]
fn fallback_and_explicit_eviction_update_metrics_accurately() {
    let cleanup_count = Rc::new(Cell::new(0usize));
    let cc = Rc::clone(&cleanup_count);

    let stack = NavigationStack::new(RouteEntry::new("/home", "Home"));
    let router = RouterView::lazy_empty(stack.clone())
        .lazy_route("/home", UnmountPolicy::KeepAlive, move |_, _, scope| {
            let cc_inner = Rc::clone(&cc);
            scope.on_cleanup(move || cc_inner.set(cc_inner.get() + 1));
            let counter = scope.create_signal(3);
            let doubled = scope.create_memo(move || counter.get() * 2);
            PageComponent {
                label: "Home".into(),
                counter,
                doubled,
            }
        })
        .with_fallback(|entry, _, _| WidgetNode::text(format!("Custom 404: {}", entry.path)));

    assert!(!router.evict_route("/home"));
    let metrics = router.metrics_handle();
    let mut harness = UiTestHarness::mount(router, viewport());
    assert_eq!(metrics.snapshot().mounted_routes, 1);

    stack.push(RouteEntry::new("/unknown", "Missing"));
    harness.update();
    assert!(
        harness
            .rendered_texts()
            .iter()
            .any(|t| t.contains("Custom 404: /unknown"))
    );

    // Dropping the harness disposes the mounted KeepAlive scope automatically.
    drop(harness);
    assert_eq!(cleanup_count.get(), 1);
    assert_eq!(metrics.snapshot(), LazyRouteMetrics::default());
}
