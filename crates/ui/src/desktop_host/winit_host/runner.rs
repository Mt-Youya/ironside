//! Multi-window `winit::application::ApplicationHandler` event routing and lifecycle runner.

use std::time::Instant;

use ironside_core::component::Component;
use ironside_core::types::Error;
use ironside_engine::runtime::Modifiers as KeyModifiers;
use ironside_platform::desktop_services::query_system_visual_preferences;
use ironside_platform::{
    DesktopNativeViewHost, NativeIslandManager, WindowConfig, WindowController, WindowHandle,
    map_winit_modifiers,
};
use ironside_widget::semantic_surface::KernelSurfaceSync;
use ironside_widget::set_system_color_scheme;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
#[cfg(feature = "a11y-accesskit")]
use winit::event_loop::EventLoopProxy;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

use super::window_state::{CreateWindowParams, HostWindow, WindowTable};
use super::{MultiWindowContext, map_winit_theme};
use crate::desktop_host::extensions::{
    DesktopEventProxy, DesktopWakeEvent, HostExtensionHooks, WindowHostCommand,
};
use crate::desktop_host::{CloseAction, DesktopApp};

pub(super) type NativeIslandSyncHook =
    Box<dyn FnMut(WindowHandle, &mut DesktopApp, &mut NativeIslandManager<DesktopNativeViewHost>)>;

pub(super) struct WinitRunner<E: Send + 'static> {
    pub(super) primary_config: WindowConfig,
    pub(super) pending_root: Option<Box<dyn Component>>,
    pub(super) sync: Option<KernelSurfaceSync>,
    pub(super) proxy: DesktopEventProxy<E>,
    pub(super) hooks: HostExtensionHooks<E>,
    pub(super) native_island_sync: Option<NativeIslandSyncHook>,
    #[cfg(feature = "a11y-accesskit")]
    pub(super) a11y_proxy: EventLoopProxy<DesktopWakeEvent<E>>,
    pub(super) table: WindowTable,
    pub(super) modifiers: KeyModifiers,
    pub(super) started_at: Instant,
    pub(super) startup_error: Option<Error>,
}

/// Pure close-policy precedence resolver shared by `WinitRunner` and unit tests.
pub(super) fn resolve_close_action_policy<FW, FP>(
    handle: WindowHandle,
    is_primary: bool,
    on_window_close_requested: Option<FW>,
    on_primary_close_requested: Option<FP>,
) -> CloseAction
where
    FW: FnOnce(WindowHandle) -> CloseAction,
    FP: FnOnce() -> CloseAction,
{
    if let Some(hook) = on_window_close_requested {
        hook(handle)
    } else if is_primary {
        on_primary_close_requested.map_or(CloseAction::Close, |hook| hook())
    } else {
        CloseAction::Close
    }
}

impl<E: Send + 'static> WinitRunner<E> {
    fn dispatch_primary_hook(
        &mut self,
        f: impl FnOnce(&mut HostExtensionHooks<E>, &mut DesktopApp) -> bool,
    ) {
        if let Some(primary) = self.table.primary_handle()
            && let Some(win) = self.table.get_mut_by_handle(primary)
            && f(&mut self.hooks, &mut win.app)
        {
            win.window.request_redraw();
            win.sync_a11y_if_active();
        }
    }

    fn sync_control_flow(&self, event_loop: &ActiveEventLoop) {
        if let Some(deadline) = self.table.earliest_deadline() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.started_at + deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn sync_window_native_islands(&mut self, window_id: WindowId) {
        let Some(hook) = self.native_island_sync.as_mut() else {
            return;
        };
        let Some(win) = self.table.get_mut(window_id) else {
            return;
        };
        let _ = win.attach_native_islands();
        if let Some(islands) = win.native_islands.as_mut() {
            hook(win.handle, &mut win.app, islands);
        }
        if win.app.flush_external_updates() || win.app.needs_redraw() {
            win.window.request_redraw();
            win.sync_a11y_if_active();
        }
    }

    fn resolve_close_action(&mut self, window_id: WindowId) -> Option<(WindowHandle, CloseAction)> {
        let win = self.table.get(window_id)?;
        let handle = win.handle;
        let is_primary = win.is_primary;
        let controller = &win.controller;
        let action = resolve_close_action_policy(
            handle,
            is_primary,
            self.hooks
                .on_window_close_requested
                .as_mut()
                .map(|hook| move |h| hook(h, controller)),
            self.hooks
                .on_close_requested
                .as_mut()
                .map(|hook| move || hook(controller)),
        );
        Some((handle, action))
    }

    fn handle_window_resize(
        &mut self,
        window_id: WindowId,
        physical_width: u32,
        physical_height: u32,
        scale: f32,
    ) {
        let resized = if let Some(win) = self.table.get_mut(window_id) {
            win.app
                .handle_resize(physical_width, physical_height, scale);
            let sanitized_scale = win.app.scale_factor();
            let logical = win.app.logical_size();
            win.renderer.resize(logical, sanitized_scale);
            win.update_native_islands_viewport(logical, sanitized_scale);
            Some((win.handle, logical, sanitized_scale))
        } else {
            None
        };
        if let (Some((handle, logical, sanitized_scale)), Some(hook)) =
            (resized, self.hooks.on_window_resized.as_mut())
        {
            hook(handle, logical, sanitized_scale);
        }
        if let Some(win) = self.table.get_mut(window_id) {
            let _ = win.app.flush_external_updates();
            win.window.request_redraw();
            win.sync_a11y_if_active();
        }
        self.sync_window_native_islands(window_id);
    }

    fn handle_window_command(&mut self, event_loop: &ActiveEventLoop, cmd: WindowHostCommand) {
        match cmd {
            WindowHostCommand::Show(handle) => {
                if let Some(win) = self.table.get_by_handle(handle) {
                    let _ = win.controller.show();
                    win.window.request_redraw();
                }
            }
            WindowHostCommand::Hide(handle) => {
                if let Some(win) = self.table.get_by_handle(handle) {
                    let _ = win.controller.hide();
                }
            }
            WindowHostCommand::Focus(handle) => {
                if let Some(win) = self.table.get_by_handle(handle) {
                    let _ = win.controller.focus();
                }
            }
            WindowHostCommand::Close(handle) => {
                self.table
                    .close_window(event_loop, handle, self.hooks.on_window_closed.as_mut());
            }
            WindowHostCommand::SetTitle(handle, title) => {
                if let Some(win) = self.table.get_by_handle(handle) {
                    let _ = win.controller.set_title(&title);
                }
            }
            WindowHostCommand::SetMinimized(handle, minimized) => {
                if let Some(win) = self.table.get_by_handle(handle) {
                    let _ = win.controller.set_minimized(minimized);
                }
            }
            WindowHostCommand::SetAlwaysOnTop(handle, always_on_top) => {
                if let Some(win) = self.table.get_by_handle(handle) {
                    let _ = win.controller.set_always_on_top(always_on_top);
                }
            }
            WindowHostCommand::ExitApp => self.table.close_all(event_loop),
        }
    }
}

impl<E: Send + 'static> ApplicationHandler<DesktopWakeEvent<E>> for WinitRunner<E> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.table.primary_handle().is_some() {
            return;
        }
        let Some(root) = self.pending_root.take() else {
            return;
        };
        let handle = self.table.allocate_handle();

        let mut host_window = match HostWindow::create(
            event_loop,
            CreateWindowParams {
                handle,
                is_primary: true,
                config: &self.primary_config,
                root,
                sync: self.sync.clone(),
                shared_bitmaps: self.hooks.bitmap_registry.clone(),
                proxy: &self.proxy,
                #[cfg(feature = "a11y-accesskit")]
                a11y_proxy: &self.a11y_proxy,
            },
        ) {
            Ok(w) => w,
            Err(err) => {
                self.startup_error = Some(err);
                event_loop.exit();
                return;
            }
        };

        if let Some(hook) = self.hooks.on_visual_preferences.as_mut() {
            let prefs = query_system_visual_preferences();
            if hook(prefs, &mut host_window.app) {
                host_window.window.request_redraw();
            }
        }
        if let Some(hook) = self.hooks.on_window_ready.as_mut() {
            hook(&host_window.controller, self.proxy.clone());
        }

        self.table.insert(host_window);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: DesktopWakeEvent<E>) {
        match event {
            DesktopWakeEvent::KernelChanged => {
                if let Some(sync) = self.sync.as_ref()
                    && sync.sync_if_dirty()
                {
                    self.table.flush_all();
                }
            }
            DesktopWakeEvent::UiTasksPending => {
                for win in self.table.values_mut() {
                    if win.app.drain_ui_tasks() || win.app.has_pending_bitmap_sync() {
                        win.window.request_redraw();
                        win.sync_a11y_if_active();
                    }
                }
                if self.native_island_sync.is_some() {
                    for id in self.table.window_ids() {
                        self.sync_window_native_islands(id);
                    }
                }
            }
            DesktopWakeEvent::WindowCommand(cmd) => {
                self.handle_window_command(event_loop, cmd);
            }
            DesktopWakeEvent::MenuItemClicked(item_id) => {
                self.dispatch_primary_hook(|hooks, app| {
                    hooks
                        .on_menu_event
                        .as_mut()
                        .is_some_and(|h| h(item_id, app))
                });
            }
            DesktopWakeEvent::TrayIconClicked => {
                self.dispatch_primary_hook(|hooks, app| {
                    hooks.on_tray_event.as_mut().is_some_and(|h| h(app))
                });
            }
            DesktopWakeEvent::GlobalHotkeyTriggered(hotkey_id) => {
                self.dispatch_primary_hook(|hooks, app| {
                    hooks
                        .on_global_hotkey
                        .as_mut()
                        .is_some_and(|h| h(hotkey_id, app))
                });
            }
            DesktopWakeEvent::VisualPreferencesChanged(prefs) => {
                self.dispatch_primary_hook(|hooks, app| {
                    hooks
                        .on_visual_preferences
                        .as_mut()
                        .is_some_and(|h| h(prefs, app))
                });
            }
            DesktopWakeEvent::Custom(custom) => {
                if let Some(mut hook) = self.hooks.on_multi_window_event.take() {
                    let mut ctx = MultiWindowContext {
                        event_loop,
                        table: &mut self.table,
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
                    && let Some(primary) = self.table.primary_handle()
                    && let Some(win) = self.table.get_mut_by_handle(primary)
                    && (hook(custom, &win.controller, &mut win.app)
                        || win.app.has_pending_bitmap_sync())
                {
                    win.window.request_redraw();
                    win.sync_a11y_if_active();
                }
            }
            #[cfg(feature = "a11y-accesskit")]
            DesktopWakeEvent::AccessKit(ak_event) => {
                if let Some(win) = self.table.get_mut(ak_event.window_id) {
                    win.handle_accesskit_event(ak_event);
                }
                // Flush sibling windows sharing reactive Signals so multi-window trees stay synced.
                self.table.flush_all();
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
        if let Some(win) = self.table.get_mut(window_id)
            && let Some(adapter) = win.a11y_adapter.as_mut()
        {
            adapter.process_window_event(&win.window, &event);
        }

        match event {
            WindowEvent::CloseRequested => {
                if let Some((handle, action)) = self.resolve_close_action(window_id) {
                    match action {
                        CloseAction::Close => {
                            self.table.close_window(
                                event_loop,
                                handle,
                                self.hooks.on_window_closed.as_mut(),
                            );
                        }
                        CloseAction::Hide => {
                            if let Some(win) = self.table.get(window_id) {
                                let _ = win.controller.hide();
                            }
                        }
                        CloseAction::Ignore => {}
                    }
                }
            }
            WindowEvent::ThemeChanged(theme) => {
                set_system_color_scheme(map_winit_theme(theme));
                if let Some(hook) = self.hooks.on_visual_preferences.as_mut()
                    && let Some(primary) = self.table.primary_handle()
                    && let Some(win) = self.table.get_mut_by_handle(primary)
                {
                    let prefs = query_system_visual_preferences();
                    let _ = hook(prefs, &mut win.app);
                }
                self.table.flush_all();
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
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_cursor_moved(position.x, position.y, elapsed, self.modifiers);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_cursor_left(self.modifiers);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let elapsed = self.started_at.elapsed();
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_mouse_input(state, button, elapsed, self.modifiers);
                }
            }
            WindowEvent::Touch(touch) => {
                let elapsed = self.started_at.elapsed();
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_touch(touch, elapsed, self.modifiers);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_mouse_wheel(delta, self.modifiers);
                }
            }
            WindowEvent::PinchGesture { delta, .. } => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_pinch_gesture(delta, self.modifiers);
                }
            }
            WindowEvent::RotationGesture { delta, .. } => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_rotation_gesture(delta, self.modifiers);
                }
            }
            WindowEvent::Ime(ime) => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_ime(ime);
                }
            }
            WindowEvent::HoveredFile(path) => {
                let drop_handle = self.table.allocate_drop_handle();
                if let Some(win) = self.table.get_mut(window_id) {
                    win.dispatch_file_drop(path, false, drop_handle);
                }
            }
            WindowEvent::DroppedFile(path) => {
                let drop_handle = self.table.allocate_drop_handle();
                if let Some(win) = self.table.get_mut(window_id) {
                    win.dispatch_file_drop(path, true, drop_handle);
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_drop_cancelled();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.handle_keyboard(&event, self.modifiers);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let Some(scale) = self
                    .table
                    .get(window_id)
                    .map(|w| w.window.scale_factor() as f32)
                {
                    self.handle_window_resize(window_id, new_size.width, new_size.height, scale);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(phys) = self.table.get(window_id).map(|w| w.window.inner_size()) {
                    self.handle_window_resize(
                        window_id,
                        phys.width,
                        phys.height,
                        scale_factor as f32,
                    );
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(win) = self.table.get_mut(window_id) {
                    win.render_if_needed();
                }
                self.sync_window_native_islands(window_id);
            }
            _ => {}
        }
        self.sync_control_flow(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(mgr) = self.hooks.global_hotkeys.as_mut() {
            for ev in mgr.poll_events() {
                self.dispatch_primary_hook(|h, app| {
                    h.on_global_hotkey.as_mut().is_some_and(|cb| cb(ev.id, app))
                });
            }
        }
        let elapsed = self.started_at.elapsed();
        for win in self.table.values_mut() {
            win.advance_time_and_redraw(elapsed);
        }
        self.sync_control_flow(event_loop);
    }
}
