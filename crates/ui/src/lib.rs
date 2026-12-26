//! Public facade crate re-exporting the Ironside UI runtime, layout, rendering, and agent kernel APIs.

#[cfg(not(target_arch = "wasm32"))]
pub mod app_controller;
pub mod application;
pub mod desktop_host;
pub mod flagship;
#[cfg(feature = "hot-reload")]
pub mod hot_reload;
#[cfg(not(target_arch = "wasm32"))]
pub mod mobile_bridge;
pub mod plugin_bridge;
pub mod todo_app;
pub mod updater;

#[cfg(not(target_arch = "wasm32"))]
pub use app_controller::{
    AppController, AppLifecycleState, HapticFeedbackKind, RedrawCallback, SafeAreaInsets,
    ScreenOrientation, TouchPhase,
};
pub use application::{Application, ApplicationStep, is_headless_environment, run_window};
pub use desktop_host::{CloseAction, DesktopApp, WindowEntry, WindowRegistry, WindowRegistryError};
#[cfg(all(feature = "desktop-winit", not(target_arch = "wasm32")))]
pub use desktop_host::{
    DesktopEventProxy, DesktopWakeEvent, HostExtensionHooks, MultiWindowContext, WindowHostCommand,
    WinitHost,
};
#[cfg(all(
    feature = "wasm-debug-host",
    target_arch = "wasm32",
    target_os = "unknown"
))]
pub use desktop_host::{WebHost, WebWakeEvent};
pub use ironside_render_gpu::{
    CosmicTextMeasurer, GpuRenderer, HeadlessFrame, SharedFontRegistry, SurfaceLifecycle,
    SurfaceState,
};
pub use ironside_widget::semantic_surface::{
    A11yActionError, A11yActionResult, A11yDispatchError, A11yDispatchResult, KernelSurface,
    KernelSurfaceSync, SemanticA11yDispatcher, SemanticA11yProjector, SemanticRenderMetrics,
    SemanticViewContext, ViewOverrideRegistry,
};
pub use ironside_widget::surface_app::{
    WidgetActionCommand, WidgetSurfaceApp, WidgetSurfaceBridge, WidgetSurfaceQueue,
};
pub use plugin_bridge::KernelPluginBridge;

pub use ironside_core::a11y::{
    A11yActionKind, A11yActionPayload, A11yActionRequestDto, A11yNodeDto, A11yNodeId,
    A11ySnapshotDto, A11yTreeUpdateDto, AccessibilityTree, AccessibilityTreeUpdate, AccessibleNode,
    LiveAnnouncement, Role, State,
};
pub use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionOutcome, ActionRequest, ActionRisk, Actor, ActorKind,
    Revision, TraceContext,
};
pub use ironside_core::component::{
    BuildContext, Clipboard, ClipboardImage, ClipboardText, Component, VoidComponent, WidgetNode,
    WidgetSemantics,
};
pub use ironside_core::geometry::{Insets, Point, Rect, Size, Transform};
pub use ironside_core::i18n;
pub use ironside_core::render::Renderer;
pub use ironside_core::scene::{
    Clip, DrawCall, ImageId, PathOp, RenderScene, SceneCursor, TransformOp,
};
pub use ironside_core::semantic::{
    ActionBinding, NodeId, SemanticKey, SemanticKeyError, SemanticNode, SemanticNodeDraft,
    SemanticRole, SemanticState, SemanticTree, SemanticTreeBuilder, SemanticTreeError,
};
pub use ironside_core::style::{
    Border, BorderSides, BorderStyle, BoxShadow, CaretShape, Color, CornerRadii, CursorShape,
    FlexAlign, FlexDirection, FlexLayout, FlexWrap, FontWeight, GridLayout, GridTrack, LayoutMode,
    LinearGradient, Overflow, Position, RadialGradient, StackAlign, StackLayout, StateStyle, Style,
    StyleTransition, TextModifiers, TextOverflow, TransitionEasing, WidgetInteractionState,
};
pub use ironside_core::text::{TextAlign, TextEditor, TextMetrics, TextStyle};
pub use ironside_core::types::{ComponentId, Error, IdGenerator, WidgetId};
pub use ironside_core::widget::{Widget, WidgetKind, WidgetTree};
#[cfg(feature = "debug")]
pub use ironside_debug;
#[cfg(feature = "debug")]
pub use ironside_devtools;
pub use ironside_engine::bitmap::{
    BitmapDecodeOptions, BitmapError, BitmapSyncDelta, BitmapSyncPlan, BitmapSyncState,
    BitmapTextureRegistry, DecodedBitmap,
};
#[cfg(feature = "bitmap")]
pub use ironside_engine::bitmap::{decode_bitmap, decode_bitmap_with_options};
pub use ironside_engine::layout::{
    ComputedGeometry, Constraints, LayoutTree, MonospaceTextMeasurer, Placement, PlacementAlign,
    PlacementSide, SceneBuilder, TextMeasurer, place,
};
pub use ironside_engine::memory_renderer::MemoryRenderer;
pub use ironside_engine::runtime::{
    ChangeSubscription, DoubleClickConfig, DragEvent, DragEventKind, DragPayload, DropPayload,
    DroppedFile, EditCommand, Event, EventPropagation, ExternalDropEvent, ExternalDropKind,
    FocusEvent, GestureEvent, GestureKind, GestureRecognizer, ImeEvent, ImeEventKind, Key,
    KeyboardEvent, Keymap, MemoryClipboard, Modifiers as KeyModifiers, PointerButton, PointerEvent,
    PointerEventKind, PointerType, Runtime, ScrollDelta, SwipeDirection, TimerId, WheelEvent,
    WidgetChanges, WindowEvent,
};
pub use ironside_kernel::{AgentKernel, KernelApp, KernelAppMetadata};
#[cfg(feature = "a11y-accesskit")]
pub use ironside_platform::{
    AccessKitAdapterEvent, WinitAccessKitAdapter, from_accesskit_action, to_accesskit_update,
};
pub use ironside_platform::{
    AccessibilityHost, Event as PlatformEvent, InputEvent, KeyboardEvent as PlatformKeyboardEvent,
    LifecycleEvent, MockAccessibilityHost, MockNativeViewHost, Modifiers, NativeCustomViewState,
    NativeHostCall, NativeIslandManager, NativeTextInputState, NativeViewHost, NativeViewKind,
    PlatformFileDrop, PlatformHost, PlatformImeEvent, PointerEvent as PlatformPointerEvent,
    WindowConfig, WindowEvent as PlatformWindowEvent, WindowHandle,
};
pub use ironside_plugins::api::{ExtensionPointId, PluginId, PluginMetadata, PluginVersion};
pub use ironside_protocol as protocol;
pub use ironside_reactivity::{
    Effect, Memo, ReadSignal, Scope, Signal, Subscription, WriteSignal, batch, on_cleanup, signal,
    split_signal, untrack, with_observer,
};
pub use ironside_render_terminal::{
    ANSI_BSU, ANSI_CURSOR_STYLE_RESET, ANSI_ESU, ANSI_RESET, Cell, CellBuffer, CellPatch, CellRect,
    InputOutcome, TerminalApp, TerminalColorMode, TerminalCursor, TerminalExitPolicy,
    TerminalHostConfig, TerminalInput, TerminalRenderer, TerminalTextMeasurer,
    TerminalViewportMode, encode_cursor_shape, encode_modifiers,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ironside_render_terminal::{TerminalHost, map_crossterm_event};
pub use ironside_widget as widget;
pub use ironside_widget::{
    Interactive, StyledNode, col, interactive, on_click, on_event, primary_button, row, spacer,
    spacer_px, stack, text, ui,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_application_creation() {
        let _app = Application::new();
    }
}
