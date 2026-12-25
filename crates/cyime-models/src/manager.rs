//! Model manager: resumable verified downloads, transactional installation,
//! verification, uninstall and rollback.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

struct LimitedWriter<'a> {
    inner: &'a mut dyn Write,
    remaining: u64,
    written: u64,
}

impl Write for LimitedWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Ok(0);
        }
        let take = buf.len().min(self.remaining as usize);
        let n = self.inner.write(&buf[..take])?;
        self.written += n as u64;
        self.remaining -= n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

use cyime_protocol::{atomic_write, VerifyReport, XdgPaths};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::catalog::{ModelCatalog, ModelCategory, ModelEntry};
use crate::download::{parse_content_range, ByteRange, DownloadError, Downloader};
use crate::ModelError;

pub const MAX_DOWNLOAD_ATTEMPTS: u32 = 4;
const STATE_FILE: &str = "installed.json";
const STATE_SCHEMA: u32 = 1;
const MAX_ZIP_ENTRIES: usize = 2048;

fn now_rfc3339() -> String {
    cyime_protocol::timestamp::utc_timestamp()
}

fn random_suffix() -> String {
    let n: u64 = rand::random();
    format!("{n:016x}")
}

/// Streaming SHA-256 as lower-case hex.
pub fn sha256_file_hex(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn current_len(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn ensure_private_dir(path: &Path) -> io::Result<()> {
    if !path.exists() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

fn harden_tree(root: &Path) -> io::Result<()> {
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|e| io::Error::other(e.to_string()))?;
        let ft = entry.file_type();
        if ft.is_dir() {
            fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o700))?;
        } else if ft.is_file() {
            fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o600))?;
        } else {
            return Err(io::Error::other(format!(
                "refusing non-regular file in model tree: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn copy_file_secure(src: &Path, dst: &Path) -> io::Result<()> {
    if let Some(parent) = dst.parent() {
        ensure_private_dir(parent)?;
    }
    let mut input = File::open(src)?;
    let mut output = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(dst)?;
    io::copy(&mut input, &mut output)?;
    output.flush()?;
    fs::set_permissions(dst, fs::Permissions::from_mode(0o600))
}

/// Copy a directory tree into a fresh staging directory, rejecting symlinks and other
/// special files. The caller verifies hashes from the staged copy, so changes to the source
/// during the copy cannot bypass verification.
fn copy_dir_secure(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if !meta.file_type().is_dir() {
        return Err(io::Error::other(format!(
            "source {} is not a directory or is a symlink",
            src.display()
        )));
    }
    for entry in WalkDir::new(src).follow_links(false) {
        let entry = entry.map_err(|e| io::Error::other(e.to_string()))?;
        let ft = entry.file_type();
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| io::Error::other(e.to_string()))?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dst.join(rel);
        if ft.is_dir() {
            ensure_private_dir(&out)?;
        } else if ft.is_file() {
            copy_file_secure(entry.path(), &out)?;
        } else {
            return Err(io::Error::other(format!(
                "refusing non-regular file in source directory: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn append_file(chunk: &Path, part: &Path) -> io::Result<()> {
    let mut src = File::open(chunk)?;
    let mut dst = fs::OpenOptions::new().append(true).open(part)?;
    io::copy(&mut src, &mut dst)?;
    dst.flush()
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains('\0')
        && path
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..")
}

fn partial_component(file: &str) -> String {
    let safe: String = file
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(24)
        .collect();
    let digest = Sha256::digest(file.as_bytes());
    if safe.is_empty() {
        format!("{digest:x}")
    } else {
        format!("{safe}-{digest:x}")
    }
}

fn prune_staging_dir(root: &Path, dir: &Path, keep: &BTreeSet<String>) -> io::Result<bool> {
    let mut empty = true;
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let md = fs::symlink_metadata(&path)?;
        if md.file_type().is_dir() {
            if prune_staging_dir(root, &path, keep)? {
                fs::remove_dir(&path)?;
            } else {
                empty = false;
            }
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| io::Error::other("staging path outside root"))?
                .to_string_lossy()
                .replace('\\', "/");
            if md.file_type().is_file() && keep.contains(&rel) {
                empty = false;
            } else {
                fs::remove_file(&path)?;
            }
        }
    }
    Ok(empty)
}

fn prune_staging_to_files(root: &Path, files: &[InstalledFile]) -> io::Result<()> {
    let keep: BTreeSet<String> = files.iter().map(|f| f.path.clone()).collect();
    prune_staging_dir(root, root, &keep)?;
    Ok(())
}

fn check_safe_id(id: &str) -> Result<(), ModelError> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(ModelError::UnknownModel(id.to_string()))
    }
}

/// One verified file inside an installed model directory.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledFile {
    /// Relative path inside the model directory, POSIX separators.
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstalledModel {
    pub current: String,
    #[serde(default)]
    pub previous: Option<String>,
    #[serde(default)]
    pub installed_at: String,
    #[serde(default)]
    pub files: Vec<InstalledFile>,
    /// File records of the `previous` version, used to verify it before rollback.
    #[serde(default)]
    pub previous_files: Option<Vec<InstalledFile>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstalledState {
    #[serde(default = "default_state_schema")]
    pub schema: u32,
    #[serde(default)]
    pub models: BTreeMap<String, InstalledModel>,
}

fn default_state_schema() -> u32 {
    STATE_SCHEMA
}

impl Default for InstalledState {
    fn default() -> Self {
        Self {
            schema: STATE_SCHEMA,
            models: BTreeMap::new(),
        }
    }
}

/// Result of a successful installation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallReport {
    pub id: String,
    pub version: String,
    /// Absolute directory of the installed version (`<models_dir>/<id>/<version>`).
    pub path: PathBuf,
    pub files: Vec<InstalledFile>,
    pub total_bytes: u64,
    pub previous_version: Option<String>,
    /// Bytes already present in the `.part` file when the download started (resume).
    pub resumed_from: u64,
}

/// State of a catalog entry in [`ModelManager::list`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelState {
    /// Not installed; can be downloaded (or installed from a directory when offline).
    Available,
    /// The catalog version is installed and present on disk.
    Installed,
    /// Another version is installed; the catalog version differs.
    UpdateAvailable,
    /// A verification pass is in progress.
    Verifying,
}

/// Per-model status row returned by `list()`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelStatus {
    pub id: String,
    pub name: String,
    pub category: ModelCategory,
    /// Version advertised by the catalog.
    pub version: String,
    pub installed_version: Option<String>,
    pub status: ModelState,
    pub size_bytes: u64,
    pub description: String,
    pub runtime: String,
    pub files: Vec<String>,
    /// Absolute path of the installed version directory, when installed.
    pub installed_path: Option<PathBuf>,
    /// True when the model ships with the CyIME installation.
    #[serde(default)]
    pub bundled: bool,
    /// True when this model is the active model for its capability (set by the CLI).
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Deserialize)]
struct DirManifest {
    #[serde(default)]
    schema: Option<u32>,
    files: Vec<DirManifestFile>,
}

#[derive(Debug, Deserialize)]
struct DirManifestFile {
    path: String,
    #[serde(default)]
    bytes: Option<u64>,
    sha256: String,
}

pub struct ModelManager {
    paths: XdgPaths,
    catalog: ModelCatalog,
    downloader: Box<dyn Downloader>,
    offline: bool,
    resource_roots: Vec<PathBuf>,
}

impl ModelManager {
    pub fn new(
        paths: XdgPaths,
        catalog: ModelCatalog,
        downloader: Box<dyn Downloader>,
        offline: bool,
    ) -> Self {
        let mut resource_roots = vec![paths.system_models_dir()];
        if paths.models_dir() != paths.system_models_dir() {
            resource_roots.push(paths.models_dir());
        }
        Self {
            paths,
            catalog,
            downloader,
            offline,
            resource_roots,
        }
    }

    /// Add an extra directory that may contain bundled model directories (for example the
    /// directory holding `catalog.json`). It takes priority over the default locations.
    pub fn with_resource_root(mut self, root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        self.resource_roots.retain(|existing| existing != &root);
        self.resource_roots.insert(0, root);
        self
    }

    pub fn paths(&self) -> &XdgPaths {
        &self.paths
    }

    pub fn catalog(&self) -> &ModelCatalog {
        &self.catalog
    }

    /// Directory of a bundled model when all of its catalog files are present on disk.
    pub fn bundled_dir(&self, entry: &ModelEntry) -> Option<PathBuf> {
        if !entry.bundled {
            return None;
        }
        for root in &self.resource_roots {
            let dir = root.join(&entry.id).join(&entry.version);
            if dir.is_dir() && entry.files.iter().all(|f| dir.join(f).is_file()) {
                return Some(dir);
            }
        }
        None
    }

    pub fn bundled_dir_for_id(&self, id: &str) -> Option<PathBuf> {
        self.catalog
            .get(id)
            .and_then(|entry| self.bundled_dir(entry))
    }

    /// Directory of a user-installed version recorded in `installed.json`.
    pub fn installed_dir(&self, id: &str) -> Option<PathBuf> {
        let state = self.load_state().ok()?;
        let inst = state.models.get(id)?;
        let dir = self.paths.models_dir().join(id).join(&inst.current);
        dir.is_dir().then_some(dir)
    }

    /// User-installed directory first, then a bundled copy.
    pub fn available_dir(&self, id: &str) -> Option<PathBuf> {
        self.installed_dir(id)
            .or_else(|| self.bundled_dir_for_id(id))
    }

    /// True when installation is offline: either the owner set `offline`, or the
    /// environment variable `CYIME_OFFLINE` is `1`/`true`/`yes`.
    pub fn is_offline(&self) -> bool {
        if self.offline {
            return true;
        }
        matches!(
            std::env::var("CYIME_OFFLINE").ok().as_deref(),
            Some("1") | Some("true") | Some("yes")
        )
    }

    fn state_path(&self) -> PathBuf {
        self.paths.models_dir().join(STATE_FILE)
    }

    fn partial_dir(&self, id: &str) -> PathBuf {
        self.paths.cache_dir().join("model-downloads").join(id)
    }

    fn load_state(&self) -> Result<InstalledState, ModelError> {
        let path = self.state_path();
        match fs::read_to_string(&path) {
            Ok(text) => {
                let state: InstalledState = serde_json::from_str(&text)
                    .map_err(|e| ModelError::InvalidManifest(format!("{}: {e}", path.display())))?;
                Ok(state)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(InstalledState::default()),
            Err(e) => Err(ModelError::Io(e)),
        }
    }

    fn save_state(&self, state: &InstalledState) -> Result<(), ModelError> {
        let bytes = serde_json::to_vec_pretty(state).map_err(|e| {
            ModelError::InvalidManifest(format!("cannot serialize installed state: {e}"))
        })?;
        atomic_write(&self.state_path(), &bytes, 0o600)?;
        Ok(())
    }

    fn require_entry(&self, id: &str) -> Result<&ModelEntry, ModelError> {
        self.catalog
            .get(id)
            .ok_or_else(|| ModelError::UnknownModel(id.to_string()))
    }

    /// List catalog entries with their install state.
    pub fn list(&self) -> Vec<ModelStatus> {
        let state = self.load_state().unwrap_or_default();
        self.catalog
            .entries()
            .iter()
            .map(|entry| {
                let user_installed = state.models.get(&entry.id).filter(|m| {
                    self.paths
                        .models_dir()
                        .join(&entry.id)
                        .join(&m.current)
                        .is_dir()
                });
                let bundled_dir = self.bundled_dir(entry);
                let (installed_version, installed_path) = match user_installed {
                    Some(m) => (
                        Some(m.current.clone()),
                        Some(self.paths.models_dir().join(&entry.id).join(&m.current)),
                    ),
                    None => match bundled_dir {
                        Some(dir) => (Some(entry.version.clone()), Some(dir)),
                        None => (None, None),
                    },
                };
                let status = match &installed_version {
                    None => ModelState::Available,
                    Some(v) if *v == entry.version => ModelState::Installed,
                    Some(_) => ModelState::UpdateAvailable,
                };
                ModelStatus {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    category: entry.category,
                    version: entry.version.clone(),
                    installed_version,
                    status,
                    size_bytes: entry.total_size(),
                    description: entry.description.clone(),
                    runtime: entry.runtime.clone(),
                    files: entry.files.clone(),
                    installed_path,
                    bundled: entry.bundled,
                    active: false,
                }
            })
            .collect()
    }

    // ----- download helpers ---------------------------------------------------------------

    /// Download a single artifact from a list of URLs (primary first, then mirrors) into
    /// `part`, resuming from any bytes already present. Returns the number of bytes that
    /// were already present when the download started (`resumed_from`).
    fn fetch_from_urls(
        &self,
        urls: &[String],
        part: &Path,
        expected_size: u64,
        expected_sha: &str,
    ) -> Result<u64, ModelError> {
        let mut last: Option<ModelError> = None;
        for url in urls {
            match self.fetch_one_url(url, part, expected_size, expected_sha) {
                Ok(resumed) => return Ok(resumed),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| ModelError::Download {
            id: part.display().to_string(),
            message: "no download URL available".into(),
        }))
    }

    fn fetch_one_url(
        &self,
        url: &str,
        part: &Path,
        expected_size: u64,
        expected_sha: &str,
    ) -> Result<u64, ModelError> {
        if let Some(parent) = part.parent() {
            ensure_private_dir(parent)?;
        }
        let chunk = part.with_extension("chunk");
        if current_len(part) > expected_size {
            let _ = fs::remove_file(part);
        }
        let mut resumed_from = current_len(part);
        let mut last_err: Option<ModelError> = None;

        for _attempt in 0..MAX_DOWNLOAD_ATTEMPTS {
            let offset = current_len(part);
            if offset == expected_size {
                let actual = sha256_file_hex(part)?;
                if actual.eq_ignore_ascii_case(expected_sha) {
                    return Ok(resumed_from);
                }
                let _ = fs::remove_file(part);
                return Err(ModelError::ChecksumMismatch {
                    expected: expected_sha.to_ascii_lowercase(),
                    actual,
                });
            }
            if offset > expected_size {
                let _ = fs::remove_file(part);
                continue;
            }
            let _ = fs::remove_file(&chunk);
            let range: Option<ByteRange> = if offset > 0 {
                Some((offset, u64::MAX))
            } else {
                None
            };

            let fetch_result = {
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(if offset > 0 { &chunk } else { part })?;
                let mut sink = BufWriter::new(&mut file);
                // A server may ignore Range and return the whole body (200), which is
                // written to `chunk` and then replaces `part`; allow up to the full size.
                let allowed = expected_size;
                let (res, written, limited_flush) = {
                    let mut limited = LimitedWriter {
                        inner: &mut sink,
                        remaining: allowed.saturating_add(1),
                        written: 0,
                    };
                    let res = self.downloader.fetch(url, range, &mut limited);
                    let written = limited.written;
                    let limited_flush = limited.flush();
                    (res, written, limited_flush)
                };
                let flushed = limited_flush.and_then(|_| sink.flush());
                match res {
                    Ok(resp) => {
                        flushed?;
                        if written > allowed {
                            drop(sink);
                            let _ = fs::remove_file(part);
                            let _ = fs::remove_file(&chunk);
                            return Err(ModelError::SizeMismatch {
                                expected: expected_size,
                                actual: offset.saturating_add(written),
                            });
                        }
                        Ok(resp)
                    }
                    Err(e) => {
                        let _ = flushed;
                        Err(e)
                    }
                }
            };

            let response = match fetch_result {
                Ok(r) => r,
                Err(DownloadError::RangeNotSatisfiable) => {
                    let _ = fs::remove_file(part);
                    let _ = fs::remove_file(&chunk);
                    last_err = Some(ModelError::Download {
                        id: String::new(),
                        message: format!("{url}: range not satisfiable; restarting from zero"),
                    });
                    continue;
                }
                Err(e @ DownloadError::Status(code))
                    if code != 408 && code != 429 && code < 500 =>
                {
                    // Permanent HTTP errors (404, 403, ...) are not retried; move on to the next mirror.
                    let _ = fs::remove_file(&chunk);
                    return Err(ModelError::Download {
                        id: String::new(),
                        message: format!("{url}: {e}"),
                    });
                }
                Err(e) => {
                    let _ = fs::remove_file(&chunk);
                    last_err = Some(ModelError::Download {
                        id: String::new(),
                        message: format!("{url}: {e}"),
                    });
                    // Keep partial bytes in `part`; the next attempt resumes from them.
                    continue;
                }
            };

            if offset > 0 {
                match response.status {
                    206 => {
                        let Some(cr) = response
                            .content_range
                            .as_deref()
                            .and_then(parse_content_range)
                        else {
                            let _ = fs::remove_file(&chunk);
                            last_err = Some(ModelError::Download {
                                id: String::new(),
                                message: format!(
                                    "{url}: 206 response without a valid Content-Range while resuming at {offset}"
                                ),
                            });
                            continue;
                        };
                        if cr.start != offset {
                            let _ = fs::remove_file(&chunk);
                            let _ = fs::remove_file(part);
                            last_err = Some(ModelError::Download {
                                id: String::new(),
                                message: format!(
                                    "{url}: server returned Content-Range starting at {} while resuming at {offset}",
                                    cr.start
                                ),
                            });
                            continue;
                        }
                        if let Some(total) = cr.total {
                            if total != expected_size {
                                let _ = fs::remove_file(part);
                                let _ = fs::remove_file(&chunk);
                                return Err(ModelError::SizeMismatch {
                                    expected: expected_size,
                                    actual: total,
                                });
                            }
                        }
                        append_file(&chunk, part)?;
                        let _ = fs::remove_file(&chunk);
                    }
                    200 => {
                        // Server ignored the Range header: the chunk holds the full body,
                        // so replace the stale prefix instead of appending to it.
                        resumed_from = 0;
                        fs::rename(&chunk, part)?;
                    }
                    other => {
                        let _ = fs::remove_file(&chunk);
                        last_err = Some(ModelError::Download {
                            id: String::new(),
                            message: format!("{url}: unexpected status {other}"),
                        });
                        continue;
                    }
                }
            } else {
                let _ = fs::remove_file(&chunk);
                if response.status != 200 && response.status != 206 {
                    last_err = Some(ModelError::Download {
                        id: String::new(),
                        message: format!("{url}: unexpected status {}", response.status),
                    });
                    continue;
                }
            }

            let now = current_len(part);
            if now > expected_size {
                let _ = fs::remove_file(part);
                return Err(ModelError::SizeMismatch {
                    expected: expected_size,
                    actual: now,
                });
            }
            if now == expected_size {
                let actual = sha256_file_hex(part)?;
                if actual.eq_ignore_ascii_case(expected_sha) {
                    return Ok(resumed_from);
                }
                let _ = fs::remove_file(part);
                return Err(ModelError::ChecksumMismatch {
                    expected: expected_sha.to_ascii_lowercase(),
                    actual,
                });
            }
            last_err = Some(ModelError::Download {
                id: String::new(),
                message: format!("{url}: incomplete response ({now} of {expected_size} bytes)"),
            });
        }
        Err(last_err.unwrap_or_else(|| ModelError::Download {
            id: String::new(),
            message: format!("{url}: download failed"),
        }))
    }

    // ----- verification helpers -----------------------------------------------------------

    /// Verify the files inside `dir` against the catalog's per-file hashes, or (when the
    /// catalog has none) against the `manifest.json` shipped inside the directory.
    fn verify_dir_source(
        &self,
        entry: &ModelEntry,
        dir: &Path,
    ) -> Result<Vec<InstalledFile>, ModelError> {
        let meta = fs::symlink_metadata(dir).map_err(|_| {
            ModelError::MissingFile(format!("source directory {} does not exist", dir.display()))
        })?;
        if !meta.is_dir() {
            return Err(ModelError::MissingFile(format!(
                "{} is not a directory",
                dir.display()
            )));
        }
        let expected = entry.expected_file_hashes();
        if !expected.is_empty() {
            let mut out = Vec::new();
            for rel in &entry.files {
                let want = expected.get(rel).ok_or_else(|| {
                    ModelError::InvalidManifest(format!(
                        "catalog has no sha256 for required file '{rel}' of model '{}'",
                        entry.id
                    ))
                })?;
                let file = dir.join(rel);
                let md = fs::symlink_metadata(&file).map_err(|_| {
                    ModelError::MissingFile(format!("{}: file '{}' is missing", dir.display(), rel))
                })?;
                if !md.file_type().is_file() {
                    return Err(ModelError::InvalidManifest(format!(
                        "'{rel}' must be a regular file (symlinks are rejected)"
                    )));
                }
                let actual = sha256_file_hex(&file)?;
                if !actual.eq_ignore_ascii_case(want) {
                    return Err(ModelError::ChecksumMismatch {
                        expected: want.clone(),
                        actual,
                    });
                }
                out.push(InstalledFile {
                    path: rel.clone(),
                    bytes: md.len(),
                    sha256: actual,
                });
            }
            return Ok(out);
        }
        self.verify_manifest_dir(entry, dir)
    }

    fn verify_manifest_dir(
        &self,
        entry: &ModelEntry,
        dir: &Path,
    ) -> Result<Vec<InstalledFile>, ModelError> {
        let manifest_path = dir.join("manifest.json");
        let manifest_md = fs::symlink_metadata(&manifest_path).map_err(|_| {
            ModelError::InvalidManifest(format!(
                "model '{}' has no catalog file_hashes and {} has no manifest.json",
                entry.id,
                dir.display()
            ))
        })?;
        if !manifest_md.file_type().is_file() {
            return Err(ModelError::InvalidManifest(
                "manifest.json must be a regular file (symlinks are rejected)".into(),
            ));
        }
        let text = fs::read_to_string(&manifest_path).map_err(|_| {
            ModelError::InvalidManifest(format!(
                "model '{}' has no catalog file_hashes and {} has no manifest.json",
                entry.id,
                dir.display()
            ))
        })?;
        let manifest: DirManifest = serde_json::from_str(&text)
            .map_err(|e| ModelError::InvalidManifest(format!("manifest.json: {e}")))?;
        if let Some(schema) = manifest.schema {
            if schema != 1 {
                return Err(ModelError::InvalidManifest(format!(
                    "unsupported manifest.json schema {schema}"
                )));
            }
        }
        let mut by_path: BTreeMap<String, DirManifestFile> = BTreeMap::new();
        for f in manifest.files {
            if !safe_relative(&f.path) {
                return Err(ModelError::InvalidManifest(format!(
                    "manifest.json contains unsafe path '{}'",
                    f.path
                )));
            }
            if by_path.insert(f.path.clone(), f).is_some() {
                return Err(ModelError::InvalidManifest(format!(
                    "manifest.json lists a duplicate path '{}'",
                    by_path.keys().last().map(String::as_str).unwrap_or("")
                )));
            }
        }
        if !entry.files.is_empty() {
            for rel in &entry.files {
                if !by_path.contains_key(rel) {
                    return Err(ModelError::InvalidManifest(format!(
                        "manifest.json does not list required file '{rel}'"
                    )));
                }
            }
        }
        let wanted: Vec<&String> = if entry.files.is_empty() {
            by_path.keys().collect()
        } else {
            entry.files.iter().collect()
        };
        let mut out = Vec::new();
        for rel in wanted {
            let rec = by_path.get(rel).expect("checked above");
            let file = dir.join(rel);
            let md = fs::symlink_metadata(&file).map_err(|_| {
                ModelError::MissingFile(format!("{}: file '{}' is missing", dir.display(), rel))
            })?;
            if !md.file_type().is_file() {
                return Err(ModelError::InvalidManifest(format!(
                    "'{rel}' must be a regular file (symlinks are rejected)"
                )));
            }
            let actual = sha256_file_hex(&file)?;
            if !actual.eq_ignore_ascii_case(&rec.sha256) {
                return Err(ModelError::ChecksumMismatch {
                    expected: rec.sha256.to_ascii_lowercase(),
                    actual,
                });
            }
            if let Some(bytes) = rec.bytes {
                if bytes != md.len() {
                    return Err(ModelError::SizeMismatch {
                        expected: bytes,
                        actual: md.len(),
                    });
                }
            }
            out.push(InstalledFile {
                path: rel.clone(),
                bytes: md.len(),
                sha256: actual,
            });
        }
        Ok(out)
    }

    fn create_staging(&self, id: &str) -> Result<tempfile::TempDir, ModelError> {
        let models_dir = self.paths.models_dir();
        ensure_private_dir(&models_dir)?;
        let model_dir = models_dir.join(id);
        ensure_private_dir(&model_dir)?;
        tempfile::Builder::new()
            .prefix(".staging-")
            .tempdir_in(&model_dir)
            .map_err(ModelError::Io)
    }

    /// Move the verified staging directory into place and update `installed.json`.
    fn commit_staged(
        &mut self,
        entry: &ModelEntry,
        staging: tempfile::TempDir,
        files: Vec<InstalledFile>,
        resumed_from: u64,
    ) -> Result<InstallReport, ModelError> {
        let id = entry.id.clone();
        let models_dir = self.paths.models_dir();
        let model_dir = models_dir.join(&id);
        ensure_private_dir(&model_dir)?;
        let version_dir = model_dir.join(&entry.version);
        let stage_path = staging.into_path();
        if let Err(e) = harden_tree(&stage_path) {
            let _ = fs::remove_dir_all(&stage_path);
            return Err(ModelError::Io(e));
        }

        let mut displaced: Option<PathBuf> = None;
        if version_dir.exists() {
            let trash = model_dir.join(format!(".old-{}-{}", entry.version, random_suffix()));
            if let Err(e) = fs::rename(&version_dir, &trash) {
                let _ = fs::remove_dir_all(&stage_path);
                return Err(ModelError::Io(e));
            }
            displaced = Some(trash);
        }
        if let Err(e) = fs::rename(&stage_path, &version_dir) {
            let _ = fs::remove_dir_all(&stage_path);
            if let Some(trash) = &displaced {
                if let Err(restore) = fs::rename(trash, &version_dir) {
                    return Err(ModelError::Io(io::Error::other(format!(
                        "rename staging failed: {e}; restoring previous version also failed: {restore}"
                    ))));
                }
            }
            return Err(ModelError::Io(e));
        }

        let update = (|| -> Result<InstalledModel, ModelError> {
            let mut state = self.load_state()?;
            let previous = match state.models.get(&id) {
                Some(old) if old.current == entry.version => old.previous.clone(),
                Some(old) => Some(old.current.clone()),
                None => None,
            };
            let previous_files = match state.models.get(&id) {
                Some(old) if old.current == entry.version => old.previous_files.clone(),
                Some(old) if !old.files.is_empty() => Some(old.files.clone()),
                _ => None,
            };
            let installed = InstalledModel {
                current: entry.version.clone(),
                previous,
                installed_at: now_rfc3339(),
                files: files.clone(),
                previous_files,
            };
            state.models.insert(id.clone(), installed.clone());
            self.save_state(&state)?;
            Ok(installed)
        })();

        let installed = match update {
            Ok(i) => i,
            Err(e) => {
                let remove_err = fs::remove_dir_all(&version_dir).err();
                let restore_err = displaced
                    .as_ref()
                    .and_then(|trash| fs::rename(trash, &version_dir).err());
                if remove_err.is_some() || restore_err.is_some() {
                    return Err(ModelError::Io(io::Error::other(format!(
                        "commit failed: {e}; rollback problems: remove={remove_err:?}, restore={restore_err:?}"
                    ))));
                }
                return Err(e);
            }
        };
        if let Some(trash) = displaced {
            let _ = fs::remove_dir_all(trash);
        }
        let total_bytes = files.iter().map(|f| f.bytes).sum();
        Ok(InstallReport {
            id,
            version: entry.version.clone(),
            path: version_dir,
            files,
            total_bytes,
            previous_version: installed.previous,
            resumed_from,
        })
    }

    // ----- public operations --------------------------------------------------------------

    /// Download, verify and atomically install a catalog model. In offline mode this returns
    /// [`ModelError::Offline`] without touching the filesystem.
    pub fn install(&mut self, id: &str) -> Result<InstallReport, ModelError> {
        let result = self.install_inner(id);
        if result.is_err() {
            self.cleanup_empty_model_dir(id);
        }
        result
    }

    fn cleanup_empty_model_dir(&self, id: &str) {
        if !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return;
        }
        let model_dir = self.paths.models_dir().join(id);
        if let Ok(mut entries) = fs::read_dir(&model_dir) {
            if entries.next().is_none() {
                let _ = fs::remove_dir(&model_dir);
            }
        }
    }

    fn install_inner(&mut self, id: &str) -> Result<InstallReport, ModelError> {
        let entry = self.require_entry(id)?.clone();
        if entry.bundled {
            let dir = self.bundled_dir(&entry).ok_or_else(|| {
                ModelError::MissingFile(format!(
                    "bundled model '{}' files are missing from the CyIME installation",
                    entry.id
                ))
            })?;
            let files = self.verify_dir_source(&entry, &dir)?;
            let total_bytes = files.iter().map(|f| f.bytes).sum();
            return Ok(InstallReport {
                id: entry.id.clone(),
                version: entry.version.clone(),
                path: dir,
                files,
                total_bytes,
                previous_version: None,
                resumed_from: 0,
            });
        }
        if self.is_offline() {
            return Err(ModelError::Offline(id.to_string()));
        }
        if !entry.is_per_file() && (entry.sha256.is_empty() || entry.size_bytes == 0) {
            return Err(ModelError::Download {
                id: entry.id.clone(),
                message: "entry has no single download artifact (per-file hashes only); use install_from_dir".into(),
            });
        }
        let partial_dir = self.partial_dir(&entry.id);
        ensure_private_dir(&partial_dir)?;
        let mut resumed_from: u64 = 0;

        if entry.is_per_file() {
            for d in &entry.downloads {
                let part = partial_dir.join(format!(
                    "{}.{}.part",
                    entry.version,
                    partial_component(&d.file)
                ));
                let resumed = self
                    .fetch_from_urls(&d.all_urls(), &part, d.size_bytes, &d.sha256)
                    .map_err(|e| self.with_id(&entry.id, e))?;
                resumed_from = resumed_from.max(resumed);
            }
        } else {
            let part = partial_dir.join(format!("{}.part", entry.version));
            let resumed = self
                .fetch_from_urls(&entry.all_urls(), &part, entry.size_bytes, &entry.sha256)
                .map_err(|e| self.with_id(&entry.id, e))?;
            resumed_from = resumed;
        }

        // All bytes are downloaded and verified; now build the staged tree.
        let staging = self.create_staging(id)?;
        if entry.is_per_file() {
            for d in &entry.downloads {
                let part = partial_dir.join(format!(
                    "{}.{}.part",
                    entry.version,
                    partial_component(&d.file)
                ));
                let dst = staging.path().join(&d.file);
                if let Some(parent) = dst.parent() {
                    ensure_private_dir(parent)?;
                }
                copy_file_secure(&part, &dst)?;
            }
        } else {
            let part = partial_dir.join(format!("{}.part", entry.version));
            if entry.is_zip() {
                let max_unpacked = entry.size_bytes.saturating_mul(16).max(64 * 1024 * 1024);
                extract_zip_secure(&part, staging.path(), MAX_ZIP_ENTRIES, max_unpacked)?;
            } else {
                let file_name = entry.files.first().ok_or_else(|| {
                    ModelError::InvalidManifest(format!("model '{}' lists no files", entry.id))
                })?;
                let dst = staging.path().join(file_name);
                if let Some(parent) = dst.parent() {
                    ensure_private_dir(parent)?;
                }
                copy_file_secure(&part, &dst)?;
            }
        }

        let mut files = self
            .verify_dir_source(&entry, staging.path())
            .map_err(|e| self.with_id(&entry.id, e))?;
        // A manifest.json is only an installation input, never part of the installed tree.
        if !entry.files.iter().any(|f| f == "manifest.json") {
            files.retain(|f| f.path != "manifest.json");
        }
        prune_staging_to_files(staging.path(), &files)?;

        let report = self.commit_staged(&entry, staging, files, resumed_from)?;

        // Cleanup only after a successful commit; failed installs keep .part for resume.
        // Removing the whole directory also clears `.part` files left by older versions.
        let _ = fs::remove_dir_all(&partial_dir);
        Ok(report)
    }

    fn with_id(&self, id: &str, err: ModelError) -> ModelError {
        match err {
            ModelError::Download { message, .. } => ModelError::Download {
                id: id.to_string(),
                message,
            },
            other => other,
        }
    }

    /// Install from a local directory (offline-capable). File hashes from the catalog are
    /// checked when present; otherwise the directory must carry a `manifest.json`.
    pub fn install_from_dir(&mut self, id: &str, dir: &Path) -> Result<InstallReport, ModelError> {
        let result = self.install_from_dir_inner(id, dir);
        if result.is_err() {
            self.cleanup_empty_model_dir(id);
        }
        result
    }

    fn install_from_dir_inner(
        &mut self,
        id: &str,
        dir: &Path,
    ) -> Result<InstallReport, ModelError> {
        let entry = self.require_entry(id)?.clone();
        if entry.bundled {
            return self.install_inner(id);
        }
        let staging = self.create_staging(id)?;
        copy_dir_secure(dir, staging.path())?;
        let mut files = self
            .verify_dir_source(&entry, staging.path())
            .map_err(|e| self.with_id(id, e))?;
        if !entry.files.iter().any(|f| f == "manifest.json") {
            files.retain(|f| f.path != "manifest.json");
        }
        prune_staging_to_files(staging.path(), &files)?;
        self.commit_staged(&entry, staging, files, 0)
    }

    /// Verify the installed files of `id` (existence, sizes, recorded sha256 and, when the
    /// installed version matches the catalog, the catalog hashes).
    pub fn verify(&self, id: &str) -> Result<VerifyReport, ModelError> {
        let entry = self.require_entry(id)?;
        let state = self.load_state()?;
        let Some(installed) = state.models.get(id) else {
            if entry.bundled {
                if let Some(dir) = self.bundled_dir(entry) {
                    return match self.verify_dir_source(entry, &dir) {
                        Ok(files) => Ok(VerifyReport {
                            ok: true,
                            manifest_version: 1,
                            checked_files: files.len(),
                            problems: Vec::new(),
                        }),
                        Err(e) => Ok(VerifyReport {
                            ok: false,
                            manifest_version: 1,
                            checked_files: entry.files.len(),
                            problems: vec![e.to_string()],
                        }),
                    };
                }
            }
            return Err(ModelError::NotInstalled(id.to_string()));
        };
        let dir = self.paths.models_dir().join(id).join(&installed.current);
        if !dir.is_dir() {
            return Err(ModelError::NotInstalled(id.to_string()));
        }
        let catalog_hashes = if installed.current == entry.version {
            entry.expected_file_hashes()
        } else {
            BTreeMap::new()
        };
        let files: Vec<InstalledFile> = if installed.files.is_empty() {
            entry
                .files
                .iter()
                .map(|f| InstalledFile {
                    path: f.clone(),
                    bytes: 0,
                    sha256: String::new(),
                })
                .collect()
        } else {
            installed.files.clone()
        };
        let mut problems = Vec::new();
        let mut checked_files = 0usize;
        for f in &files {
            checked_files += 1;
            let path = dir.join(&f.path);
            match fs::symlink_metadata(&path) {
                Ok(md) if md.file_type().is_file() => {
                    if f.bytes != 0 && md.len() != f.bytes {
                        problems.push(format!(
                            "{}: size mismatch (expected {} bytes, got {} bytes)",
                            f.path,
                            f.bytes,
                            md.len()
                        ));
                    }
                    match sha256_file_hex(&path) {
                        Ok(actual) => {
                            if !f.sha256.is_empty() && !actual.eq_ignore_ascii_case(&f.sha256) {
                                problems.push(format!(
                                    "{}: sha256 mismatch (expected {}, got {actual})",
                                    f.path, f.sha256
                                ));
                            }
                            if let Some(want) = catalog_hashes.get(&f.path) {
                                if !actual.eq_ignore_ascii_case(want) {
                                    problems.push(format!(
                                        "{}: catalog sha256 mismatch (expected {want}, got {actual})",
                                        f.path
                                    ));
                                }
                            }
                        }
                        Err(e) => problems.push(format!("{}: cannot read ({e})", f.path)),
                    }
                }
                Ok(_) => problems.push(format!("{}: not a regular file", f.path)),
                Err(_) => problems.push(format!("{}: missing", f.path)),
            }
        }
        if !catalog_hashes.is_empty() {
            for name in &entry.files {
                if !files.iter().any(|f| &f.path == name) {
                    problems.push(format!(
                        "{name}: required by the catalog but missing from installed.json"
                    ));
                }
            }
        }
        Ok(VerifyReport {
            ok: problems.is_empty(),
            manifest_version: 1,
            checked_files,
            problems,
        })
    }

    /// Remove all installed versions of `id`, its metadata and cached downloads.
    pub fn uninstall(&mut self, id: &str) -> Result<(), ModelError> {
        check_safe_id(id)?;
        if self.catalog.get(id).is_some_and(|entry| entry.bundled) {
            return Err(ModelError::Bundled(id.to_string()));
        }
        let mut state = self.load_state()?;
        let model_dir = self.paths.models_dir().join(id);
        let had_state = state.models.remove(id).is_some();
        let had_dir = model_dir.exists();
        if !had_state && !had_dir {
            return Err(ModelError::NotInstalled(id.to_string()));
        }
        // Move the directory aside first, persist the state, and only then delete it. A
        // failed state write restores the directory so metadata and files stay in sync.
        let trash = model_dir.with_file_name(format!(".uninstall-{id}-{}", random_suffix()));
        let mut moved = false;
        if had_dir {
            fs::rename(&model_dir, &trash)?;
            moved = true;
        }
        if had_state {
            if let Err(e) = self.save_state(&state) {
                if moved {
                    let _ = fs::rename(&trash, &model_dir);
                }
                return Err(e);
            }
        }
        if moved {
            let _ = fs::remove_dir_all(&trash);
        }
        let partial = self.partial_dir(id);
        if partial.exists() {
            let _ = fs::remove_dir_all(&partial);
        }
        Ok(())
    }

    /// Roll back `id` to the version installed before the current one.
    pub fn rollback(&mut self, id: &str) -> Result<(), ModelError> {
        check_safe_id(id)?;
        let mut state = self.load_state()?;
        let installed = state
            .models
            .get(id)
            .cloned()
            .ok_or_else(|| ModelError::NotInstalled(id.to_string()))?;
        let previous = installed
            .previous
            .clone()
            .ok_or_else(|| ModelError::NoPreviousVersion(id.to_string()))?;
        let model_dir = self.paths.models_dir().join(id);
        let prev_dir = model_dir.join(&previous);
        if !prev_dir.is_dir() {
            return Err(ModelError::MissingFile(format!(
                "previous version directory {} is missing",
                prev_dir.display()
            )));
        }
        let previous_files = installed.previous_files.clone().ok_or_else(|| {
            ModelError::InvalidManifest(format!(
                "rollback of model '{id}' requires recorded hashes for version '{previous}'; reinstall it first"
            ))
        })?;
        verify_recorded_dir(&prev_dir, &previous_files)?;
        let updated = InstalledModel {
            current: previous,
            previous: Some(installed.current.clone()),
            installed_at: now_rfc3339(),
            files: previous_files,
            previous_files: if installed.files.is_empty() {
                None
            } else {
                Some(installed.files.clone())
            },
        };
        state.models.insert(id.to_string(), updated);
        self.save_state(&state)?;
        Ok(())
    }
}

fn collect_dir_files(dir: &Path) -> Result<Vec<InstalledFile>, ModelError> {
    let mut paths = Vec::new();
    for entry in WalkDir::new(dir).follow_links(false) {
        let entry = entry.map_err(|e| ModelError::InvalidManifest(e.to_string()))?;
        if entry.file_type().is_file() {
            paths.push(entry.path().to_path_buf());
        } else if !entry.file_type().is_dir() {
            return Err(ModelError::InvalidManifest(format!(
                "unexpected non-regular file {}",
                entry.path().display()
            )));
        }
    }
    paths.sort();
    let mut out = Vec::new();
    for p in paths {
        let rel = p
            .strip_prefix(dir)
            .map_err(|e| ModelError::InvalidManifest(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        let md = fs::symlink_metadata(&p)?;
        out.push(InstalledFile {
            path: rel,
            bytes: md.len(),
            sha256: sha256_file_hex(&p)?,
        });
    }
    Ok(out)
}

/// Verify that `dir` contains exactly the recorded regular files (no extras, no symlinks),
/// with matching sizes and SHA-256 digests.
fn verify_recorded_dir(dir: &Path, expected: &[InstalledFile]) -> Result<(), ModelError> {
    let actual = collect_dir_files(dir)?;
    let mut want: Vec<InstalledFile> = expected.to_vec();
    want.sort_by(|a, b| a.path.cmp(&b.path));
    if actual.len() != want.len() {
        return Err(ModelError::InvalidManifest(format!(
            "directory {} has {} files, expected {}",
            dir.display(),
            actual.len(),
            want.len()
        )));
    }
    for (a, e) in actual.iter().zip(want.iter()) {
        if a.path != e.path {
            return Err(ModelError::InvalidManifest(format!(
                "unexpected file '{}' in {} (expected '{}')",
                a.path,
                dir.display(),
                e.path
            )));
        }
        if !e.sha256.is_empty() && !a.sha256.eq_ignore_ascii_case(&e.sha256) {
            return Err(ModelError::ChecksumMismatch {
                expected: e.sha256.clone(),
                actual: a.sha256.clone(),
            });
        }
        if e.bytes != 0 && a.bytes != e.bytes {
            return Err(ModelError::SizeMismatch {
                expected: e.bytes,
                actual: a.bytes,
            });
        }
    }
    Ok(())
}

/// Safely extract a ZIP archive: rejects path traversal, absolute paths, symlinks, duplicate
/// names, excessive entry counts and excessive uncompressed size (zip-bomb guard).
pub fn extract_zip_secure(
    archive_path: &Path,
    dest: &Path,
    max_entries: usize,
    max_unpacked: u64,
) -> Result<(), ModelError> {
    let file = File::open(archive_path)?;
    let mut archive = cyime_archive::Archive::new(file)
        .map_err(|e| ModelError::InvalidManifest(format!("cannot open zip archive: {e}")))?;
    if archive.len() > max_entries {
        return Err(ModelError::InvalidManifest(format!(
            "zip archive has {} entries (limit {max_entries})",
            archive.len()
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| ModelError::InvalidManifest(format!("zip entry {i}: {e}")))?;
        let name = entry.name().to_string();
        if name.ends_with('/') && entry.size() == 0 {
            validate_zip_dir_name(&name)?;
            continue;
        }
        let rel = name.clone();
        if !safe_relative(&rel) {
            return Err(ModelError::InvalidManifest(format!(
                "zip entry '{name}' has an unsafe path"
            )));
        }
        if !seen.insert(rel.clone()) {
            return Err(ModelError::InvalidManifest(format!(
                "zip entry '{name}' is duplicated"
            )));
        }
        let remaining = max_unpacked.saturating_sub(total);
        if entry.size() > remaining {
            return Err(ModelError::InvalidManifest(format!(
                "zip archive expands to more than {max_unpacked} bytes"
            )));
        }
        let out_path = dest.join(&rel);
        if let Some(parent) = out_path.parent() {
            ensure_private_dir(parent)?;
        }
        let mut out = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&out_path)?;
        let mut limited = (&mut entry).take(remaining.saturating_add(1));
        let copied = io::copy(&mut limited, &mut out)?;
        if copied > remaining {
            drop(out);
            let _ = fs::remove_file(&out_path);
            return Err(ModelError::InvalidManifest(format!(
                "zip archive expands to more than {max_unpacked} bytes"
            )));
        }
        if copied != entry.size() {
            drop(out);
            let _ = fs::remove_file(&out_path);
            return Err(ModelError::InvalidManifest(format!(
                "zip entry '{name}' size mismatch while extracting"
            )));
        }
        total = total.saturating_add(copied);
        out.flush()?;
    }
    Ok(())
}

fn validate_zip_dir_name(name: &str) -> Result<(), ModelError> {
    let trimmed = name.trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return Err(ModelError::InvalidManifest(format!(
            "zip directory entry '{name}' is unsafe"
        )));
    }
    Ok(())
}

impl std::fmt::Debug for ModelManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelManager")
            .field("paths", &self.paths)
            .field("offline", &self.offline)
            .field("models", &self.catalog.models.len())
            .finish()
    }
}

#[cfg(test)]
mod archive_tests {
    use super::*;

    #[test]
    fn imports_zip_members_and_enforces_limits() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("model.zip");
        let file = File::create(&archive).unwrap();
        let contents = b"fixture model data";
        cyime_archive::write_snapshot(
            &file,
            std::iter::once(("model/weights.bin", contents.as_slice())),
        )
        .unwrap();
        let dest = dir.path().join("install");
        assert!(extract_zip_secure(&archive, &dest, 0, 128).is_err());
        assert!(extract_zip_secure(&archive, &dest, 1, 2).is_err());
        assert!(!dest.join("model/weights.bin").exists());
        extract_zip_secure(&archive, &dest, 1, 128).unwrap();
        assert_eq!(fs::read(dest.join("model/weights.bin")).unwrap(), contents);
    }
}
