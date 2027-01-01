//! Native desktop `winit` + `GpuRenderer` + `WinitAccessKitAdapter` window host.

mod input;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Once};
use std::time::Instant;

use ironside_core::component::Component;
use ironside_core::geometry::Size;
use ironside_core::text::set_active_text_layout_engine;
use ironside_core::types::Error;
use ironside_engine::runtime::{
    ImeEventKind, Modifiers as KeyModifiers, PointerButton, PointerEventKind, PointerType,
    ScrollDelta,
};
use ironside_kernel::KernelSubscription;
use ironside_platform::{
    AccessKitAdapterEvent, WinitAccessKitAdapter, map_winit_modifiers, map_winit_mouse_button,
};
use ironside_render_gpu::{CosmicTextLayoutEngine, GpuRenderer};
use ironside_widget::semantic_surface::KernelSurfaceSync;
use ironside_widget::{ThemeMode, set_system_color_scheme, theme_signal};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Theme, Window, WindowAttributes, WindowId, WindowLevel};

use crate::app::AppConfig;
use crate::session::{BoxedComponent, DesktopSession, sanitize_scale};
use input::{map_cursor_icon, map_winit_key_event, map_winit_theme};

#[derive(Debug)]
enum WindowWakeEvent {
    KernelChanged,
    UiTasksPending,
    AccessKit(ironside_platform::a11y::accesskit_winit::Event),
}

impl From<ironside_platform::a11y::accesskit_winit::Event> for WindowWakeEvent {
    fn from(value: ironside_platform::a11y::accesskit_winit::Event) -> Self {
        Self::AccessKit(value)
    }
}

struct ActiveWindow {
    renderer: GpuRenderer,
    window: Arc<Window>,
    session: DesktopSession,
    a11y: WinitAccessKitAdapter,
    cursor_pos: (f64, f64),
    applied_theme: Option<Option<Theme>>,
}

impl ActiveWindow {
    fn sync_window_theme(&mut self) {
        let desired = match theme_signal().get_untracked().mode {
            ThemeMode::Light => Some(Theme::Light),
            ThemeMode::Dark => Some(Theme::Dark),
            ThemeMode::System => None,
        };
        if self.applied_theme != Some(desired) {
            self.applied_theme = Some(desired);
            self.window.set_theme(desired);
        }
    }

    fn sync_ime(&self) {
        if let Some(rect) = self.session.ime_cursor_area() {
            self.window.set_ime_allowed(true);
            self.window.set_ime_cursor_area(
                LogicalPosition::new(rect.x, rect.y),
                LogicalSize::new(rect.width.max(1.0), rect.height.max(1.0)),
            );
        } else {
            self.window.set_ime_allowed(false);
        }
    }

    fn sync_a11y(&mut self) {
        let session = &mut self.session;
        self.a11y
            .update_if_active(|| session.take_a11y_update(false));
    }

    fn handle_resize(&mut self, phys_w: u32, phys_h: u32, scale: f32) {
        self.session.resize(phys_w, phys_h, scale);
        self.renderer
            .resize(self.session.logical_size(), self.session.scale_factor());
        self.window.request_redraw();
        self.sync_a11y();
    }
}

struct SingleWindowRunner {
    config: AppConfig,
    pending_root: Option<Box<dyn Component>>,
    sync: Option<KernelSurfaceSync>,
    proxy: EventLoopProxy<WindowWakeEvent>,
    active: Option<ActiveWindow>,
    modifiers: KeyModifiers,
    started_at: Instant,
    startup_error: Option<Error>,
}

impl SingleWindowRunner {
    fn sync_control_flow(&self, event_loop: &ActiveEventLoop) {
        if let Some(deadline) = self
            .active
            .as_ref()
            .and_then(|win| win.session.next_deadline())
        {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.started_at + deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

impl ApplicationHandler<WindowWakeEvent> for SingleWindowRunner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_some() {
            return;
        }
        let Some(root) = self.pending_root.take() else {
            return;
        };
        let attrs = build_window_attributes(&self.config);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(err) => {
                self.startup_error = Some(Error::PlatformError(format!(
                    "failed to create window: {err}"
                )));
                event_loop.exit();
                return;
            }
        };

        if let Some(theme) = window.theme() {
            set_system_color_scheme(map_winit_theme(theme));
        }

        let scale = sanitize_scale(window.scale_factor() as f32);
        let phys = window.inner_size();
        let logical = Size::new(
            (phys.width as f32 / scale).max(1.0),
            (phys.height as f32 / scale).max(1.0),
        );

        let renderer = match GpuRenderer::new_with_surface(Arc::clone(&window), logical, scale) {
            Ok(r) => r,
            Err(err) => {
                self.startup_error = Some(err);
                event_loop.exit();
                return;
            }
        };

        static TEXT_ENGINE_INIT: Once = Once::new();
        TEXT_ENGINE_INIT.call_once(|| {
            set_active_text_layout_engine(CosmicTextLayoutEngine::shared());
        });

        let mut session = match self.sync.clone() {
            Some(sync) => {
                DesktopSession::with_kernel_sync(BoxedComponent(root), sync, logical, scale)
            }
            None => DesktopSession::with_scale(BoxedComponent(root), logical, scale),
        };
        let ui_wake_proxy = self.proxy.clone();
        session.ui_proxy().set_wakeup(move || {
            let _ = ui_wake_proxy.send_event(WindowWakeEvent::UiTasksPending);
        });
        session.focus_next();

        let a11y = WinitAccessKitAdapter::new(event_loop, &window, self.proxy.clone());
        window.set_visible(true);
        window.request_redraw();

        let mut active = ActiveWindow {
            renderer,
            window,
            session,
            a11y,
            cursor_pos: (0.0, 0.0),
            applied_theme: None,
        };
        active.sync_window_theme();
        self.active = Some(active);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: WindowWakeEvent) {
        let Some(win) = self.active.as_mut() else {
            return;
        };
        match event {
            WindowWakeEvent::KernelChanged => {
                if let Some(sync) = self.sync.as_ref()
                    && sync.sync_if_dirty()
                    && win.session.flush()
                {
                    win.window.request_redraw();
                    win.sync_a11y();
                }
            }
            WindowWakeEvent::UiTasksPending => {
                if win.session.drain_ui_tasks() {
                    win.window.request_redraw();
                    win.sync_ime();
                    win.sync_a11y();
                }
            }
            WindowWakeEvent::AccessKit(ak_event) => match win.a11y.handle_accesskit_event(ak_event)
            {
                AccessKitAdapterEvent::Activated => {
                    let session = &mut win.session;
                    win.a11y.update_if_active(|| session.take_a11y_update(true));
                }
                AccessKitAdapterEvent::Deactivated => {
                    win.session.reset_a11y_baseline();
                }
                AccessKitAdapterEvent::Action(req) => {
                    if win.session.dispatch_accesskit_action(&req) || win.session.needs_redraw() {
                        win.window.request_redraw();
                    }
                    win.sync_ime();
                    win.sync_a11y();
                }
            },
        }
        self.sync_control_flow(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(win) = self.active.as_mut() else {
            return;
        };
        win.a11y.process_window_event(&win.window, &event);

        match event {
            WindowEvent::CloseRequested => {
                win.session.runtime_mut().unmount();
                self.active = None;
                event_loop.exit();
                return;
            }
            WindowEvent::ThemeChanged(theme) => {
                set_system_color_scheme(map_winit_theme(theme));
                win.session.flush();
                win.window.request_redraw();
                win.sync_a11y();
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
                win.cursor_pos = (position.x, position.y);
                let elapsed = self.started_at.elapsed();
                let time_dirty = win.session.advance_time(elapsed);
                if win.session.handle_physical_pointer(
                    PointerEventKind::Move,
                    position.x,
                    position.y,
                    PointerButton::Left,
                    PointerType::Mouse,
                    self.modifiers,
                ) || time_dirty
                {
                    win.window.request_redraw();
                    win.sync_a11y();
                }
                win.window
                    .set_cursor(map_cursor_icon(win.session.cursor_shape()));
            }
            WindowEvent::CursorLeft { .. } => {
                if win.session.handle_physical_pointer(
                    PointerEventKind::Leave,
                    win.cursor_pos.0,
                    win.cursor_pos.1,
                    PointerButton::Left,
                    PointerType::Mouse,
                    self.modifiers,
                ) {
                    win.window.request_redraw();
                    win.sync_a11y();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(btn) = map_winit_mouse_button(button) {
                    let rt_btn = match btn {
                        ironside_platform::PointerButton::Left => PointerButton::Left,
                        ironside_platform::PointerButton::Middle => PointerButton::Middle,
                        ironside_platform::PointerButton::Right => PointerButton::Right,
                    };
                    let kind = match state {
                        ElementState::Pressed => PointerEventKind::Down,
                        ElementState::Released => PointerEventKind::Up,
                    };
                    let time_dirty = win.session.advance_time(self.started_at.elapsed());
                    if win.session.handle_physical_pointer(
                        kind,
                        win.cursor_pos.0,
                        win.cursor_pos.1,
                        rt_btn,
                        PointerType::Mouse,
                        self.modifiers,
                    ) || time_dirty
                    {
                        win.window.request_redraw();
                    }
                    win.sync_ime();
                    win.sync_a11y();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let mapped = match delta {
                    MouseScrollDelta::LineDelta(x, y) => ScrollDelta::Lines(x, y),
                    MouseScrollDelta::PixelDelta(pos) => {
                        let scale = win.session.scale_factor();
                        ScrollDelta::Pixels(pos.x as f32 / scale, pos.y as f32 / scale)
                    }
                };
                if win.session.handle_wheel(
                    win.cursor_pos.0,
                    win.cursor_pos.1,
                    mapped,
                    self.modifiers,
                ) {
                    win.window.request_redraw();
                    win.sync_a11y();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(key) = map_winit_key_event(&event) {
                    if win.session.handle_keyboard(key, self.modifiers) {
                        win.window.request_redraw();
                    }
                    win.sync_ime();
                    win.sync_a11y();
                }
            }
            WindowEvent::Ime(ime) => {
                let kind = match ime {
                    Ime::Enabled => ImeEventKind::Enabled,
                    Ime::Preedit(text, cursor) => ImeEventKind::Preedit { text, cursor },
                    Ime::Commit(text) => ImeEventKind::Commit(text),
                    Ime::Disabled => ImeEventKind::Disabled,
                };
                if win.session.handle_ime(kind) {
                    win.window.request_redraw();
                }
                win.sync_ime();
                win.sync_a11y();
            }
            WindowEvent::Resized(new_size) => {
                let scale = win.window.scale_factor() as f32;
                win.handle_resize(new_size.width, new_size.height, scale);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let phys = win.window.inner_size();
                win.handle_resize(phys.width, phys.height, scale_factor as f32);
            }
            WindowEvent::RedrawRequested => {
                win.sync_window_theme();
                if let Some(scene) = win.session.take_scene_if_needed() {
                    let _ = win.renderer.render_to_surface(&scene);
                }
                win.sync_a11y();
            }
            _ => {}
        }
        self.sync_control_flow(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(win) = self.active.as_mut()
            && win.session.advance_time(self.started_at.elapsed())
        {
            win.window.request_redraw();
            win.sync_a11y();
        }
        self.sync_control_flow(event_loop);
    }
}

pub(crate) fn run_native_window<C: Component>(
    config: AppConfig,
    root: C,
    sync: Option<KernelSurfaceSync>,
) -> Result<(), Error> {
    let event_loop = EventLoop::<WindowWakeEvent>::with_user_event()
        .build()
        .map_err(|err| Error::PlatformError(format!("failed to create event loop: {err}")))?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let proxy = event_loop.create_proxy();
    let _kernel_sub: Option<KernelSubscription> = sync.as_ref().map(|handle| {
        let wake = proxy.clone();
        handle.bind_wakeup(move |_change| {
            let _ = wake.send_event(WindowWakeEvent::KernelChanged);
        })
    });

    let mut runner = SingleWindowRunner {
        config,
        pending_root: Some(Box::new(root)),
        sync,
        proxy,
        active: None,
        modifiers: KeyModifiers::default(),
        started_at: Instant::now(),
        startup_error: None,
    };

    event_loop
        .run_app(&mut runner)
        .map_err(|err| Error::PlatformError(format!("event loop error: {err}")))?;

    if let Some(err) = runner.startup_error {
        return Err(err);
    }
    Ok(())
}

pub(crate) fn build_window_attributes(config: &AppConfig) -> WindowAttributes {
    let mut attrs = Window::default_attributes()
        .with_title(config.title.clone())
        .with_inner_size(LogicalSize::new(
            f64::from(config.width),
            f64::from(config.height),
        ))
        .with_resizable(config.resizable)
        .with_decorations(config.decorations)
        .with_visible(false);

    if config.always_on_top {
        attrs = attrs.with_window_level(WindowLevel::AlwaysOnTop);
    }
    if let Some((mw, mh)) = config.min_size {
        attrs = attrs.with_min_inner_size(LogicalSize::new(f64::from(mw), f64::from(mh)));
    }
    attrs
}
