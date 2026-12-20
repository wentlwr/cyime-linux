//! Framed JSON IPC between CyIME components and the daemon control socket.
//!
//! Transport: Unix-domain socket, `u32` big-endian length prefix + JSON payload (see
//! `cyime_protocol::ipc`), with a `Hello`/`Welcome` handshake on every connection.
//! Security: socket directory `0700`, socket file `0600`, Linux `SO_PEERCRED` uid check against
//! the current effective uid, per-connection token-bucket rate limiting, and frame length
//! bounded by `MAX_FRAME_BYTES` (via `read_frame`).

mod client;
mod error;
mod rate_limit;
mod server;

pub use client::ControlClient;
pub use error::IpcError;
pub use rate_limit::RateLimitConfig;
pub use server::{ControlHandler, ControlServer, ControlServerHandle, ServerConfig};
