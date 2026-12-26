//! Zero-subprocess native desktop local notification delivery and cancellation (ADR-0035).
//!
//! - macOS: `UNUserNotificationCenter` (bundle-guarded; zero external subprocesses)
//! - Windows: Win32 `Shell_NotifyIconW` (`NIF_INFO` / `NIM_DELETE`; zero external subprocesses)
//! - Linux: Pure-Rust Session D-Bus `org.freedesktop.Notifications` (`Notify` / `CloseNotification`)

#[cfg(any(target_os = "linux", test))]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(test)]
mod tests;

use ironside_core::os_capabilities::{
    OsCapabilityError, OsCapabilityResult, OsNotificationReceipt, OsNotificationRequest,
    PushTokenResponse,
};

use crate::desktop_services::{NotificationSpec, send_desktop_notification_with_id};

/// Dispatches a native desktop local notification without spawning external subprocesses.
pub fn notification_send(
    request: &OsNotificationRequest,
) -> OsCapabilityResult<OsNotificationReceipt> {
    if request.title.trim().is_empty() && request.body.trim().is_empty() {
        return Err(OsCapabilityError::InvalidInput);
    }
    for action in &request.actions {
        if action.id.trim().is_empty() || action.label.trim().is_empty() {
            return Err(OsCapabilityError::InvalidInput);
        }
    }

    let mut spec = NotificationSpec::new(request.title.clone(), request.body.clone());
    if let Some(sub) = request.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        spec = spec.with_subtitle(sub);
    }
    for action in &request.actions {
        spec = spec.with_action(action.id.clone(), action.label.clone());
    }

    let id =
        send_desktop_notification_with_id(&spec).map_err(|err| map_notification_error(&err))?;
    Ok(OsNotificationReceipt {
        id: request
            .id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| id.to_string()),
        delivered: true,
    })
}

/// Cancels a previously presented or pending desktop local notification without subprocesses.
pub fn notification_cancel(id: &str) -> OsCapabilityResult<bool> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(OsCapabilityError::InvalidInput);
    }
    #[cfg(target_os = "macos")]
    {
        macos::cancel(trimmed)
    }
    #[cfg(target_os = "windows")]
    {
        windows::cancel(trimmed)
    }
    #[cfg(target_os = "linux")]
    {
        linux::cancel(trimmed)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = trimmed;
        Err(OsCapabilityError::Unsupported)
    }
}

/// Desktop processes do not own a mobile push registration daemon; surfaces structured
/// [`OsCapabilityError::Unsupported`].
pub fn notification_request_push_token() -> OsCapabilityResult<PushTokenResponse> {
    Err(OsCapabilityError::Unsupported)
}

/// Parses a numeric notification identifier from either a plain integer (`"42"`) or the
/// Ironside-prefixed format (`"ironside-notify-42"`).
pub fn parse_numeric_notification_id(id: &str) -> Option<u32> {
    let trimmed = id.trim();
    let raw = trimmed.strip_prefix("ironside-notify-").unwrap_or(trimmed);
    raw.parse::<u32>().ok().filter(|&n| n > 0)
}

/// Maps low-level desktop notification backend error messages into structured
/// [`OsCapabilityError`] variants.
pub fn map_notification_error(msg: &str) -> OsCapabilityError {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("cannot both be empty") || lower.contains("invalid") {
        OsCapabilityError::InvalidInput
    } else if lower.contains("denied") || lower.contains("authorization") && lower.contains("deny")
    {
        OsCapabilityError::Denied
    } else if lower.contains("unsupported") {
        OsCapabilityError::Unsupported
    } else if lower.contains("bundled .app")
        || lower.contains("not linked")
        || lower.contains("dbus_session_bus_address")
        || lower.contains("failed to connect")
        || lower.contains("unavailable")
        || lower.contains("returned null")
        || lower.contains("shell_notifyiconw")
    {
        OsCapabilityError::Unavailable
    } else {
        OsCapabilityError::Internal(msg.to_string())
    }
}
