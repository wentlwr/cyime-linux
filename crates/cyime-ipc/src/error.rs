use cyime_protocol::{ControlStatus, FrameError};
use std::io;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("i/o error: {0}")]
    Io(#[from] io::Error),
    #[error("frame error: {0}")]
    Frame(#[from] FrameError),
    #[error("request timed out after {0:?}")]
    Timeout(Duration),
    #[error("connection closed by peer")]
    Closed,
    #[error("remote error {code:?}: {message}")]
    Remote { code: ControlStatus, message: String },
    #[error("unexpected response: {0}")]
    UnexpectedResponse(String),
    #[error("connection rejected: {0}")]
    Rejected(String),
    #[error("peer uid {peer} does not match current euid {euid}")]
    PeerUidMismatch { peer: u32, euid: u32 },
    #[error("a server is already listening at {0}")]
    AlreadyListening(PathBuf),
    #[error("invalid socket path {path}: {reason}")]
    InvalidPath { path: PathBuf, reason: String },
    #[error("invalid server configuration: {0}")]
    InvalidConfig(String),
}

impl IpcError {
    /// True when the connection stream itself is no longer usable and must be re-established.
    pub fn is_transport_failure(&self) -> bool {
        match self {
            IpcError::Io(_) | IpcError::Timeout(_) | IpcError::Closed => true,
            IpcError::Frame(FrameError::Io(_)) => true,
            _ => false,
        }
    }
}
