//! Persistent config store: atomic 0600 writes, backups, corrupt-file recovery, migrations.

use crate::catalog::SettingsCatalog;
use crate::migrate::{parse_config_value, ParsedDoc};
use crate::patch::{apply_patch, validate_ranges};
use crate::{ConfigError, ConfigPatchMap};
use cyime_protocol::paths::{atomic_write, XdgPaths};
use cyime_protocol::Config;
use fs2::FileExt;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE_MODE: u32 = 0o600;

#[derive(Default)]
struct StoreState {
    warnings: Vec<String>,
    needs_save: bool,
    read_only: bool,
}

pub struct ConfigStore {
    paths: XdgPaths,
    catalog: SettingsCatalog,
    state: Mutex<StoreState>,
}

fn parse_bytes(bytes: &[u8]) -> Result<ParsedDoc, ConfigError> {
    let text =
        std::str::from_utf8(bytes).map_err(|e| ConfigError::Parse(format!("not UTF-8: {e}")))?;
    let value: toml::Value = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
    let table = match value {
        toml::Value::Table(t) => t,
        _ => return Err(ConfigError::Parse("config root must be a table".into())),
    };
    parse_config_value(table).map_err(ConfigError::Parse)
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("config.toml");
    path.with_file_name(format!("{name}.bak"))
}

fn corrupt_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("config.toml");
    let ts = cyime_protocol::timestamp::utc_filename_timestamp();
    let mut candidate = path.with_file_name(format!("{name}.corrupt-{ts}"));
    let mut n = 1;
    while candidate.exists() {
        candidate = path.with_file_name(format!("{name}.corrupt-{ts}-{n}"));
        n += 1;
    }
    candidate
}

fn backup_original(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    atomic_write(&backup_path(path), bytes, FILE_MODE)
}

impl ConfigStore {
    pub fn new(paths: XdgPaths) -> Self {
        ConfigStore {
            paths,
            catalog: SettingsCatalog::new(),
            state: Mutex::new(StoreState::default()),
        }
    }

    pub fn paths(&self) -> &XdgPaths {
        &self.paths
    }

    pub fn catalog(&self) -> &SettingsCatalog {
        &self.catalog
    }

    pub fn catalog_for(&self, config: &Config) -> SettingsCatalog {
        SettingsCatalog::from_config(config)
    }

    pub fn load_warnings(&self) -> Vec<String> {
        self.lock().warnings.clone()
    }

    pub fn needs_save(&self) -> bool {
        self.lock().needs_save
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, StoreState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn load(&self) -> Config {
        let path = self.paths.config_file();
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let mut st = self.lock();
                st.warnings.clear();
                st.needs_save = false;
                st.read_only = false;
                return Config::default();
            }
            Err(e) => {
                let mut st = self.lock();
                st.warnings = vec![format!("failed to read {}: {e}", path.display())];
                st.needs_save = false;
                st.read_only = false;
                return Config::default();
            }
        };

        match parse_bytes(&bytes) {
            Ok(parsed) => {
                let mut warnings = parsed.warnings.clone();
                if parsed.migrated_from.is_some() {
                    if let Err(e) = backup_original(&path, &bytes) {
                        warnings.push(format!("failed to back up previous config: {e}"));
                    }
                }
                let mut st = self.lock();
                st.warnings = warnings;
                st.needs_save = parsed.needs_save;
                st.read_only = false;
                parsed.config
            }
            Err(err) if err.to_string().starts_with("unsupported config version") => {
                let mut st = self.lock();
                st.warnings = vec![format!(
                    "config {} uses an unsupported newer version ({err}); leaving it untouched",
                    path.display()
                )];
                st.needs_save = false;
                st.read_only = true;
                Config::default()
            }
            Err(err) => {
                let target = corrupt_path(&path);
                let mut warnings = vec![format!(
                    "config {} is corrupt ({err}); moved to {} and loaded defaults",
                    path.display(),
                    target.display()
                )];
                if let Err(e) = fs::rename(&path, &target) {
                    warnings.push(format!("failed to move corrupt config aside: {e}"));
                }
                let mut st = self.lock();
                st.warnings = warnings;
                st.needs_save = true;
                st.read_only = false;
                Config::default()
            }
        }
    }

    /// Parse a backup without modifying a profile or silently replacing bad values.
    pub fn validate_backup(bytes: &[u8]) -> Result<Config, ConfigError> {
        let text = std::str::from_utf8(bytes).map_err(|e| ConfigError::Parse(e.to_string()))?;
        let table = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        crate::migrate::parse_config(table, true)
            .map(|doc| doc.config)
            .map_err(ConfigError::Parse)
    }

    pub fn load_from_path(path: &Path) -> Result<Config, ConfigError> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(ConfigError::Io(e)),
        };
        let parsed = parse_bytes(&bytes)?;
        Ok(parsed.config)
    }

    pub fn to_toml(config: &Config) -> Result<String, ConfigError> {
        to_toml(config)
    }

    fn lock_store(&self) -> Result<fs::File, ConfigError> {
        self.paths.ensure_dirs().map_err(ConfigError::Io)?;
        let dir = self.paths.config_dir();
        let path = dir.join(".config.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(FILE_MODE)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(ConfigError::Io)?;
        if !file.metadata().map_err(ConfigError::Io)?.is_file() {
            return Err(ConfigError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "config lock path is not a regular file",
            )));
        }
        file.set_permissions(fs::Permissions::from_mode(FILE_MODE))
            .map_err(ConfigError::Io)?;
        file.lock_exclusive().map_err(ConfigError::Io)?;
        Ok(file)
    }

    pub fn save(&self, config: &Config) -> Result<(), ConfigError> {
        let _guard = self.lock_store()?;
        self.save_unlocked(config)
    }

    fn save_unlocked(&self, config: &Config) -> Result<(), ConfigError> {
        if self.lock().read_only {
            return Err(ConfigError::Validation(
                "config file uses an unsupported newer version; refusing to overwrite it".into(),
            ));
        }
        validate_ranges(config)?;
        config.validate().map_err(ConfigError::Validation)?;
        let text = to_toml(config)?;
        let path = self.paths.config_file();
        let existing = match fs::read(&path) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(ConfigError::Io(e)),
        };
        if let Some(old) = existing {
            backup_original(&path, &old)?;
        }
        atomic_write(&path, text.as_bytes(), FILE_MODE)?;
        let mut st = self.lock();
        st.needs_save = false;
        Ok(())
    }

    pub fn patch(&self, patch: &ConfigPatchMap) -> Result<Config, ConfigError> {
        self.patch_checked(patch, |_| Ok(()))
    }

    /// Validate against the live backend under the same lock as the read and write.
    pub fn patch_checked(
        &self,
        patch: &ConfigPatchMap,
        check: impl FnOnce(&Config) -> Result<(), ConfigError>,
    ) -> Result<Config, ConfigError> {
        let _guard = self.lock_store()?;
        let current = Self::load_from_path(&self.paths.config_file())?;
        let next = apply_patch(&current, patch)?;
        check(&next)?;
        self.save_unlocked(&next)?;
        Ok(next)
    }
}

pub fn to_toml(config: &Config) -> Result<String, ConfigError> {
    toml::to_string_pretty(config).map_err(|e| ConfigError::Serialize(e.to_string()))
}

pub fn load_from_path(path: &Path) -> Result<Config, ConfigError> {
    ConfigStore::load_from_path(path)
}
