//! `cyime-backup`: full ZIP backups (Android BackupManager v2-compatible layout),
//! portable `cyime-portable` JSON and legacy `.cyime-keys.json` import for CyIME Linux.
//!
//! - Full backup ZIP: `_xime_backup/manifest.json` (format version, created time,
//!   cyime_version, scopes, per-file size + sha256), `_xime_backup/settings.json`,
//!   `_xime_backup/speech_tuning/...`, `_xime_backup/userdb.json` and Rime user files at the
//!   archive root (compatible with Android BackupManager v2). Legacy plugin and clipboard
//!   entries in old archives are ignored and reported as skipped.
//! - Restores are verified first, extracted into an isolated temporary directory, backed up
//!   (pre-restore safety copy in the backups directory) and then applied. Userdb format or
//!   schema conflicts are reported and those entries are never overwritten blindly.

pub mod full;
pub mod portable;
pub mod util;

use std::path::Path;

use cyime_protocol::{BackupReport, BackupScope, RestoreReport, VerifyReport, XdgPaths};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use full::{
    create_full_backup, restore_full_backup, verify_archive, FullManifest, UserdbInfo,
    FORMAT_VERSION, META_PREFIX, SETTINGS_ENTRY, USERDB_ENTRY,
};
pub use portable::{LegacyKeysImport, PortableBackup, PortableLegacy};

/// How existing data is treated during a restore/import.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictMode {
    /// Keep existing files; add missing ones; merge settings where possible.
    Merge,
    /// Overwrite files with the backup contents (except incompatible userdb data).
    Replace,
    /// Only apply settings; skip user data and Rime files.
    SettingsOnly,
}

impl Default for ConflictMode {
    fn default() -> Self {
        ConflictMode::Merge
    }
}

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("backup archive is invalid: {0}")]
    InvalidArchive(String),
    #[error("unsupported backup format version {0} (supported: 1..=2)")]
    UnsupportedFormat(u32),
    #[error("unsafe archive entry: {0}")]
    UnsafeEntry(String),
    #[error("archive entry '{path}' failed verification: {reason}")]
    CorruptEntry { path: String, reason: String },
    #[error("archive has {actual} entries, limit is {limit}")]
    TooManyEntries { actual: usize, limit: usize },
    #[error("archive expands to {actual} bytes, limit is {limit}")]
    TooLarge { actual: u64, limit: u64 },
    #[error("archive compression ratio {ratio:.1} exceeds limit {limit:.0}")]
    CompressionRatio { ratio: f64, limit: f64 },
    #[error("archive is missing _xime_backup/manifest.json")]
    MissingManifest,
    #[error("backup is missing entry: {0}")]
    MissingEntry(String),
    #[error("manifest is invalid: {0}")]
    InvalidManifest(String),
    #[error("unsupported portable backup: {0}")]
    UnsupportedPortable(String),
    #[error("scope is not supported for full backups: {0}")]
    UnsupportedScope(String),
    #[error("backup not found: {0}")]
    NotFound(String),
}

/// Facade used by the control service and the CLI. All operations are local; nothing is
/// sent over the network.
#[derive(Clone, Debug)]
pub struct BackupManager {
    paths: XdgPaths,
    version: String,
}

impl BackupManager {
    pub fn new(paths: XdgPaths) -> Self {
        Self { paths, version: cyime_protocol::CYIME_VERSION.to_string() }
    }

    pub fn with_version(paths: XdgPaths, version: impl Into<String>) -> Self {
        Self { paths, version: version.into() }
    }

    pub fn paths(&self) -> &XdgPaths {
        &self.paths
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Create a full backup ZIP for `scope` at `dest`.
    pub fn create_full(&self, scope: BackupScope, dest: &Path) -> Result<BackupReport, BackupError> {
        create_full_backup(&self.paths, &self.version, scope, dest)
    }

    /// Verify every entry of a full backup archive against its manifest.
    pub fn verify(&self, archive: &Path) -> Result<VerifyReport, BackupError> {
        if !archive.exists() {
            return Err(BackupError::NotFound(archive.display().to_string()));
        }
        Ok(verify_archive(archive))
    }

    /// Restore a full backup archive. With `dry_run` nothing on disk changes (no safety
    /// backup is written) and `RestoreReport.conflicts` lists existing/incompatible items.
    pub fn restore(
        &self,
        archive: &Path,
        dry_run: bool,
        mode: ConflictMode,
    ) -> Result<RestoreReport, BackupError> {
        restore_full_backup(&self.paths, &self.version, archive, dry_run, mode)
    }

    /// Serialize a portable backup (`cyime-portable` JSON). Unknown fields and the legacy
    /// section are preserved. Old `.cyime-keys.json` files are never produced here.
    pub fn create_portable(&self, data: &PortableBackup) -> Result<Vec<u8>, BackupError> {
        data.to_bytes(&self.version)
    }

    /// Import a portable backup or a legacy `.cyime-keys.json`.
    pub fn import_portable(
        &self,
        bytes: &[u8],
        mode: ConflictMode,
    ) -> Result<RestoreReport, BackupError> {
        portable::import_portable_bytes(&self.paths, &self.version, bytes, mode)
    }

    /// Snapshot the current desktop data into a portable backup structure.
    pub fn export_portable(&self) -> Result<PortableBackup, BackupError> {
        portable::export_portable_data(&self.paths, &self.version)
    }
}
