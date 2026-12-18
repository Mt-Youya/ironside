use ironside_platform::{WindowConfig, WindowHandle};
use ironside_widget::SystemColorScheme;
use winit::window::Theme;

use super::runner::resolve_close_action_policy;
use super::{build_window_attributes, map_winit_theme};
use crate::desktop_host::CloseAction;

#[test]
fn maps_winit_themes_to_system_color_scheme() {
    assert_eq!(map_winit_theme(Theme::Light), SystemColorScheme::Light);
    assert_eq!(map_winit_theme(Theme::Dark), SystemColorScheme::Dark);
}

#[test]
fn build_window_attributes_applies_child_window_config_and_hides_start_minimized() {
    let config = WindowConfig::new("Drop Target", 220, 156)
        .with_min_size(220, 156)
        .with_resizable(false)
        .with_decorations(false)
        .with_always_on_top(true)
        .with_start_minimized(true);

    let attrs = build_window_attributes(&config);
    assert_eq!(attrs.title, "Drop Target");
    assert!(!attrs.resizable);
    assert!(!attrs.decorations);
    assert!(!attrs.visible);
    assert_eq!(attrs.window_level, winit::window::WindowLevel::AlwaysOnTop);
    assert!(attrs.min_inner_size.is_some());
}

#[test]
fn close_action_policy_prefers_per_window_hook_then_primary_hook_then_close_default() {
    let primary = WindowHandle(1);
    let child = WindowHandle(2);

    // Per-window hook takes precedence for both primary and child windows.
    assert_eq!(
        resolve_close_action_policy(
            primary,
            true,
            Some(|h: WindowHandle| if h == primary {
                CloseAction::Hide
            } else {
                CloseAction::Ignore
            }),
            Some(|| CloseAction::Close),
        ),
        CloseAction::Hide
    );
    assert_eq!(
        resolve_close_action_policy(
            child,
            false,
            Some(|h: WindowHandle| if h == primary {
                CloseAction::Hide
            } else {
                CloseAction::Ignore
            }),
            Some(|| CloseAction::Hide),
        ),
        CloseAction::Ignore
    );

    // Legacy single-window hook applies only to the primary window; child defaults to Close.
    assert_eq!(
        resolve_close_action_policy::<fn(WindowHandle) -> CloseAction, _>(
            primary,
            true,
            None,
            Some(|| CloseAction::Hide),
        ),
        CloseAction::Hide
    );
    assert_eq!(
        resolve_close_action_policy::<fn(WindowHandle) -> CloseAction, _>(
            child,
            false,
            None,
            Some(|| CloseAction::Hide),
        ),
        CloseAction::Close
    );
}
