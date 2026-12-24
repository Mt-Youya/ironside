//! Subcommand implementations grouped into `offline` and `live` modules.

pub mod live;
pub mod offline;

pub use live::{apps, kernel, rpc};
pub use offline::{completions, doctor, schema, trace};
