use crate::prelude::*;

struct CounterView(Signal<usize>);

impl Component for CounterView {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let count = self.0;
        rsx! {
            <Col surface p={16} gap={10}>
                <Row items-center gap={12}>
                    <Text title_md>"Count: " {count.get()}</Text>
                    <Spacer />
                    <PrimaryButton on_click={count.updater(|n| *n += 1)}>
                        "Increment"
                    </PrimaryButton>
                </Row>
            </Col>
        }
    }
}

#[test]
fn desktop_session_renders_and_updates_count_on_real_pointer_click() {
    let mut session = DesktopSession::new(CounterView(signal(0)), 420, 180);
    assert!(session.contains_text("Count: 0"));
    let scene = session.build_scene().expect("initial RenderScene");
    assert!(!scene.draw_calls.is_empty());

    assert!(session.click_text("Increment"));
    assert!(session.contains_text("Count: 1"));
    assert!(!session.contains_text("Count: 0"));
}

#[cfg(feature = "desktop")]
#[test]
fn desktop_session_exports_default_accesskit_tree_and_handles_at_click() {
    use ironside_platform::a11y::accesskit;

    let mut session = DesktopSession::new(CounterView(signal(0)), 420, 180);
    let ak = session
        .export_accesskit_update(true)
        .expect("default AccessKit tree update");
    assert_eq!(
        ak.tree.as_ref().and_then(|t| t.toolkit_name.as_deref()),
        Some("Ironside")
    );

    let (btn_id, _) = ak
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::Button && node.label() == Some("Increment")
        })
        .expect("AccessKit tree must expose Increment button by default");

    let click = accesskit::ActionRequest {
        action: accesskit::Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: *btn_id,
        data: None,
    };
    assert!(session.dispatch_accesskit_action(&click));
    assert!(session.contains_text("Count: 1"));

    let delta = session
        .export_accesskit_update(false)
        .expect("incremental AccessKit update after state change");
    assert!(delta.tree.is_none());
    assert!(
        delta
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Count: 1")),
        "incremental AccessKit update must reflect updated Count: 1 text"
    );
}

#[test]
fn non_dismissible_modal_backdrop_click_preserves_inner_focus() {
    use ironside_core::component::{DismissPolicy, OverlaySpec};

    struct ModalHost;
    impl Component for ModalHost {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::container(vec![WidgetNode::overlay(
                OverlaySpec::modal().with_dismiss(DismissPolicy {
                    outside_pointer: false,
                    escape: false,
                }),
                WidgetNode::container(vec![WidgetNode::component(Button::new("ModalAction"))])
                    .with_style(Style::default().width(140.0).height(44.0)),
            )])
            .with_style(Style::default().width(400.0).height(300.0))
        }
    }

    let mut session = DesktopSession::new(ModalHost, 400, 300);
    session.focus_next();
    let focused_before = session.runtime().focused_widget();
    assert!(
        focused_before.is_some(),
        "modal auto-focus should focus ModalAction"
    );

    // Click outside the 140x44 modal content (on the backdrop) where outside_pointer == false.
    session.click_logical(350.0, 260.0);
    assert_eq!(
        session.runtime().focused_widget(),
        focused_before,
        "clicking backdrop of non-dismissible modal must preserve focus inside modal"
    );
}
