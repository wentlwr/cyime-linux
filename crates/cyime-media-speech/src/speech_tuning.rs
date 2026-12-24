//! Persistent speech tuning: hotwords and user-facing speech/hold settings.
//!
//! Files live under `XdgPaths::speech_tuning_dir()` as JSON:
//! * `config.json` — [`SpeechTuningConfig`]
//! * `hotwords.json` — JSON array of hotword strings
//!
//! The directory is created with mode 0700 and files with mode 0600. Writes go to a temporary
//! file in the same directory and are atomically renamed into place.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use cyime_protocol::XdgPaths;
use serde::{Deserialize, Serialize};

/// Default hold-to-talk threshold in milliseconds.
pub const DEFAULT_HOLD_THRESHOLD_MS: u64 = 1000;
/// Default time to wait for a final transcription after release.
pub const DEFAULT_FINAL_TIMEOUT_MS: u64 = 3000;

pub const CONFIG_FILE: &str = "config.json";
pub const HOTWORDS_FILE: &str = "hotwords.json";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, thiserror::Error)]
pub enum TuningError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// User-adjustable speech and hold-to-talk configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechTuningConfig {
    pub language: String,
    pub punctuation: bool,
    pub vad: bool,
    pub hold_threshold_ms: u64,
    pub final_timeout_ms: u64,
    pub toggle_mode: bool,
}

impl Default for SpeechTuningConfig {
    fn default() -> Self {
        SpeechTuningConfig {
            language: "zh".into(),
            punctuation: true,
            vad: true,
            hold_threshold_ms: DEFAULT_HOLD_THRESHOLD_MS,
            final_timeout_ms: DEFAULT_FINAL_TIMEOUT_MS,
            toggle_mode: false,
        }
    }
}

/// Combined tuning document (config + hotwords) loaded from / saved to the tuning directory.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpeechTuning {
    pub config: SpeechTuningConfig,
    pub hotwords: Vec<String>,
}

/// Directory holding speech tuning files.
pub fn tuning_dir(paths: &XdgPaths) -> PathBuf {
    paths.speech_tuning_dir()
}

/// Trim whitespace, drop empty entries and remove duplicates while preserving order.
pub fn normalize_hotwords(hotwords: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(hotwords.len());
    for word in hotwords {
        let trimmed = word.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), TuningError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), TuningError> {
    Ok(())
}

fn ensure_dir(dir: &Path) -> Result<(), TuningError> {
    if !dir.exists() {
        std::fs::create_dir_all(dir)?;
    }
    if !dir.is_dir() {
        return Err(TuningError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("speech tuning path {} is not a directory", dir.display()),
        )));
    }
    set_mode(dir, 0o700)
}

fn write_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<(), TuningError> {
    ensure_dir(dir)?;
    let target = dir.join(file_name);
    let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(
        ".{file_name}.tmp.{}.{}",
        std::process::id(),
        nonce
    ));
    let result = (|| -> Result<(), TuningError> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        set_mode(&tmp, 0o600)?;
        std::fs::rename(&tmp, &target)?;
        set_mode(&target, 0o600)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn read_optional(path: &Path) -> Result<Option<String>, TuningError> {
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(TuningError::Io(err)),
    }
}

/// Load config; a missing file yields defaults. Invalid JSON is reported as an error.
pub fn load_config_from_dir(dir: &Path) -> Result<SpeechTuningConfig, TuningError> {
    match read_optional(&dir.join(CONFIG_FILE))? {
        Some(contents) => Ok(serde_json::from_str(&contents)?),
        None => Ok(SpeechTuningConfig::default()),
    }
}

/// Load hotwords; a missing file yields an empty list.
pub fn load_hotwords_from_dir(dir: &Path) -> Result<Vec<String>, TuningError> {
    match read_optional(&dir.join(HOTWORDS_FILE))? {
        Some(contents) => Ok(serde_json::from_str(&contents)?),
        None => Ok(Vec::new()),
    }
}

/// Save config atomically with mode 0600 (directory 0700).
pub fn save_config_to_dir(dir: &Path, config: &SpeechTuningConfig) -> Result<(), TuningError> {
    let mut bytes = serde_json::to_vec_pretty(config)?;
    bytes.push(b'\n');
    write_atomic(dir, CONFIG_FILE, &bytes)
}

/// Save hotwords atomically after trimming and deduplicating.
pub fn save_hotwords_to_dir(dir: &Path, hotwords: &[String]) -> Result<(), TuningError> {
    let normalized = normalize_hotwords(hotwords);
    let mut bytes = serde_json::to_vec_pretty(&normalized)?;
    bytes.push(b'\n');
    write_atomic(dir, HOTWORDS_FILE, &bytes)
}

/// Load config and hotwords from the paths' speech tuning directory.
pub fn load_speech_tuning(paths: &XdgPaths) -> Result<SpeechTuning, TuningError> {
    let dir = tuning_dir(paths);
    Ok(SpeechTuning {
        config: load_config_from_dir(&dir)?,
        hotwords: load_hotwords_from_dir(&dir)?,
    })
}

/// Save config and hotwords to the paths' speech tuning directory.
pub fn save_speech_tuning(paths: &XdgPaths, tuning: &SpeechTuning) -> Result<(), TuningError> {
    let dir = tuning_dir(paths);
    save_config_to_dir(&dir, &tuning.config)?;
    save_hotwords_to_dir(&dir, &tuning.hotwords)
}

pub fn load_tuning(paths: &XdgPaths) -> Result<SpeechTuning, TuningError> {
    load_speech_tuning(paths)
}

pub fn save_tuning(paths: &XdgPaths, tuning: &SpeechTuning) -> Result<(), TuningError> {
    save_speech_tuning(paths, tuning)
}

pub fn load_speech_config(paths: &XdgPaths) -> Result<SpeechTuningConfig, TuningError> {
    load_config_from_dir(&tuning_dir(paths))
}

pub fn save_speech_config(
    paths: &XdgPaths,
    config: &SpeechTuningConfig,
) -> Result<(), TuningError> {
    save_config_to_dir(&tuning_dir(paths), config)
}

pub fn load_hotwords(paths: &XdgPaths) -> Result<Vec<String>, TuningError> {
    load_hotwords_from_dir(&tuning_dir(paths))
}

pub fn save_hotwords(paths: &XdgPaths, hotwords: &[String]) -> Result<(), TuningError> {
    save_hotwords_to_dir(&tuning_dir(paths), hotwords)
}
