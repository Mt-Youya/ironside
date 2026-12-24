//! Local Debug Mode discovery registry and live IPC session attach.

pub mod discovery;
pub mod session;

pub use discovery::{DiscoveryEntry, DiscoveryRegistry, is_process_alive};
pub use session::{
    DebugModeConfig, DebugModeGuard, flush_frame, highlighted_widget, latest_ui_snapshot,
    publish_ui_snapshot, query_live_endpoint, query_live_endpoint_with_params,
    send_raw_jsonrpc_to_endpoint, set_highlighted_widget,
};
