//! Desktop GPU host (`WinitHost`) and windowless on-demand redraw coordinator (`DesktopApp`).
//!
//! Per ADR-0010, the host owns the `winit` window and surface while `GpuRenderer` only consumes
//! `RenderScene`.

mod a11y;
mod debug_overlay;
mod viewport;
use viewport::sanitize_scale;
#[cfg(all(feature = "desktop-winit", not(target_arch = "wasm32")))]
mod extensions;
#[cfg(feature = "desktop-winit")]
mod key_map;
#[cfg(all(
    feature = "wasm-debug-host",
    target_arch = "wasm32",
    target_os = "unknown"
))]
mod web_host;
pub mod window_registry;
#[cfg(all(feature = "desktop-winit", not(target_arch = "wasm32")))]
mod winit_host;

use std::{cell::RefCell, rc::Rc, time::Duration};

use ironside_core::component::Component;
use ironside_core::geometry::{Rect, Size};
use ironside_core::scene::RenderScene;
use ironside_core::types::{Error, WidgetId};
use ironside_engine::bitmap::{BitmapSyncState, BitmapTextureRegistry};
use ironside_engine::layout::{LayoutTree, SceneBuilder};
use ironside_engine::runtime::{
    ChangeSubscription, Event, ExternalDropEvent, ExternalDropKind, ImeEvent, ImeEventKind, Key,
    Modifiers as KeyModifiers, PointerButton, PointerEvent, PointerEventKind, PointerType, Runtime,
    RuntimeDirtyFlags, ScrollDelta, UiProxy, UiTaskQueue, WheelEvent, WidgetChanges, ui_channel,
};
use ironside_reactivity::{ReadSignal, Signal, split_signal};
use ironside_render_gpu::{CosmicTextMeasurer, GpuRenderer};

#[cfg(all(feature = "desktop-winit", not(target_arch = "wasm32")))]
pub use extensions::{DesktopEventProxy, DesktopWakeEvent, HostExtensionHooks, WindowHostCommand};
#[cfg(feature = "wasm-debug-host")]
pub use ironside_platform::WebWindowController;
pub use ironside_platform::{
    TaskbarProgressState, WindowControlError, WindowController, WindowHandle, WinitWindowController,
};
#[cfg(feature = "desktop-winit")]
pub use key_map::map_winit_key_event;
#[cfg(all(
    feature = "wasm-debug-host",
    target_arch = "wasm32",
    target_os = "unknown"
))]
pub use web_host::{WebHost, WebWakeEvent};
pub use window_registry::{CloseAction, WindowEntry, WindowRegistry, WindowRegistryError};
#[cfg(all(feature = "desktop-winit", not(target_arch = "wasm32")))]
pub use winit_host::{MultiWindowContext, WinitHost};

use a11y::DesktopA11yBridge;
pub use debug_overlay::DebugOverlayState;

/// Windowless on-demand redraw coordinator bridging `Runtime`, `LayoutTree`, and `SceneBuilder`.
///
/// Handles physical-to-logical coordinate scaling, hit testing, and dirty-redraw tracking.
pub struct DesktopApp {
    runtime: Runtime,
    layout: LayoutTree,
    measurer: CosmicTextMeasurer,
    pending_changes: Rc<RefCell<WidgetChanges>>,
    _change_sub: ChangeSubscription,
    ui_proxy: UiProxy,
    ui_queue: UiTaskQueue,
    logical_size: Size<f32>,
    safe_area: ironside_core::geometry::Insets<f32>,
    viewport_size: Signal<Size<f32>>,
    scale_factor: f32,
    needs_redraw: bool,
    a11y: Option<DesktopA11yBridge>,
    bitmap_registry: BitmapTextureRegistry,
    bitmap_sync: BitmapSyncState,
    debug_overlay: DebugOverlayState,
}

impl DesktopApp {
    /// Mounts `root`, computes the initial layout, and marks the first frame for redraw.
    pub fn new<C: Component>(root: C, logical_size: Size<f32>, scale_factor: f32) -> Self {
        let mut runtime = Runtime::new();
        #[cfg(all(feature = "desktop-clipboard", not(target_arch = "wasm32")))]
        if let Some(sys_clip) = ironside_platform::desktop_services::SystemClipboard::try_new() {
            runtime.set_clipboard(std::sync::Arc::new(sys_clip));
        }
        let pending_changes = Rc::new(RefCell::new(WidgetChanges::default()));
        let sink = Rc::clone(&pending_changes);
        let _change_sub = runtime.subscribe_changes(move |changes| {
            sink.borrow_mut().merge(
                changes.added.iter().copied(),
                changes.removed.iter().copied(),
                changes.rebuilt.iter().copied(),
            );
        });

        runtime.mount(root);

        let scale = sanitize_scale(scale_factor);
        let measurer = CosmicTextMeasurer::new();
        let mut layout = LayoutTree::new();
        if let Some(tree) = runtime.widget_tree() {
            layout.sync_widget_tree(tree);
            layout.compute(logical_size, &measurer);
        }
        let _ = runtime.take_dirty_flags();

        let (ui_proxy, ui_queue) = ui_channel();
        Self {
            runtime,
            layout,
            measurer,
            pending_changes,
            _change_sub,
            ui_proxy,
            ui_queue,
            logical_size,
            safe_area: ironside_core::geometry::Insets::all(0.0),
            viewport_size: Signal::new(logical_size),
            scale_factor: scale,
            needs_redraw: true,
            a11y: Some(DesktopA11yBridge::standalone()),
            bitmap_registry: BitmapTextureRegistry::new(),
            bitmap_sync: BitmapSyncState::new(),
            debug_overlay: DebugOverlayState::new(),
        }
    }

    pub fn bitmap_registry(&self) -> BitmapTextureRegistry {
        self.bitmap_registry.clone()
    }

    pub fn set_bitmap_registry(&mut self, registry: BitmapTextureRegistry) {
        self.bitmap_registry = registry;
        self.bitmap_sync.mark_registry_switched();
        self.needs_redraw = true;
    }

    pub fn has_pending_bitmap_sync(&self) -> bool {
        self.bitmap_registry.has_pending_sync(&self.bitmap_sync)
    }

    /// Synchronizes pending bitmap texture uploads and removals into `renderer`.
    pub fn sync_gpu_textures(
        &mut self,
        renderer: &mut GpuRenderer,
        reupload_all: bool,
    ) -> Result<usize, Error> {
        let plan = self
            .bitmap_registry
            .plan_sync(&self.bitmap_sync, reupload_all);
        let mut applied = 0;
        for id in plan.removals {
            renderer.remove_rgba_texture(id);
            self.bitmap_sync.mark_removed(id);
            applied += 1;
        }
        for (id, revision, bitmap) in plan.uploads {
            renderer.upload_rgba_texture(id, bitmap.width(), bitmap.height(), bitmap.rgba())?;
            self.bitmap_sync.mark_uploaded(id, revision);
            applied += 1;
        }
        self.bitmap_sync.mark_synced(plan.target_revision);
        if applied > 0 {
            self.needs_redraw = true;
        }
        Ok(applied)
    }

    pub fn ui_proxy(&self) -> UiProxy {
        self.ui_proxy.clone()
    }

    /// Drains all tasks posted via [`DesktopApp::ui_proxy`] on the UI thread.
    pub fn drain_ui_tasks(&mut self) -> bool {
        let ran = self.ui_queue.drain_into(&mut self.runtime);
        let changed = self.flush_changes();
        if ran > 0 && !changed {
            if let Some(tree) = self.runtime.widget_tree() {
                self.layout.sync_widget_tree(tree);
                self.layout
                    .compute(self.effective_layout_size(), &self.measurer);
            }
            self.needs_redraw = true;
        }
        ran > 0 || changed
    }

    pub fn focus_next(&mut self) -> Option<WidgetId> {
        let next = self.runtime.focus_next_with_layout(&self.layout);
        self.flush_changes();
        next
    }

    /// Flushes runtime changes triggered outside input handlers (e.g., background `AgentKernel`).
    pub fn flush_external_updates(&mut self) -> bool {
        self.flush_changes()
    }

    /// Dispatches a pointer click at physical pixel coordinates and returns whether a redraw is needed.
    pub fn handle_physical_click(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        button: PointerButton,
    ) -> bool {
        self.handle_physical_pointer(
            PointerEventKind::Down,
            physical_x,
            physical_y,
            button,
            PointerType::Mouse,
            KeyModifiers::default(),
        )
    }

    /// Dispatches any full-lifecycle pointer event at physical pixel coordinates.
    pub fn handle_physical_pointer(
        &mut self,
        kind: PointerEventKind,
        physical_x: f64,
        physical_y: f64,
        button: PointerButton,
        pointer_type: PointerType,
        modifiers: KeyModifiers,
    ) -> bool {
        let logical = self.logical_content_point(physical_x, physical_y);
        if kind == PointerEventKind::Down
            && self
                .runtime
                .handle_overlay_pointer_down(&self.layout, logical)
                .unwrap_or(false)
        {
            return self.flush_changes();
        }
        let prev_debug_hover = self
            .debug_overlay
            .is_enabled()
            .then(|| self.runtime.hovered_widgets().last().copied());
        let hit = (kind != PointerEventKind::Leave)
            .then(|| self.runtime.hit_test_with_overlays(&self.layout, logical))
            .flatten();
        if kind == PointerEventKind::Down {
            let focus_target = hit.and_then(|id| self.runtime.nearest_focusable(id));
            let _ = self
                .runtime
                .set_focus_with_layout(&self.layout, focus_target);
        }
        let fallback_id = self
            .runtime
            .widget_tree()
            .map_or(WidgetId::new(0), |t| t.root().id());
        let mut ev = PointerEvent::down(hit.unwrap_or(fallback_id), (logical.x, logical.y), button);
        ev.kind = if kind == PointerEventKind::Leave {
            PointerEventKind::Move
        } else {
            kind
        };
        ev.pointer_type = pointer_type;
        ev.click_count = u8::from(kind == PointerEventKind::Down);
        ev.modifiers = modifiers;
        let _ = self
            .runtime
            .dispatch_pointer_with_layout(&self.layout, hit, ev);
        let dirty = self.flush_changes();
        if prev_debug_hover.is_some_and(|p| self.runtime.hovered_widgets().last().copied() != p) {
            self.needs_redraw = true;
            return true;
        }
        dirty
    }

    pub fn handle_physical_wheel(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        delta: ScrollDelta,
        modifiers: KeyModifiers,
    ) -> bool {
        let logical = self.logical_content_point(physical_x, physical_y);
        if let Some(hit_id) = self.runtime.hit_test_with_overlays(&self.layout, logical) {
            let _ = self.runtime.dispatch_event(Event::Wheel(WheelEvent {
                widget_id: hit_id,
                delta,
                position: (logical.x, logical.y),
                modifiers,
            }));
            let _ = self.runtime.handle_wheel(&self.layout, hit_id, delta);
        }
        self.flush_changes()
    }

    pub fn handle_ime(&mut self, kind: ImeEventKind) -> bool {
        if let Some(focused) = self.runtime.focused_widget() {
            let _ = self.runtime.dispatch_event(Event::Ime(ImeEvent {
                widget_id: focused,
                kind,
            }));
        }
        self.flush_changes()
    }

    pub fn handle_external_drop(
        &mut self,
        physical_x: f64,
        physical_y: f64,
        kind: ExternalDropKind,
    ) -> bool {
        let logical = self.logical_content_point(physical_x, physical_y);
        let target_id = self
            .runtime
            .hit_test_with_overlays(&self.layout, logical)
            .or_else(|| self.runtime.focused_widget())
            .or_else(|| self.runtime.widget_tree().map(|t| t.root().id()));
        if let Some(widget_id) = target_id {
            let _ = self
                .runtime
                .dispatch_event(Event::ExternalDrop(ExternalDropEvent { widget_id, kind }));
        }
        self.flush_changes()
    }

    pub fn advance_time(&mut self, now: Duration) -> bool {
        self.debug_overlay.record_frame_timestamp(now);
        let _ = self.runtime.advance_time(now);
        self.flush_changes()
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        self.runtime.next_deadline()
    }

    /// Returns the logical bounding rectangle of the focused editable widget for IME positioning.
    pub fn ime_cursor_area(&self) -> Option<Rect<f32>> {
        let id = self.runtime.focused_widget()?;
        use ironside_core::semantic::SemanticRole as Role;
        let editable = self.runtime.get_widget(id).and_then(|w| w.semantics())
            .is_none_or(|s| matches!(s.role, Role::TextInput | Role::TextArea));
        editable.then(|| self.layout.geometry(id).map(|g| g.rect)).flatten()
    }

    pub fn cursor_shape(&self) -> ironside_core::style::CursorShape {
        self.runtime.hovered_cursor()
    }

    pub fn has_modal_overlay(&self) -> bool {
        self.runtime.has_modal_overlay()
    }

    pub fn non_modal_overlay_rects(&self) -> Vec<Rect<f32>> {
        self.runtime.non_modal_overlay_rects(&self.layout)
    }

    /// Synchronizes native view islands while hiding islands occluded by overlays (ADR-0017 §9).
    pub fn sync_native_islands<H: ironside_platform::NativeViewHost>(
        &self,
        manager: &mut ironside_platform::NativeIslandManager<H>,
        desired: &[ironside_platform::NativeTextInputState],
    ) {
        manager.sync_with_overlays(
            desired,
            self.has_modal_overlay(),
            &self.non_modal_overlay_rects(),
        );
    }

    pub fn handle_keyboard(&mut self, key: Key, modifiers: KeyModifiers) -> bool {
        if key == Key::F(12) && modifiers == KeyModifiers::default() {
            self.toggle_debug_overlay();
            return true;
        }
        let _ = self
            .runtime
            .dispatch_keyboard_with_layout(&self.layout, key, modifiers);
        self.flush_changes()
    }

    pub fn handle_resize(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) -> bool {
        let scale = sanitize_scale(scale_factor);
        self.scale_factor = scale;
        let prev_size = self.logical_size;
        self.logical_size = Size::new(
            (physical_width as f32) / scale,
            (physical_height as f32) / scale,
        );
        if physical_width > 0 && physical_height > 0 && self.logical_size != prev_size {
            self.viewport_size.set(self.logical_size);
        }
        self.runtime.update();
        let changes = std::mem::take(&mut *self.pending_changes.borrow_mut());
        let _ = self.runtime.take_dirty_flags();
        if let Some(tree) = self.runtime.widget_tree() {
            if !changes.is_empty() {
                self.layout.sync_changes(tree, &changes);
            }
            if self.logical_size.width > 0.0 && self.logical_size.height > 0.0 {
                self.layout
                    .compute(self.effective_layout_size(), &self.measurer);
            }
        }
        self.needs_redraw = true;
        true
    }

    pub fn request_redraw(&mut self) {
        self.needs_redraw = true;
    }

    /// Builds a `RenderScene` and clears the redraw flag, or `None` when clean.
    pub fn take_scene_if_needed(&mut self) -> Option<RenderScene> {
        if !self.needs_redraw {
            return None;
        }
        self.needs_redraw = false;
        let mut scene = SceneBuilder::build_for_runtime_with_measurer(
            &self.runtime,
            &self.layout,
            &self.measurer,
        )?;
        self.debug_overlay
            .append_to_scene(&self.runtime, &self.layout, &mut scene);
        Some(scene)
    }

    pub fn needs_redraw(&self) -> bool {
        self.needs_redraw
    }

    pub fn logical_size(&self) -> Size<f32> {
        self.logical_size
    }

    pub fn viewport_size_signal(&self) -> ReadSignal<Size<f32>> {
        split_signal(self.viewport_size.clone()).0
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut Runtime {
        &mut self.runtime
    }

    pub fn layout(&self) -> &LayoutTree {
        &self.layout
    }

    pub fn clear_focus(&mut self) -> bool {
        self.runtime.focused_widget().is_some() && {
            let _ = self.runtime.set_focus(None);
            self.flush_changes()
        }
    }

    fn flush_changes(&mut self) -> bool {
        self.runtime.update();
        let changes = std::mem::take(&mut *self.pending_changes.borrow_mut());
        let transition_trigger = RuntimeDirtyFlags::WIDGET_TREE
            | RuntimeDirtyFlags::INTERACTION_STATE
            | RuntimeDirtyFlags::FOCUS;
        if self.runtime.dirty_flags().intersects(transition_trigger) {
            self.runtime.sync_declarative_transitions();
        }
        let dirty = self.runtime.take_dirty_flags();
        let has_changes = !changes.is_empty();
        if (has_changes || dirty.needs_layout())
            && let Some(tree) = self.runtime.widget_tree()
        {
            if has_changes {
                self.layout.sync_changes(tree, &changes);
            } else {
                self.layout.sync_widget_tree(tree);
            }
            self.layout
                .compute(self.effective_layout_size(), &self.measurer);
        }
        let redraw = has_changes || !dirty.is_empty();
        self.needs_redraw |= redraw;
        redraw
    }
}

#[cfg(test)]
mod tests;
