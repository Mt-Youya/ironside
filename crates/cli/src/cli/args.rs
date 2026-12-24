use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

/// Unified human- and AI-Agent-first CLI for Ironside (clig.dev + MCP 2026-07-28).
#[derive(Debug, Clone, Parser)]
#[command(
    name = "is",
    version,
    about = "Ironside CLI — inspect schemas, traces, live Debug Mode apps, and run MCP 2026-07-28",
    long_about = "Unified Rust-first CLI for Ironside.\n\nUse `--json` on any command for machine-readable JSON Schema Draft 2020-12 envelope output on stdout (diagnostics always go to stderr)."
)]
pub struct CliArgs {
    /// Emit machine-readable JSON envelope on stdout (diagnostics always go to stderr).
    #[arg(long, global = true)]
    pub json: bool,

    /// Override the local Debug Mode discovery registry directory (also reads `IRONSIDE_DISCOVERY_DIR`).
    #[arg(long, global = true)]
    pub discovery_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: CliCommand,
}

#[derive(Debug, Clone, Subcommand)]
pub enum CliCommand {
    /// Check toolchain, protocol versions, core schemas, and local discovery status (works offline).
    Doctor,
    /// Discover or resolve live Debug Mode Ironside applications.
    Apps {
        #[command(subcommand)]
        action: AppsCommand,
    },
    /// Observe the Semantic Tree of a live Ironside application.
    Observe {
        /// Target Debug Mode application PID.
        #[arg(long)]
        pid: Option<u32>,
        /// Explicit local socket or pipe endpoint path.
        #[arg(long)]
        endpoint: Option<String>,
        /// Optional SemanticKey for a paginated subtree query.
        #[arg(long)]
        key: Option<String>,
        /// Pagination start offset (used with `--key`).
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Maximum nodes returned per page (used with `--key`).
        #[arg(long)]
        limit: Option<usize>,
        /// Fetch the full Semantic Tree snapshot instead of the summary.
        #[arg(long)]
        full: bool,
    },
    /// List Actions authorized on a live Ironside application along with their Draft 2020-12 schemas.
    Actions {
        /// Target Debug Mode application PID.
        #[arg(long)]
        pid: Option<u32>,
        /// Explicit local socket or pipe endpoint path.
        #[arg(long)]
        endpoint: Option<String>,
    },
    /// Invoke a typed Action on a live Ironside application.
    Invoke {
        /// Action name (for example, `todo.add`).
        action: String,
        /// JSON object of action parameters.
        #[arg(long, default_value = "{}")]
        params: String,
        /// Optional target node SemanticKey.
        #[arg(long)]
        target: Option<String>,
        /// Optional expected Revision for optimistic concurrency.
        #[arg(long)]
        expected_revision: Option<u64>,
        /// Validate parameters against the target action's inputSchema without mutating state.
        #[arg(long)]
        dry_run: bool,
        /// Target Debug Mode application PID.
        #[arg(long)]
        pid: Option<u32>,
        /// Explicit local socket or pipe endpoint path.
        #[arg(long)]
        endpoint: Option<String>,
    },
    /// Raw JSON-RPC 2.0 / MCP escape hatch against a live endpoint.
    Rpc {
        /// JSON-RPC method name (for example, `server/discover`).
        method: String,
        /// JSON object of method parameters.
        #[arg(long, default_value = "{}")]
        params: String,
        /// Target Debug Mode application PID.
        #[arg(long)]
        pid: Option<u32>,
        /// Explicit local socket or pipe endpoint path.
        #[arg(long)]
        endpoint: Option<String>,
    },
    /// Start the unified Ironside developer MCP 2026-07-28 server (`stdio` or Streamable HTTP).
    Mcp {
        /// Transport mode (`stdio` or `http`).
        #[arg(long, value_enum, default_value_t = McpTransport::Stdio)]
        transport: McpTransport,
        /// Bind address when `--transport http` is used.
        #[arg(long, default_value = "127.0.0.1:7788")]
        bind: String,
        /// Optional default Debug Mode application PID for live-attach tools.
        #[arg(long)]
        pid: Option<u32>,
        /// Optional default local socket/pipe endpoint for live-attach tools.
        #[arg(long)]
        endpoint: Option<String>,
    },
    /// List, export, or validate Ironside core JSON Schema Draft 2020-12 contracts offline.
    Schema {
        #[command(subcommand)]
        action: SchemaCommand,
    },
    /// Summarize `.ironside-trace` NDJSON, export Perfetto JSON, or replay Action Logs read-only.
    Trace {
        #[command(subcommand)]
        action: TraceCommand,
    },
    /// Generate shell completion scripts for `is`.
    Completions {
        /// Target shell.
        #[arg(value_enum)]
        shell: ShellKind,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub enum AppsCommand {
    /// List discovered live Debug Mode applications.
    List {
        /// Remove stale discovery files whose PIDs are no longer alive.
        #[arg(long)]
        prune: bool,
    },
    /// Resolve an app name substring or PID into a stable discovery entry and endpoint.
    Resolve {
        /// PID or application name substring.
        query: String,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub enum SchemaCommand {
    /// List all exported core JSON Schema Draft 2020-12 names.
    List,
    /// Export a core schema by name to stdout or `--out <file>`.
    Export {
        /// Core schema name (for example, `SemanticTree` or `DispatchOutcome`).
        name: String,
        /// Optional output file path.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Validate a JSON file (or `-` for stdin) against a core schema offline.
    Validate {
        /// Core schema name (for example, `SemanticTree`).
        name: String,
        /// Path to JSON file to validate, or `-` to read from stdin.
        file: String,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub enum TraceCommand {
    /// Print per-layer event counts and durations from a `.ironside-trace` NDJSON file.
    Summary {
        /// Path to `.ironside-trace` NDJSON file.
        file: PathBuf,
    },
    /// Export a `.ironside-trace` NDJSON file to Chrome / Perfetto Trace Event JSON.
    Export {
        /// Input `.ironside-trace` NDJSON file.
        file: PathBuf,
        /// Output Perfetto JSON file path.
        #[arg(long)]
        out: PathBuf,
    },
    /// Inspect an Action Log NDJSON file up to an optional target Revision (read-only).
    Replay {
        /// Path to Action Log NDJSON file.
        file: PathBuf,
        /// Optional maximum Revision to include in the replay summary.
        #[arg(long)]
        revision: Option<u64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum McpTransport {
    Stdio,
    Http,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ShellKind {
    Bash,
    Zsh,
    Fish,
    Powershell,
}
