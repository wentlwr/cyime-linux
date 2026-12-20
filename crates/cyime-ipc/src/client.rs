use crate::error::IpcError;
use cyime_protocol::{
    client_handshake, read_frame, write_frame, ControlRequest, ControlResponse, ControlSuccess,
    FrameError, Hello, DEFAULT_RPC_TIMEOUT, CYIME_VERSION,
};
use std::io;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

const CLIENT_COMPONENT: &str = "cyime-ipc-client";

/// Client for the daemon control socket. Performs the Hello/Welcome handshake on connect.
/// After a transport failure the underlying stream is dropped and the next request transparently
/// reconnects (and re-handshakes).
pub struct ControlClient {
    path: PathBuf,
    stream: Option<UnixStream>,
    hello: Hello,
}

impl ControlClient {
    pub fn connect(path: &Path) -> Result<Self, IpcError> {
        let hello = Hello::new(CLIENT_COMPONENT, CYIME_VERSION, ["control".to_string()]);
        let mut stream = UnixStream::connect(path)?;
        configure_timeouts(&stream, DEFAULT_RPC_TIMEOUT);
        client_handshake(&mut stream, &hello)?;
        Ok(ControlClient {
            path: path.to_path_buf(),
            stream: Some(stream),
            hello,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// True if a live handshaken stream is currently held (it may still have been closed by the
    /// peer; the next request would then reconnect).
    pub fn is_connected(&self) -> bool {
        self.stream.is_some()
    }

    pub fn request(&mut self, req: ControlRequest) -> Result<ControlResponse, IpcError> {
        self.request_timeout(req, DEFAULT_RPC_TIMEOUT)
    }

    /// Send a request and wait at most `timeout` for its response. On timeout the connection is
    /// dropped (the late response would desynchronize the stream); the next request reconnects.
    pub fn request_timeout(
        &mut self,
        req: ControlRequest,
        timeout: Duration,
    ) -> Result<ControlResponse, IpcError> {
        if timeout.is_zero() {
            return Err(IpcError::Timeout(timeout));
        }
        if let Some(stream) = &self.stream {
            if peer_closed(stream) {
                // The server closed an idle connection (timeout or restart); don't send on a
                // dead socket, reconnect and handshake instead.
                self.stream = None;
            }
        }
        if self.stream.is_none() {
            self.reconnect()?;
        }
        match self.exchange(&req, timeout) {
            Ok(response) => Ok(response),
            Err(err) => {
                if err.is_transport_failure() {
                    self.stream = None;
                }
                Err(err)
            }
        }
    }

    /// Send `Ping` and unwrap the `Pong` payload.
    pub fn ping(&mut self) -> Result<ControlSuccess, IpcError> {
        match self.request(ControlRequest::Ping)? {
            ControlResponse::Ok { payload } => Ok(payload),
            ControlResponse::Err(err) => Err(IpcError::Remote {
                code: err.code,
                message: err.message,
            }),
        }
    }

    fn reconnect(&mut self) -> Result<(), IpcError> {
        let mut stream = UnixStream::connect(&self.path)?;
        configure_timeouts(&stream, DEFAULT_RPC_TIMEOUT);
        client_handshake(&mut stream, &self.hello)?;
        self.stream = Some(stream);
        Ok(())
    }

    fn exchange(
        &mut self,
        req: &ControlRequest,
        timeout: Duration,
    ) -> Result<ControlResponse, IpcError> {
        let stream = self.stream.as_mut().ok_or(IpcError::Closed)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let result = (|| -> Result<ControlResponse, IpcError> {
            write_frame(stream, req).map_err(|e| map_frame_error(e, timeout))?;
            match read_frame::<_, ControlResponse>(stream).map_err(|e| map_frame_error(e, timeout))?
            {
                Some(response) => Ok(response),
                None => Err(IpcError::Closed),
            }
        })();
        // Restore defaults so later calls (e.g. a fresh request on a reused stream) are not
        // constrained by a short per-request timeout.
        configure_timeouts(stream, DEFAULT_RPC_TIMEOUT);
        result
    }
}

/// Non-blocking peek: true when the peer has closed/reset the socket and no data is pending.
fn peer_closed(stream: &UnixStream) -> bool {
    loop {
        let mut byte = 0u8;
        let rc = unsafe {
            libc::recv(
                stream.as_raw_fd(),
                &mut byte as *mut u8 as *mut libc::c_void,
                1,
                libc::MSG_PEEK | libc::MSG_DONTWAIT,
            )
        };
        if rc > 0 {
            return false;
        }
        if rc == 0 {
            return true;
        }
        let err = io::Error::last_os_error();
        match err.kind() {
            io::ErrorKind::WouldBlock => return false,
            io::ErrorKind::Interrupted => continue,
            _ => return true,
        }
    }
}

fn configure_timeouts(stream: &UnixStream, timeout: Duration) {
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
}

fn map_frame_error(err: FrameError, timeout: Duration) -> IpcError {
    match err {
        FrameError::Io(io_err) => match io_err.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => IpcError::Timeout(timeout),
            io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionAborted => IpcError::Closed,
            _ => IpcError::Io(io_err),
        },
        FrameError::VersionMismatch { peer, local } => IpcError::Rejected(format!(
            "protocol version mismatch: peer={peer} local={local}"
        )),
        other => IpcError::Frame(other),
    }
}
