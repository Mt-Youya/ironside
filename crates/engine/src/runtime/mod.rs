//! Reactive UI runtime: component reconciliation, lifecycle hooks, focus management, and event dispatch.

mod adapter;
mod caret;
mod change;
mod clock;
mod dirty;
mod dispatch;
mod dnd;
mod focus;
mod gesture;
mod keymap;
mod overlay;
mod pointer;
mod reconcile;
#[allow(clippy::module_inception)]
mod runtime;
pub(crate) mod scroll;
mod semantic_projection;
mod transition;
mod ui_proxy;

pub use caret::CARET_BLINK_INTERVAL;
pub use change::{ChangeSubscription, WidgetChanges};
pub use clock::{DoubleClickConfig, TimerId};
pub use dirty::{
    RuntimeDirtyFlags, cancel_deferred_timer, release_pointer_capture, request_pointer_capture,
    schedule_deferred_timer,
};
pub use gesture::GestureRecognizer;
pub use ironside_core::component::{
    Clipboard, ClipboardText, DismissEvent, DismissPolicy, DismissReason, DragEvent, DragEventKind,
    DragPayload, DropPayload, DroppedFile, Event, EventPropagation, ExternalDropEvent,
    ExternalDropKind, FocusEvent, GestureEvent, GestureKind, ImeEvent, ImeEventKind, Key,
    KeyboardEvent, Modifiers, OverlayAnchor, OverlaySpec, Placement, PlacementAlign, PlacementSide,
    PointerButton, PointerEvent, PointerEventKind, PointerType, ScrollDelta, SwipeDirection,
    WheelEvent, WidgetSemantics, WindowEvent,
};
pub use ironside_core::style::WidgetInteractionState;
pub use keymap::{EditCommand, Keymap, MemoryClipboard};
pub use overlay::{OverlayEntry, TooltipDelay};
pub use runtime::Runtime;
pub use scroll::ScrollOffset;
pub use semantic_projection::project_widget_tree_to_semantic_tree;
pub use transition::{Easing, TransitionSpec, lerp_color, lerp_f32};
pub use ui_proxy::{UiProxy, UiTask, UiTaskQueue, WakeCallback, ui_channel};
