//! Subcommand implementations grouped into `offline`, `live`, and `dev` modules.

pub mod dev;
pub mod live;
pub mod offline;

pub use live::{apps, kernel, rpc};
pub use offline::{completions, doctor, schema, trace};
