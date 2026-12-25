//! XDG directory layout (plan v3.2 §6.1). All components resolve paths through `XdgPaths` so
//! tests can isolate everything with `CYIME_HOME` (or explicit env vars) without touching the
//! user's real profile.

use std::env;
use std::path::{Path, PathBuf};

pub const SYSTEM_DATA_DIR: &str = "/usr/share/cyime";
pub const APP_DIR_NAME: &str = "cyime";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XdgPaths {
    /// Overrides every XDG root when `CYIME_HOME` is set (tests, sandboxes).
    pub home_override: Option<PathBuf>,
    pub config_home: PathBuf,
    pub data_home: PathBuf,
    pub state_home: PathBuf,
    pub cache_home: PathBuf,
    pub runtime_dir: PathBuf,
    pub system_data: PathBuf,
}

fn env_path(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(unix)]
fn passwd_home() -> Option<PathBuf> {
    use std::ffi::{CStr, OsString};
    use std::os::unix::ffi::OsStringExt;

    let uid = unsafe { libc::geteuid() };
    let mut buf = vec![0u8; 2048];
    loop {
        let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = unsafe {
            libc::getpwuid_r(
                uid,
                &mut pwd,
                buf.as_mut_ptr() as *mut libc::c_char,
                buf.len(),
                &mut result,
            )
        };
        if rc == libc::ERANGE && buf.len() < 1 << 20 {
            let len = buf.len() * 2;
            buf.resize(len, 0);
            continue;
        }
        if rc != 0 || result.is_null() || pwd.pw_dir.is_null() {
            return None;
        }
        let cstr = unsafe { CStr::from_ptr(pwd.pw_dir) };
        return Some(PathBuf::from(OsString::from_vec(cstr.to_bytes().to_vec())));
    }
}

fn home_dir() -> PathBuf {
    if let Some(home) = env_path("HOME") {
        return home;
    }
    #[cfg(unix)]
    if let Some(home) = passwd_home() {
        if !home.as_os_str().is_empty() {
            return home;
        }
    }
    #[cfg(unix)]
    {
        let uid = unsafe { libc::geteuid() };
        return env::temp_dir().join(format!("cyime-home-{uid}"));
    }
    #[cfg(not(unix))]
    {
        PathBuf::from("/tmp")
    }
}

impl XdgPaths {
    pub fn from_env() -> Self {
        if let Some(root) = env_path("CYIME_HOME") {
            return Self::under(&root);
        }
        let home = home_dir();
        let config_home = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let data_home = env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let state_home = env_path("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state"));
        let cache_home = env_path("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache"));
        let runtime_dir = env_path("XDG_RUNTIME_DIR").unwrap_or_else(|| state_home.join("run"));
        let system_data =
            env_path("CYIME_SYSTEM_DATA_DIR").unwrap_or_else(|| PathBuf::from(SYSTEM_DATA_DIR));
        XdgPaths {
            home_override: None,
            config_home,
            data_home,
            state_home,
            cache_home,
            runtime_dir,
            system_data,
        }
    }

    /// Every root lives below `root`; used by `CYIME_HOME` and tests.
    pub fn under(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        XdgPaths {
            home_override: Some(root.clone()),
            config_home: root.join("config"),
            data_home: root.join("data"),
            state_home: root.join("state"),
            cache_home: root.join("cache"),
            runtime_dir: root.join("run"),
            system_data: root.join("usr-share-cyime"),
        }
    }

    pub fn config_dir(&self) -> PathBuf {
        self.config_home.join(APP_DIR_NAME)
    }
    pub fn config_file(&self) -> PathBuf {
        self.config_dir().join("config.toml")
    }
    pub fn themes_dir(&self) -> PathBuf {
        self.config_dir().join("themes")
    }
    pub fn data_dir(&self) -> PathBuf {
        self.data_home.join(APP_DIR_NAME)
    }
    pub fn rime_user_dir(&self) -> PathBuf {
        self.data_dir().join("rime")
    }
    pub fn models_dir(&self) -> PathBuf {
        self.data_dir().join("models")
    }
    pub fn speech_tuning_dir(&self) -> PathBuf {
        self.data_dir().join("speech_tuning")
    }
    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir().join("backups")
    }
    pub fn state_dir(&self) -> PathBuf {
        self.state_home.join(APP_DIR_NAME)
    }
    pub fn log_dir(&self) -> PathBuf {
        self.state_dir().join("logs")
    }
    pub fn rime_log_dir(&self) -> PathBuf {
        self.state_dir().join("rime")
    }
    pub fn diagnostics_dir(&self) -> PathBuf {
        self.state_dir().join("diagnostics")
    }
    pub fn cache_dir(&self) -> PathBuf {
        self.cache_home.join(APP_DIR_NAME)
    }
    pub fn rime_cache_dir(&self) -> PathBuf {
        self.cache_dir().join("rime")
    }
    pub fn model_downloads_dir(&self) -> PathBuf {
        self.cache_dir().join("downloads")
    }
    pub fn runtime_dir(&self) -> PathBuf {
        self.runtime_dir.join(APP_DIR_NAME)
    }
    pub fn control_socket(&self) -> PathBuf {
        self.runtime_dir().join("control.sock")
    }
    pub fn lock_file(&self) -> PathBuf {
        self.runtime_dir().join("cyime.lock")
    }
    pub fn pid_file(&self) -> PathBuf {
        self.runtime_dir().join("cyime.pid")
    }
    pub fn system_rime_dir(&self) -> PathBuf {
        self.system_data.join("rime")
    }
    pub fn system_themes_dir(&self) -> PathBuf {
        self.system_data.join("themes")
    }
    pub fn system_models_dir(&self) -> PathBuf {
        self.system_data.join("models")
    }
    pub fn system_schemas_file(&self) -> PathBuf {
        self.system_data.join("schemas.json")
    }
    pub fn system_manifest_file(&self) -> PathBuf {
        self.system_data.join("manifest.json")
    }

    /// Create all writable roots with user-only permissions (0700) on Unix.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        use std::os::unix::fs::DirBuilderExt;
        let dirs = [
            self.config_dir(),
            self.themes_dir(),
            self.data_dir(),
            self.rime_user_dir(),
            self.models_dir(),
            self.speech_tuning_dir(),
            self.backups_dir(),
            self.state_dir(),
            self.log_dir(),
            self.rime_log_dir(),
            self.diagnostics_dir(),
            self.cache_dir(),
            self.rime_cache_dir(),
            self.model_downloads_dir(),
            self.runtime_dir(),
        ];
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let euid = unsafe { libc::geteuid() };
        for d in dirs {
            match std::fs::symlink_metadata(&d) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || !meta.is_dir() {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            format!("{} is not a real directory", d.display()),
                        ));
                    }
                    if meta.uid() != euid {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            format!("{} is not owned by the current user", d.display()),
                        ));
                    }
                    if meta.permissions().mode() & 0o077 != 0 {
                        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700))?;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::DirBuilder::new()
                        .recursive(true)
                        .mode(0o700)
                        .create(&d)?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// Expand a leading `~/` against `$HOME`.
pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        home_dir().join(rest)
    } else if path == "~" {
        home_dir()
    } else {
        PathBuf::from(path)
    }
}

/// Write a file atomically (temp file in the same directory → fsync → rename) and set its
/// permissions to `mode`. Parent directories are created.
pub fn atomic_write(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let stem = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let (tmp, mut f) = loop {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = path.with_file_name(format!(".{stem}.tmp-{pid}-{seq}-{nanos}"));
        match std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(mode)
            .open(&candidate)
        {
            Ok(f) => break (candidate, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let outcome = (|| -> std::io::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        if let Some(parent) = path.parent() {
            if let Ok(dir) = std::fs::File::open(parent) {
                let _ = dir.sync_all();
            }
        }
        Ok(())
    })();
    if outcome.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    outcome
}

/// Lock the stable sibling of the user dictionary across atomic replacements.
/// The caller holds the returned file through read/modify/write or restore.
pub fn lock_user_dict(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(parent) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path.with_extension("json.lock"))?;
    fs2::FileExt::lock_exclusive(&file)?;
    Ok(file)
}
