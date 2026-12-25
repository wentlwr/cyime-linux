//! Internal helpers shared by the full ZIP and portable backup code paths.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::BackupError;

pub const SETTINGS_FORMAT: &str = "cyime-linux-settings-v1";

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn now_rfc3339() -> String {
    cyime_protocol::timestamp::utc_timestamp()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn sha256_and_len(bytes: &[u8]) -> (u64, String) {
    (bytes.len() as u64, sha256_hex(bytes))
}

/// Read at most `limit` bytes; fails if the reader yields more.
pub fn read_limited<R: Read>(reader: &mut R, limit: u64) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    reader.take(limit.saturating_add(1)).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("data exceeds {limit} bytes"),
        ));
    }
    Ok(buf)
}

/// Create `path` (and missing ancestors) as private directories, rejecting symlinked or
/// non-directory components. Existing ancestors are only validated, never re-chmodded.
pub fn ensure_dir_700(path: &Path) -> io::Result<()> {
    ensure_directory(path, true)
}

fn ensure_directory(path: &Path, private: bool) -> io::Result<()> {
    if path.as_os_str().is_empty() || path == Path::new(".") {
        return Ok(());
    }
    let mut cur = std::path::PathBuf::new();
    for comp in path.components() {
        cur.push(comp.as_os_str());
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        format!("refusing symlinked directory component: {}", cur.display()),
                    ));
                }
                if !meta.is_dir() {
                    return Err(io::Error::new(
                        io::ErrorKind::NotADirectory,
                        format!("directory component is not a directory: {}", cur.display()),
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                match fs::DirBuilder::new().mode(0o700).create(&cur) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        let meta = fs::symlink_metadata(&cur)?;
                        if meta.file_type().is_symlink() || !meta.is_dir() {
                            return Err(io::Error::new(
                                io::ErrorKind::PermissionDenied,
                                format!("unsafe directory component: {}", cur.display()),
                            ));
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
            Err(e) => return Err(e),
        }
    }
    if private && path.parent().is_some() {
        let meta = fs::symlink_metadata(path)?;
        let euid = unsafe { libc::geteuid() };
        if meta.uid() != euid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "directory {} is not owned by the current user",
                    path.display()
                ),
            ));
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(crate) fn export_temp(dest: &Path) -> io::Result<tempfile::NamedTempFile> {
    let dir = parent_dir(dest);
    ensure_directory(dir, false)?;
    tempfile::Builder::new()
        .prefix(".cyime-backup-")
        .tempfile_in(dir)
}

pub(crate) fn publish(
    mut tmp: tempfile::NamedTempFile,
    dest: &Path,
    automatic: bool,
) -> io::Result<PathBuf> {
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    tmp.as_file().sync_all()?;
    let mut target = dest.to_owned();
    if automatic {
        for n in 1_u64.. {
            match tmp.persist_noclobber(&target) {
                Ok(_) => break,
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {
                    tmp = e.file;
                    let stem = dest.file_stem().unwrap_or_default().to_string_lossy();
                    let ext = dest.extension().unwrap_or_default().to_string_lossy();
                    target = dest.with_file_name(format!("{stem}-{n}.{ext}"));
                }
                Err(e) => return Err(e.error),
            }
        }
    } else {
        tmp.persist(dest).map_err(|e| e.error)?;
    }
    fs::File::open(parent_dir(&target))?.sync_all()?;
    Ok(target)
}

pub(crate) fn optional_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    use std::os::unix::fs::OpenOptionsExt;
    match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(mut f) if f.metadata()?.is_file() => {
            read_limited(&mut f, crate::full::MAX_ENTRY_BYTES).map(Some)
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a regular file: {}", path.display()),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) fn settings_snapshot(paths: &cyime_protocol::XdgPaths) -> Result<String, BackupError> {
    use cyime_config::ConfigStore;
    match optional_file(&paths.config_file())? {
        Some(bytes) => {
            validate_settings(&bytes)?;
            String::from_utf8(bytes).map_err(|e| BackupError::InvalidManifest(e.to_string()))
        }
        None => ConfigStore::to_toml(&cyime_protocol::Config::default())
            .map_err(|e| BackupError::InvalidManifest(e.to_string())),
    }
}

pub(crate) fn validate_settings(bytes: &[u8]) -> Result<(), BackupError> {
    cyime_config::ConfigStore::validate_backup(bytes)
        .map(|_| ())
        .map_err(|e| BackupError::InvalidManifest(format!("settings: {e}")))
}

fn atomic_temp_in(parent: &Path) -> io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".cyime-tmp-")
        .tempfile_in(parent)
}

fn persist_0600(tmp: tempfile::NamedTempFile, target: &Path) -> io::Result<()> {
    tmp.as_file().sync_all()?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    tmp.persist(target).map_err(|e| e.error)?;
    if let Some(parent) = target.parent() {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    fs::set_permissions(target, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// Atomic 0600 write with a private parent directory.
pub fn write_file_600(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = parent_dir(path);
    ensure_dir_700(parent)?;
    let mut tmp = atomic_temp_in(parent)?;
    tmp.write_all(bytes)?;
    persist_0600(tmp, path)
}

/// Copy a file (streaming) into `target` atomically with mode 0600.
pub fn write_file_600_from(source: &Path, target: &Path) -> io::Result<()> {
    let parent = parent_dir(target);
    ensure_dir_700(parent)?;
    let mut tmp = atomic_temp_in(parent)?;
    let mut src = fs::File::open(source)?;
    io::copy(&mut src, tmp.as_file_mut())?;
    persist_0600(tmp, target)
}

/// True when the path itself exists and is a symbolic link (does not follow it).
pub fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

/// Validate an archive entry name: relative POSIX path, no `.`/`..`/empty segments, no
/// backslashes or NUL, not absolute or Windows-drive-prefixed. A single trailing slash is
/// allowed for directory entries (the caller trims it).
pub fn safe_archive_name(raw: &str) -> bool {
    let name = raw.strip_suffix('/').unwrap_or(raw);
    if name.is_empty() || name.len() > 1024 {
        return false;
    }
    if name.starts_with('/') || name.contains('\\') || name.contains('\0') {
        return false;
    }
    if name.as_bytes().get(1) == Some(&b':') {
        return false;
    }
    name.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// Join `rel` under `base`, refusing anything that would escape `base`.
pub fn target_under(base: &Path, rel: &str) -> Result<PathBuf, BackupError> {
    if !safe_archive_name(rel) {
        return Err(BackupError::UnsafeEntry(rel.to_string()));
    }
    let path = base.join(rel);
    // `rel` has no `..`, so the join is lexically inside `base`; keep the check as a guard.
    if !path.starts_with(base) {
        return Err(BackupError::UnsafeEntry(rel.to_string()));
    }
    Ok(path)
}

/// True when any path segment ends with `.userdb` (a Rime LevelDB user dictionary).
pub fn is_userdb_path(rel: &str) -> bool {
    rel == "userdb.json" || rel.split('/').any(|seg| seg.ends_with(".userdb"))
}

/// Rime LevelDB lock/log files are not data and must not be overwritten on restore.
pub fn is_userdb_lock(rel: &str) -> bool {
    let mut segments = rel.split('/');
    let last = segments.next_back().unwrap_or("");
    let in_userdb = rel.split('/').any(|seg| seg.ends_with(".userdb"));
    in_userdb && matches!(last, "LOCK" | "LOG" | "LOG.old")
}

pub fn wrap_toml(format: &str, toml_text: &str) -> Vec<u8> {
    let value = serde_json::json!({ "format": format, "toml": toml_text });
    serde_json::to_vec_pretty(&value).expect("serializing a string map cannot fail")
}

/// If `bytes` is a `{ "format": "cyime-linux-settings-v1", "toml": "..." }` wrapper, return
/// the embedded TOML text. Android's typed-preferences JSON (values shaped
/// `{"type": ..., "value": ...}`) returns `None`.
pub fn unwrap_toml(bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let obj = value.as_object()?;
    let format = obj.get("format")?.as_str()?;
    if format != SETTINGS_FORMAT {
        return None;
    }
    Some(obj.get("toml")?.as_str()?.to_string())
}

/// Heuristic for Android's typed SharedPreferences JSON (`{"key": {"type": ..., "value": ...}}`).
pub fn looks_like_android_prefs(bytes: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    let Some(obj) = value.as_object() else {
        return false;
    };
    !obj.is_empty()
        && obj.values().all(|v| {
            v.as_object()
                .map(|o| o.contains_key("type") && o.contains_key("value"))
                .unwrap_or(false)
        })
}

pub fn parse_toml_table(text: &str) -> Result<toml::value::Table, String> {
    if text.trim().is_empty() {
        return Ok(toml::value::Table::new());
    }
    match toml::from_str::<toml::Value>(text).map_err(|e| e.to_string())? {
        toml::Value::Table(t) => Ok(t),
        _ => Err("top-level TOML value is not a table".into()),
    }
}

fn merge_toml_values(base: &mut toml::Value, incoming: toml::Value) {
    match (base, incoming) {
        (toml::Value::Table(base_table), toml::Value::Table(incoming_table)) => {
            for (key, value) in incoming_table {
                match base_table.get_mut(&key) {
                    Some(existing) => merge_toml_values(existing, value),
                    None => {
                        base_table.insert(key, value);
                    }
                }
            }
        }
        (base_slot, incoming_value) => *base_slot = incoming_value,
    }
}

/// Merge `incoming` TOML keys over `existing` TOML text (tables are merged recursively;
/// scalar/array values in `incoming` win).
pub fn merge_toml_texts(existing: &str, incoming: &str) -> Result<String, String> {
    let mut base = parse_toml_table(existing)?;
    let incoming_table = parse_toml_table(incoming)?;
    let mut base_value = toml::Value::Table(std::mem::take(&mut base));
    merge_toml_values(&mut base_value, toml::Value::Table(incoming_table));
    match base_value {
        toml::Value::Table(t) => toml::to_string_pretty(&t).map_err(|e| e.to_string()),
        _ => Err("merged TOML is not a table".into()),
    }
}

/// Convert a JSON object into TOML text (portable `settings` section).
pub fn toml_text_from_json(value: &Value) -> Result<String, String> {
    let toml_value = toml::Value::try_from(value.clone()).map_err(|e| e.to_string())?;
    match toml_value {
        toml::Value::Table(t) => toml::to_string_pretty(&t).map_err(|e| e.to_string()),
        _ => Err("settings section must be a JSON object".into()),
    }
}

/// Standard restore target mode helper: Merge skips an existing destination.
pub fn merge_skips_existing(mode: crate::ConflictMode) -> bool {
    matches!(mode, crate::ConflictMode::Merge)
}
