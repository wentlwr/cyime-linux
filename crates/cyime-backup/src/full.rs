//! Full backup ZIP: layout compatible with Android `BackupManager` v2 plus Linux desktop
//! metadata (per-file sha256 list, scopes, userdb compatibility information).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use cyime_protocol::{BackupFileEntry, BackupReport, BackupScope, RestoreReport, VerifyReport, XdgPaths};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::util::{
    ensure_dir_700, is_symlink, is_userdb_lock, is_userdb_path, looks_like_android_prefs,
    merge_toml_texts, now_millis, now_rfc3339, parse_toml_table, safe_archive_name,
    sha256_and_len, target_under, toml_text_from_json, unwrap_toml, wrap_toml, write_file_600,
    write_file_600_from, SETTINGS_FORMAT,
};
use crate::{BackupError, ConflictMode};

pub const FORMAT_VERSION: u32 = 2;
pub const META_PREFIX: &str = "_xime_backup/";
pub const MANIFEST_ENTRY: &str = "_xime_backup/manifest.json";
pub const SETTINGS_ENTRY: &str = "_xime_backup/settings.json";
pub const USERDB_ENTRY: &str = "_xime_backup/userdb.json";
pub const SPEECH_PREFIX: &str = "_xime_backup/speech_tuning/";
const LEGACY_PLUGINS_ENTRY: &str = "_xime_backup/plugins.json";
const LEGACY_CLIPBOARD_ENTRY: &str = "_xime_backup/clipboard.json";
const LEGACY_PLUGINS_PREFIX: &str = "_xime_backup/plugins/";

pub const MAX_ENTRIES: usize = 4096;
pub const MAX_UNCOMPRESSED: u64 = 256 * 1024 * 1024;
pub const MAX_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum tolerated uncompressed/compressed ratio for the whole archive.
pub const MAX_RATIO: f64 = 200.0;
/// Highest Rime userdb format version this build understands.
pub const SUPPORTED_USERDB_FORMAT: u32 = 1;

fn default_one() -> u32 {
    1
}

fn default_userdb_engine() -> String {
    "librime".to_string()
}

/// Rime userdb format information. Stored both in the archive manifest (`userdb`) and in
/// `_xime_backup/userdb.json`; locally in `<rime_user_dir>/userdb.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserdbInfo {
    #[serde(default = "default_userdb_engine")]
    pub engine: String,
    #[serde(default = "default_one")]
    pub format_version: u32,
    #[serde(default = "default_one")]
    pub min_compatible: u32,
    #[serde(default)]
    pub schemas: Vec<String>,
}

impl Default for UserdbInfo {
    fn default() -> Self {
        Self { engine: default_userdb_engine(), format_version: 1, min_compatible: 1, schemas: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FullManifest {
    #[serde(default)]
    pub app: String,
    pub format: u32,
    #[serde(default)]
    pub cyime_version: String,
    #[serde(default, rename = "versionName", skip_serializing_if = "String::is_empty")]
    pub version_name: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default, rename = "createdAt")]
    pub created_at_millis: u64,
    #[serde(default, rename = "personalData")]
    pub personal_data: bool,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Per-file size and sha256. Absent (`None`) in Android-origin manifests, which have
    /// no checksum list; `Some` in every archive written by this crate (even if empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<BackupFileEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub userdb: Option<UserdbInfo>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

pub fn scope_name(scope: &BackupScope) -> &'static str {
    match scope {
        BackupScope::All => "all",
        BackupScope::Settings => "settings",
        BackupScope::RimeUser => "rime_user",
        BackupScope::SpeechConfig => "speech_config",
        BackupScope::Models => "models",
    }
}

fn scope_includes(scope: &BackupScope, part: &str) -> bool {
    match scope {
        BackupScope::All => true,
        BackupScope::Settings => part == "settings",
        BackupScope::RimeUser => part == "rime",
        BackupScope::SpeechConfig => part == "speech",
        BackupScope::Models => false,
    }
}

fn scopes_for(scope: &BackupScope) -> Vec<String> {
    match scope {
        BackupScope::All => ["settings", "rime_user", "speech_config"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        other => vec![scope_name(other).to_string()],
    }
}

enum EntryData {
    Bytes(Vec<u8>),
    File(PathBuf),
}

struct EntrySource {
    arc: String,
    data: EntryData,
}

fn zip_io(e: zip::result::ZipError) -> BackupError {
    BackupError::Io(io::Error::other(format!("zip error: {e}")))
}

/// Read local userdb format information from `<rime_user_dir>/userdb.json` (defaults 1/1).
pub fn read_local_userdb_info(paths: &XdgPaths) -> UserdbInfo {
    let path = paths.rime_user_dir().join("userdb.json");
    match fs::read(&path).ok().and_then(|b| serde_json::from_slice::<UserdbInfo>(&b).ok()) {
        Some(info) => info,
        None => UserdbInfo::default(),
    }
}

/// Return a human-readable incompatibility reason when the archive's userdb format must
/// not be applied over the local userdb.
pub fn userdb_conflict(local: &UserdbInfo, archive: &UserdbInfo) -> Option<String> {
    if archive.format_version > SUPPORTED_USERDB_FORMAT {
        return Some(format!(
            "backup userdb format_version {} is newer than supported format {}",
            archive.format_version, SUPPORTED_USERDB_FORMAT
        ));
    }
    if archive.format_version > local.format_version {
        return Some(format!(
            "backup userdb format_version {} is newer than local userdb format_version {}",
            archive.format_version, local.format_version
        ));
    }
    if archive.min_compatible > local.format_version {
        return Some(format!(
            "backup requires userdb format_version >= {} but local userdb is {}",
            archive.min_compatible, local.format_version
        ));
    }
    if !local.schemas.is_empty()
        && !archive.schemas.is_empty()
        && !archive.schemas.iter().any(|s| local.schemas.contains(s))
    {
        return Some(format!(
            "backup userdb schemas {:?} do not match local schemas {:?}",
            archive.schemas, local.schemas
        ));
    }
    None
}

fn add_dir_files(
    base: &Path,
    prefix: &str,
    out: &mut Vec<EntrySource>,
    skip: impl Fn(&str) -> bool,
) -> Result<(), BackupError> {
    if !base.is_dir() {
        return Ok(());
    }
    let mut files = Vec::new();
    for entry in WalkDir::new(base).follow_links(false) {
        let entry = entry.map_err(|e| BackupError::Io(io::Error::other(e.to_string())))?;
        if entry.file_type().is_file() {
            files.push(entry.path().to_path_buf());
        }
    }
    files.sort();
    for path in files {
        let rel = path
            .strip_prefix(base)
            .map_err(|e| BackupError::InvalidArchive(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        if skip(&rel) {
            continue;
        }
        let arc = format!("{prefix}{rel}");
        if !safe_archive_name(&arc) {
            return Err(BackupError::UnsafeEntry(arc));
        }
        let len = fs::metadata(&path)?.len();
        if len > MAX_ENTRY_BYTES {
            return Err(BackupError::TooLarge { actual: len, limit: MAX_ENTRY_BYTES });
        }
        out.push(EntrySource { arc, data: EntryData::File(path) });
    }
    Ok(())
}

fn hash_file_stream(path: &Path) -> Result<(u64, String), BackupError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_ENTRY_BYTES {
            return Err(BackupError::TooLarge { actual: total, limit: MAX_ENTRY_BYTES });
        }
        hasher.update(&buf[..n]);
    }
    Ok((total, format!("{:x}", hasher.finalize())))
}

/// Build and write the full backup archive. See the module docs in `lib.rs`.
pub fn create_full_backup(
    paths: &XdgPaths,
    version: &str,
    scope: BackupScope,
    dest: &Path,
) -> Result<BackupReport, BackupError> {
    if matches!(scope, BackupScope::Models) {
        return Err(BackupError::UnsupportedScope(
            "models are not included in full backups (reinstallable from the model catalog)".into(),
        ));
    }
    let mut entries: Vec<EntrySource> = Vec::new();
    let mut userdb_info: Option<UserdbInfo> = None;

    // Settings: config.toml wrapped losslessly as JSON.
    if scope_includes(&scope, "settings") {
        if let Ok(text) = fs::read_to_string(paths.config_file()) {
            let _ = parse_toml_table(&text);
            entries.push(EntrySource {
                arc: SETTINGS_ENTRY.to_string(),
                data: EntryData::Bytes(wrap_toml(SETTINGS_FORMAT, &text)),
            });
        }
    }

    // Speech tuning: personal hotwords / dictation configuration (never voiceprints).
    if scope_includes(&scope, "speech") {
        add_dir_files(&paths.speech_tuning_dir(), SPEECH_PREFIX, &mut entries, |_| false)?;
    }

    // Rime user directory at the archive root (Android compatible).
    if scope_includes(&scope, "rime") {
        add_dir_files(&paths.rime_user_dir(), "", &mut entries, is_userdb_lock)?;
        let info = read_local_userdb_info(paths);
        let bytes = serde_json::to_vec_pretty(&info)
            .map_err(|e| BackupError::InvalidManifest(e.to_string()))?;
        entries.push(EntrySource { arc: USERDB_ENTRY.to_string(), data: EntryData::Bytes(bytes) });
        userdb_info = Some(info);
    }

    if entries.len() + 1 > MAX_ENTRIES {
        return Err(BackupError::TooManyEntries { actual: entries.len() + 1, limit: MAX_ENTRIES });
    }
    let mut seen = BTreeSet::new();
    seen.insert(MANIFEST_ENTRY.to_string());
    for e in &entries {
        if !safe_archive_name(&e.arc) {
            return Err(BackupError::UnsafeEntry(e.arc.clone()));
        }
        if !seen.insert(e.arc.clone()) {
            return Err(BackupError::InvalidArchive(format!("duplicate archive entry '{}'", e.arc)));
        }
    }

    // Compute the per-file manifest list (all payload entries; manifest itself excluded).
    let mut files_meta: Vec<BackupFileEntry> = Vec::with_capacity(entries.len());
    for e in &entries {
        let (bytes_len, sha256) = match &e.data {
            EntryData::Bytes(bytes) => sha256_and_len(bytes),
            EntryData::File(path) => hash_file_stream(path)?,
        };
        files_meta.push(BackupFileEntry { path: e.arc.clone(), bytes: bytes_len, sha256 });
    }
    let manifest = FullManifest {
        app: "CyIME".into(),
        format: FORMAT_VERSION,
        cyime_version: version.to_string(),
        version_name: version.to_string(),
        created_at: now_rfc3339(),
        created_at_millis: now_millis(),
        personal_data: true,
        scope: scope_name(&scope).to_string(),
        scopes: scopes_for(&scope),
        files: Some(files_meta.clone()),
        userdb: userdb_info,
        extra: BTreeMap::new(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| BackupError::InvalidManifest(e.to_string()))?;

    // Write the ZIP into a temporary file next to `dest`, then persist atomically.
    let parent = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent)?;
    }
    let temp = tempfile::Builder::new()
        .prefix(".cyime-backup-")
        .tempfile_in(parent)?;
    {
        let mut zw = zip::ZipWriter::new(temp.as_file());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o600);
        for e in &entries {
            zw.start_file(e.arc.as_str(), opts).map_err(zip_io)?;
            match &e.data {
                EntryData::Bytes(bytes) => zw.write_all(bytes).map_err(BackupError::Io)?,
                EntryData::File(path) => {
                    let mut f = File::open(path)?;
                    io::copy(&mut f, &mut zw).map_err(BackupError::Io)?;
                }
            }
        }
        zw.start_file(MANIFEST_ENTRY, opts).map_err(zip_io)?;
        zw.write_all(&manifest_bytes).map_err(BackupError::Io)?;
        zw.finish().map_err(zip_io)?;
    }
    {
        let file = temp.as_file();
        file.sync_all().map_err(BackupError::Io)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(BackupError::Io)?;
    }
    let _archive_file = temp.persist(dest).map_err(|e| BackupError::Io(e.error))?;
    fs::set_permissions(dest, fs::Permissions::from_mode(0o600)).map_err(BackupError::Io)?;
    let total_bytes = files_meta.iter().map(|f| f.bytes).sum();
    Ok(BackupReport {
        archive_path: dest.display().to_string(),
        manifest_version: FORMAT_VERSION,
        files: files_meta,
        total_bytes,
    })
}

fn set_report(manifest_version: u32, checked_files: usize, problems: Vec<String>) -> VerifyReport {
    VerifyReport { ok: problems.is_empty(), manifest_version, checked_files, problems }
}

fn hash_zip_entry(
    zip: &mut zip::ZipArchive<File>,
    name: &str,
    total_hashed: &mut u64,
) -> Result<(u64, String), String> {
    let mut entry = zip.by_name(name).map_err(|e| format!("cannot read entry: {e}"))?;
    let mut hasher = Sha256::new();
    let mut count: u64 = 0;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = entry.read(&mut buf).map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > MAX_ENTRY_BYTES {
            return Err(format!("entry expands beyond {MAX_ENTRY_BYTES} bytes"));
        }
        *total_hashed = total_hashed.saturating_add(n as u64);
        if *total_hashed > MAX_UNCOMPRESSED {
            return Err(format!("archive expands beyond {MAX_UNCOMPRESSED} bytes"));
        }
        hasher.update(&buf[..n]);
    }
    Ok((count, format!("{:x}", hasher.finalize())))
}

/// Verify the ZIP structure, manifest format and every listed file's size and sha256.
/// Structural security checks (path traversal, symlinks, entry count, total size and
/// compression ratio) are part of verification too.
pub fn verify_archive(archive: &Path) -> VerifyReport {
    let mut problems: Vec<String> = Vec::new();
    let archive_len = match fs::metadata(archive) {
        Ok(m) => m.len(),
        Err(e) => return set_report(0, 0, vec![format!("cannot read archive: {e}")]),
    };
    let file = match File::open(archive) {
        Ok(f) => f,
        Err(e) => return set_report(0, 0, vec![format!("cannot open archive: {e}")]),
    };
    let mut zip = match zip::ZipArchive::new(file) {
        Ok(z) => z,
        Err(e) => return set_report(0, 0, vec![format!("not a valid ZIP archive: {e}")]),
    };
    if zip.len() > MAX_ENTRIES {
        problems.push(format!("archive has {} entries, limit is {MAX_ENTRIES}", zip.len()));
    }

    let mut entries: BTreeSet<String> = BTreeSet::new();
    let mut total_uncompressed: u64 = 0;
    let mut unsafe_entries: BTreeSet<String> = BTreeSet::new();
    for i in 0..zip.len() {
        let entry = match zip.by_index(i) {
            Ok(e) => e,
            Err(e) => {
                problems.push(format!("cannot read zip entry {i}: {e}"));
                continue;
            }
        };
        let raw = entry.name().to_string();
        if !safe_archive_name(&raw) {
            problems.push(format!("unsafe archive entry path: '{raw}'"));
            unsafe_entries.insert(raw);
            continue;
        }
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                problems.push(format!("unsafe archive entry (symbolic link): '{raw}'"));
                unsafe_entries.insert(raw);
                continue;
            }
        }
        if raw.ends_with('/') {
            continue;
        }
        let size = entry.size();
        if size > MAX_ENTRY_BYTES {
            problems.push(format!("entry '{raw}' is {size} bytes (limit {MAX_ENTRY_BYTES})"));
        }
        total_uncompressed = total_uncompressed.saturating_add(size);
        if !entries.insert(raw.clone()) {
            problems.push(format!("duplicate archive entry: '{raw}'"));
        }
    }
    if total_uncompressed > MAX_UNCOMPRESSED {
        problems.push(format!(
            "archive expands to {total_uncompressed} bytes, limit is {MAX_UNCOMPRESSED}"
        ));
    }
    if archive_len > 0 {
        let ratio = total_uncompressed as f64 / archive_len as f64;
        if ratio > MAX_RATIO {
            problems.push(format!(
                "archive compression ratio {ratio:.1} exceeds limit {MAX_RATIO:.0} (possible zip bomb)"
            ));
        }
    }

    let manifest: FullManifest = if unsafe_entries.contains(MANIFEST_ENTRY) || !entries.contains(MANIFEST_ENTRY) {
        problems.push("missing _xime_backup/manifest.json".into());
        return set_report(0, 0, problems);
    } else {
        match zip.by_name(MANIFEST_ENTRY).and_then(|mut e| {
            crate::util::read_limited(&mut e, MAX_MANIFEST_BYTES)
                .map_err(zip::result::ZipError::Io)
        }) {
            Ok(buf) => match serde_json::from_slice::<FullManifest>(&buf) {
                Ok(m) => m,
                Err(e) => {
                    problems.push(format!("manifest.json is invalid: {e}"));
                    return set_report(0, 0, problems);
                }
            },
            Err(e) => {
                problems.push(format!("cannot read manifest.json: {e}"));
                return set_report(0, 0, problems);
            }
        }
    };

    if manifest.app != "CyIME" {
        problems.push(format!("unexpected backup app '{}'", manifest.app));
    }
    let manifest_version = manifest.format;
    if !(1..=2).contains(&manifest_version) {
        problems.push(format!(
            "unsupported backup format version {manifest_version} (supported: 1..=2)"
        ));
        return set_report(manifest_version, 0, problems);
    }
    if manifest.files.is_none() {
        problems.push("manifest is missing the files checksum list; refusing unverified archive".into());
        return set_report(manifest_version, 0, problems);
    }
    if !problems.is_empty() {
        // Structural problems (size, ratio, duplicate/unsafe entries) abort before any
        // entry is decompressed for hashing.
        return set_report(manifest_version, 0, problems);
    }

    let mut checked_files = 0usize;
    match &manifest.files {
        Some(listed) => {
            let mut listed_set: BTreeSet<String> = BTreeSet::new();
            for item in listed {
                if item.path == MANIFEST_ENTRY {
                    problems.push("manifest must not list itself".into());
                    continue;
                }
                if !safe_archive_name(&item.path) {
                    problems.push(format!("manifest lists unsafe path '{}'", item.path));
                    continue;
                }
                if !listed_set.insert(item.path.clone()) {
                    problems.push(format!("manifest lists '{}' more than once", item.path));
                }
                if !entries.contains(&item.path) {
                    problems.push(format!("missing archive entry listed in manifest: '{}'", item.path));
                    continue;
                }
                if unsafe_entries.contains(&item.path) {
                    problems.push(format!("manifest lists unsafe archive entry '{}'", item.path));
                }
            }
            for name in &entries {
                if name == MANIFEST_ENTRY {
                    continue;
                }
                if !listed_set.contains(name) {
                    problems.push(format!("extra archive entry not listed in manifest: '{name}'"));
                }
            }
            if !problems.is_empty() {
                return set_report(manifest_version, 0, problems);
            }
            let mut total_hashed: u64 = 0;
            for item in listed {
                match hash_zip_entry(&mut zip, &item.path, &mut total_hashed) {
                    Ok((len, actual_sha)) => {
                        checked_files += 1;
                        if len != item.bytes {
                            problems.push(format!(
                                "corrupt entry '{}': size mismatch (manifest {}, archive {len})",
                                item.path, item.bytes
                            ));
                        }
                        if !actual_sha.eq_ignore_ascii_case(&item.sha256) {
                            problems.push(format!(
                                "corrupt entry '{}': sha256 mismatch (manifest {}, archive {actual_sha})",
                                item.path, item.sha256
                            ));
                        }
                    }
                    Err(e) => problems.push(format!("corrupt entry '{}': {e}", item.path)),
                }
            }
        }
        None => {
            // Only format 1 (Android BackupManager v2) may omit the checksum list; the
            // archive structure was already validated above.
            checked_files = entries.len().saturating_sub(1);
        }
    }
    set_report(manifest_version, checked_files, problems)
}

/// Safely extract every file entry into `dest` (a fresh temporary directory) with bounds.
fn extract_archive(archive: &Path, dest: &Path) -> Result<(), BackupError> {
    let file = File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| BackupError::InvalidArchive(e.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(BackupError::TooManyEntries { actual: zip.len(), limit: MAX_ENTRIES });
    }
    let mut total: u64 = 0;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| BackupError::InvalidArchive(format!("zip entry {i}: {e}")))?;
        let raw = entry.name().to_string();
        if !safe_archive_name(&raw) {
            return Err(BackupError::UnsafeEntry(raw));
        }
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                return Err(BackupError::UnsafeEntry(format!("{raw} (symbolic link)")));
            }
        }
        if raw.ends_with('/') {
            continue;
        }
        if !seen.insert(raw.clone()) {
            return Err(BackupError::InvalidArchive(format!("duplicate entry '{raw}'")));
        }
        let size = entry.size();
        if size > MAX_ENTRY_BYTES {
            return Err(BackupError::TooLarge { actual: size, limit: MAX_ENTRY_BYTES });
        }
        total = total.saturating_add(size);
        if total > MAX_UNCOMPRESSED {
            return Err(BackupError::TooLarge { actual: total, limit: MAX_UNCOMPRESSED });
        }
        let out_path = target_under(dest, &raw)?;
        if let Some(parent) = out_path.parent() {
            ensure_dir_700(parent)?;
        }
        let mut out = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&out_path)?;
        let mut limited = (&mut entry).take(size.saturating_add(1));
        let copied = io::copy(&mut limited, &mut out)?;
        if copied != size {
            return Err(BackupError::CorruptEntry {
                path: raw.clone(),
                reason: format!("entry size mismatch while extracting (expected {size}, extracted {copied})"),
            });
        }
    }
    Ok(())
}

enum Route {
    Settings,
    RemovedFeature,
    SpeechFile(String),
    Rime(String),
    LegacyKeys,
    Skip(String),
}

fn route_entry(rel: &str) -> Route {
    if rel == SETTINGS_ENTRY {
        return Route::Settings;
    }
    if rel == LEGACY_PLUGINS_ENTRY || rel == LEGACY_CLIPBOARD_ENTRY || rel.starts_with(LEGACY_PLUGINS_PREFIX) {
        return Route::RemovedFeature;
    }
    if rel == USERDB_ENTRY {
        return Route::Skip("userdb metadata".into());
    }
    if let Some(rest) = rel.strip_prefix(SPEECH_PREFIX) {
        return Route::SpeechFile(rest.to_string());
    }
    if rel.starts_with(META_PREFIX) {
        return Route::Skip("Android/unsupported metadata entry".into());
    }
    let base = rel.rsplit('/').next().unwrap_or(rel);
    if base == ".cyime-keys.json" || base == "cyime-keys.json" {
        return Route::LegacyKeys;
    }
    Route::Rime(rel.to_string())
}

struct ApplyOp {
    arc: String,
    target: PathBuf,
    kind: ApplyKind,
}

enum ApplyKind {
    WriteFile(PathBuf),
    SettingsMerge { incoming: String },
    SettingsReplace { incoming: String },
}

/// Restore a full backup archive. Nothing is written when `dry_run` is true. Before any
/// non-dry-run restore, a safety backup of the current data is written to
/// `<data_dir>/backups/pre-restore-<millis>.zip`.
pub fn restore_full_backup(
    paths: &XdgPaths,
    version: &str,
    archive: &Path,
    dry_run: bool,
    mode: ConflictMode,
) -> Result<RestoreReport, BackupError> {
    restore_full_backup_inner(paths, version, archive, dry_run, mode, true)
}

fn restore_full_backup_inner(
    paths: &XdgPaths,
    version: &str,
    archive: &Path,
    dry_run: bool,
    mode: ConflictMode,
    create_safety: bool,
) -> Result<RestoreReport, BackupError> {
    ensure_dir_700(&paths.state_dir())?;
    // Snapshot the archive into a private temporary file so verification and extraction
    // read the same bytes even if the original path is replaced concurrently.
    let staged = {
        let mut tmp = tempfile::Builder::new()
            .prefix("restore-archive-")
            .tempfile_in(paths.state_dir())?;
        let mut src = File::open(archive).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                BackupError::NotFound(archive.display().to_string())
            } else {
                BackupError::Io(e)
            }
        })?;
        io::copy(&mut src, tmp.as_file_mut())?;
        tmp.as_file_mut().sync_all()?;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
        tmp
    };
    let verify = verify_archive(staged.path());
    if !verify.ok {
        return Err(BackupError::InvalidArchive(format!(
            "backup verification failed: {}",
            verify.problems.join("; ")
        )));
    }
    let work = tempfile::Builder::new()
        .prefix("restore-")
        .tempdir_in(paths.state_dir())?;
    extract_archive(staged.path(), work.path())?;

    let manifest_bytes = fs::read(work.path().join(MANIFEST_ENTRY))?;
    let manifest: FullManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| BackupError::InvalidManifest(e.to_string()))?;

    let local_userdb = read_local_userdb_info(paths);
    let incoming_userdb = manifest.userdb.clone().unwrap_or_else(|| {
        fs::read(work.path().join(USERDB_ENTRY))
            .ok()
            .and_then(|b| serde_json::from_slice::<UserdbInfo>(&b).ok())
            .unwrap_or_default()
    });
    let userdb_conflict_msg = userdb_conflict(&local_userdb, &incoming_userdb);

    let mut report = RestoreReport { dry_run, ..Default::default() };
    if let Some(msg) = &userdb_conflict_msg {
        report.conflicts.push(format!("userdb: {msg}"));
    }

    // Collect all extracted files in deterministic order.
    let mut extracted: Vec<(String, PathBuf)> = Vec::new();
    for entry in WalkDir::new(work.path()).follow_links(false) {
        let entry = entry.map_err(|e| BackupError::Io(io::Error::other(e.to_string())))?;
        if entry.file_type().is_file() {
            let p = entry.path().to_path_buf();
            let rel = p
                .strip_prefix(work.path())
                .map_err(|e| BackupError::InvalidArchive(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            extracted.push((rel, p));
        }
    }
    extracted.sort_by(|a, b| a.0.cmp(&b.0));

    let mut ops: Vec<ApplyOp> = Vec::new();
    let mut legacy_records: Vec<Vec<u8>> = Vec::new();
    for (rel, path) in &extracted {
        if rel == MANIFEST_ENTRY {
            continue;
        }
        match route_entry(rel) {
            Route::Skip(_reason) => report.skipped_files.push(rel.clone()),
            Route::RemovedFeature => {
                report.skipped_files.push(rel.clone());
                report.conflicts.push(format!(
                    "{rel}: plugin/clipboard backup entry is no longer supported; skipped"
                ));
            }
            Route::LegacyKeys => {
                // Old `.cyime-keys.json` from an Android backup: keep the record, never
                // apply phone keyboard geometry or gestures. Validation happens during
                // planning; the state file is only written after the dry-run check.
                let bytes = fs::read(path)?;
                crate::portable::LegacyKeysImport::parse(&bytes)?;
                legacy_records.push(bytes);
                report.skipped_files.push(rel.clone());
                report
                    .conflicts
                    .push(format!("{rel}: legacy keyboard settings are kept as ignored legacy data"));
            }
            Route::Settings => {
                let bytes = fs::read(path)?;
                let target = paths.config_file();
                let incoming = match unwrap_toml(&bytes) {
                    Some(text) => Some(text),
                    None if looks_like_android_prefs(&bytes) => {
                        report.conflicts.push(format!(
                            "{rel}: Android SharedPreferences settings cannot be applied to config.toml; skipped"
                        ));
                        report.skipped_files.push(rel.clone());
                        None
                    }
                    None => match serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| toml_text_from_json(&v).ok()) {
                        Some(text) => Some(text),
                        None => {
                            report.conflicts.push(format!("{rel}: unrecognised settings format; skipped"));
                            report.skipped_files.push(rel.clone());
                            None
                        }
                    },
                };
                if let Some(incoming) = incoming {
                    let exists = target.exists();
                    if exists {
                        report.conflicts.push(format!("{rel}: target {} already exists", target.display()));
                    }
                    if matches!(mode, ConflictMode::Merge) {
                        ops.push(ApplyOp {
                            arc: rel.clone(),
                            target,
                            kind: ApplyKind::SettingsMerge { incoming },
                        });
                    } else {
                        ops.push(ApplyOp {
                            arc: rel.clone(),
                            target,
                            kind: ApplyKind::SettingsReplace { incoming },
                        });
                    }
                }
            }
            Route::SpeechFile(rest) => {
                if matches!(mode, ConflictMode::SettingsOnly) {
                    report.skipped_files.push(rel.clone());
                    continue;
                }
                let target = target_under(&paths.speech_tuning_dir(), &rest)?;
                plan_plain_file(rel, target, path.clone(), mode, &mut ops, &mut report, "speech_tuning");
            }
            Route::Rime(rest) => {
                if matches!(mode, ConflictMode::SettingsOnly) {
                    report.skipped_files.push(rel.clone());
                    continue;
                }
                if is_userdb_lock(&rest) {
                    report.skipped_files.push(rel.clone());
                    continue;
                }
                if is_userdb_path(&rest) && userdb_conflict_msg.is_some() {
                    // Conflicting userdb data is never overwritten; the conflict itself is
                    // already recorded in `report.conflicts`.
                    report.skipped_files.push(rel.clone());
                    continue;
                }
                let target = target_under(&paths.rime_user_dir(), &rest)?;
                plan_plain_file(rel, target, path.clone(), mode, &mut ops, &mut report, "rime");
            }
        }
    }

    if dry_run {
        report.restored_files.extend(ops.iter().map(|op| op.arc.clone()));
        return Ok(report);
    }

    let legacy_target = crate::portable::legacy_record_path(paths);
    let legacy_change = !legacy_records.is_empty();
    let legacy_prev = if legacy_change {
        match fs::read(&legacy_target) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(BackupError::Io(e)),
        }
    } else {
        None
    };

    let safety = if create_safety && (!ops.is_empty() || legacy_change) {
        // Safety backup of the current data before touching anything.
        ensure_dir_700(&paths.backups_dir())?;
        let safety = paths.backups_dir().join(format!("pre-restore-{}.zip", now_millis()));
        create_full_backup(paths, version, BackupScope::All, &safety)?;
        Some(safety)
    } else {
        None
    };

    let mut created_targets: Vec<PathBuf> = Vec::new();
    let apply_result = (|| -> Result<(), BackupError> {
        for op in &ops {
            if is_symlink(&op.target) {
                report.skipped_files.push(op.arc.clone());
                report.conflicts.push(format!("{}: target is a symbolic link; skipped", op.arc));
                continue;
            }
            let existed = match fs::symlink_metadata(&op.target) {
                Ok(_) => true,
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(BackupError::Io(e)),
            };
            match &op.kind {
                ApplyKind::WriteFile(source) => {
                    write_file_600_from(source, &op.target)?;
                }
                ApplyKind::SettingsMerge { incoming } => {
                    let existing = match fs::read_to_string(&op.target) {
                        Ok(text) => text,
                        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
                        Err(e) => return Err(BackupError::Io(e)),
                    };
                    let merged = merge_toml_texts(&existing, incoming)
                        .map_err(|e| BackupError::InvalidManifest(format!("{}: {e}", op.arc)))?;
                    write_file_600(&op.target, merged.as_bytes())?;
                }
                ApplyKind::SettingsReplace { incoming } => {
                    write_file_600(&op.target, incoming.as_bytes())?;
                }
            }
            if !existed {
                created_targets.push(op.target.clone());
            }
            report.restored_files.push(op.arc.clone());
        }
        if legacy_change {
            for bytes in &legacy_records {
                crate::portable::record_legacy_keys(paths, bytes)?;
            }
        }
        Ok(())
    })();

    if let Err(err) = apply_result {
        if let Some(safety) = &safety {
            if let Err(rollback_err) = restore_full_backup_inner(
                paths,
                version,
                safety,
                false,
                ConflictMode::Replace,
                false,
            ) {
                eprintln!("cyime-backup: restore rollback failed: {rollback_err}");
            }
        }
        if legacy_change {
            match &legacy_prev {
                Some(bytes) => {
                    let _ = write_file_600(&legacy_target, bytes);
                }
                None => {
                    let _ = fs::remove_file(&legacy_target);
                }
            }
        }
        for target in created_targets.iter().rev() {
            if let Ok(meta) = fs::symlink_metadata(target) {
                if meta.is_file() && !meta.file_type().is_symlink() {
                    let _ = fs::remove_file(target);
                }
            }
        }
        return Err(err);
    }
    Ok(report)
}

fn plan_plain_file(
    arc: &str,
    target: PathBuf,
    source: PathBuf,
    mode: ConflictMode,
    ops: &mut Vec<ApplyOp>,
    report: &mut RestoreReport,
    base_label: &str,
) {
    let exists = target.exists();
    if exists {
        report.conflicts.push(format!("{arc}: target {} already exists", target.display()));
        if matches!(mode, ConflictMode::Merge) {
            report.skipped_files.push(arc.to_string());
            return;
        }
    }
    let _ = base_label;
    ops.push(ApplyOp { arc: arc.to_string(), target, kind: ApplyKind::WriteFile(source) });
}

impl From<zip::result::ZipError> for BackupError {
    fn from(e: zip::result::ZipError) -> Self {
        zip_io(e)
    }
}
