//! Cross-platform native zero-subprocess desktop OS notifications (ADR-0027 §1).
//!
//! - macOS: native `UNUserNotificationCenter` (App Sandbox compliant; no `osascript` subprocess)
//! - Windows: native Win32 `Shell_NotifyIconW` (`NIF_INFO` Action Center / balloon Toast with
//!   deferred async `NIM_DELETE` cleanup so the notification stays visible; no `powershell`)
//! - Linux: pure-Rust D-Bus `org.freedesktop.Notifications.Notify` (no `notify-send` subprocess)

mod platform;

use std::sync::{Arc, OnceLock, RwLock};

/// Interactive action button attached to a desktop notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationAction {
    pub id: String,
    pub label: String,
}

impl NotificationAction {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// Callback event emitted when a user activates a desktop notification or one of its actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationActivationEvent {
    pub notification_id: u32,
    pub action_id: Option<String>,
}

type NotificationActivationHandler = Arc<dyn Fn(NotificationActivationEvent) + Send + Sync>;

fn activation_handler_slot() -> &'static RwLock<Option<NotificationActivationHandler>> {
    static HANDLER: OnceLock<RwLock<Option<NotificationActivationHandler>>> = OnceLock::new();
    HANDLER.get_or_init(|| RwLock::new(None))
}

/// Registers a global activation callback notified when a user clicks a desktop notification.
pub fn set_notification_activation_handler(
    handler: impl Fn(NotificationActivationEvent) + Send + Sync + 'static,
) {
    if let Ok(mut guard) = activation_handler_slot().write() {
        *guard = Some(Arc::new(handler));
    }
}

/// Clears any registered desktop notification activation callback.
pub fn clear_notification_activation_handler() {
    if let Ok(mut guard) = activation_handler_slot().write() {
        *guard = None;
    }
}

/// Dispatches a notification activation event to the registered handler (if any).
pub fn dispatch_notification_activation(event: NotificationActivationEvent) -> bool {
    let handler = activation_handler_slot()
        .read()
        .ok()
        .and_then(|guard| guard.clone());
    if let Some(cb) = handler {
        cb(event);
        true
    } else {
        false
    }
}

/// Declarative cross-platform desktop notification payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotificationSpec {
    pub title: String,
    pub body: String,
    pub subtitle: Option<String>,
    pub actions: Vec<NotificationAction>,
}

impl NotificationSpec {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            subtitle: None,
            actions: Vec::new(),
        }
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn with_action(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.actions.push(NotificationAction::new(id, label));
        self
    }
}

/// Escapes a string for safe double-quoted literal serialization.
pub fn escape_applescript_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Formats a declarative AppleScript expression for compatibility/diagnostics (never spawned by
/// [`send_desktop_notification`], which uses native `UNUserNotificationCenter`).
pub fn build_macos_osascript(spec: &NotificationSpec) -> String {
    let body = escape_applescript_string(&spec.body);
    let title = escape_applescript_string(&spec.title);
    match spec.subtitle.as_deref().filter(|s| !s.is_empty()) {
        Some(sub) => format!(
            "display notification \"{body}\" with title \"{title}\" subtitle \"{}\"",
            escape_applescript_string(sub)
        ),
        None => format!("display notification \"{body}\" with title \"{title}\""),
    }
}

pub(super) fn sanitize_plain_arg(input: &str) -> String {
    input
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

/// Formats sanitized summary/body fields compatible with freedesktop notification payloads.
pub fn build_linux_notify_send_args(spec: &NotificationSpec) -> Vec<String> {
    let summary = sanitize_plain_arg(&spec.title);
    let body_clean = sanitize_plain_arg(&spec.body);
    let combined_body = combine_subtitle_and_body(spec.subtitle.as_deref(), &body_clean);

    let mut args = vec!["--".to_string(), summary];
    if !combined_body.is_empty() {
        args.push(combined_body);
    }
    args
}

pub(super) fn combine_subtitle_and_body(subtitle: Option<&str>, body: &str) -> String {
    match subtitle.map(sanitize_plain_arg) {
        Some(sub) if !sub.is_empty() && !body.is_empty() => format!("{sub}\n{body}"),
        Some(sub) if !sub.is_empty() => sub,
        _ => body.to_string(),
    }
}

/// Escapes text for WinRT Toast XML payload serialization.
pub fn escape_windows_toast_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Builds a WinRT Toast Generic XML template string for diagnostics/native Toast binding.
pub fn build_windows_toast_xml(spec: &NotificationSpec) -> String {
    let mut lines = String::new();
    lines.push_str(&format!(
        "<text>{}</text>",
        escape_windows_toast_text(&spec.title)
    ));
    if let Some(sub) = spec.subtitle.as_deref().filter(|s| !s.is_empty()) {
        lines.push_str(&format!("<text>{}</text>", escape_windows_toast_text(sub)));
    }
    if !spec.body.is_empty() {
        lines.push_str(&format!(
            "<text>{}</text>",
            escape_windows_toast_text(&spec.body)
        ));
    }
    let actions_xml = if spec.actions.is_empty() {
        String::new()
    } else {
        let mut buf = String::from("<actions>");
        for act in &spec.actions {
            buf.push_str(&format!(
                "<action content=\"{}\" arguments=\"{}\" activationType=\"foreground\"/>",
                escape_windows_toast_text(&act.label),
                escape_windows_toast_text(&act.id)
            ));
        }
        buf.push_str("</actions>");
        buf
    };
    format!(
        "<toast><visual><binding template=\"ToastGeneric\">{lines}</binding></visual>{actions_xml}</toast>"
    )
}

/// Legacy compatibility formatter returning a single-line Toast script representation (never
/// spawned by [`send_desktop_notification`], which uses native Win32/Toast APIs directly).
pub fn build_windows_powershell_script(spec: &NotificationSpec) -> String {
    let xml = build_windows_toast_xml(spec);
    format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
         [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; \
         $xml = New-Object Windows.Data.Xml.Dom.XmlDocument; \
         $xml.LoadXml('{xml}'); \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Ironside').Show($toast)"
    )
}

/// Dispatches a native OS desktop notification without spawning any external shell subprocess.
///
/// Returns the assigned notification identifier on success or a structured platform error when
/// running in a headless/unbundled environment.
pub fn send_desktop_notification_with_id(spec: &NotificationSpec) -> Result<u32, String> {
    if spec.title.trim().is_empty() && spec.body.trim().is_empty() {
        return Err("notification title and body cannot both be empty".to_string());
    }

    #[cfg(target_arch = "wasm32")]
    {
        Err("desktop notifications are unsupported on wasm".to_string())
    }

    #[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
    {
        platform::send_macos_native(spec)
    }

    #[cfg(all(not(target_arch = "wasm32"), target_os = "linux"))]
    {
        platform::send_linux_dbus(spec)
    }

    #[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
    {
        platform::send_windows_native(spec)
    }

    #[cfg(not(any(
        target_arch = "wasm32",
        target_os = "macos",
        target_os = "linux",
        target_os = "windows"
    )))]
    {
        Err("desktop notifications are unsupported on this platform".to_string())
    }
}

/// Dispatches a native OS desktop notification via platform-native APIs (zero subprocesses).
pub fn send_desktop_notification(spec: &NotificationSpec) -> Result<(), String> {
    send_desktop_notification_with_id(spec).map(|_| ())
}
