//! Plugin CLI subcommand and option value enums (`is plugin ...`).

use std::path::PathBuf;

use clap::{Subcommand, ValueEnum};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PluginLangArg {
    Rust,
    Ts,
    Go,
}

impl PluginLangArg {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Ts => "ts",
            Self::Go => "go",
        }
    }
}

#[derive(Debug, Clone, Subcommand)]
pub enum PluginCommand {
    /// Scaffold a standalone zero-core-dependency Ironside plugin project (`rust`, `ts`, or `go`).
    New {
        /// Plugin identifier (e.g. `org.example.hello`).
        id: String,
        /// Target plugin language (`rust`, `ts`, or `go`).
        #[arg(long, value_enum, default_value_t = PluginLangArg::Rust)]
        lang: PluginLangArg,
        /// Parent directory where the plugin directory will be created (defaults to current working directory).
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Parse and validate an `ironside-plugin.toml` manifest (SemVer, SPDX, host API matrix, extensions).
    Check {
        /// Path to a plugin directory or `ironside-plugin.toml` file.
        path: PathBuf,
    },
    /// Run headless Conformance Test Kit (CTK) checks against a plugin directory, manifest, or `.ispkg` bundle.
    Test {
        /// Path to a plugin directory, `ironside-plugin.toml`, or `.ispkg` bundle.
        path: PathBuf,
    },
    /// Pack a plugin directory into a deterministic `.ispkg` archive with SPDX 2.3 SBOM and SHA-256 checksums.
    Pack {
        /// Path to a plugin directory or `ironside-plugin.toml` file.
        path: PathBuf,
        /// Output `.ispkg` file path (defaults to `<id>-<version>.ispkg`).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Audit declared capability risks, SPDX license compliance, and `.ispkg` supply-chain integrity.
    Audit {
        /// Path to a plugin directory, `ironside-plugin.toml`, or `.ispkg` bundle.
        path: PathBuf,
    },
    /// Discover and list plugins under a directory using `DiscoveryIndex`.
    List {
        /// Directory to scan for plugins (defaults to current working directory).
        #[arg(long)]
        dir: Option<PathBuf>,
    },
}
