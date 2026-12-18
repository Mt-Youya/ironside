//! Multi-window `winit` desktop GPU host (`WinitHost`) and UI-thread window manager context.

mod runner;
mod window_state;

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use ironside_core::component::Component;
use ironside_core::types::Error;
use ironside_engine::bitmap::BitmapTextureRegistry;
use ironside_engine::runtime::Modifiers as KeyModifiers;
use ironside_kernel::KernelSubscription;
use ironside_platform::{
    WindowConfig, WindowControlError, WindowController, WindowHandle, WinitWindowController,
};
use ironside_widget::SystemColorScheme;
use winit::dpi::LogicalSize;
#[cfg(feature = "a11y-accesskit")]
use winit::event_loop::EventLoopProxy;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Theme, Window, WindowAttributes, WindowId, WindowLevel};

use super::DesktopApp;
use super::extensions::{
    DesktopEventProxy, DesktopWakeEvent, HostExtensionHooks, WindowClosedHook,
};
use runner::WinitRunner;
use window_state::HostWindow;

pub struct WinitHost;

impl WinitHost {
    pub fn run<C: Component>(config: WindowConfig, root: C) -> std::result::Result<(), Error> {
        Self::run_with_extensions::<C, ()>(config, root, None, HostExtensionHooks::default())
    }

    /// Runs the desktop GPU window with `EventLoopProxy` wakeups bound to external `AgentKernel`
    /// updates and (when compiled with `a11y-accesskit`) native OS accessibility.
    pub fn run_with_kernel_sync<C: Component>(
        config: WindowConfig,
        root: C,
        sync: ironside_widget::semantic_surface::KernelSurfaceSync,
    ) -> std::result::Result<(), Error> {
        Self::run_with_extensions::<C, ()>(config, root, Some(sync), HostExtensionHooks::default())
    }

    /// Runs the multi-window desktop GPU host with custom event injection, per-window control
    /// hooks, bitmap texture sync, and dynamic child window creation.
    pub fn run_with_extensions<C: Component, E: Send + 'static>(
        config: WindowConfig,
        root: C,
        sync: Option<ironside_widget::semantic_surface::KernelSurfaceSync>,
        hooks: HostExtensionHooks<E>,
    ) -> std::result::Result<(), Error> {
        let event_loop = EventLoop::<DesktopWakeEvent<E>>::with_user_event()
            .build()
            .map_err(|err| Error::PlatformError(format!("failed to create event loop: {err}")))?;
        event_loop.set_control_flow(ControlFlow::Wait);

        let raw_proxy = event_loop.create_proxy();
        let proxy = DesktopEventProxy {
            proxy: raw_proxy.clone(),
        };
        #[cfg(feature = "a11y-accesskit")]
        let a11y_proxy = raw_proxy;

        let _kernel_sub: Option<KernelSubscription> = sync.as_ref().map(|handle| {
            let wake = proxy.clone();
            handle.bind_wakeup(move |_change| {
                let _ = wake.wake_kernel();
            })
        });

        let mut runner = WinitRunner {
            primary_config: config,
            pending_root: Some(Box::new(root)),
            sync,
            proxy,
            hooks,
            #[cfg(feature = "a11y-accesskit")]
            a11y_proxy,
            windows: HashMap::new(),
            handle_to_id: BTreeMap::new(),
            primary_handle: None,
            next_handle: 1,
            modifiers: KeyModifiers::default(),
            started_at: Instant::now(),
            next_drop_handle: 1,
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
}

/// UI-thread context passed to [`HostExtensionHooks::on_multi_window_event`] for opening,
/// controlling, inspecting, and closing real OS windows while sharing `!Send` reactive `Signal`s.
pub struct MultiWindowContext<'a, E: Send + 'static> {
    event_loop: &'a ActiveEventLoop,
    windows: &'a mut HashMap<WindowId, HostWindow>,
    handle_to_id: &'a mut BTreeMap<u64, WindowId>,
    primary_handle: Option<WindowHandle>,
    next_handle: &'a mut u64,
    proxy: &'a DesktopEventProxy<E>,
    shared_bitmaps: Option<&'a BitmapTextureRegistry>,
    on_window_closed: Option<&'a mut WindowClosedHook>,
    #[cfg(feature = "a11y-accesskit")]
    a11y_proxy: &'a EventLoopProxy<DesktopWakeEvent<E>>,
}

impl<'a, E: Send + 'static> MultiWindowContext<'a, E> {
    /// Creates and shows a new OS child window backed by its own `GpuRenderer` and `DesktopApp`.
    pub fn open_window<C: Component>(
        &mut self,
        config: WindowConfig,
        root: C,
    ) -> Result<WindowHandle, Error> {
        let handle = WindowHandle(*self.next_handle);
        *self.next_handle += 1;
        let host_window = HostWindow::create(
            self.event_loop,
            handle,
            false,
            &config,
            Box::new(root),
            None,
            self.shared_bitmaps.cloned(),
            self.proxy,
            #[cfg(feature = "a11y-accesskit")]
            self.a11y_proxy,
        )?;
        let id = host_window.window.id();
        self.handle_to_id.insert(handle.0, id);
        self.windows.insert(id, host_window);
        Ok(handle)
    }

    /// Closes a window by [`WindowHandle`], releasing its GPU surface and widget tree.
    /// Closing the primary window destroys all windows and exits the event loop.
    pub fn close_window(&mut self, handle: WindowHandle) -> bool {
        let Some(window_id) = self.handle_to_id.remove(&handle.0) else {
            return false;
        };
        let Some(removed) = self.windows.remove(&window_id) else {
            return false;
        };
        let was_primary = removed.is_primary;
        drop(removed);
        if was_primary {
            self.windows.clear();
            self.handle_to_id.clear();
            self.event_loop.exit();
        } else if let Some(cb) = self.on_window_closed.as_deref_mut() {
            cb(handle);
        }
        true
    }

    pub fn primary_handle(&self) -> Option<WindowHandle> {
        self.primary_handle
    }

    pub fn window_handles(&self) -> Vec<WindowHandle> {
        self.handle_to_id
            .keys()
            .copied()
            .map(WindowHandle)
            .collect()
    }

    pub fn controller(&self, handle: WindowHandle) -> Option<&WinitWindowController> {
        let id = self.handle_to_id.get(&handle.0)?;
        self.windows.get(id).map(|w| &w.controller)
    }

    pub fn app_mut(&mut self, handle: WindowHandle) -> Option<&mut DesktopApp> {
        let id = self.handle_to_id.get(&handle.0)?;
        self.windows.get_mut(id).map(|w| &mut w.app)
    }

    pub fn show_window(&self, handle: WindowHandle) -> Result<(), WindowControlError> {
        let Some(ctrl) = self.controller(handle) else {
            return Err(WindowControlError::Platform(format!(
                "unknown window handle {}",
                handle.0
            )));
        };
        ctrl.show()?;
        ctrl.window().request_redraw();
        Ok(())
    }

    pub fn hide_window(&self, handle: WindowHandle) -> Result<(), WindowControlError> {
        let Some(ctrl) = self.controller(handle) else {
            return Err(WindowControlError::Platform(format!(
                "unknown window handle {}",
                handle.0
            )));
        };
        ctrl.hide()
    }

    pub fn focus_window(&self, handle: WindowHandle) -> Result<(), WindowControlError> {
        let Some(ctrl) = self.controller(handle) else {
            return Err(WindowControlError::Platform(format!(
                "unknown window handle {}",
                handle.0
            )));
        };
        ctrl.focus()
    }

    pub fn set_window_title(
        &self,
        handle: WindowHandle,
        title: &str,
    ) -> Result<(), WindowControlError> {
        let Some(ctrl) = self.controller(handle) else {
            return Err(WindowControlError::Platform(format!(
                "unknown window handle {}",
                handle.0
            )));
        };
        ctrl.set_title(title)
    }

    pub fn request_redraw(&self, handle: WindowHandle) {
        if let Some(id) = self.handle_to_id.get(&handle.0)
            && let Some(w) = self.windows.get(id)
        {
            w.window.request_redraw();
        }
    }

    /// Flushes reactive updates and pending bitmap sync across all open windows.
    pub fn flush_all(&mut self) {
        for win in self.windows.values_mut() {
            win.flush_and_request_redraw();
        }
    }

    /// Destroys all open windows and exits the desktop event loop.
    pub fn exit(&mut self) {
        self.windows.clear();
        self.handle_to_id.clear();
        self.event_loop.exit();
    }
}

struct BoxedRoot(Box<dyn Component>);

impl Component for BoxedRoot {
    fn build(
        &self,
        ctx: &mut ironside_core::component::BuildContext,
    ) -> ironside_core::component::WidgetNode {
        self.0.build(ctx)
    }

    fn on_mount(&mut self) {
        self.0.on_mount();
    }

    fn on_unmount(&mut self) {
        self.0.on_unmount();
    }
}

pub(crate) fn build_window_attributes(config: &WindowConfig) -> WindowAttributes {
    let mut attrs = Window::default_attributes()
        .with_title(config.title.clone())
        .with_inner_size(LogicalSize::new(
            f64::from(config.width),
            f64::from(config.height),
        ))
        .with_resizable(config.resizable)
        .with_decorations(config.decorations);

    if config.always_on_top {
        attrs = attrs.with_window_level(WindowLevel::AlwaysOnTop);
    }
    if config.min_width.is_some() || config.min_height.is_some() {
        attrs = attrs.with_min_inner_size(LogicalSize::new(
            f64::from(config.min_width.unwrap_or(0)),
            f64::from(config.min_height.unwrap_or(0)),
        ));
    }
    #[cfg(feature = "a11y-accesskit")]
    {
        attrs = attrs.with_visible(false);
    }
    attrs
}

pub(crate) fn map_winit_theme(theme: Theme) -> SystemColorScheme {
    match theme {
        Theme::Light => SystemColorScheme::Light,
        Theme::Dark => SystemColorScheme::Dark,
    }
}

#[cfg(test)]
mod tests;
