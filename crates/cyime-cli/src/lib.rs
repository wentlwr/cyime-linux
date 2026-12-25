//! CyIME Linux CLI, daemon host and control-plane client.

pub mod cli;
pub mod daemon;
pub mod host;

pub use daemon::{run_daemon, DaemonOptions};
pub use host::{resolve_model_catalog, EngineHost};

/// Crate version reported by `cyime ping` and the control plane.
pub const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(test)]
mod regression;
