//! Declarative desktop menu bar and system tray specifications with optional native builders.

/// Single entry inside an [`AppMenuSpec`] or nested submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntrySpec {
    Item {
        id: String,
        label: String,
        enabled: bool,
    },
    Separator,
    Submenu {
        title: String,
        items: Vec<MenuEntrySpec>,
    },
}

impl MenuEntrySpec {
    /// Creates an enabled menu item entry.
    pub fn item(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Item {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    /// Creates a disabled menu item entry.
    pub fn disabled_item(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Item {
            id: id.into(),
            label: label.into(),
            enabled: false,
        }
    }

    /// Creates a visual separator entry.
    pub const fn separator() -> Self {
        Self::Separator
    }

    /// Creates a nested submenu entry.
    pub fn submenu(title: impl Into<String>, items: Vec<MenuEntrySpec>) -> Self {
        Self::Submenu {
            title: title.into(),
            items,
        }
    }
}

/// High-level declarative application or context menu tree specification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppMenuSpec {
    pub entries: Vec<MenuEntrySpec>,
}

impl AppMenuSpec {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_entries(entries: Vec<MenuEntrySpec>) -> Self {
        Self { entries }
    }

    pub fn entry(mut self, entry: MenuEntrySpec) -> Self {
        self.entries.push(entry);
        self
    }

    pub fn item(mut self, id: impl Into<String>, label: impl Into<String>, enabled: bool) -> Self {
        self.entries.push(MenuEntrySpec::Item {
            id: id.into(),
            label: label.into(),
            enabled,
        });
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(MenuEntrySpec::Separator);
        self
    }

    pub fn submenu(mut self, title: impl Into<String>, items: Vec<MenuEntrySpec>) -> Self {
        self.entries.push(MenuEntrySpec::Submenu {
            title: title.into(),
            items,
        });
        self
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Recursively collects all menu item IDs in depth-first traversal order.
    pub fn item_ids(&self) -> Vec<&str> {
        fn collect<'a>(entries: &'a [MenuEntrySpec], out: &mut Vec<&'a str>) {
            for entry in entries {
                match entry {
                    MenuEntrySpec::Item { id, .. } => out.push(id.as_str()),
                    MenuEntrySpec::Separator => {}
                    MenuEntrySpec::Submenu { items, .. } => collect(items, out),
                }
            }
        }
        let mut ids = Vec::new();
        collect(&self.entries, &mut ids);
        ids
    }
}

/// High-level declarative system tray configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayConfig {
    pub tooltip: String,
    pub menu: Option<AppMenuSpec>,
}

impl TrayConfig {
    pub fn new(tooltip: impl Into<String>) -> Self {
        Self {
            tooltip: tooltip.into(),
            menu: None,
        }
    }

    pub fn with_menu(mut self, menu: AppMenuSpec) -> Self {
        self.menu = Some(menu);
        self
    }
}

#[cfg(all(
    any(feature = "desktop-menus", feature = "desktop-tray"),
    any(target_os = "macos", target_os = "windows")
))]
macro_rules! define_menu_builder {
    ($fn_name:ident, $sub_fn_name:ident, $($menu_mod:ident)::+) => {
        fn $sub_fn_name(
            submenu: &$($menu_mod)::+::Submenu,
            entries: &[MenuEntrySpec],
        ) -> Result<(), String> {
            for entry in entries {
                match entry {
                    MenuEntrySpec::Item { id, label, enabled } => {
                        let item = $($menu_mod)::+::MenuItem::with_id(
                            id.as_str(),
                            label.as_str(),
                            *enabled,
                            None,
                        );
                        submenu.append(&item).map_err(|err| err.to_string())?;
                    }
                    MenuEntrySpec::Separator => {
                        let sep = $($menu_mod)::+::PredefinedMenuItem::separator();
                        submenu.append(&sep).map_err(|err| err.to_string())?;
                    }
                    MenuEntrySpec::Submenu { title, items } => {
                        let child = $($menu_mod)::+::Submenu::new(title.as_str(), true);
                        $sub_fn_name(&child, items)?;
                        submenu.append(&child).map_err(|err| err.to_string())?;
                    }
                }
            }
            Ok(())
        }

        fn $fn_name(spec: &AppMenuSpec) -> Result<$($menu_mod)::+::Menu, String> {
            #[cfg(target_os = "macos")]
            if objc2::MainThreadMarker::new().is_none() {
                return Err("native macOS menus must be created on the main thread".to_string());
            }
            let menu = $($menu_mod)::+::Menu::new();
            for entry in &spec.entries {
                match entry {
                    MenuEntrySpec::Item { id, label, enabled } => {
                        let item = $($menu_mod)::+::MenuItem::with_id(
                            id.as_str(),
                            label.as_str(),
                            *enabled,
                            None,
                        );
                        menu.append(&item).map_err(|err| err.to_string())?;
                    }
                    MenuEntrySpec::Separator => {
                        let sep = $($menu_mod)::+::PredefinedMenuItem::separator();
                        menu.append(&sep).map_err(|err| err.to_string())?;
                    }
                    MenuEntrySpec::Submenu { title, items } => {
                        let child = $($menu_mod)::+::Submenu::new(title.as_str(), true);
                        $sub_fn_name(&child, items)?;
                        menu.append(&child).map_err(|err| err.to_string())?;
                    }
                }
            }
            Ok(menu)
        }
    };
}

#[cfg(all(
    feature = "desktop-menus",
    any(target_os = "macos", target_os = "windows")
))]
define_menu_builder!(build_muda_menu_inner, append_muda_submenu, muda);

/// Builds a native [`muda::Menu`] from a declarative [`AppMenuSpec`].
#[cfg(all(
    feature = "desktop-menus",
    any(target_os = "macos", target_os = "windows")
))]
pub fn build_muda_menu(spec: &AppMenuSpec) -> Result<muda::Menu, String> {
    build_muda_menu_inner(spec)
}

#[cfg(all(
    feature = "desktop-tray",
    any(target_os = "macos", target_os = "windows")
))]
define_menu_builder!(build_tray_menu_inner, append_tray_submenu, tray_icon::menu);

/// Builds a pre-configured [`tray_icon::TrayIconBuilder`] from a declarative [`TrayConfig`].
///
/// Callers can attach an icon (`.with_icon(...)`) or further customize the builder before calling
/// `.build()`.
#[cfg(all(
    feature = "desktop-tray",
    any(target_os = "macos", target_os = "windows")
))]
pub fn build_tray_icon_builder(config: &TrayConfig) -> Result<tray_icon::TrayIconBuilder, String> {
    let mut builder = tray_icon::TrayIconBuilder::new();
    if !config.tooltip.is_empty() {
        builder = builder.with_tooltip(&config.tooltip);
    }
    if let Some(menu_spec) = &config.menu {
        let menu = build_tray_menu_inner(menu_spec)?;
        builder = builder.with_menu(Box::new(menu));
    }
    Ok(builder)
}

/// Builds a live [`tray_icon::TrayIcon`] from a declarative [`TrayConfig`] and RGBA icon pixels.
#[cfg(all(
    feature = "desktop-tray",
    any(target_os = "macos", target_os = "windows")
))]
pub fn build_tray_icon(
    config: &TrayConfig,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
) -> Result<tray_icon::TrayIcon, String> {
    let icon = tray_icon::Icon::from_rgba(rgba, width, height).map_err(|err| err.to_string())?;
    build_tray_icon_builder(config)?
        .with_icon(icon)
        .build()
        .map_err(|err| err.to_string())
}
