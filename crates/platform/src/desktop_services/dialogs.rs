//! Native desktop file & folder dialogs with main-thread-safe async scheduling (ADR-0027 §1).
//!
//! Uses `rfd::AsyncFileDialog` so macOS dispatches `NSOpenPanel`/`NSSavePanel` onto the AppKit
//! main queue via `dispatch2::run_on_main`, preventing background-thread AppKit exceptions while
//! keeping UI rendering non-blocking.

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
use std::future::Future;
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
use std::path::PathBuf;
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
use std::task::{Context, Poll, Wake, Waker};

/// Extension filter pair passed to native file open/save dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

impl FileDialogFilter {
    pub fn new(
        name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            name: name.into(),
            extensions: extensions.into_iter().map(Into::into).collect(),
        }
    }
}

/// Configuration for native open/save file and folder dialogs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDialogRequest {
    pub title: Option<String>,
    pub default_file_name: Option<String>,
    pub filters: Vec<FileDialogFilter>,
}

impl FileDialogRequest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn default_file_name(mut self, name: impl Into<String>) -> Self {
        self.default_file_name = Some(name.into());
        self
    }

    pub fn filter(mut self, filter: FileDialogFilter) -> Self {
        self.filters.push(filter);
        self
    }
}

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
fn build_rfd_dialog(req: &FileDialogRequest) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new();
    if let Some(title) = &req.title {
        dialog = dialog.set_title(title);
    }
    if let Some(file_name) = &req.default_file_name {
        dialog = dialog.set_file_name(file_name);
    }
    for f in &req.filters {
        let exts: Vec<&str> = f.extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(&f.name, &exts);
    }
    dialog
}

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
fn build_rfd_async_dialog(req: &FileDialogRequest) -> rfd::AsyncFileDialog {
    let mut dialog = rfd::AsyncFileDialog::new();
    if let Some(title) = &req.title {
        dialog = dialog.set_title(title);
    }
    if let Some(file_name) = &req.default_file_name {
        dialog = dialog.set_file_name(file_name);
    }
    for f in &req.filters {
        let exts: Vec<&str> = f.extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(&f.name, &exts);
    }
    dialog
}

/// Opens a native single-file chooser dialog synchronously on the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_file(req: &FileDialogRequest) -> Option<PathBuf> {
    build_rfd_dialog(req).pick_file()
}

/// Opens a native multi-file chooser dialog synchronously on the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_files(req: &FileDialogRequest) -> Option<Vec<PathBuf>> {
    build_rfd_dialog(req).pick_files()
}

/// Opens a native folder chooser dialog synchronously on the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_folder(req: &FileDialogRequest) -> Option<PathBuf> {
    build_rfd_dialog(req).pick_folder()
}

/// Opens a native save-file chooser dialog synchronously on the UI thread.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn save_file(req: &FileDialogRequest) -> Option<PathBuf> {
    build_rfd_dialog(req).save_file()
}

/// Main-thread-safe async future opening a native single-file chooser (`rfd::AsyncFileDialog`).
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub async fn pick_file_future(req: FileDialogRequest) -> Option<PathBuf> {
    build_rfd_async_dialog(&req)
        .pick_file()
        .await
        .map(|h| h.path().to_path_buf())
}

/// Main-thread-safe async future opening a native multi-file chooser (`rfd::AsyncFileDialog`).
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub async fn pick_files_future(req: FileDialogRequest) -> Option<Vec<PathBuf>> {
    build_rfd_async_dialog(&req)
        .pick_files()
        .await
        .map(|handles| {
            handles
                .into_iter()
                .map(|h| h.path().to_path_buf())
                .collect()
        })
}

/// Main-thread-safe async future opening a native folder chooser (`rfd::AsyncFileDialog`).
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub async fn pick_folder_future(req: FileDialogRequest) -> Option<PathBuf> {
    build_rfd_async_dialog(&req)
        .pick_folder()
        .await
        .map(|h| h.path().to_path_buf())
}

/// Main-thread-safe async future opening a native save-file chooser (`rfd::AsyncFileDialog`).
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub async fn save_file_future(req: FileDialogRequest) -> Option<PathBuf> {
    build_rfd_async_dialog(&req)
        .save_file()
        .await
        .map(|h| h.path().to_path_buf())
}

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
struct SignalWaker {
    ready: Mutex<bool>,
    cv: Condvar,
}

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
impl Wake for SignalWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if let Ok(mut ready) = self.ready.lock() {
            *ready = true;
            self.cv.notify_one();
        }
    }
}

#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
fn drive_future_blocking<F: Future>(future: F) -> F::Output {
    let signal = Arc::new(SignalWaker {
        ready: Mutex::new(false),
        cv: Condvar::new(),
    });
    let waker = Waker::from(Arc::clone(&signal));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(future);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(out) => return out,
            Poll::Pending => {
                if let Ok(mut ready) = signal.ready.lock() {
                    while !*ready {
                        ready = match signal.cv.wait(ready) {
                            Ok(guard) => guard,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                    }
                    *ready = false;
                }
            }
        }
    }
}

/// Spawns a lightweight waiter thread driving an `rfd::AsyncFileDialog` future.
///
/// On macOS `AsyncFileDialog` schedules the AppKit panel onto the main queue via `run_on_main`,
/// keeping both UI rendering non-blocking and AppKit main-thread rules strictly satisfied.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
fn spawn_async_dialog<F, T>(future: F, on_complete: impl FnOnce(T) + Send + 'static)
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let _ = std::thread::Builder::new()
        .name("ironside-async-file-dialog".into())
        .spawn(move || on_complete(drive_future_blocking(future)));
}

/// Opens a native single-file chooser dialog asynchronously without blocking UI rendering or
/// violating macOS AppKit main-thread invariants.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_file_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    spawn_async_dialog(pick_file_future(req), on_complete);
}

/// Opens a native multi-file chooser dialog asynchronously without blocking UI rendering.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_files_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<Vec<PathBuf>>) + Send + 'static,
) {
    spawn_async_dialog(pick_files_future(req), on_complete);
}

/// Opens a native folder chooser dialog asynchronously without blocking UI rendering.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn pick_folder_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    spawn_async_dialog(pick_folder_future(req), on_complete);
}

/// Opens a native save-file chooser dialog asynchronously without blocking UI rendering.
#[cfg(all(feature = "desktop-dialogs", not(target_arch = "wasm32")))]
pub fn save_file_async(
    req: FileDialogRequest,
    on_complete: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    spawn_async_dialog(save_file_future(req), on_complete);
}

#[cfg(all(test, feature = "desktop-dialogs", not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn async_dialog_driver_executes_send_future_without_runtime_dependency() {
        let out = drive_future_blocking(async { Some(PathBuf::from("/tmp/ok.txt")) });
        assert_eq!(out, Some(PathBuf::from("/tmp/ok.txt")));
    }

    #[test]
    fn file_dialog_request_builder_populates_title_file_name_and_filters() {
        let req = FileDialogRequest::new()
            .title("Open Workspace")
            .default_file_name("main.rs")
            .filter(FileDialogFilter::new("Rust", ["rs", "toml"]));
        assert_eq!(req.title.as_deref(), Some("Open Workspace"));
        assert_eq!(req.default_file_name.as_deref(), Some("main.rs"));
        assert_eq!(req.filters.len(), 1);
        assert_eq!(req.filters[0].extensions, vec!["rs", "toml"]);
    }
}
