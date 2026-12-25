//! Full backup ZIP: layout compatible with Android `BackupManager` v2 plus Linux desktop
//! metadata (per-file sha256 list, scopes, userdb compatibility information).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use cyime_protocol::{
    BackupFileEntry, BackupReport, BackupScope, RestoreReport, VerifyReport, XdgPaths,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::util::{
    ensure_dir_700, is_symlink, is_userdb_lock, is_userdb_path, looks_like_android_prefs,
    now_millis, now_rfc3339, optional_file, safe_archive_name, sha256_and_len, target_under,
    toml_text_from_json, unwrap_toml, wrap_toml, SETTINGS_FORMAT,
};
use crate::{
    transaction::{self, Change, Content},
    BackupError, ConflictMode, Selection,
};

pub const FORMAT_VERSION: u32 = 2;
pub const META_PREFIX: &str = "_xime_backup/";
pub const MANIFEST_ENTRY: &str = "_xime_backup/manifest.json";
pub const SETTINGS_ENTRY: &str = "_xime_backup/settings.json";
pub const USERDB_ENTRY: &str = "_xime_backup/userdb.json";
pub const DICT_ENTRY: &str = "_xime_backup/user_dict.json";
pub const LEGACY_RECORD_ENTRY: &str = "_xime_backup/portable-legacy.json";
pub const SPEECH_PREFIX: &str = "_xime_backup/speech_tuning/";
const LEGACY_PLUGINS_ENTRY: &str = "_xime_backup/plugins.json";
const LEGACY_CLIPBOARD_ENTRY: &str = "_xime_backup/clipboard.json";
const LEGACY_PLUGINS_PREFIX: &str = "_xime_backup/plugins/";

type FileStamp = (u64, i64, i64, u64);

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
        Self {
            engine: default_userdb_engine(),
            format_version: 1,
            min_compatible: 1,
            schemas: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FullManifest {
    #[serde(default)]
    pub app: String,
    pub format: u32,
    #[serde(default)]
    pub cyime_version: String,
    #[serde(
        default,
        rename = "versionName",
        skip_serializing_if = "String::is_empty"
    )]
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

/// A closed snapshot. Data is bounded by MAX_UNCOMPRESSED and is never
/// re-opened while writing the archive or generating its manifest.
#[derive(Default)]
struct Snapshot {
    entries: BTreeMap<String, Vec<u8>>,
    size: u64,
}

impl Snapshot {
    fn add(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), BackupError> {
        if !safe_archive_name(name) || name == MANIFEST_ENTRY || self.entries.contains_key(name) {
            return Err(BackupError::UnsafeEntry(name.to_owned()));
        }
        if self.entries.len() + 2 > MAX_ENTRIES {
            return Err(BackupError::TooManyEntries {
                actual: self.entries.len() + 2,
                limit: MAX_ENTRIES,
            });
        }
        if bytes.len() as u64 > MAX_ENTRY_BYTES {
            return Err(BackupError::TooLarge {
                actual: bytes.len() as u64,
                limit: MAX_ENTRY_BYTES,
            });
        }
        self.size += bytes.len() as u64;
        if self.size > MAX_UNCOMPRESSED {
            return Err(BackupError::TooLarge {
                actual: self.size,
                limit: MAX_UNCOMPRESSED,
            });
        }
        self.entries.insert(name.to_owned(), bytes);
        Ok(())
    }

    fn directory(&mut self, root: &Path, prefix: &str) -> Result<(), BackupError> {
        // Compare the entire file set and inode/ctime/size across both ends of
        // the read, including multi-file LevelDB updates and atomic renames.
        let scan = || -> Result<BTreeMap<String, FileStamp>, BackupError> {
            use std::os::unix::fs::MetadataExt;
            let mut stamps = BTreeMap::new();
            if !root.try_exists()? {
                return Ok(stamps);
            }
            if is_symlink(root) || !root.is_dir() {
                return Err(BackupError::UnsafeEntry(root.display().to_string()));
            }
            for entry in WalkDir::new(root).follow_links(false) {
                let entry = entry.map_err(io::Error::other)?;
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path().strip_prefix(root).expect("walked under root");
                let name = path
                    .to_str()
                    .ok_or_else(|| BackupError::UnsafeEntry(path.display().to_string()))?;
                if prefix.is_empty() && is_userdb_lock(name) {
                    continue;
                }
                if !safe_archive_name(name) || (prefix.is_empty() && name.starts_with(META_PREFIX))
                {
                    return Err(BackupError::UnsafeEntry(name.into()));
                }
                let meta = fs::symlink_metadata(entry.path())?;
                stamps.insert(
                    name.to_owned(),
                    (meta.ino(), meta.ctime(), meta.ctime_nsec(), meta.len()),
                );
                if stamps.len() > MAX_ENTRIES {
                    return Err(BackupError::TooManyEntries {
                        actual: stamps.len(),
                        limit: MAX_ENTRIES,
                    });
                }
            }
            Ok(stamps)
        };
        let initial = scan()?;
        for key in initial.keys() {
            let bytes = optional_file(&root.join(key))?
                .ok_or_else(|| BackupError::MissingEntry(key.clone()))?;
            self.add(&format!("{prefix}{key}"), bytes)?;
        }
        if scan()? != initial {
            return Err(io::Error::other(format!(
                "{} changed during backup, please retry",
                root.display()
            ))
            .into());
        }
        Ok(())
    }
}

/// Read local userdb format information from `<rime_user_dir>/userdb.json` (defaults 1/1).
pub fn read_local_userdb_info(paths: &XdgPaths) -> UserdbInfo {
    let path = paths.rime_user_dir().join("userdb.json");
    fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<UserdbInfo>(&b).ok())
        .unwrap_or_default()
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

pub fn create_full_backup(
    paths: &XdgPaths,
    version: &str,
    scope: BackupScope,
    dest: &Path,
) -> Result<BackupReport, BackupError> {
    let selection = Selection::new(Some(scope), &Default::default())?;
    create_selected(paths, version, selection, dest, false)
}

pub(crate) fn safety_copy(
    paths: &XdgPaths,
    version: &str,
    prefix: &str,
) -> Result<BackupReport, BackupError> {
    ensure_dir_700(&paths.backups_dir())?;
    let dest = paths
        .backups_dir()
        .join(format!("{prefix}-{}.zip", now_millis()));
    create_selected(
        paths,
        version,
        Selection::new(Some(BackupScope::All), &Default::default())?,
        &dest,
        true,
    )
}

pub(crate) fn create_selected(
    paths: &XdgPaths,
    version: &str,
    selected: Selection,
    dest: &Path,
    automatic: bool,
) -> Result<BackupReport, BackupError> {
    let mut snapshot = Snapshot::default();
    if selected.settings {
        let text = crate::util::settings_snapshot(paths)?;
        snapshot.add(SETTINGS_ENTRY, wrap_toml(SETTINGS_FORMAT, &text))?;
    }
    if selected.speech {
        snapshot.directory(&paths.speech_tuning_dir(), SPEECH_PREFIX)?;
    }
    let mut userdb = None;
    if selected.rime {
        snapshot.directory(&paths.rime_user_dir(), "")?;
        let info: UserdbInfo = snapshot
            .entries
            .get("userdb.json")
            .map(|bytes| serde_json::from_slice(bytes))
            .transpose()
            .map_err(|e| BackupError::InvalidManifest(e.to_string()))?
            .unwrap_or_default();
        snapshot.add(
            USERDB_ENTRY,
            serde_json::to_vec_pretty(&info)
                .map_err(|e| BackupError::InvalidManifest(e.to_string()))?,
        )?;
        userdb = Some(info);
        if let Some(bytes) = optional_file(&paths.data_dir().join("user_dict.json"))? {
            snapshot.add(DICT_ENTRY, bytes)?;
        }
        if let Some(bytes) = optional_file(&crate::portable::legacy_record_path(paths))? {
            snapshot.add(LEGACY_RECORD_ENTRY, bytes)?;
        }
    }
    let files: Vec<_> = snapshot
        .entries
        .iter()
        .map(|(path, bytes)| {
            let (bytes, sha256) = sha256_and_len(bytes);
            BackupFileEntry {
                path: path.clone(),
                bytes,
                sha256,
            }
        })
        .collect();
    let scopes = selected.names();
    let scope = match scopes.len() {
        3 => "all".to_string(),
        1 => scopes[0].clone(),
        _ => "custom".to_string(),
    };
    let manifest = FullManifest {
        app: "CyIME".into(),
        format: FORMAT_VERSION,
        cyime_version: version.into(),
        version_name: version.into(),
        created_at: now_rfc3339(),
        created_at_millis: now_millis(),
        personal_data: selected.rime || selected.speech,
        scope,
        scopes,
        files: Some(files.clone()),
        userdb,
        extra: BTreeMap::new(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| BackupError::InvalidManifest(e.to_string()))?;
    let temp = crate::util::export_temp(dest)?;
    cyime_archive::write_snapshot(
        temp.as_file(),
        snapshot
            .entries
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .chain(std::iter::once((MANIFEST_ENTRY, manifest_bytes.as_slice()))),
    )?;
    let checked = verify_archive(temp.path());
    if !checked.ok {
        return Err(BackupError::InvalidArchive(checked.problems.join(", ")));
    }
    let path = crate::util::publish(temp, dest, automatic)?;
    Ok(BackupReport {
        archive_path: path.display().to_string(),
        manifest_version: FORMAT_VERSION,
        files,
        total_bytes: snapshot.size,
    })
}

fn set_report(manifest_version: u32, checked_files: usize, problems: Vec<String>) -> VerifyReport {
    VerifyReport {
        ok: problems.is_empty(),
        manifest_version,
        checked_files,
        problems,
    }
}

fn hash_zip_entry(
    zip: &mut cyime_archive::Archive,
    name: &str,
    total_hashed: &mut u64,
) -> Result<(u64, String), String> {
    let mut entry = zip
        .by_name(name)
        .map_err(|e| format!("cannot read entry: {e}"))?;
    let mut hasher = Sha256::new();
    let mut count: u64 = 0;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = entry
            .read(&mut buf)
            .map_err(|e| format!("read failed: {e}"))?;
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
    let mut zip = match cyime_archive::Archive::new(file) {
        Ok(z) => z,
        Err(e) => return set_report(0, 0, vec![format!("not a valid ZIP archive: {e}")]),
    };
    if zip.len() > MAX_ENTRIES {
        problems.push(format!(
            "archive has {} entries, limit is {MAX_ENTRIES}",
            zip.len()
        ));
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
        if raw.ends_with('/') {
            continue;
        }
        let size = entry.size();
        if size > MAX_ENTRY_BYTES {
            problems.push(format!(
                "entry '{raw}' is {size} bytes (limit {MAX_ENTRY_BYTES})"
            ));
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

    let manifest: FullManifest =
        if unsafe_entries.contains(MANIFEST_ENTRY) || !entries.contains(MANIFEST_ENTRY) {
            problems.push("missing _xime_backup/manifest.json".into());
            return set_report(0, 0, problems);
        } else {
            match zip
                .by_name(MANIFEST_ENTRY)
                .and_then(|mut e| crate::util::read_limited(&mut e, MAX_MANIFEST_BYTES))
            {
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
    if (manifest.scope == "settings" || manifest.scopes.iter().any(|s| s == "settings"))
        && !entries.contains(SETTINGS_ENTRY)
    {
        problems.push("missing settings payload".into());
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
                    problems.push(format!(
                        "missing archive entry listed in manifest: '{}'",
                        item.path
                    ));
                    continue;
                }
                if unsafe_entries.contains(&item.path) {
                    problems.push(format!(
                        "manifest lists unsafe archive entry '{}'",
                        item.path
                    ));
                }
            }
            for name in &entries {
                if name == MANIFEST_ENTRY {
                    continue;
                }
                if !listed_set.contains(name) {
                    problems.push(format!(
                        "extra archive entry not listed in manifest: '{name}'"
                    ));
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
    let mut zip = cyime_archive::Archive::new(file)
        .map_err(|e| BackupError::InvalidArchive(e.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(BackupError::TooManyEntries {
            actual: zip.len(),
            limit: MAX_ENTRIES,
        });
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
        if raw.ends_with('/') {
            continue;
        }
        if !seen.insert(raw.clone()) {
            return Err(BackupError::InvalidArchive(format!(
                "duplicate entry '{raw}'"
            )));
        }
        let size = entry.size();
        if size > MAX_ENTRY_BYTES {
            return Err(BackupError::TooLarge {
                actual: size,
                limit: MAX_ENTRY_BYTES,
            });
        }
        total = total.saturating_add(size);
        if total > MAX_UNCOMPRESSED {
            return Err(BackupError::TooLarge {
                actual: total,
                limit: MAX_UNCOMPRESSED,
            });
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
                reason: format!(
                    "entry size mismatch while extracting (expected {size}, extracted {copied})"
                ),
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
    DesktopFile,
    Skip(String),
}

fn route_entry(rel: &str) -> Route {
    if rel == SETTINGS_ENTRY {
        return Route::Settings;
    }
    if rel == LEGACY_PLUGINS_ENTRY
        || rel == LEGACY_CLIPBOARD_ENTRY
        || rel.starts_with(LEGACY_PLUGINS_PREFIX)
    {
        return Route::RemovedFeature;
    }
    if rel == DICT_ENTRY || rel == LEGACY_RECORD_ENTRY {
        return Route::DesktopFile;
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

pub fn restore_full_backup(
    paths: &XdgPaths,
    version: &str,
    archive: &Path,
    dry_run: bool,
    mode: ConflictMode,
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

    let local_userdb = optional_file(&paths.rime_user_dir().join("userdb.json"))?
        .map(|b| serde_json::from_slice(&b))
        .transpose()
        .map_err(|e| BackupError::InvalidManifest(e.to_string()))?
        .unwrap_or_default();
    let incoming_userdb = manifest.userdb.clone().unwrap_or_else(|| {
        fs::read(work.path().join(USERDB_ENTRY))
            .ok()
            .and_then(|b| serde_json::from_slice::<UserdbInfo>(&b).ok())
            .unwrap_or_default()
    });
    let userdb_conflict_msg = userdb_conflict(&local_userdb, &incoming_userdb);

    let mut report = RestoreReport {
        dry_run,
        ..Default::default()
    };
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

    let mut ops: Vec<Change> = Vec::new();
    let has_legacy_record = work.path().join(LEGACY_RECORD_ENTRY).is_file();
    let mut legacy = None;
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
                report.skipped_files.push(rel.clone());
                if mode == ConflictMode::SettingsOnly || has_legacy_record {
                    continue;
                }
                let data = crate::portable::LegacyKeysImport::parse(&fs::read(path)?)?
                    .into_portable(version)
                    .legacy;
                legacy = Some(
                    serde_json::to_vec_pretty(&data)
                        .map_err(|e| BackupError::InvalidManifest(e.to_string()))?,
                );
                report
                    .conflicts
                    .push(format!("{rel}: ignored legacy keyboard settings"));
            }
            Route::DesktopFile => {
                if mode == ConflictMode::SettingsOnly {
                    report.skipped_files.push(rel.clone());
                    continue;
                }
                let target = if rel == DICT_ENTRY {
                    paths.data_dir().join("user_dict.json")
                } else {
                    crate::portable::legacy_record_path(paths)
                };
                plan_plain_file(rel, target, path.clone(), mode, &mut ops, &mut report);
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
                    None => match serde_json::from_slice::<Value>(&bytes)
                        .ok()
                        .and_then(|v| toml_text_from_json(&v).ok())
                    {
                        Some(text) => Some(text),
                        None => {
                            report
                                .conflicts
                                .push(format!("{rel}: unrecognised settings format; skipped"));
                            report.skipped_files.push(rel.clone());
                            None
                        }
                    },
                };
                if let Some(incoming) = incoming {
                    let exists = target.exists();
                    if exists {
                        report
                            .conflicts
                            .push(format!("{rel}: target {} already exists", target.display()));
                    }
                    ops.push(Change {
                        label: rel.clone(),
                        target,
                        content: transaction::settings(paths, incoming, mode)?,
                    });
                }
            }
            Route::SpeechFile(rest) => {
                if matches!(mode, ConflictMode::SettingsOnly) {
                    report.skipped_files.push(rel.clone());
                    continue;
                }
                let target = target_under(&paths.speech_tuning_dir(), &rest)?;
                plan_plain_file(rel, target, path.clone(), mode, &mut ops, &mut report);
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
                plan_plain_file(rel, target, path.clone(), mode, &mut ops, &mut report);
            }
        }
    }

    if let Some(data) = legacy {
        ops.push(Change {
            label: "legacy".into(),
            target: crate::portable::legacy_record_path(paths),
            content: Content::Bytes(data),
        });
    }
    transaction::apply(paths, version, "pre-restore", ops, &mut report)?;
    Ok(report)
}

fn plan_plain_file(
    arc: &str,
    target: PathBuf,
    source: PathBuf,
    mode: ConflictMode,
    ops: &mut Vec<Change>,
    report: &mut RestoreReport,
) {
    let exists = target.exists();
    if exists {
        report
            .conflicts
            .push(format!("{arc}: target {} already exists", target.display()));
        if matches!(mode, ConflictMode::Merge) {
            report.skipped_files.push(arc.to_string());
            return;
        }
    }
    ops.push(Change {
        label: arc.to_string(),
        target,
        content: Content::File(source),
    });
}
