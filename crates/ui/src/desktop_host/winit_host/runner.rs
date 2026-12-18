//! Multi-window `winit::application::ApplicationHandler` event routing and lifecycle runner.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use ironside_core::component::Component;
use ironside_core::types::Error;
use ironside_engine::runtime::{ExternalDropKind, Modifiers as KeyModifiers};
use ironside_platform::{WindowConfig, WindowController, WindowHandle, map_winit_modifiers};
use ironside_widget::semantic_surface::KernelSurfaceSync;
use ironside_widget::set_system_color_scheme;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
#[cfg(feature = "a11y-accesskit")]
use winit::event_loop::EventLoopProxy;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

use super::window_state::HostWindow;
use super::{MultiWindowContext, map_winit_theme};
use crate::desktop_host::CloseAction;
use crate::desktop_host::extensions::{
    DesktopEventProxy, DesktopWakeEvent, HostExtensionHooks, WindowHostCommand,
};

pub(super) struct WinitRunner<E: Send + 'static> {
    pub(super) primary_config: WindowConfig,
    pub(super) pending_root: Option<Box<dyn Component>>,
    pub(super) sync: Option<KernelSurfaceSync>,
    pub(super) proxy: DesktopEventProxy<E>,
    pub(super) hooks: HostExtensionHooks<E>,
    #[cfg(feature = "a11y-accesskit")]
    pub(super) a11y_proxy: EventLoopProxy<DesktopWakeEvent<E>>,
    pub(super) windows: HashMap<WindowId, HostWindow>,
    pub(super) handle_to_id: BTreeMap<u64, WindowId>,
    pub(super) primary_handle: Option<WindowHandle>,
    pub(super) next_handle: u64,
    pub(super) modifiers: KeyModifiers,
    pub(super) started_at: Instant,
    pub(super) next_drop_handle: u64,
    pub(super) startup_error: Option<Error>,
}

impl<E: Send + 'static> WinitRunner<E> {
    fn sync_control_flow(&self, event_loop: &ActiveEventLoop) {
        let earliest = self
            .windows
            .values()
            .filter_map(|w| w.app.next_deadline())
            .min();
        if let Some(deadline) = earliest {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.started_at + deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn resolve_close_action(
        &mut self,
        window_id: WindowId,
    ) -> Option<(WindowHandle, bool, CloseAction)> {
        let win = self.windows.get(&window_id)?;
        let handle = win.handle;
        let is_primary = win.is_primary;
        let action = if let Some(hook) = self.hooks.on_window_close_requested.as_mut() {
            hook(handle, &win.controller)
        } else if is_primary {
            match self.hooks.on_close_requested.as_mut() {
                Some(hook) => hook(&win.controller),
                None => CloseAction::Close,
            }
        } else {
            CloseAction::Close
        };
        Some((handle, is_primary, action))
    }

    fn close_window_by_handle(&mut self, event_loop: &ActiveEventLoop, handle: WindowHandle) {
        let Some(window_id) = self.handle_to_id.remove(&handle.0) else {
            return;
        };
        let Some(removed) = self.windows.remove(&window_id) else {
            return;
        };
        let was_primary = removed.is_primary;
        drop(removed);
        if was_primary {
            self.windows.clear();
            self.handle_to_id.clear();
            event_loop.exit();
        } else if let Some(cb) = self.hooks.on_window_closed.as_mut() {
            cb(handle);
        }
    }

    fn handle_window_resize(
        &mut self,
        window_id: WindowId,
        physical_width: u32,
        physical_height: u32,
        scale: f32,
    ) {
        let resized = if let Some(win) = self.windows.get_mut(&window_id) {
            win.app
                .handle_resize(physical_width, physical_height, scale);
            win.renderer.resize(win.app.logical_size(), scale);
            win.window.request_redraw();
            Some((win.handle, win.app.logical_size(), scale))
        } else {
            None
        };
        if let (Some((handle, logical, scale)), Some(hook)) =
            (resized, self.hooks.on_window_resized.as_mut())
        {
            hook(handle, logical, scale);
        }
    }

    fn handle_window_command(&mut self, event_loop: &ActiveEventLoop, cmd: WindowHostCommand) {
        match cmd {
            WindowHostCommand::Show(handle) => {
                if let Some(id) = self.handle_to_id.get(&handle.0)
                    && let Some(win) = self.windows.get(id)
                {
                    let _ = win.controller.show();
                    win.window.request_redraw();
                }
            }
            WindowHostCommand::Hide(handle) => {
                if let Some(id) = self.handle_to_id.get(&handle.0)
                    && let Some(win) = self.windows.get(id)
                {
                    let _ = win.controller.hide();
                }
            }
            WindowHostCommand::Focus(handle) => {
                if let Some(id) = self.handle_to_id.get(&handle.0)
                    && let Some(win) = self.windows.get(id)
                {
                    let _ = win.controller.focus();
                }
            }
            WindowHostCommand::Close(handle) => self.close_window_by_handle(event_loop, handle),
            WindowHostCommand::SetTitle(handle, title) => {
                if let Some(id) = self.handle_to_id.get(&handle.0)
                    && let Some(win) = self.windows.get(id)
                {
                    let _ = win.controller.set_title(&title);
                }
            }
            WindowHostCommand::SetMinimized(handle, minimized) => {
                if let Some(id) = self.handle_to_id.get(&handle.0)
                    && let Some(win) = self.windows.get(id)
                {
                    let _ = win.controller.set_minimized(minimized);
                }
            }
            WindowHostCommand::SetAlwaysOnTop(handle, always_on_top) => {
                if let Some(id) = self.handle_to_id.get(&handle.0)
                    && let Some(win) = self.windows.get(id)
                {
                    let _ = win.controller.set_always_on_top(always_on_top);
                }
            }
            WindowHostCommand::ExitApp => {
                self.windows.clear();
                self.handle_to_id.clear();
                event_loop.exit();
            }
        }
    }
}

impl<E: Send + 'static> ApplicationHandler<DesktopWakeEvent<E>> for WinitRunner<E> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.primary_handle.is_some() {
            return;
        }
        let Some(root) = self.pending_root.take() else {
            return;
        };
        let handle = WindowHandle(self.next_handle);
        self.next_handle += 1;

        let mut host_window = match HostWindow::create(
            event_loop,
            handle,
            true,
            &self.primary_config,
            root,
            self.sync.clone(),
            self.hooks.bitmap_registry.clone(),
            &self.proxy,
            #[cfg(feature = "a11y-accesskit")]
            &self.a11y_proxy,
        ) {
            Ok(w) => w,
            Err(err) => {
                self.startup_error = Some(err);
                event_loop.exit();
                return;
            }
        };

        if let Some(theme) = host_window.window.theme() {
            set_system_color_scheme(map_winit_theme(theme));
            let _ = host_window.app.flush_external_updates();
        }

        if let Some(hook) = self.hooks.on_window_ready.as_mut() {
            hook(&host_window.controller, self.proxy.clone());
        }

        let id = host_window.window.id();
        self.primary_handle = Some(handle);
        self.handle_to_id.insert(handle.0, id);
        self.windows.insert(id, host_window);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: DesktopWakeEvent<E>) {
        match event {
            DesktopWakeEvent::KernelChanged => {
                if let Some(sync) = self.sync.as_ref()
                    && sync.sync_if_dirty()
                {
                    for win in self.windows.values_mut() {
                        if win.flush_and_request_redraw() {
                            win.sync_a11y_if_active();
                        }
                    }
                }
            }
            DesktopWakeEvent::UiTasksPending => {
                for win in self.windows.values_mut() {
                    if win.app.drain_ui_tasks() || win.app.has_pending_bitmap_sync() {
                        win.window.request_redraw();
                    }
                }
            }
            DesktopWakeEvent::WindowCommand(cmd) => {
                self.handle_window_command(event_loop, cmd);
            }
            DesktopWakeEvent::Custom(custom) => {
                if let Some(mut hook) = self.hooks.on_multi_window_event.take() {
                    let mut ctx = MultiWindowContext {
                        event_loop,
                        windows: &mut self.windows,
                        handle_to_id: &mut self.handle_to_id,
                        primary_handle: self.primary_handle,
                        next_handle: &mut self.next_handle,
                        proxy: &self.proxy,
                        shared_bitmaps: self.hooks.bitmap_registry.as_ref(),
                        on_window_closed: self.hooks.on_window_closed.as_mut(),
                        #[cfg(feature = "a11y-accesskit")]
                        a11y_proxy: &self.a11y_proxy,
                    };
                    hook(custom, &mut ctx);
                    ctx.flush_all();
                    self.hooks.on_multi_window_event = Some(hook);
                } else if let Some(hook) = self.hooks.on_custom_event.as_mut()
                    && let Some(primary) = self.primary_handle
                    && let Some(id) = self.handle_to_id.get(&primary.0).copied()
                    && let Some(win) = self.windows.get_mut(&id)
                    && (hook(custom, &win.controller, &mut win.app)
                        || win.app.has_pending_bitmap_sync())
                {
                    win.window.request_redraw();
                }
            }
            #[cfg(feature = "a11y-accesskit")]
            DesktopWakeEvent::AccessKit(ak_event) => {
                if let Some(win) = self.windows.get_mut(&ak_event.window_id) {
                    win.handle_accesskit_event(ak_event);
                }
            }
        }
        self.sync_control_flow(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        #[cfg(feature = "a11y-accesskit")]
        if let Some(win) = self.windows.get_mut(&window_id)
            && let Some(adapter) = win.a11y_adapter.as_mut()
        {
            adapter.process_window_event(&win.window, &event);
        }

        match event {
            WindowEvent::CloseRequested => {
                if let Some((handle, is_primary, action)) = self.resolve_close_action(window_id) {
                    match action {
                        CloseAction::Close => {
                            if is_primary {
                                self.windows.clear();
                                self.handle_to_id.clear();
                                event_loop.exit();
                            } else {
                                self.close_window_by_handle(event_loop, handle);
                            }
                        }
                        CloseAction::Hide => {
                            if let Some(win) = self.windows.get(&window_id) {
                                let _ = win.controller.hide();
                            }
                        }
                        CloseAction::Ignore => {}
                    }
                }
            }
            WindowEvent::ThemeChanged(theme) => {
                set_system_color_scheme(map_winit_theme(theme));
                for win in self.windows.values_mut() {
                    let _ = win.flush_and_request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                let mapped = map_winit_modifiers(mods.state());
                self.modifiers = KeyModifiers {
                    shift: mapped.shift,
                    ctrl: mapped.ctrl,
                    alt: mapped.alt,
                    meta: mapped.meta,
                };
            }
            WindowEvent::CursorMoved { position, .. } => {
                let elapsed = self.started_at.elapsed();
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.handle_cursor_moved(position.x, position.y, elapsed, self.modifiers);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.handle_cursor_left(self.modifiers);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let elapsed = self.started_at.elapsed();
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.handle_mouse_input(state, button, elapsed, self.modifiers);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.handle_mouse_wheel(delta, self.modifiers);
                }
            }
            WindowEvent::Ime(ime) => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.handle_ime(ime);
                }
            }
            WindowEvent::HoveredFile(path) => {
                let drop_handle = self.next_drop_handle;
                self.next_drop_handle += 1;
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.dispatch_file_drop(path, false, drop_handle);
                }
            }
            WindowEvent::DroppedFile(path) => {
                let drop_handle = self.next_drop_handle;
                self.next_drop_handle += 1;
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.dispatch_file_drop(path, true, drop_handle);
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(win) = self.windows.get_mut(&window_id)
                    && win.app.handle_external_drop(
                        win.cursor_pos.0,
                        win.cursor_pos.1,
                        ExternalDropKind::Cancel,
                    )
                {
                    win.window.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.handle_keyboard(&event, self.modifiers);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let Some(scale) = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.window.scale_factor() as f32)
                {
                    self.handle_window_resize(window_id, new_size.width, new_size.height, scale);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(phys) = self.windows.get(&window_id).map(|w| w.window.inner_size()) {
                    self.handle_window_resize(
                        window_id,
                        phys.width,
                        phys.height,
                        scale_factor as f32,
                    );
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    win.render_if_needed();
                }
            }
            _ => {}
        }
        self.sync_control_flow(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let elapsed = self.started_at.elapsed();
        for win in self.windows.values_mut() {
            win.advance_time_and_redraw(elapsed);
        }
        self.sync_control_flow(event_loop);
    }
}
