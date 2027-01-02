//! Declarative plugin activation events controlling eager or lazy instantiation.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Declarative trigger specifying when a plugin should be activated by the host.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", content = "target", rename_all = "snake_case")]
pub enum ActivationEvent {
    /// Activate eagerly during host startup.
    OnStartup,
    /// Activate when the specified extension point is first rendered or queried.
    OnExtensionPoint(String),
    /// Activate when the specified semantic action is first dispatched.
    OnAction(String),
    /// Activate when the specified command palette / CLI command is invoked.
    OnCommand(String),
    /// Activate when another plugin or host component calls the named service.
    OnService(String),
    /// Activate when a workspace file matching the glob pattern is opened or touched.
    OnFilePattern(String),
}

impl ActivationEvent {
    /// Returns `true` if this event requests eager startup activation.
    #[must_use]
    pub fn is_startup(&self) -> bool {
        matches!(self, Self::OnStartup)
    }

    /// Returns the target identifier or glob pattern for non-startup events.
    #[must_use]
    pub fn target(&self) -> Option<&str> {
        match self {
            Self::OnStartup => None,
            Self::OnExtensionPoint(target)
            | Self::OnAction(target)
            | Self::OnCommand(target)
            | Self::OnService(target)
            | Self::OnFilePattern(target) => Some(target.as_str()),
        }
    }

    /// Parses compact spec strings such as `"on_startup"`, `"on_extension_point:sidebar.tools"`,
    /// `"on_action:editor.format"`, `"on_command:fmt"`, `"on_service:search.v1"`,
    /// or `"on_file_pattern:**/*.rs"`.
    #[must_use]
    pub fn parse_spec(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed == "on_startup" {
            return Some(Self::OnStartup);
        }
        let (kind, target) = trimmed.split_once(':')?;
        let target = target.trim();
        if target.is_empty() {
            return None;
        }
        match kind {
            "on_extension_point" => Some(Self::OnExtensionPoint(target.to_string())),
            "on_action" => Some(Self::OnAction(target.to_string())),
            "on_command" => Some(Self::OnCommand(target.to_string())),
            "on_service" => Some(Self::OnService(target.to_string())),
            "on_file_pattern" => Some(Self::OnFilePattern(target.to_string())),
            _ => None,
        }
    }
}

impl fmt::Display for ActivationEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OnStartup => write!(f, "on_startup"),
            Self::OnExtensionPoint(id) => write!(f, "on_extension_point:{id}"),
            Self::OnAction(name) => write!(f, "on_action:{name}"),
            Self::OnCommand(name) => write!(f, "on_command:{name}"),
            Self::OnService(name) => write!(f, "on_service:{name}"),
            Self::OnFilePattern(pattern) => write!(f, "on_file_pattern:{pattern}"),
        }
    }
}
