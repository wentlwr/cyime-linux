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
mod transaction;
pub mod util;

use std::path::{Path, PathBuf};

use cyime_protocol::{BackupReport, BackupScope, RestoreReport, VerifyReport, XdgPaths};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use full::{
    create_full_backup, restore_full_backup, verify_archive, FullManifest, UserdbInfo,
    FORMAT_VERSION, META_PREFIX, SETTINGS_ENTRY, USERDB_ENTRY,
};
pub use portable::{LegacyKeysImport, PortableBackup, PortableLegacy};

/// How existing data is treated during a restore/import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictMode {
    /// Keep existing files; add missing ones; merge settings where possible.
    #[default]
    Merge,
    /// Overwrite files with the backup contents (except incompatible userdb data).
    Replace,
    /// Only apply settings; skip user data and Rime files.
    SettingsOnly,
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

/// One scope resolution for both archive formats. Explicit scopes override the
/// saved selection, safety copies always cover every restorable data file.
#[derive(Clone, Copy)]
pub(crate) struct Selection {
    settings: bool,
    rime: bool,
    speech: bool,
}

impl Selection {
    fn new(
        scope: Option<BackupScope>,
        cfg: &cyime_protocol::BackupConfig,
    ) -> Result<Self, BackupError> {
        let (settings, rime, speech) = match scope {
            Some(BackupScope::All) => (true, true, true),
            Some(BackupScope::Settings) => (true, false, false),
            Some(BackupScope::RimeUser) => (false, true, false),
            Some(BackupScope::SpeechConfig) => (false, false, true),
            Some(BackupScope::Models) => {
                return Err(BackupError::UnsupportedScope("models".into()))
            }
            None => (
                cfg.include_settings,
                cfg.include_rime_user,
                cfg.include_speech_config,
            ),
        };
        if !(settings || rime || speech) {
            return Err(BackupError::UnsupportedScope(
                "no backup sections selected".into(),
            ));
        }
        Ok(Self {
            settings,
            rime,
            speech,
        })
    }

    fn names(self) -> Vec<String> {
        [
            (self.settings, "settings"),
            (self.rime, "rime_user"),
            (self.speech, "speech_config"),
        ]
        .into_iter()
        .filter(|(include, _)| *include)
        .map(|(_, name)| name.to_owned())
        .collect()
    }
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
        Self {
            paths,
            version: cyime_protocol::CYIME_VERSION.to_string(),
        }
    }

    pub fn with_version(paths: XdgPaths, version: impl Into<String>) -> Self {
        Self {
            paths,
            version: version.into(),
        }
    }

    pub fn paths(&self) -> &XdgPaths {
        &self.paths
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Default destinations use no-clobber publication. Callers supplying an
    /// explicit path get an atomic replacement only after successful verification.
    pub fn create(
        &self,
        portable: bool,
        scope: Option<BackupScope>,
        dest: Option<PathBuf>,
    ) -> Result<BackupReport, BackupError> {
        let cfg = cyime_config::ConfigStore::load_from_path(&self.paths.config_file())
            .map_err(|e| BackupError::InvalidManifest(e.to_string()))?
            .backup;
        let selected = Selection::new(scope, &cfg)?;
        let automatic = dest.is_none();
        let path = dest.unwrap_or_else(|| {
            let dir = if cfg.dir.trim().is_empty()
                || cfg.dir == cyime_protocol::BackupConfig::default().dir
            {
                self.paths.backups_dir()
            } else {
                cyime_protocol::expand_tilde(&cfg.dir)
            };
            let stamp = util::now_millis();
            dir.join(if portable {
                format!("cyime-portable-{stamp}.json")
            } else {
                format!("cyime-backup-{stamp}.zip")
            })
        });
        if portable {
            let data = portable::export_selected(&self.paths, &self.version, selected)?;
            let bytes = self.create_portable(&data)?;
            PortableBackup::parse(&bytes)?;
            let mut tmp = util::export_temp(&path)?;
            std::io::Write::write_all(&mut tmp, &bytes)?;
            let path = util::publish(tmp, &path, automatic)?;
            let total_bytes = bytes.len() as u64;
            return Ok(BackupReport {
                archive_path: path.display().to_string(),
                manifest_version: portable::PORTABLE_SCHEMA,
                files: vec![cyime_protocol::BackupFileEntry {
                    path: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    bytes: total_bytes,
                    sha256: util::sha256_hex(&bytes),
                }],
                total_bytes,
            });
        }
        full::create_selected(&self.paths, &self.version, selected, &path, automatic)
    }

    /// Create a full backup ZIP for `scope` at `dest`.
    pub fn create_full(
        &self,
        scope: BackupScope,
        dest: &Path,
    ) -> Result<BackupReport, BackupError> {
        create_full_backup(&self.paths, &self.version, scope, dest)
    }

    /// Verify every entry of a full backup archive against its manifest.
    pub fn verify(&self, archive: &Path) -> Result<VerifyReport, BackupError> {
        if !archive.exists() {
            return Err(BackupError::NotFound(archive.display().to_string()));
        }
        if let Some(bytes) = portable::read_json(archive)? {
            let problems: Vec<_> = portable::decode(&bytes, &self.version)
                .err()
                .map(|e| e.to_string())
                .into_iter()
                .collect();
            return Ok(VerifyReport {
                ok: problems.is_empty(),
                manifest_version: portable::PORTABLE_SCHEMA,
                checked_files: 1,
                problems,
            });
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
        if let Some(bytes) = portable::read_json(archive)? {
            return portable::restore_bytes(&self.paths, &self.version, &bytes, mode, dry_run);
        }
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
#[cfg(test)]
mod regression;
