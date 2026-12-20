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
}

pub struct ConfigStore {
    paths: XdgPaths,
    catalog: SettingsCatalog,
    state: Mutex<StoreState>,
}

fn parse_bytes(bytes: &[u8]) -> Result<ParsedDoc, ConfigError> {
    let text = std::str::from_utf8(bytes).map_err(|e| ConfigError::Parse(format!("not UTF-8: {e}")))?;
    let value: toml::Value = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
    let table = match value {
        toml::Value::Table(t) => t,
        _ => return Err(ConfigError::Parse("config root must be a table".into())),
    };
    parse_config_value(table).map_err(ConfigError::Parse)
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("config.toml");
    path.with_file_name(format!("{name}.bak"))
}

fn corrupt_path(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("config.toml");
    let ts = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ");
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
                return Config::default();
            }
            Err(e) => {
                let mut st = self.lock();
                st.warnings = vec![format!("failed to read {}: {e}", path.display())];
                st.needs_save = false;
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
                parsed.config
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
                Config::default()
            }
        }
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
        let dir = self.paths.config_dir();
        fs::create_dir_all(&dir).map_err(ConfigError::Io)?;
        let mode = fs::symlink_metadata(&dir).map_err(ConfigError::Io)?.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(ConfigError::Io)?;
        }
        let path = dir.join(".config.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(FILE_MODE)
            .open(&path)
            .map_err(ConfigError::Io)?;
        file.lock_exclusive().map_err(ConfigError::Io)?;
        Ok(file)
    }

    pub fn save(&self, config: &Config) -> Result<(), ConfigError> {
        let _guard = self.lock_store()?;
        self.save_unlocked(config)
    }

    fn save_unlocked(&self, config: &Config) -> Result<(), ConfigError> {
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
        st.warnings.clear();
        st.needs_save = false;
        Ok(())
    }

    pub fn patch(&self, patch: &ConfigPatchMap) -> Result<Config, ConfigError> {
        let _guard = self.lock_store()?;
        let current = self.load();
        let next = apply_patch(&current, patch)?;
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
