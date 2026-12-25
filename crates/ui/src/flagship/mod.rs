//! Flagship tactile tracker & Agent collaboration dogfooding app (**Daypulse**, Ticket 06).

mod chrome;
mod kernel_app;
mod model;
mod sheet;
mod view;
mod views_secondary;

#[cfg(test)]
mod tests;

pub use kernel_app::{DaypulseKernelApp, daypulse_default_kernel_config};
pub use model::{DaypulseState, DaypulseTab, HobbyCategory, SessionEntry};
pub use view::DaypulseApp;
