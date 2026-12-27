//! Unified cross-platform Native Control Binding specification (ADR-0041).
//!
//! Defines the 6 standard native control descriptors shared across desktop (macOS/Windows/Linux)
//! and mobile (iOS/Android/HarmonyOS) hosts without leaking any OS SDK dependency into Layer 2.
//! Business code opts into OS-native rendering via `.native()`; omitting `.native()` keeps
//! default GPU Renderer drawing.

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::style::Color;
use crate::types::WidgetId;

/// Soft-keyboard / input-method presentation hint shared by `TextInput` and `TextArea`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardKind {
    #[default]
    Default,
    Email,
    Url,
    Number,
    Decimal,
    Phone,
    Password,
}

/// Return / submit action label shown on mobile soft keyboards and desktop IMEs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnKeyKind {
    #[default]
    Default,
    Done,
    Go,
    Next,
    Search,
    Send,
}

/// Presentation granularity for a native `DatePicker`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatePickerMode {
    #[default]
    Date,
    Time,
    DateTime,
}

/// Option entry inside a native `Select` dropdown / popup menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeSelectOption {
    pub value: String,
    pub label: String,
}

impl NativeSelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// The 6 standard cross-platform native controls (ADR-0041).
///
/// Password entry is modeled as [`NativeControlKind::TextInput`] with
/// [`KeyboardKind::Password`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NativeControlKind {
    TextInput {
        value: String,
        placeholder: String,
        keyboard: KeyboardKind,
        return_key: ReturnKeyKind,
        disabled: bool,
    },
    NumberInput {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        precision: u8,
        disabled: bool,
    },
    TextArea {
        value: String,
        placeholder: String,
        max_lines: Option<u32>,
        disabled: bool,
    },
    DatePicker {
        year: i32,
        month: u8,
        day: u8,
        mode: DatePickerMode,
        disabled: bool,
    },
    Select {
        options: Vec<NativeSelectOption>,
        selected_value: String,
        placeholder: String,
        disabled: bool,
    },
    Switch {
        checked: bool,
        label: String,
        disabled: bool,
    },
}

impl NativeControlKind {
    /// Stable discriminant tag used for host view-class reconciliation (when the kind changes,
    /// the host recreates the underlying OS control).
    pub const fn discriminant_name(&self) -> &'static str {
        match self {
            Self::TextInput { .. } => "text_input",
            Self::NumberInput { .. } => "number_input",
            Self::TextArea { .. } => "text_area",
            Self::DatePicker { .. } => "date_picker",
            Self::Select { .. } => "select",
            Self::Switch { .. } => "switch",
        }
    }

    /// Returns whether two descriptors share the same OS control class.
    pub const fn same_class(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::TextInput { .. }, Self::TextInput { .. })
                | (Self::NumberInput { .. }, Self::NumberInput { .. })
                | (Self::TextArea { .. }, Self::TextArea { .. })
                | (Self::DatePicker { .. }, Self::DatePicker { .. })
                | (Self::Select { .. }, Self::Select { .. })
                | (Self::Switch { .. }, Self::Switch { .. })
        )
    }
}

/// Complete visual and behavioral specification attached to a `.native()` widget node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeControlDescriptor {
    pub kind: NativeControlKind,
    pub corner_radius: f32,
    pub accent_color: Option<Color>,
    pub is_dark: bool,
    /// Monotonic revision used by platform hosts for loop-free echo suppression.
    pub sync_revision: u64,
}

impl NativeControlDescriptor {
    pub fn new(kind: NativeControlKind) -> Self {
        Self {
            kind,
            corner_radius: 8.0,
            accent_color: None,
            is_dark: false,
            sync_revision: 0,
        }
    }

    pub fn with_corner_radius(mut self, radius: f32) -> Self {
        self.corner_radius = radius.max(0.0);
        self
    }

    pub fn with_accent_color(mut self, color: Color) -> Self {
        self.accent_color = Some(color);
        self
    }

    pub fn with_dark_mode(mut self, is_dark: bool) -> Self {
        self.is_dark = is_dark;
        self
    }

    pub fn with_sync_revision(mut self, revision: u64) -> Self {
        self.sync_revision = revision;
        self
    }
}

/// Unified serializable snapshot of a live `.native()` control shared by local
/// mobile/desktop `Platform Embedder`s and remote `Live Preview` (ADR-0041 / ADR-0042).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeControlSnapshot {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub clip_x: f32,
    pub clip_y: f32,
    pub clip_width: f32,
    pub clip_height: f32,
    pub visible: bool,
    #[serde(default)]
    pub occluded: bool,
    pub descriptor: NativeControlDescriptor,
}

impl NativeControlSnapshot {
    /// Creates a snapshot whose clip rectangle matches its layout rectangle.
    pub fn from_rect(id: u64, rect: Rect<f32>, descriptor: NativeControlDescriptor) -> Self {
        Self {
            id,
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
            clip_x: rect.x,
            clip_y: rect.y,
            clip_width: rect.width,
            clip_height: rect.height,
            visible: true,
            occluded: false,
            descriptor,
        }
    }

    pub const fn rect(&self) -> Rect<f32> {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }

    pub const fn clip_rect(&self) -> Rect<f32> {
        Rect {
            x: self.clip_x,
            y: self.clip_y,
            width: self.clip_width,
            height: self.clip_height,
        }
    }

    pub const fn sync_revision(&self) -> u64 {
        self.descriptor.sync_revision
    }
}

/// Inbound event emitted by a real OS native control back to its owning Rust widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum NativeControlEvent {
    TextChanged {
        widget_id: WidgetId,
        value: String,
        revision: u64,
    },
    Submitted {
        widget_id: WidgetId,
        value: String,
    },
    NumberChanged {
        widget_id: WidgetId,
        value: f64,
        revision: u64,
    },
    DateChanged {
        widget_id: WidgetId,
        year: i32,
        month: u8,
        day: u8,
        revision: u64,
    },
    SelectionChanged {
        widget_id: WidgetId,
        value: String,
        revision: u64,
    },
    SwitchToggled {
        widget_id: WidgetId,
        checked: bool,
        revision: u64,
    },
    Focused {
        widget_id: WidgetId,
    },
    Blurred {
        widget_id: WidgetId,
    },
}

impl NativeControlEvent {
    pub const fn widget_id(&self) -> WidgetId {
        match self {
            Self::TextChanged { widget_id, .. }
            | Self::Submitted { widget_id, .. }
            | Self::NumberChanged { widget_id, .. }
            | Self::DateChanged { widget_id, .. }
            | Self::SelectionChanged { widget_id, .. }
            | Self::SwitchToggled { widget_id, .. }
            | Self::Focused { widget_id }
            | Self::Blurred { widget_id } => *widget_id,
        }
    }

    pub const fn revision(&self) -> Option<u64> {
        match self {
            Self::TextChanged { revision, .. }
            | Self::NumberChanged { revision, .. }
            | Self::DateChanged { revision, .. }
            | Self::SelectionChanged { revision, .. }
            | Self::SwitchToggled { revision, .. } => Some(*revision),
            Self::Submitted { .. } | Self::Focused { .. } | Self::Blurred { .. } => None,
        }
    }
}
