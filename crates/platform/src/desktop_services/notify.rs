//! Cross-platform non-blocking desktop OS notifications with injection-safe escaping.

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
use std::process::{Command, Stdio};

/// Declarative cross-platform desktop notification payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotificationSpec {
    pub title: String,
    pub body: String,
    pub subtitle: Option<String>,
}

impl NotificationSpec {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            subtitle: None,
        }
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
}

/// Escapes a string for safe embedding inside an AppleScript double-quoted string literal.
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

/// Builds the `osascript -e` AppleScript expression for macOS `display notification`.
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

fn sanitize_plain_arg(input: &str) -> String {
    input
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

/// Builds CLI arguments passed directly to Linux `notify-send` (prefixed with `--` to prevent flag
/// injection when titles start with `-`).
pub fn build_linux_notify_send_args(spec: &NotificationSpec) -> Vec<String> {
    let summary = sanitize_plain_arg(&spec.title);
    let body_clean = sanitize_plain_arg(&spec.body);
    let combined_body = match spec.subtitle.as_deref().map(sanitize_plain_arg) {
        Some(sub) if !sub.is_empty() && !body_clean.is_empty() => format!("{sub}\n{body_clean}"),
        Some(sub) if !sub.is_empty() => sub,
        _ => body_clean,
    };

    let mut args = vec!["--".to_string(), summary];
    if !combined_body.is_empty() {
        args.push(combined_body);
    }
    args
}

/// Escapes text for XML embedded inside a PowerShell single-quoted string literal (`'...'`).
///
/// Escaping `'` to `&apos;` guarantees no single quote can terminate the PowerShell literal, while
/// escaping XML metacharacters and newlines prevents XML injection and keeps the script single-line.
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

/// Builds a self-contained single-line PowerShell WinRT Toast script for Windows notifications.
pub fn build_windows_powershell_script(spec: &NotificationSpec) -> String {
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
    format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
         [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; \
         $xml = New-Object Windows.Data.Xml.Dom.XmlDocument; \
         $xml.LoadXml('<toast><visual><binding template=\"ToastGeneric\">{lines}</binding></visual></toast>'); \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Ironside').Show($toast)"
    )
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn spawn_detached(cmd: &mut Command, tool: &str) -> Result<(), String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("failed to dispatch desktop notification via `{tool}`: {err}"))?;
    let _ = std::thread::Builder::new()
        .name(format!("ironside-notify-{tool}"))
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

/// Dispatches a native OS desktop notification asynchronously (non-blocking).
///
/// - macOS: `osascript -e 'display notification ...'`
/// - Linux: `notify-send -- <title> [body]`
/// - Windows: `powershell -NoProfile -NonInteractive -WindowStyle Hidden -Command <toast>`
/// - WebAssembly (`wasm32`): returns `Err("unsupported on wasm")`
pub fn send_desktop_notification(spec: &NotificationSpec) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = spec;
        Err("unsupported on wasm".to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if spec.title.trim().is_empty() && spec.body.trim().is_empty() {
            return Err("notification title and body cannot both be empty".to_string());
        }

        #[cfg(target_os = "macos")]
        {
            let script = build_macos_osascript(spec);
            let mut cmd = Command::new("osascript");
            cmd.args(["-e", &script]);
            spawn_detached(&mut cmd, "osascript")
        }

        #[cfg(target_os = "linux")]
        {
            let args = build_linux_notify_send_args(spec);
            let mut cmd = Command::new("notify-send");
            cmd.args(args);
            spawn_detached(&mut cmd, "notify-send")
        }

        #[cfg(target_os = "windows")]
        {
            let script = build_windows_powershell_script(spec);
            let mut cmd = Command::new("powershell");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &script,
            ]);
            spawn_detached(&mut cmd, "powershell")
        }

        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            Err("desktop notifications are unsupported on this platform".to_string())
        }
    }
}
