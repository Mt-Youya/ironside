//! Optional first-class desktop OS integrations (system clipboard, native file dialogs,
//! native menus, system tray, desktop notifications, global hotkeys, and deep-link URL schemes).

pub mod deep_link;
pub mod hotkey;
pub mod menu_tray;
pub mod notify;
pub mod preferences;

#[cfg(test)]
mod deep_link_tests;
#[cfg(test)]
mod tests;

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
use std::path::PathBuf;

#[cfg(all(feature = "desktop-clipboard", not(target_arch = "wasm32")))]
use std::sync::Mutex;

#[cfg(all(feature = "desktop-clipboard", not(target_arch = "wasm32")))]
use ironside_core::component::{Clipboard, ClipboardText};

pub use deep_link::{DeepLinkUri, UrlSchemeRegistration, parse_launch_deep_links, percent_decode};
pub use hotkey::{
    GlobalHotkeyEvent, GlobalHotkeyManager, GlobalHotkeySpec, map_macos_keycode,
    map_macos_modifiers, map_windows_modifiers, map_windows_virtual_key, map_x11_keysym,
    map_x11_modifiers,
};
pub use preferences::{
    PreferredColorScheme, SystemVisualPreferences, query_system_visual_preferences,
};

#[cfg(all(
    feature = "desktop-menus",
    any(target_os = "macos", target_os = "windows")
))]
pub use menu_tray::build_muda_menu;
pub use menu_tray::{AppMenuSpec, MenuEntrySpec, TrayConfig};
#[cfg(all(
    feature = "desktop-tray",
    any(target_os = "macos", target_os = "windows")
))]
pub use menu_tray::{build_tray_icon, build_tray_icon_builder};
#[cfg(all(
    feature = "desktop-menus",
    any(target_os = "macos", target_os = "windows")
))]
pub use muda;
pub use notify::{
    NotificationSpec, build_linux_notify_send_args, build_macos_osascript,
    build_windows_powershell_script, escape_applescript_string, escape_windows_toast_text,
    send_desktop_notification,
};
#[cfg(all(
    feature = "desktop-tray",
    any(target_os = "macos", target_os = "windows")
))]
pub use tray_icon;

/// Native OS clipboard implementing [`ironside_core::component::Clipboard`] via `arboard`.
///
/// Lazily connects to the host clipboard and gracefully degrades on headless displays without
/// panicking.
#[cfg(all(feature = "desktop-clipboard", not(target_arch = "wasm32")))]
pub struct SystemClipboard {
    inner: Mutex<Option<arboard::Clipboard>>,
}

#[cfg(all(feature = "desktop-clipboard", not(target_arch = "wasm32")))]
impl SystemClipboard {
    /// Connects to the host OS clipboard, returning `None` on headless environments with no display.
    pub fn try_new() -> Option<Self> {
        arboard::Clipboard::new().ok().map(|cb| Self {
            inner: Mutex::new(Some(cb)),
        })
    }

    /// Creates a lazy clipboard adapter that connects on first read/write.
    pub fn new_lazy() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    fn with_clipboard<R>(&self, f: impl FnOnce(&mut arboard::Clipboard) -> R) -> Option<R> {
        let mut guard = self.inner.lock().ok()?;
        if guard.is_none() {
            *guard = arboard::Clipboard::new().ok();
        }
        guard.as_mut().map(f)
    }
}

#[cfg(all(feature = "desktop-clipboard", not(target_arch = "wasm32")))]
impl Clipboard for SystemClipboard {
    fn read_text(&self) -> ClipboardText {
        let text = self.with_clipboard(|cb| cb.get_text().ok()).flatten();
        ClipboardText::Ready(text)
    }

    fn write_text(&self, text: &str) {
        let _ = self.with_clipboard(|cb| cb.set_text(text.to_owned()));
    }
}

/// Extension filter pair passed to native file open/save dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

impl FileDialogFilter {
    pub fn new(
        name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            name: name.into(),
            extensions: extensions.into_iter().map(Into::into).collect(),
        }
    }
}

/// Configuration for native open/save file and folder dialogs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDialogRequest {
    pub title: Option<String>,
    pub default_file_name: Option<String>,
    pub filters: Vec<FileDialogFilter>,
}

impl FileDialogRequest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn default_file_name(mut self, name: impl Into<String>) -> Self {
        self.default_file_name = Some(name.into());
        self
    }

    pub fn filter(mut self, filter: FileDialogFilter) -> Self {
        self.filters.push(filter);
        self
    }
}

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
fn build_rfd_dialog(req: &FileDialogRequest) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new();
    if let Some(title) = &req.title {
        dialog = dialog.set_title(title);
    }
    if let Some(file_name) = &req.default_file_name {
        dialog = dialog.set_file_name(file_name);
    }
    for f in &req.filters {
        let exts: Vec<&str> = f.extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(&f.name, &exts);
    }
    dialog
}

/// Opens a native single-file chooser dialog on desktop platforms.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_file(req: &FileDialogRequest) -> Option<PathBuf> {
    build_rfd_dialog(req).pick_file()
}

/// Opens a native multi-file chooser dialog on desktop platforms.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_files(req: &FileDialogRequest) -> Option<Vec<PathBuf>> {
    build_rfd_dialog(req).pick_files()
}

/// Opens a native folder chooser dialog on desktop platforms.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_folder(req: &FileDialogRequest) -> Option<PathBuf> {
    build_rfd_dialog(req).pick_folder()
}

/// Opens a native save-file chooser dialog on desktop platforms.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn save_file(req: &FileDialogRequest) -> Option<PathBuf> {
    build_rfd_dialog(req).save_file()
}

/// Opens a native single-file chooser dialog asynchronously without blocking the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_file_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("ironside-file-dialog".into())
        .spawn(move || {
            let result = pick_file(&req);
            on_complete(result);
        });
}

/// Opens a native multi-file chooser dialog asynchronously without blocking the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_files_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<Vec<PathBuf>>) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("ironside-file-dialog".into())
        .spawn(move || {
            let result = pick_files(&req);
            on_complete(result);
        });
}

/// Opens a native folder chooser dialog asynchronously without blocking the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_folder_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("ironside-file-dialog".into())
        .spawn(move || {
            let result = pick_folder(&req);
            on_complete(result);
        });
}

/// Opens a native save-file chooser dialog asynchronously without blocking the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn save_file_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("ironside-file-dialog".into())
        .spawn(move || {
            let result = save_file(&req);
            on_complete(result);
        });
}
