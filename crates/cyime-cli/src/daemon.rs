//! Daemon runtime: single-instance lock, Unix socket control server, signal handling.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use cyime_ipc::{ControlHandler, ControlServer, ServerConfig};
use cyime_protocol::{ControlRequest, XdgPaths};
use fs2::FileExt;

use crate::host::EngineHost;

static SIGNAL_STOP: AtomicBool = AtomicBool::new(false);
static SIGNAL_RELOAD: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(sig: libc::c_int) {
    if sig == libc::SIGHUP {
        SIGNAL_RELOAD.store(true, Ordering::SeqCst);
    } else {
        SIGNAL_STOP.store(true, Ordering::SeqCst);
    }
}

fn install_signal_handlers() {
    SIGNAL_STOP.store(false, Ordering::SeqCst);
    SIGNAL_RELOAD.store(false, Ordering::SeqCst);
    unsafe {
        libc::signal(libc::SIGINT, handle_signal as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handle_signal as libc::sighandler_t);
        libc::signal(libc::SIGHUP, handle_signal as libc::sighandler_t);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
}

#[derive(Clone, Debug, Default)]
pub struct DaemonOptions {
    /// Explicit socket path (`--socket`); defaults to `paths.control_socket()`.
    pub socket: Option<PathBuf>,
    /// Offline mode: no network downloads.
    pub offline: bool,
    /// Double-fork into the background.
    pub detach: bool,
    /// Run in the foreground (default; kept for a symmetric CLI).
    pub foreground: bool,
}

/// Double-fork daemonization. The parent returns `false` and exits the function; the
/// grandchild continues with stdio redirected to `/dev/null`.
fn daemonize() -> Result<()> {
    unsafe {
        let pid = libc::fork();
        if pid < 0 {
            bail!("fork failed: {}", std::io::Error::last_os_error());
        }
        if pid > 0 {
            libc::_exit(0);
        }
        if libc::setsid() < 0 {
            bail!("setsid failed: {}", std::io::Error::last_os_error());
        }
        let pid = libc::fork();
        if pid < 0 {
            bail!("fork failed: {}", std::io::Error::last_os_error());
        }
        if pid > 0 {
            libc::_exit(0);
        }
        let devnull = libc::open(b"/dev/null\0".as_ptr() as *const libc::c_char, libc::O_RDWR);
        if devnull >= 0 {
            libc::dup2(devnull, 0);
            libc::dup2(devnull, 1);
            libc::dup2(devnull, 2);
            if devnull > 2 {
                libc::close(devnull);
            }
        }
    }
    Ok(())
}

fn write_pid(paths: &XdgPaths) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let pid_path = paths.pid_file();
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&pid_path)
        .with_context(|| format!("open pid file {}", pid_path.display()))?;
    if !f.metadata()?.is_file() {
        bail!("pid path {} is not a regular file", pid_path.display());
    }
    f.set_permissions(fs::Permissions::from_mode(0o600))?;
    writeln!(f, "{}", std::process::id())?;
    f.sync_all().ok();
    Ok(())
}

fn remove_pid_if_ours(path: &std::path::Path) {
    let ours = std::process::id().to_string();
    if let Ok(contents) = fs::read_to_string(path) {
        if contents.trim() == ours {
            let _ = fs::remove_file(path);
        }
    }
}

/// Run the control daemon until Shutdown/SIGINT/SIGTERM.
pub fn run_daemon(paths: XdgPaths, opts: DaemonOptions) -> Result<()> {
    if opts.detach && !opts.foreground {
        daemonize()?;
    }
    paths.ensure_dirs().context("create XDG directories")?;
    install_signal_handlers();

    let lock_path = paths.lock_file();
    let lock_file = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&lock_path)
            .with_context(|| format!("open lock file {}", lock_path.display()))?
    };
    {
        use std::os::unix::fs::PermissionsExt;
        if !lock_file.metadata()?.is_file() {
            bail!("lock path {} is not a regular file", lock_path.display());
        }
        lock_file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    if lock_file.try_lock_exclusive().is_err() {
        bail!(
            "another cyime daemon is already running (lock {})",
            lock_path.display()
        );
    }

    let socket_path = opts
        .socket
        .clone()
        .unwrap_or_else(|| paths.control_socket());
    let mut host = EngineHost::new(paths.clone(), opts.offline || cfg!(feature = "offline"));
    host.prewarm_speech();
    let shutdown = host.shutdown_flag();
    let handler: Arc<Mutex<dyn ControlHandler>> = Arc::new(Mutex::new(host));
    let reload_handler = handler.clone();
    let config = ServerConfig {
        capabilities: vec!["control".into(), "engine".into(), "cli".into()],
        ..ServerConfig::default()
    };
    let server = ControlServer::bind_with_config(&socket_path, handler, config)
        .with_context(|| format!("bind control socket {}", socket_path.display()))?;
    let handle = server.handle();
    write_pid(&paths)?;

    let server_thread = thread::spawn(move || {
        let _ = server.run();
    });

    while !shutdown.load(Ordering::SeqCst) && !SIGNAL_STOP.load(Ordering::SeqCst) {
        if SIGNAL_RELOAD.swap(false, Ordering::SeqCst) {
            if let Ok(mut h) = reload_handler.lock() {
                // Empty patch reloads the current file under the config lock instead of
                // overwriting concurrent edits with a config read outside the lock.
                let _ = h.handle(ControlRequest::PatchConfig {
                    patch: serde_json::json!({}),
                });
            }
        }
        thread::sleep(Duration::from_millis(100));
    }

    handle.shutdown();
    let _ = server_thread.join();
    remove_pid_if_ours(&paths.pid_file());
    // The lock file is intentionally kept; flock is released when the descriptor closes.
    drop(lock_file);
    Ok(())
}
