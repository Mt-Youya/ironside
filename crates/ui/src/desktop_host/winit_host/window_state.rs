//! Per-window GPU surface, `DesktopApp`, input handling, and multi-window lifecycle table.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ironside_core::component::Component;
use ironside_core::geometry::Size;
use ironside_core::types::Error;
use ironside_engine::bitmap::BitmapTextureRegistry;
use ironside_engine::runtime::{
    DropPayload, DroppedFile, ExternalDropKind, ImeEventKind, Modifiers as KeyModifiers,
    PointerButton, PointerEventKind, PointerType, ScrollDelta,
};
#[cfg(feature = "a11y-accesskit")]
use ironside_platform::{AccessKitAdapterEvent, WinitAccessKitAdapter, from_accesskit_action};
use ironside_platform::{
    WindowConfig, WindowHandle, WinitWindowController, map_winit_mouse_button,
};
use ironside_render_gpu::GpuRenderer;
use ironside_widget::semantic_surface::KernelSurfaceSync;
use ironside_widget::set_system_color_scheme;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta};
use winit::event_loop::ActiveEventLoop;
#[cfg(feature = "a11y-accesskit")]
use winit::event_loop::EventLoopProxy;
use winit::window::{Window, WindowId};

use super::{BoxedRoot, build_window_attributes, map_winit_theme};
#[cfg(feature = "a11y-accesskit")]
use crate::desktop_host::extensions::DesktopWakeEvent;
use crate::desktop_host::extensions::{DesktopEventProxy, WindowClosedHook, map_cursor_icon};
use crate::desktop_host::{DesktopApp, map_winit_key_event, sanitize_scale};

pub(super) struct CreateWindowParams<'a, E: Send + 'static> {
    pub(super) handle: WindowHandle,
    pub(super) is_primary: bool,
    pub(super) config: &'a WindowConfig,
    pub(super) root: Box<dyn Component>,
    pub(super) sync: Option<KernelSurfaceSync>,
    pub(super) shared_bitmaps: Option<BitmapTextureRegistry>,
    pub(super) proxy: &'a DesktopEventProxy<E>,
    #[cfg(feature = "a11y-accesskit")]
    pub(super) a11y_proxy: &'a EventLoopProxy<DesktopWakeEvent<E>>,
}

/// Cohesive bidirectional table owning all live OS windows and their logical [`WindowHandle`]s.
pub(super) struct WindowTable {
    windows: HashMap<WindowId, HostWindow>,
    handle_to_id: BTreeMap<WindowHandle, WindowId>,
    primary_handle: Option<WindowHandle>,
    next_handle: u64,
}

impl WindowTable {
    pub(super) fn new() -> Self {
        Self {
            windows: HashMap::new(),
            handle_to_id: BTreeMap::new(),
            primary_handle: None,
            next_handle: 1,
        }
    }

    pub(super) fn allocate_handle(&mut self) -> WindowHandle {
        let handle = WindowHandle(self.next_handle);
        self.next_handle += 1;
        handle
    }

    pub(super) fn insert(&mut self, win: HostWindow) {
        let id = win.window.id();
        let handle = win.handle;
        if win.is_primary {
            self.primary_handle = Some(handle);
        }
        self.handle_to_id.insert(handle, id);
        self.windows.insert(id, win);
    }

    pub(super) fn primary_handle(&self) -> Option<WindowHandle> {
        self.primary_handle
    }

    pub(super) fn handles(&self) -> Vec<WindowHandle> {
        self.handle_to_id.keys().copied().collect()
    }

    pub(super) fn get(&self, id: WindowId) -> Option<&HostWindow> {
        self.windows.get(&id)
    }

    pub(super) fn get_mut(&mut self, id: WindowId) -> Option<&mut HostWindow> {
        self.windows.get_mut(&id)
    }

    pub(super) fn get_by_handle(&self, handle: WindowHandle) -> Option<&HostWindow> {
        let id = self.handle_to_id.get(&handle)?;
        self.windows.get(id)
    }

    pub(super) fn get_mut_by_handle(&mut self, handle: WindowHandle) -> Option<&mut HostWindow> {
        let id = self.handle_to_id.get(&handle).copied()?;
        self.windows.get_mut(&id)
    }

    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut HostWindow> {
        self.windows.values_mut()
    }

    pub(super) fn earliest_deadline(&self) -> Option<Duration> {
        self.windows
            .values()
            .filter_map(|w| w.app.next_deadline())
            .min()
    }

    pub(super) fn flush_all(&mut self) {
        for win in self.windows.values_mut() {
            let _ = win.flush_and_request_redraw();
        }
    }

    /// Unmounts every mounted window cleanly, releases all GPU surfaces, and exits the loop.
    pub(super) fn close_all(&mut self, event_loop: &ActiveEventLoop) {
        for (_, mut win) in self.windows.drain() {
            win.app.runtime_mut().unmount();
        }
        self.handle_to_id.clear();
        self.primary_handle = None;
        event_loop.exit();
    }

    /// Closes a single window by [`WindowHandle`]. Primary window closure destroys all windows and
    /// exits the loop; child window closure unmounts and frees only that window, notifies
    /// `on_window_closed`, and flushes remaining windows so reactive updates paint immediately.
    pub(super) fn close_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        handle: WindowHandle,
        on_window_closed: Option<&mut WindowClosedHook>,
    ) -> bool {
        let Some(window_id) = self.handle_to_id.remove(&handle) else {
            return false;
        };
        let Some(mut removed) = self.windows.remove(&window_id) else {
            return false;
        };
        let was_primary = removed.is_primary;
        removed.app.runtime_mut().unmount();
        drop(removed);
        if was_primary {
            self.close_all(event_loop);
        } else {
            if let Some(cb) = on_window_closed {
                cb(handle);
            }
            self.flush_all();
        }
        true
    }
}

pub(super) struct HostWindow {
    pub(super) handle: WindowHandle,
    pub(super) is_primary: bool,
    pub(super) window: Arc<Window>,
    pub(super) controller: WinitWindowController,
    pub(super) renderer: GpuRenderer,
    pub(super) app: DesktopApp,
    pub(super) cursor_pos: (f64, f64),
    #[cfg(feature = "a11y-accesskit")]
    pub(super) a11y_adapter: Option<WinitAccessKitAdapter>,
}

impl HostWindow {
    pub(super) fn create<E: Send + 'static>(
        event_loop: &ActiveEventLoop,
        params: CreateWindowParams<'_, E>,
    ) -> Result<Self, Error> {
        let attrs = build_window_attributes(params.config);
        let window = event_loop
            .create_window(attrs)
            .map(Arc::new)
            .map_err(|err| Error::PlatformError(format!("failed to create window: {err}")))?;

        // Sync host OS color scheme before mounting the root component so the first frame uses
        // the active system palette without a redundant initial rebuild.
        if let Some(theme) = window.theme() {
            set_system_color_scheme(map_winit_theme(theme));
        }

        let scale = window.scale_factor() as f32;
        let phys = window.inner_size();
        let logical = Size::new(
            (phys.width as f32) / sanitize_scale(scale),
            (phys.height as f32) / sanitize_scale(scale),
        );

        let renderer = GpuRenderer::new_with_surface(Arc::clone(&window), logical, scale)?;

        let mut app = match params.sync {
            Some(sync) => {
                DesktopApp::with_kernel_sync(BoxedRoot(params.root), sync, logical, scale)
            }
            None => DesktopApp::new(BoxedRoot(params.root), logical, scale),
        };
        if let Some(registry) = params.shared_bitmaps {
            app.set_bitmap_registry(registry);
        }
        let wake = params.proxy.clone();
        app.ui_proxy().set_wakeup(move || {
            let _ = wake.wake_ui_tasks();
        });
        app.focus_next();

        #[cfg(feature = "a11y-accesskit")]
        let a11y_adapter = Some(WinitAccessKitAdapter::new(
            event_loop,
            &window,
            params.a11y_proxy.clone(),
        ));

        if params.config.start_minimized {
            window.set_minimized(true);
            window.set_visible(true);
        } else {
            #[cfg(feature = "a11y-accesskit")]
            window.set_visible(true);
            window.request_redraw();
        }

        let controller = WinitWindowController::new(Arc::clone(&window));

        Ok(Self {
            handle: params.handle,
            is_primary: params.is_primary,
            window,
            controller,
            renderer,
            app,
            cursor_pos: (0.0, 0.0),
            #[cfg(feature = "a11y-accesskit")]
            a11y_adapter,
        })
    }

    pub(super) fn sync_ime(&self) {
        if let Some(rect) = self.app.ime_cursor_area() {
            self.window.set_ime_allowed(true);
            self.window.set_ime_cursor_area(
                LogicalPosition::new(rect.x, rect.y),
                LogicalSize::new(rect.width.max(1.0), rect.height.max(1.0)),
            );
        } else {
            self.window.set_ime_allowed(false);
        }
    }

    pub(super) fn sync_a11y_if_active(&mut self) {
        #[cfg(feature = "a11y-accesskit")]
        if let Some(adapter) = self.a11y_adapter.as_mut() {
            adapter.update_if_active(|| self.app.take_a11y_update(false));
        }
    }

    pub(super) fn dispatch_file_drop(&mut self, path: PathBuf, is_drop: bool, drop_handle: u64) {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let pos = (
            self.cursor_pos.0 as f32 / self.app.scale_factor(),
            self.cursor_pos.1 as f32 / self.app.scale_factor(),
        );
        let payload = DropPayload::Files(vec![DroppedFile {
            name,
            path: Some(path),
            size: None,
            handle: drop_handle,
        }]);
        let kind = if is_drop {
            ExternalDropKind::Drop {
                payload,
                position: pos,
            }
        } else {
            ExternalDropKind::Hover {
                payload,
                position: pos,
            }
        };
        if self
            .app
            .handle_external_drop(self.cursor_pos.0, self.cursor_pos.1, kind)
        {
            self.window.request_redraw();
        }
    }

    pub(super) fn flush_and_request_redraw(&mut self) -> bool {
        let changed = self.app.flush_external_updates() || self.app.has_pending_bitmap_sync();
        if changed {
            self.window.request_redraw();
        }
        changed
    }

    pub(super) fn advance_time_and_redraw(&mut self, elapsed: Duration) {
        if self.app.advance_time(elapsed) || self.app.has_pending_bitmap_sync() {
            self.window.request_redraw();
        }
    }

    pub(super) fn render_if_needed(&mut self) {
        if self.renderer.surface_lifecycle().needs_full_redraw() {
            self.app.request_redraw();
        }
        let cache_empty =
            self.renderer.texture_cache_stats().0 == 0 && !self.app.bitmap_registry().is_empty();
        if self
            .app
            .sync_gpu_textures(&mut self.renderer, cache_empty)
            .is_err()
        {
            // Keep dirty so transient upload errors retry on the next redraw.
            self.app.request_redraw();
        }
        if let Some(scene) = self.app.take_scene_if_needed() {
            let _ = self.renderer.render_to_surface(&scene);
        }
        self.sync_a11y_if_active();
    }

    pub(super) fn handle_cursor_moved(
        &mut self,
        x: f64,
        y: f64,
        elapsed: Duration,
        modifiers: KeyModifiers,
    ) {
        self.cursor_pos = (x, y);
        let _ = self.app.advance_time(elapsed);
        if self.app.handle_physical_pointer(
            PointerEventKind::Move,
            x,
            y,
            PointerButton::Left,
            PointerType::Mouse,
            modifiers,
        ) {
            self.window.request_redraw();
        }
        self.window
            .set_cursor(map_cursor_icon(self.app.cursor_shape()));
    }

    pub(super) fn handle_cursor_left(&mut self, modifiers: KeyModifiers) {
        if self.app.handle_physical_pointer(
            PointerEventKind::Leave,
            self.cursor_pos.0,
            self.cursor_pos.1,
            PointerButton::Left,
            PointerType::Mouse,
            modifiers,
        ) {
            self.window.request_redraw();
        }
    }

    pub(super) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        elapsed: Duration,
        modifiers: KeyModifiers,
    ) {
        let Some(btn) = map_winit_mouse_button(button) else {
            return;
        };
        let _ = self.app.advance_time(elapsed);
        let rt_btn = match btn {
            ironside_platform::PointerButton::Left => PointerButton::Left,
            ironside_platform::PointerButton::Middle => PointerButton::Middle,
            ironside_platform::PointerButton::Right => PointerButton::Right,
        };
        let kind = match state {
            ElementState::Pressed => PointerEventKind::Down,
            ElementState::Released => PointerEventKind::Up,
        };
        if self.app.handle_physical_pointer(
            kind,
            self.cursor_pos.0,
            self.cursor_pos.1,
            rt_btn,
            PointerType::Mouse,
            modifiers,
        ) {
            self.window.request_redraw();
        }
        self.sync_ime();
        self.sync_a11y_if_active();
    }

    pub(super) fn handle_mouse_wheel(&mut self, delta: MouseScrollDelta, modifiers: KeyModifiers) {
        let mapped = match delta {
            MouseScrollDelta::LineDelta(x, y) => ScrollDelta::Lines(x, y),
            MouseScrollDelta::PixelDelta(pos) => {
                let scale = self.app.scale_factor();
                ScrollDelta::Pixels(pos.x as f32 / scale, pos.y as f32 / scale)
            }
        };
        if self
            .app
            .handle_physical_wheel(self.cursor_pos.0, self.cursor_pos.1, mapped, modifiers)
        {
            self.window.request_redraw();
        }
    }

    pub(super) fn handle_ime(&mut self, ime: Ime) {
        let kind = match ime {
            Ime::Enabled => ImeEventKind::Enabled,
            Ime::Preedit(text, cursor) => ImeEventKind::Preedit { text, cursor },
            Ime::Commit(text) => ImeEventKind::Commit(text),
            Ime::Disabled => ImeEventKind::Disabled,
        };
        if self.app.handle_ime(kind) {
            self.window.request_redraw();
        }
    }

    pub(super) fn handle_keyboard(&mut self, event: &KeyEvent, modifiers: KeyModifiers) {
        let Some(key) = map_winit_key_event(event) else {
            return;
        };
        if self.app.handle_keyboard(key, modifiers) {
            self.window.request_redraw();
        }
        self.sync_ime();
        self.sync_a11y_if_active();
    }

    #[cfg(feature = "a11y-accesskit")]
    pub(super) fn handle_accesskit_event(
        &mut self,
        ak_event: ironside_platform::a11y::accesskit_winit::Event,
    ) {
        let Some(adapter) = self.a11y_adapter.as_mut() else {
            return;
        };
        match adapter.handle_accesskit_event(ak_event) {
            AccessKitAdapterEvent::Activated => {
                adapter.update_if_active(|| self.app.take_a11y_update(true));
            }
            AccessKitAdapterEvent::Deactivated => {
                self.app.reset_a11y_baseline();
            }
            AccessKitAdapterEvent::Action(req) => {
                let tree = self
                    .app
                    .current_a11y_tree()
                    .cloned()
                    .or_else(|| self.app.a11y_tree());
                if let Some(tree) = tree
                    && let Some(dto) = from_accesskit_action(&req, &tree)
                {
                    let _ = self.app.dispatch_a11y_action(dto);
                    if self.app.needs_redraw() {
                        self.window.request_redraw();
                    }
                    adapter.update_if_active(|| self.app.take_a11y_update(false));
                }
            }
        }
    }
}
