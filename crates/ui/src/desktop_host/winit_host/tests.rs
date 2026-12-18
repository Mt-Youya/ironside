use ironside_platform::WindowConfig;
use ironside_widget::SystemColorScheme;
use winit::window::Theme;

use super::{build_window_attributes, map_winit_theme};

#[test]
fn maps_winit_themes_to_system_color_scheme() {
    assert_eq!(map_winit_theme(Theme::Light), SystemColorScheme::Light);
    assert_eq!(map_winit_theme(Theme::Dark), SystemColorScheme::Dark);
}

#[test]
fn build_window_attributes_applies_child_window_config_fields() {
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
    assert_eq!(attrs.window_level, winit::window::WindowLevel::AlwaysOnTop);
    assert!(attrs.min_inner_size.is_some());
}
