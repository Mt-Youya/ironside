//! Official six-platform single-crate `Platform Slice` starter template
//! (`is new <name> --template six-platform`, ADR-0043 / Ticket 09).

pub(super) fn render_six_platform_files(crate_name: &str) -> Vec<(String, String)> {
    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2024"

# Shared zero-platform-SDK dependencies only.
[dependencies]
ironside-core = "0.6"
ironside-widget = "0.6"

# Platform-exclusive dependencies (zero cross-platform bleed across the 6 targets).
[target.'cfg(target_os = "macos")'.dependencies]
# Add macOS-only crates here (excluded from iOS/Android/HarmonyOS/Linux/Windows).

[target.'cfg(target_os = "windows")'.dependencies]
# Add Windows-only crates here.

[target.'cfg(all(target_os = "linux", not(target_env = "ohos")))'.dependencies]
# Add desktop Linux-only crates here.

[target.'cfg(target_os = "ios")'.dependencies]
# Add iOS-only crates here.

[target.'cfg(target_os = "android")'.dependencies]
# Add Android-only crates here.

[target.'cfg(target_env = "ohos")'.dependencies]
# Add HarmonyOS-only crates here.
"#
    );

    let shared_mod = r#"//! Shared business core (zero OS SDK dependencies).
//!
//! Pure visual / navigation layout differences read runtime `TargetPlatform`
//! so `is dev --qr` on macOS/Linux/Windows renders 1:1 mobile layouts live.

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::viewport::{TargetPlatform, current_target_platform};
use ironside_widget::{col, text};

pub struct AppRoot {
    pub title: String,
}

impl AppRoot {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
        }
    }
}

impl Component for AppRoot {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let layout_target = current_target_platform();
        let nav_hint = match layout_target {
            TargetPlatform::Ios => "Navigation: Native iOS bottom TabBar",
            TargetPlatform::Android | TargetPlatform::HarmonyOS => {
                "Navigation: Mobile adaptive bottom bar"
            }
            _ => "Navigation: Desktop sidebar / top chrome",
        };
        col![
            text(self.title.clone()),
            text(format!("Runtime layout target: {}", layout_target.as_str())),
            text(nav_hint),
        ]
    }
}
"#
    .to_string();

    let platform_mod = r#"//! Compile-time Platform Slice boundary (ADR-0043).
//!
//! Only the active target OS slice is compiled into the final binary.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod linux;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_env = "ohos")]
mod harmonyos;

/// Returns the compile-time active native Platform Slice identifier.
pub const fn active_slice_name() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        macos::SLICE_NAME
    }
    #[cfg(target_os = "windows")]
    {
        windows::SLICE_NAME
    }
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        linux::SLICE_NAME
    }
    #[cfg(target_os = "ios")]
    {
        ios::SLICE_NAME
    }
    #[cfg(target_os = "android")]
    {
        android::SLICE_NAME
    }
    #[cfg(target_env = "ohos")]
    {
        harmonyos::SLICE_NAME
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux",
        target_os = "ios",
        target_os = "android",
        target_env = "ohos"
    )))]
    {
        "headless"
    }
}
"#
    .to_string();

    let main_rs = format!(
        r#"mod platform;
mod shared;

fn main() {{
    let _root = shared::AppRoot::new("{crate_name}");
    println!(
        "Ironside six-platform slice ready (compiled slice: {{}})",
        platform::active_slice_name()
    );
}}
"#
    );

    let shells_manifest = format!(
        r#"{{
  "app": "{crate_name}",
  "architecture": "platform-slice-v1",
  "targets": ["macos", "windows", "linux", "ios", "android", "harmonyos"],
  "zero_webview_core": true,
  "assets": {{
    "shared": "assets/shared",
    "target_exclusive": {{
      "macos": "assets/macos",
      "windows": "assets/windows",
      "linux": "assets/linux",
      "ios": "assets/ios",
      "android": "assets/android",
      "harmonyos": "assets/harmonyos"
    }}
  }},
  "commands": {{
    "doctor": "is doctor",
    "live_preview": "is dev --qr --package {crate_name} --bin {crate_name}",
    "live_preview_usb": "is dev --qr --usb --package {crate_name} --bin {crate_name}",
    "package_ios": "is package --target ios",
    "package_android": "is package --target android",
    "package_harmonyos": "is package --target harmonyos",
    "package_macos": "is package --target macos",
    "package_linux": "is package --target linux",
    "package_windows": "is package --target windows"
  }}
}}
"#
    );

    let readme = format!(
        r#"# {crate_name}

Six-platform pure-native **Platform Slice** project generated by `is new --template six-platform` (ADR-0043).

## Architecture: Compile-Time Slices vs Runtime `TargetPlatform`

- `src/shared/`: Shared business core with **zero OS SDK dependencies**. Pure visual/navigation differences read `ironside_core::viewport::current_target_platform()` at runtime so `is dev --qr` renders 1:1 mobile layouts from any desktop host.
- `src/platform/<os>.rs`: Compile-time native SDK slices strictly isolated by `#[cfg(target_os = "...")]` / `#[cfg(target_env = "ohos")]`. Building iOS never compiles Android, HarmonyOS, or desktop code.
- **Scaling to Multi-Crate Workspace**: When a team outgrows a single crate, move `src/shared/` into `crates/app-core/` and split each `src/platform/<os>.rs` into `crates/app-<os>/` while keeping the exact same `ironside.platforms.json` and `xtask audit` zero-bleed contract.

## Commands

```bash
is doctor
is dev --qr --package {crate_name} --bin {crate_name}
is package --target ios --dry-run
```
"#
    );

    vec![
        ("Cargo.toml".to_string(), cargo_toml),
        ("src/main.rs".to_string(), main_rs),
        ("src/shared/mod.rs".to_string(), shared_mod),
        ("src/platform/mod.rs".to_string(), platform_mod),
        (
            "src/platform/macos.rs".to_string(),
            "pub const SLICE_NAME: &str = \"macos\";\n".to_string(),
        ),
        (
            "src/platform/windows.rs".to_string(),
            "pub const SLICE_NAME: &str = \"windows\";\n".to_string(),
        ),
        (
            "src/platform/linux.rs".to_string(),
            "pub const SLICE_NAME: &str = \"linux\";\n".to_string(),
        ),
        (
            "src/platform/ios.rs".to_string(),
            "pub const SLICE_NAME: &str = \"ios\";\n".to_string(),
        ),
        (
            "src/platform/android.rs".to_string(),
            "pub const SLICE_NAME: &str = \"android\";\n".to_string(),
        ),
        (
            "src/platform/harmonyos.rs".to_string(),
            "pub const SLICE_NAME: &str = \"harmonyos\";\n".to_string(),
        ),
        ("ironside.platforms.json".to_string(), shells_manifest),
        (
            "assets/shared/theme.tokens.json".to_string(),
            "{\n  \"base\": \"dark\",\n  \"accent_primary\": \"#3B82F6\",\n  \"surface_canvas\": \"#0F172A\"\n}\n"
                .to_string(),
        ),
        ("README.md".to_string(), readme),
    ]
}
