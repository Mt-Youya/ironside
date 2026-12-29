//! Official six-platform single-crate `Platform Slice` starter template
//! (`is new <name> --template six-platform`, ADR-0043).

pub(super) fn render_six_platform_files(crate_name: &str) -> Vec<(String, String)> {
    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2024"

# Shared zero-platform-SDK dependencies only.
# Tip: You can also replace these workspace crates with the one-crate `ironside` entry point:
#   ironside = {{ version = "0.6.0", default-features = false, features = ["bitmap"] }}
[dependencies]
ironside-core = "0.6.0"
ironside-kernel = "0.6.0"
ironside-reactivity = "0.6.0"
ironside-widget = "0.6.0"
serde_json = "1.0"

# Platform-exclusive dependencies (zero cross-platform bleed across the 6 targets).
[target.'cfg(target_os = "ios")'.dependencies]
# Add iOS-only native SDK crates here (excluded from Android/HarmonyOS/Desktop).

[target.'cfg(target_os = "android")'.dependencies]
# Add Android-only native SDK crates here.

[target.'cfg(target_env = "ohos")'.dependencies]
# Add HarmonyOS-only native SDK crates here.

[target.'cfg(target_os = "macos")'.dependencies]
# Add macOS-only native SDK crates here.

[target.'cfg(target_os = "windows")'.dependencies]
# Add Windows-only native SDK crates here.

[target.'cfg(all(target_os = "linux", not(target_env = "ohos")))'.dependencies]
# Add desktop Linux-only native SDK crates here.
"#
    );

    let app_mod = r#"//! Shared business core (zero OS SDK dependencies, ADR-0043).

pub mod state;
pub mod view;

pub use state::{AppKernelState, mount_app_kernel};
pub use view::AppView;
"#
    .to_string();

    let app_state = format!(
        r#"//! Pure shared `KernelApp` state machine governed by `AgentKernel` (zero OS SDK imports).

use ironside_core::agent::{{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, ActorKind, ActorSelector,
    CapabilityPolicy, CapabilityRule,
}};
use ironside_core::semantic::{{
    ActionBinding, SemanticKey, SemanticNodeDraft, SemanticRole, SemanticTree, SemanticTreeBuilder,
    SemanticTreeError,
}};
use ironside_kernel::{{AgentKernel, KernelApp, KernelAppMetadata, KernelConfig}};
use serde_json::{{Value, json}};

/// Cross-platform business state shared identically across all 6 native targets.
pub struct AppKernelState {{
    pub title: String,
    pub items: Vec<String>,
}}

impl AppKernelState {{
    pub fn new(title: impl Into<String>) -> Self {{
        Self {{
            title: title.into(),
            items: vec!["Verify six-platform slice isolation".to_string()],
        }}
    }}
}}

impl KernelApp for AppKernelState {{
    fn metadata(&self) -> KernelAppMetadata {{
        KernelAppMetadata::new("{crate_name}.app", "{crate_name}", "0.1.0")
    }}

    fn actions(&self) -> Vec<ActionDescriptor> {{
        vec![ActionDescriptor::new(
            "items.add",
            "Add Item",
            "Appends a shared item across all platforms",
            ActionRisk::Write,
            json!({{ "type": "object", "required": ["label"] }}),
        )]
    }}

    fn validate_params(&self, req: &ActionRequest) -> Result<(), ActionError> {{
        let valid = req
            .params
            .get("label")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if valid {{
            Ok(())
        }} else {{
            Err(ActionError::InvalidParams {{
                reason: "non-empty `label` required".to_string(),
            }})
        }}
    }}

    fn execute(&mut self, req: &ActionRequest) -> Result<Value, ActionError> {{
        let label = req.params["label"].as_str().unwrap_or_default().to_string();
        self.items.push(label);
        Ok(json!({{ "count": self.items.len() }}))
    }}

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {{
        let mut b = SemanticTreeBuilder::new();
        let root = b.set_root(
            SemanticNodeDraft::new(SemanticKey::new("app")?, SemanticRole::Document)
                .with_label(self.title.clone())
                .with_action(ActionBinding::new("items.add")),
        )?;
        for (idx, item) in self.items.iter().enumerate() {{
            b.add_child(
                root,
                SemanticNodeDraft::new(
                    SemanticKey::new(format!("app/item_{{idx}}"))?,
                    SemanticRole::ListItem,
                )
                .with_label(item.clone()),
            )?;
        }}
        b.build()
    }}
}}

/// Mounts the shared `AppKernelState` under a Default-Deny `CapabilityPolicy`.
pub fn mount_app_kernel(title: impl Into<String>) -> AgentKernel<AppKernelState> {{
    let mut policy = CapabilityPolicy::default_deny();
    policy.add_rule(
        CapabilityRule::allow(ActorSelector::Kind {{
            kind: ActorKind::Human,
        }})
        .with_action_pattern("items.*"),
    );
    AgentKernel::mount_with_config(
        AppKernelState::new(title),
        KernelConfig {{
            policy,
            ..KernelConfig::default()
        }},
    )
    .expect("mount six-platform kernel")
}}
"#
    );

    let app_view =
        r#"//! Declarative cross-platform `rsx!` page (zero compile-time OS SDK imports).
//!
//! Pure visual / navigation layout differences read runtime `TargetPlatform`
//! so `is dev --qr` on macOS/Linux/Windows renders 1:1 mobile layouts live (ADR-0042).

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_core::viewport::{TargetPlatform, current_target_platform};
use ironside_reactivity::{Signal, signal};
use ironside_widget::rsx;

pub struct AppView {
    pub title: String,
    pub count: Signal<usize>,
}

impl AppView {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            count: signal(0),
        }
    }
}

impl Component for AppView {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        let count = self.count;
        let layout_target = current_target_platform();
        let nav_hint = match layout_target {
            TargetPlatform::Ios => "Navigation: Native iOS bottom TabBar",
            TargetPlatform::Android | TargetPlatform::HarmonyOS => {
                "Navigation: Mobile adaptive bottom bar"
            }
            _ => "Navigation: Desktop sidebar / top chrome",
        };
        let title = self.title.clone();
        let target_label = layout_target.as_str().to_string();

        rsx! {
            <Col surface p={20} gap={12}>
                <Row items-center gap={12}>
                    <Text title_md>{title}</Text>
                    <Spacer />
                    <PrimaryButton on_click={count.updater(|n| *n += 1)}>
                        "Tap " {count.get()}
                    </PrimaryButton>
                </Row>
                <Text muted>"Runtime layout target: " {target_label}</Text>
                <Text muted>{nav_hint}</Text>
            </Col>
        }
    }
}
"#
        .to_string();

    let platform_mod = r#"//! Compile-time Platform Slice boundary (ADR-0043).
//!
//! Only the active target OS slice is compiled into the final binary.

#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_env = "ohos")]
mod harmonyos;
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(target_os = "linux", not(target_env = "ohos"))
))]
mod desktop;

/// Compile-time descriptor of the active native Platform Slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformSliceInfo {
    pub name: &'static str,
    pub family: &'static str,
}

/// Returns the compile-time active native Platform Slice identifier.
pub const fn active_slice_name() -> &'static str {
    active_slice().name
}

/// Returns structured compile-time Platform Slice metadata.
pub const fn active_slice() -> PlatformSliceInfo {
    #[cfg(target_os = "ios")]
    {
        ios::SLICE
    }
    #[cfg(target_os = "android")]
    {
        android::SLICE
    }
    #[cfg(target_env = "ohos")]
    {
        harmonyos::SLICE
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        all(target_os = "linux", not(target_env = "ohos"))
    ))]
    {
        desktop::SLICE
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        target_env = "ohos",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    )))]
    {
        PlatformSliceInfo {
            name: "headless",
            family: "headless",
        }
    }
}

/// Runs target-exclusive native startup hooks (compiled only for the active OS slice).
pub fn init_platform_slice() {
    #[cfg(target_os = "ios")]
    ios::init();
    #[cfg(target_os = "android")]
    android::init();
    #[cfg(target_env = "ohos")]
    harmonyos::init();
    #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        all(target_os = "linux", not(target_env = "ohos"))
    ))]
    desktop::init();
}
"#
    .to_string();

    let platform_ios = r#"//! iOS-exclusive native Platform Slice (compiled only for `target_os = "ios"`).

use super::PlatformSliceInfo;

pub const SLICE: PlatformSliceInfo = PlatformSliceInfo {
    name: "ios",
    family: "apple-mobile",
};

/// Hook for iOS-exclusive capability wiring (e.g. `IronsideOsCapabilitiesBridge` / StoreKit / APNs).
pub fn init() {}
"#
    .to_string();

    let platform_android =
        r#"//! Android-exclusive native Platform Slice (compiled only for `target_os = "android"`).

use super::PlatformSliceInfo;

pub const SLICE: PlatformSliceInfo = PlatformSliceInfo {
    name: "android",
    family: "android-mobile",
};

/// Hook for Android-exclusive JNI / Keystore / BiometricPrompt wiring.
pub fn init() {}
"#
        .to_string();

    let platform_harmonyos =
        r#"//! HarmonyOS-exclusive native Platform Slice (compiled only for `target_env = "ohos"`).

use super::PlatformSliceInfo;

pub const SLICE: PlatformSliceInfo = PlatformSliceInfo {
    name: "harmonyos",
    family: "harmonyos-mobile",
};

/// Hook for HarmonyOS-exclusive N-API / HUKS / ArkUI capability wiring.
pub fn init() {}
"#
        .to_string();

    let platform_desktop =
        r#"//! Desktop-exclusive native Platform Slice (macOS / Windows / Linux).

use super::PlatformSliceInfo;

#[cfg(target_os = "macos")]
pub const SLICE: PlatformSliceInfo = PlatformSliceInfo {
    name: "macos",
    family: "desktop",
};

#[cfg(target_os = "windows")]
pub const SLICE: PlatformSliceInfo = PlatformSliceInfo {
    name: "windows",
    family: "desktop",
};

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub const SLICE: PlatformSliceInfo = PlatformSliceInfo {
    name: "linux",
    family: "desktop",
};

/// Hook for desktop-exclusive tray, menu, file dialog, or updater integration.
pub fn init() {}
"#
        .to_string();

    let main_rs = format!(
        r#"mod app;
mod platform;

use ironside_core::agent::{{ActionRequest, Actor}};
use serde_json::json;

fn main() {{
    platform::init_platform_slice();
    let mut kernel = app::mount_app_kernel("{crate_name}");
    let _ = kernel.dispatch(ActionRequest::new(
        Actor::human("local-user"),
        "items.add",
        json!({{ "label": format!("Booted on {{}}", platform::active_slice_name()) }}),
    ));
    let _view = app::AppView::new("{crate_name}");
    println!(
        "Ironside six-platform slice ready (slice={{}}, rev={{}}, nodes={{}})",
        platform::active_slice_name(),
        kernel.revision().value(),
        kernel.semantic_tree().len(),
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

- `src/app/{{mod,state,view}}.rs`: Pure shared `KernelApp` state machine + declarative `rsx!` UI with **zero OS SDK dependencies**. Pure visual/navigation differences read `ironside_core::viewport::current_target_platform()` at runtime so `is dev --qr` renders 1:1 mobile layouts from any desktop host.
- `src/platform/{{mod,ios,android,harmonyos,desktop}}.rs`: Compile-time native SDK slices strictly isolated by `#[cfg(target_os = "...")]` / `#[cfg(target_env = "ohos")]`. Building iOS never compiles Android, HarmonyOS, or desktop code.
- **Scaling to Multi-Crate Workspace**: When a team outgrows a single crate, move `src/app/` into `crates/app-core/` and split each `src/platform/<os>.rs` into `crates/app-<os>/` while keeping the exact same `ironside.platforms.json` and `xtask audit` zero-bleed contract.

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
        ("src/app/mod.rs".to_string(), app_mod),
        ("src/app/state.rs".to_string(), app_state),
        ("src/app/view.rs".to_string(), app_view),
        ("src/platform/mod.rs".to_string(), platform_mod),
        ("src/platform/ios.rs".to_string(), platform_ios),
        ("src/platform/android.rs".to_string(), platform_android),
        ("src/platform/harmonyos.rs".to_string(), platform_harmonyos),
        ("src/platform/desktop.rs".to_string(), platform_desktop),
        ("ironside.platforms.json".to_string(), shells_manifest),
        (
            "assets/shared/theme.tokens.json".to_string(),
            "{\n  \"base\": \"dark\",\n  \"accent_primary\": \"#3B82F6\",\n  \"surface_canvas\": \"#0F172A\"\n}\n"
                .to_string(),
        ),
        ("README.md".to_string(), readme),
    ]
}
