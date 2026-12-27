//! Standalone desktop & Live Preview entry point for the flagship **Daypulse** app
//! (ADR-0034 / ADR-0042).
//!
//! Run on desktop: `cargo run -p ironside-ui --example daypulse --locked`
//! Run with Live Preview: `is dev --qr --package ironside-ui --example daypulse`

use ironside_ui::flagship::DaypulseApp;
use ironside_ui::{WindowConfig, WinitHost};

fn main() -> Result<(), ironside_ui::Error> {
    WinitHost::run(
        WindowConfig::new("Daypulse — Ironside Flagship", 420, 860),
        DaypulseApp::new(),
    )
}
