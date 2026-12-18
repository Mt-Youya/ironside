//! Multi-window `winit` desktop GPU host (`WinitHost`) and UI-thread window manager context.

mod runner;
mod window_state;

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
use winit::window::{Theme, Window, WindowAttributes, WindowLevel};

use super::DesktopApp;
use super::extensions::{
    DesktopEventProxy, DesktopWakeEvent, HostExtensionHooks, WindowClosedHook,
};
use runner::WinitRunner;
use window_state::{CreateWindowParams, HostWindow, WindowTable};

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
            table: WindowTable::new(),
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
    table: &'a mut WindowTable,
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
        let handle = self.table.allocate_handle();
        let host_window = HostWindow::create(
            self.event_loop,
            CreateWindowParams {
                handle,
                is_primary: false,
                config: &config,
                root: Box::new(root),
                sync: None,
                shared_bitmaps: self.shared_bitmaps.cloned(),
                proxy: self.proxy,
                #[cfg(feature = "a11y-accesskit")]
                a11y_proxy: self.a11y_proxy,
            },
        )?;
        self.table.insert(host_window);
        Ok(handle)
    }

    /// Closes a window by [`WindowHandle`], unmounting its component tree and releasing its GPU
    /// surface. Closing the primary window destroys all windows and exits the event loop.
    pub fn close_window(&mut self, handle: WindowHandle) -> bool {
        self.table.close_window(
            self.event_loop,
            handle,
            self.on_window_closed.as_deref_mut(),
        )
    }

    pub fn primary_handle(&self) -> Option<WindowHandle> {
        self.table.primary_handle()
    }

    pub fn window_handles(&self) -> Vec<WindowHandle> {
        self.table.handles()
    }

    pub fn controller(&self, handle: WindowHandle) -> Option<&WinitWindowController> {
        self.table.get_by_handle(handle).map(|w| &w.controller)
    }

    pub fn app_mut(&mut self, handle: WindowHandle) -> Option<&mut DesktopApp> {
        self.table.get_mut_by_handle(handle).map(|w| &mut w.app)
    }

    fn require_controller(
        &self,
        handle: WindowHandle,
    ) -> Result<&WinitWindowController, WindowControlError> {
        self.controller(handle).ok_or_else(|| {
            WindowControlError::Platform(format!("unknown window handle {}", handle.0))
        })
    }

    pub fn show_window(&self, handle: WindowHandle) -> Result<(), WindowControlError> {
        let ctrl = self.require_controller(handle)?;
        ctrl.show()?;
        ctrl.window().request_redraw();
        Ok(())
    }

    pub fn hide_window(&self, handle: WindowHandle) -> Result<(), WindowControlError> {
        self.require_controller(handle)?.hide()
    }

    pub fn focus_window(&self, handle: WindowHandle) -> Result<(), WindowControlError> {
        self.require_controller(handle)?.focus()
    }

    pub fn set_window_title(
        &self,
        handle: WindowHandle,
        title: &str,
    ) -> Result<(), WindowControlError> {
        self.require_controller(handle)?.set_title(title)
    }

    pub fn request_redraw(&self, handle: WindowHandle) {
        if let Some(w) = self.table.get_by_handle(handle) {
            w.window.request_redraw();
        }
    }

    /// Flushes reactive updates and pending bitmap sync across all open windows.
    pub fn flush_all(&mut self) {
        self.table.flush_all();
    }

    /// Destroys all open windows cleanly and exits the desktop event loop.
    pub fn exit(&mut self) {
        self.table.close_all(self.event_loop);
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
    if config.start_minimized || cfg!(feature = "a11y-accesskit") {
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
