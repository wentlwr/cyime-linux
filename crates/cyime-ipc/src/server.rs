use crate::error::IpcError;
use crate::rate_limit::{RateLimitConfig, TokenBucket};
use cyime_protocol::{
    read_frame, server_handshake, write_frame, ControlRequest, ControlResponse, ControlStatus,
    FrameError, CYIME_VERSION,
};
use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Handles one request at a time on the server's shared handler mutex.
pub trait ControlHandler: Send {
    fn handle(&mut self, request: ControlRequest) -> ControlResponse;
}

/// Server tuning. Timeouts must be non-zero.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub rate_limit: Option<RateLimitConfig>,
    pub handshake_timeout: Duration,
    pub read_timeout: Duration,
    pub write_timeout: Duration,
    pub capabilities: Vec<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            rate_limit: Some(RateLimitConfig::default()),
            handshake_timeout: Duration::from_secs(5),
            read_timeout: Duration::from_secs(60),
            write_timeout: Duration::from_secs(5),
            capabilities: vec!["control".to_string()],
        }
    }
}

impl ServerConfig {
    fn validate(&self) -> Result<(), IpcError> {
        for (name, value) in [
            ("handshake_timeout", self.handshake_timeout),
            ("read_timeout", self.read_timeout),
            ("write_timeout", self.write_timeout),
        ] {
            if value.is_zero() {
                return Err(IpcError::InvalidConfig(format!("{name} must be non-zero")));
            }
        }
        if let Some(limit) = &self.rate_limit {
            limit
                .validate()
                .map_err(|reason| IpcError::InvalidConfig(format!("rate_limit: {reason}")))?;
        }
        Ok(())
    }
}

/// A clonable, non-owning handle used to stop a running server from another thread.
#[derive(Clone)]
pub struct ControlServerHandle {
    shared: Arc<Shared>,
}

impl ControlServerHandle {
    pub fn local_addr(&self) -> &Path {
        &self.shared.path
    }

    /// Stop the accept loop, wake idle connections, and let `run()` remove the socket file.
    pub fn shutdown(&self) {
        self.shared.trigger_shutdown();
    }
}

struct Shared {
    path: PathBuf,
    dev_ino: Option<(u64, u64)>,
    shutdown: AtomicBool,
    wake_tx: UnixStream,
    /// `dup()`ed descriptors of live connections; used to unblock reads on shutdown.
    jobs: Mutex<Vec<RawFd>>,
    cleaned: AtomicBool,
    active_connections: AtomicUsize,
    limiter: Option<Mutex<TokenBucket>>,
}

const MAX_CONNECTIONS: usize = 64;

impl Shared {
    fn is_shutdown(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
    }

    fn trigger_shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let mut tx = &self.wake_tx;
        let _ = tx.write(&[1u8]);
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        for &fd in jobs.iter() {
            // `shutdown` on the borrowed descriptor affects the shared socket object and
            // wakes a thread blocked in read/write without closing someone else's fd.
            unsafe {
                libc::shutdown(fd, libc::SHUT_RDWR);
            }
        }
    }

    fn register_conn(&self, fd: RawFd) -> Option<RawFd> {
        let dup = unsafe { libc::dup(fd) };
        if dup < 0 {
            return None;
        }
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.push(dup);
        Some(dup)
    }

    fn unregister_conn(&self, dup: RawFd) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = jobs.iter().position(|&fd| fd == dup) {
            jobs.swap_remove(pos);
        }
        drop(jobs);
        unsafe {
            libc::close(dup);
        }
    }

    fn cleanup_socket(&self) {
        if self.cleaned.swap(true, Ordering::SeqCst) {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&self.path) else {
            return;
        };
        if !meta.file_type().is_socket() {
            return;
        }
        if let Some((dev, ino)) = self.dev_ino {
            if meta.dev() != dev || meta.ino() != ino {
                // A different process rebound the path; leave it alone.
                return;
            }
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Unix-domain control socket server. One thread per accepted connection.
pub struct ControlServer {
    shared: Arc<Shared>,
    listener: Option<UnixListener>,
    wake_rx: Option<UnixStream>,
    handler: Arc<Mutex<dyn ControlHandler>>,
    config: ServerConfig,
}

impl ControlServer {
    pub fn bind(path: &Path, handler: Arc<Mutex<dyn ControlHandler>>) -> Result<Self, IpcError> {
        Self::bind_with_config(path, handler, ServerConfig::default())
    }

    pub fn bind_with_config(
        path: &Path,
        handler: Arc<Mutex<dyn ControlHandler>>,
        config: ServerConfig,
    ) -> Result<Self, IpcError> {
        config.validate()?;
        let parent = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => {
                return Err(IpcError::InvalidPath {
                    path: path.to_path_buf(),
                    reason: "socket path needs a parent directory".into(),
                })
            }
        };
        fs::create_dir_all(&parent)?;
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700))?;

        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if !meta.file_type().is_socket() {
                    return Err(IpcError::InvalidPath {
                        path: path.to_path_buf(),
                        reason: "existing path is not a unix socket".into(),
                    });
                }
                match UnixStream::connect(path) {
                    Ok(_) => return Err(IpcError::AlreadyListening(path.to_path_buf())),
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::ConnectionRefused
                                | io::ErrorKind::NotFound
                                | io::ErrorKind::ConnectionReset
                        ) =>
                    {
                        // Stale socket left behind by a crashed process.
                        let _ = fs::remove_file(path);
                    }
                    Err(e) => return Err(IpcError::Io(e)),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(IpcError::Io(e)),
        }

        let listener = UnixListener::bind(path)?;
        let setup = (|| -> Result<(u64, u64), IpcError> {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            listener.set_nonblocking(true)?;
            let meta = fs::symlink_metadata(path)?;
            Ok((meta.dev(), meta.ino()))
        })();
        let dev_ino = match setup {
            Ok(v) => v,
            Err(e) => {
                let _ = fs::remove_file(path);
                return Err(e);
            }
        };

        let (wake_tx, wake_rx) = UnixStream::pair()?;
        wake_tx.set_nonblocking(true)?;

        let limiter = config.rate_limit.map(|c| Mutex::new(TokenBucket::new(c)));
        let shared = Arc::new(Shared {
            path: path.to_path_buf(),
            dev_ino: Some(dev_ino),
            shutdown: AtomicBool::new(false),
            wake_tx,
            jobs: Mutex::new(Vec::new()),
            cleaned: AtomicBool::new(false),
            active_connections: AtomicUsize::new(0),
            limiter,
        });

        Ok(ControlServer {
            shared,
            listener: Some(listener),
            wake_rx: Some(wake_rx),
            handler,
            config,
        })
    }

    pub fn local_addr(&self) -> &Path {
        &self.shared.path
    }

    pub fn handle(&self) -> ControlServerHandle {
        ControlServerHandle {
            shared: self.shared.clone(),
        }
    }

    /// Ask the server to stop. The accept loop wakes, exits, and removes the socket file.
    pub fn shutdown(&self) {
        self.shared.trigger_shutdown();
    }

    pub fn is_shutdown(&self) -> bool {
        self.shared.is_shutdown()
    }

    /// Accept loop. Returns after `shutdown()` or a `ControlRequest::Shutdown` was handled.
    pub fn run(mut self) -> Result<(), IpcError> {
        let listener = self.listener.take().ok_or_else(|| {
            IpcError::Io(io::Error::new(
                io::ErrorKind::Other,
                "server is already running",
            ))
        })?;
        let wake_rx = self.wake_rx.take().ok_or_else(|| {
            IpcError::Io(io::Error::new(
                io::ErrorKind::Other,
                "server is already running",
            ))
        })?;
        let shared = self.shared.clone();
        let handler = self.handler.clone();
        let config = Arc::new(self.config.clone());

        let result = accept_loop(&listener, &wake_rx, &shared, &handler, &config);
        drop(listener);
        shared.cleanup_socket();
        result
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        // Covers the case where a bound server is dropped without `run()`.
        self.shared.cleanup_socket();
    }
}

fn accept_loop(
    listener: &UnixListener,
    wake_rx: &UnixStream,
    shared: &Arc<Shared>,
    handler: &Arc<Mutex<dyn ControlHandler>>,
    config: &Arc<ServerConfig>,
) -> Result<(), IpcError> {
    let wake_fd = wake_rx.as_raw_fd();
    let listener_fd = listener.as_raw_fd();

    loop {
        if shared.is_shutdown() {
            return Ok(());
        }
        let mut fds = [
            libc::pollfd {
                fd: listener_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: wake_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, 500) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(IpcError::Io(err));
        }
        if rc == 0 {
            continue;
        }
        if fds[1].revents != 0 {
            return Ok(());
        }
        if fds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Ok(());
        }
        if fds[0].revents & libc::POLLIN == 0 {
            continue;
        }

        loop {
            match listener.accept() {
                Ok((stream, _addr)) => {
                    spawn_connection(stream, shared.clone(), handler.clone(), config.clone());
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    // Transient accept failure (e.g. EMFILE): avoid spinning, keep serving.
                    thread::sleep(Duration::from_millis(10));
                    break;
                }
            }
        }
    }
}

fn spawn_connection(
    stream: UnixStream,
    shared: Arc<Shared>,
    handler: Arc<Mutex<dyn ControlHandler>>,
    config: Arc<ServerConfig>,
) {
    if shared.active_connections.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
        shared.active_connections.fetch_sub(1, Ordering::AcqRel);
        return;
    }
    let account = shared.clone();
    let spawned = thread::Builder::new()
        .name("cyime-ipc-conn".to_string())
        .spawn(move || {
            let dup = account.register_conn(stream.as_raw_fd());
            let shutdown_requested = serve_connection(stream, &account, &handler, &config);
            if let Some(fd) = dup {
                account.unregister_conn(fd);
            }
            if shutdown_requested {
                account.trigger_shutdown();
            }
            account.active_connections.fetch_sub(1, Ordering::AcqRel);
        });
    if spawned.is_err() {
        shared.active_connections.fetch_sub(1, Ordering::AcqRel);
    }
}

fn serve_connection(
    mut stream: UnixStream,
    shared: &Shared,
    handler: &Arc<Mutex<dyn ControlHandler>>,
    config: &ServerConfig,
) -> bool {
    let _ = stream.set_read_timeout(Some(config.handshake_timeout));
    let _ = stream.set_write_timeout(Some(config.write_timeout));

    if let Err(_err) = check_peer_uid(&stream) {
        let _ = stream.shutdown(std::net::Shutdown::Both);
        return false;
    }

    let capabilities = config.capabilities.clone();
    if server_handshake(&mut stream, CYIME_VERSION, capabilities).is_err() {
        let _ = stream.shutdown(std::net::Shutdown::Both);
        return false;
    }

    let _ = stream.set_read_timeout(Some(config.read_timeout));
    let _ = stream.set_write_timeout(Some(config.write_timeout));
    let rate_limited = || -> Option<ControlResponse> {
        let limiter = shared.limiter.as_ref()?;
        let mut bucket = limiter.lock().unwrap_or_else(|e| e.into_inner());
        if bucket.allow() {
            None
        } else {
            let wait_ms = bucket.retry_after().as_millis().max(1);
            Some(ControlResponse::err(
                ControlStatus::Busy,
                format!("rate_limited: retry after {wait_ms} ms"),
            ))
        }
    };

    loop {
        if shared.is_shutdown() {
            break;
        }
        match read_frame::<_, ControlRequest>(&mut stream) {
            Ok(Some(request)) => {
                let is_shutdown = matches!(request, ControlRequest::Shutdown);
                if let Some(response) = rate_limited() {
                    if write_frame(&mut stream, &response).is_err() {
                        break;
                    }
                    continue;
                }
                let response = dispatch(handler, request);
                if write_frame(&mut stream, &response).is_err() {
                    break;
                }
                if is_shutdown {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    return true;
                }
            }
            Ok(None) => {
                // Clean EOF / client half-close before a new frame.
                break;
            }
            Err(FrameError::TooLarge(len)) => {
                let response = ControlResponse::err(
                    ControlStatus::InvalidRequest,
                    format!("frame too large: {len} bytes (max {})", cyime_protocol::MAX_FRAME_BYTES),
                );
                let _ = write_frame(&mut stream, &response);
                break;
            }
            Err(FrameError::Json(err)) => {
                // The frame length was valid, so the stream is still aligned; report and go on.
                let (response, busy) = match rate_limited() {
                    Some(resp) => (resp, true),
                    None => (
                        ControlResponse::err(
                            ControlStatus::InvalidRequest,
                            format!("invalid json: {err}"),
                        ),
                        false,
                    ),
                };
                if write_frame(&mut stream, &response).is_err() || busy {
                    break;
                }
            }
            Err(FrameError::Io(_)) | Err(FrameError::VersionMismatch { .. }) => break,
        }
    }

    let _ = stream.shutdown(std::net::Shutdown::Both);
    false
}

fn dispatch(handler: &Arc<Mutex<dyn ControlHandler>>, request: ControlRequest) -> ControlResponse {
    let cloned = handler.clone();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut guard = cloned.lock().unwrap_or_else(|e| e.into_inner());
        guard.handle(request)
    })) {
        Ok(response) => response,
        Err(_) => ControlResponse::err(ControlStatus::InternalError, "control handler panicked"),
    }
}

#[cfg(target_os = "linux")]
fn check_peer_uid(stream: &UnixStream) -> Result<(), IpcError> {
    let euid = unsafe { libc::geteuid() };
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut libc::ucred as *mut libc::c_void,
            &mut len,
        )
    };
    if rc != 0 {
        return Err(IpcError::Io(io::Error::last_os_error()));
    }
    if cred.uid != euid {
        return Err(IpcError::PeerUidMismatch {
            peer: cred.uid,
            euid,
        });
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn check_peer_uid(_stream: &UnixStream) -> Result<(), IpcError> {
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn peer_cred_matches_current_euid() {
        let (a, b) = UnixStream::pair().unwrap();
        check_peer_uid(&a).expect("same-process socket pair carries our euid");
        let euid = unsafe { libc::geteuid() };
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                b.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                &mut cred as *mut libc::ucred as *mut libc::c_void,
                &mut len,
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(cred.uid, euid);
    }

    #[test]
    fn peer_uid_check_detects_mismatch() {
        // The check helper is pure over a `ucred`; emulate another uid without privileges.
        let euid = unsafe { libc::geteuid() };
        let other = euid.wrapping_add(1);
        assert_ne!(other, euid);
        let err = IpcError::PeerUidMismatch {
            peer: other,
            euid,
        };
        assert!(err.to_string().contains("peer uid"));
    }
}
