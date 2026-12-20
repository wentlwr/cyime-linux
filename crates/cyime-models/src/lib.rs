//! `cyime-models`: desktop-scoped model catalog, verified resumable downloads and
//! transactional install / verify / uninstall / rollback.
//!
//! Desktop scope (plan v3.2): speech recognition, punctuation, association, sentence
//! rescoring for 26-key full pinyin / double pinyin only (`t9_rerank.onnx`,
//! `t9_rerank.vocab`, `t9_ngram.lm`), candidate gloss and optional offline translation.
//! T9-only ONNX models, OCR, handwriting, glide, speaker/caption, soft keyboard and any
//! mobile-only model are rejected by catalog validation.

pub mod catalog;
pub mod download;
pub mod manager;

pub use catalog::{
    FileDownload, ModelCatalog, ModelCategory, ModelEntry, CATALOG_SCHEMA_VERSION,
    FORBIDDEN_MARKERS, SENTENCE_RESCORE_FILES,
};
pub use download::{
    ByteRange, DownloadError, DownloadResponse, Downloader, HttpDownloader, LocalFileDownloader,
    ParsedContentRange,
};
pub use manager::{
    extract_zip_secure, sha256_file_hex, InstallReport, InstalledFile, ModelManager, ModelState,
    ModelStatus,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// SHA-256 of a byte slice as lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Same as [`sha256_hex`], kept as a helper for the catalog module's re-export.
pub fn sha256_hex_str(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("model catalog is invalid: {0}")]
    InvalidCatalog(String),
    #[error("unknown model: {0}")]
    UnknownModel(String),
    #[error("offline mode: model '{0}' cannot be downloaded; install it from a local directory instead")]
    Offline(String),
    #[error("download failed for '{id}': {message}")]
    Download { id: String, message: String },
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("size mismatch: expected {expected} bytes, got {actual} bytes")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("model '{0}' is not installed")]
    NotInstalled(String),
    #[error("model '{0}' is bundled with CyIME and cannot be removed")]
    Bundled(String),
    #[error("model '{0}' has no previous version to roll back to")]
    NoPreviousVersion(String),
    #[error("missing model file: {0}")]
    MissingFile(String),
    #[error("invalid model directory manifest: {0}")]
    InvalidManifest(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Serializable checksum record (used by tooling that inspects installed models).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChecksum {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}
