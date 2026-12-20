//! Native support for the ported CyIME Linux input method.
//!
//! The portable C++20 code under `native/cyime-native` is compiled into a static
//! library by `build.rs` (always, without external dependencies) and exposed
//! through a small JSON-over-C ABI. `portable` mirrors the same algorithms in
//! pure Rust so they can be tested and used when the native library is absent.
//! `rime` / `rime_backend` contains the optional librime backend, compiled only
//! with the `librime` feature and `CYIME_LIBRIME_DIR`.

pub mod ffi;
pub mod portable;
pub mod rescore;
pub mod rime_backend;
pub mod types;

pub use types::*;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NativeError {
    #[error("native request rejected: {0}")]
    Request(String),
    #[error("native response error: {0}")]
    Response(String),
    #[error("native sentence model unavailable")]
    ModelUnavailable,
    #[error("request contains a NUL byte")]
    NulByte,
}

impl NativeError {
    pub(crate) fn from_message(message: &str) -> Self {
        if message == "model_unavailable" {
            NativeError::ModelUnavailable
        } else {
            NativeError::Request(message.to_string())
        }
    }
}

/// Alias matching the module name used in `docs/ARCHITECTURE.md`.
pub mod rime {
    pub use crate::rime_backend::RimeBackend;
}

/// Whether librime FFI was compiled in (`librime` feature **and**
/// `CYIME_LIBRIME_DIR` at build time).
pub const LIBRIME_AVAILABLE: bool = cfg!(cyime_librime);
