//! Cross-platform system accessibility & visual preference probing (color scheme, reduced motion,
//! high contrast).

/// Preferred OS light/dark appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreferredColorScheme {
    #[default]
    NoPreference,
    Light,
    Dark,
}

/// Snapshot of host OS accessibility & visual preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SystemVisualPreferences {
    pub color_scheme: PreferredColorScheme,
    pub reduced_motion: bool,
    pub high_contrast: bool,
}

/// Queries the host OS for current color scheme, reduced motion, and high contrast preferences.
///
/// Always returns a valid snapshot without failing or panicking on headless/sandboxed environments.
pub fn query_system_visual_preferences() -> SystemVisualPreferences {
    #[cfg(target_os = "macos")]
    {
        query_macos()
    }
    #[cfg(target_os = "windows")]
    {
        query_windows()
    }
    #[cfg(target_os = "linux")]
    {
        query_linux()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        SystemVisualPreferences::default()
    }
}

#[cfg(target_os = "macos")]
fn query_macos() -> SystemVisualPreferences {
    use std::process::Command;

    let read_default = |domain: &str, key: &str| -> Option<String> {
        let out = Command::new("defaults")
            .args(["read", domain, key])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };

    let color_scheme = match read_default("-g", "AppleInterfaceStyle").as_deref() {
        Some(s) if s.eq_ignore_ascii_case("dark") => PreferredColorScheme::Dark,
        _ => PreferredColorScheme::Light,
    };
    let reduced_motion =
        read_default("com.apple.universalaccess", "reduceMotion").as_deref() == Some("1");
    let high_contrast =
        read_default("com.apple.universalaccess", "increaseContrast").as_deref() == Some("1");

    SystemVisualPreferences {
        color_scheme,
        reduced_motion,
        high_contrast,
    }
}

#[cfg(target_os = "windows")]
fn query_windows() -> SystemVisualPreferences {
    use std::ffi::c_void;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };

    let mut animations_enabled: i32 = 1;
    #[allow(unsafe_code)]
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut animations_enabled as *mut i32).cast::<c_void>(),
            0,
        )
    };
    let reduced_motion = ok != 0 && animations_enabled == 0;
    SystemVisualPreferences {
        color_scheme: PreferredColorScheme::NoPreference,
        reduced_motion,
        high_contrast: false,
    }
}

#[cfg(target_os = "linux")]
fn query_linux() -> SystemVisualPreferences {
    let gtk_theme = std::env::var("GTK_THEME")
        .unwrap_or_default()
        .to_lowercase();
    let color_scheme = if gtk_theme.contains("dark") {
        PreferredColorScheme::Dark
    } else if !gtk_theme.is_empty() {
        PreferredColorScheme::Light
    } else {
        PreferredColorScheme::NoPreference
    };
    let high_contrast = gtk_theme.contains("highcontrast") || gtk_theme.contains("high-contrast");
    let reduced_motion = std::env::var("IRONSIDE_REDUCED_MOTION")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    SystemVisualPreferences {
        color_scheme,
        reduced_motion,
        high_contrast,
    }
}
