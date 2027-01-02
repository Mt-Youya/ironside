//! Plugin extension API, manifest validation, capability-gated extension registry, host runtime,
//! discovery, dependency resolution, configuration, isolated storage, inter-plugin communication,
//! supply-chain security, packaging, out-of-process IPC/MCP, and conformance testing.

pub mod api;
pub mod comm;
pub mod config;
pub mod ctk;
pub mod discovery;
pub mod error;
pub mod ipc;
pub mod manifest;
pub mod resolver;
pub mod runtime;
pub mod security;
pub mod storage;
pub mod transport;
#[cfg(feature = "wasm-sandbox")]
pub mod wasm;
