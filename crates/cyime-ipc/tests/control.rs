use cyime_ipc::{ControlClient, ControlHandler, ControlServer, IpcError, RateLimitConfig, ServerConfig};
use cyime_protocol::{
    client_handshake, read_frame, write_frame, CapabilityReport, ControlRequest, ControlResponse,
    ControlStatus, ControlSuccess, Hello, CYIME_VERSION, PROTOCOL_VERSION,
};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

struct TestHandler {
    pings: Arc<AtomicUsize>,
    delay: Duration,
}

impl TestHandler {
    fn new() -> Self {
        TestHandler {
            pings: Arc::new(AtomicUsize::new(0)),
            delay: Duration::ZERO,
        }
    }

    fn with_delay(delay: Duration) -> Self {
        TestHandler {
            pings: Arc::new(AtomicUsize::new(0)),
            delay,
        }
    }
}

impl ControlHandler for TestHandler {
    fn handle(&mut self, request: ControlRequest) -> ControlResponse {
        match request {
            ControlRequest::Ping => {
                if !self.delay.is_zero() {
                    thread::sleep(self.delay);
                }
                let n = self.pings.fetch_add(1, Ordering::SeqCst) + 1;
                ControlResponse::ok(ControlSuccess::Pong {
                    version: CYIME_VERSION.to_string(),
                    protocol_version: PROTOCOL_VERSION,
                    rime_ready: true,
                    uptime_ms: n as u64,
                })
            }
            ControlRequest::GetCapabilities => {
                ControlResponse::ok(ControlSuccess::Capabilities(CapabilityReport::default()))
            }
            ControlRequest::Shutdown => ControlResponse::ok(ControlSuccess::Ack),
            _ => ControlResponse::err(ControlStatus::Unsupported, "unsupported in tests"),
        }
    }
}

struct TempDir {
    root: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "cyime-ipc-test-{}-{}",
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        TempDir { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct RunningServer {
    addr: PathBuf,
    handle: cyime_ipc::ControlServerHandle,
    join: Option<thread::JoinHandle<Result<(), IpcError>>>,
}

impl RunningServer {
    fn shutdown_and_join(mut self) {
        self.handle.shutdown();
        if let Some(join) = self.join.take() {
            join.join().expect("server thread panicked").expect("server run failed");
        }
    }
}

fn start_server_with(dir: &TempDir, config: ServerConfig, handler: TestHandler) -> RunningServer {
    let sock = dir.path().join("run/control.sock");
    let server = ControlServer::bind_with_config(&sock, Arc::new(Mutex::new(handler)), config)
        .expect("bind");
    let addr = server.local_addr().to_path_buf();
    assert_eq!(addr, sock);
    let handle = server.handle();
    let join = thread::spawn(move || server.run());
    RunningServer {
        addr,
        handle,
        join: Some(join),
    }
}

fn start_server(dir: &TempDir, handler: TestHandler) -> RunningServer {
    start_server_with(dir, ServerConfig::default(), handler)
}

fn raw_handshake(path: &Path) -> UnixStream {
    let mut stream = UnixStream::connect(path).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let hello = Hello::new("test-client", CYIME_VERSION, ["control".to_string()]);
    client_handshake(&mut stream, &hello).expect("client handshake");
    stream
}

fn write_raw_json(stream: &mut UnixStream, payload: &[u8]) {
    let len = payload.len() as u32;
    stream.write_all(&len.to_be_bytes()).unwrap();
    stream.write_all(payload).unwrap();
    stream.flush().unwrap();
}

fn read_response(stream: &mut UnixStream) -> ControlResponse {
    read_frame::<_, ControlResponse>(stream)
        .expect("frame")
        .expect("response frame")
}

fn wait_for_removal(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while path.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!path.exists(), "socket file was not removed: {}", path.display());
}

#[test]
fn bind_sets_permissions_and_rejects_second_server() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::new());
    assert_eq!(fs::metadata(&running.addr).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(
        fs::metadata(running.addr.parent().unwrap()).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let second = ControlServer::bind(
        &running.addr,
        Arc::new(Mutex::new(TestHandler::new())),
    );
    assert!(matches!(second, Err(IpcError::AlreadyListening(_))));

    let mut client = ControlClient::connect(&running.addr).unwrap();
    assert!(client.ping().is_ok());
    client.request(ControlRequest::Shutdown).unwrap();
    wait_for_removal(&running.addr);
    running.join.unwrap().join().unwrap().unwrap();
}

#[test]
fn stale_socket_is_replaced() {
    let dir = TempDir::new();
    let run_dir = dir.path().join("run");
    fs::create_dir_all(&run_dir).unwrap();
    let sock = run_dir.join("control.sock");
    {
        let stale = UnixListener::bind(&sock).unwrap();
        drop(stale);
    }
    assert!(sock.exists(), "stale socket file should remain after drop");
    let running = start_server(&dir, TestHandler::new());
    let mut client = ControlClient::connect(&running.addr).unwrap();
    assert!(client.ping().is_ok());
    running.shutdown_and_join();
    assert!(!sock.exists());
}

#[test]
fn concurrent_clients_are_served() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::new());
    let addr = running.addr.clone();

    let mut threads = Vec::new();
    for _ in 0..4 {
        let addr = addr.clone();
        threads.push(thread::spawn(move || {
            let mut client = ControlClient::connect(&addr).unwrap();
            for _ in 0..15 {
                match client.request(ControlRequest::Ping).unwrap() {
                    ControlResponse::Ok {
                        payload: ControlSuccess::Pong { .. },
                    } => {}
                    other => panic!("unexpected response: {other:?}"),
                }
            }
            for _ in 0..5 {
                match client.request(ControlRequest::GetCapabilities).unwrap() {
                    ControlResponse::Ok {
                        payload: ControlSuccess::Capabilities(_),
                    } => {}
                    other => panic!("unexpected response: {other:?}"),
                }
            }
        }));
    }
    for t in threads {
        t.join().unwrap();
    }

    let mut client = ControlClient::connect(&addr).unwrap();
    let pong = client.ping().unwrap();
    match pong {
        ControlSuccess::Pong { uptime_ms, .. } => assert_eq!(uptime_ms, 61),
        other => panic!("unexpected ping payload: {other:?}"),
    }
    running.shutdown_and_join();
}

#[test]
fn rate_limit_busy_keeps_connection_and_recovers() {
    let dir = TempDir::new();
    let config = ServerConfig {
        rate_limit: Some(RateLimitConfig {
            rate_per_sec: 20.0,
            burst: 2.0,
        }),
        ..ServerConfig::default()
    };
    let running = start_server_with(&dir, config, TestHandler::new());
    let mut client = ControlClient::connect(&running.addr).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            client.request(ControlRequest::Ping).unwrap(),
            ControlResponse::Ok { .. }
        ));
    }
    let limited = client.request(ControlRequest::Ping).unwrap();
    match limited {
        ControlResponse::Err(err) => {
            assert_eq!(err.code, ControlStatus::Busy);
            assert!(err.message.contains("rate_limited"), "message: {}", err.message);
        }
        other => panic!("expected rate limit error, got {other:?}"),
    }
    // Same connection stays alive; wait for tokens to refill.
    thread::sleep(Duration::from_millis(150));
    match client.request(ControlRequest::Ping).unwrap() {
        ControlResponse::Ok {
            payload: ControlSuccess::Pong { .. },
        } => {}
        other => panic!("expected pong after refill, got {other:?}"),
    }
    running.shutdown_and_join();
}

#[test]
fn default_rate_limit_values() {
    let limit = RateLimitConfig::default();
    assert_eq!(limit.rate_per_sec, 200.0);
    assert_eq!(limit.burst, 400.0);
}

#[test]
fn oversized_frame_is_rejected_without_killing_server() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::new());
    let mut raw = raw_handshake(&running.addr);

    raw.write_all(&u32::MAX.to_be_bytes()).unwrap();
    raw.write_all(b"xxxx").unwrap();
    raw.flush().unwrap();
    match read_response(&mut raw) {
        ControlResponse::Err(err) => {
            assert_eq!(err.code, ControlStatus::InvalidRequest);
            assert!(err.message.contains("too large"), "message: {}", err.message);
        }
        other => panic!("expected invalid request, got {other:?}"),
    }
    // The server closed this connection after the oversized frame.
    let tail = read_frame::<_, ControlResponse>(&mut raw);
    assert!(
        matches!(tail, Ok(None) | Err(cyime_protocol::FrameError::Io(_))),
        "connection should be closed after oversized frame, got {tail:?}"
    );

    // Garbage before the handshake is also rejected without a crash.
    let mut garbage = UnixStream::connect(&running.addr).unwrap();
    garbage.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    garbage.write_all(&u32::MAX.to_be_bytes()).unwrap();
    garbage.flush().unwrap();
    let _ = read_frame::<_, cyime_protocol::Welcome>(&mut garbage);

    let mut client = ControlClient::connect(&running.addr).unwrap();
    assert!(client.ping().is_ok());
    running.shutdown_and_join();
}

#[test]
fn invalid_json_gets_error_and_connection_stays_aligned() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::new());
    let mut raw = raw_handshake(&running.addr);

    write_raw_json(&mut raw, b"{not valid json}");
    match read_response(&mut raw) {
        ControlResponse::Err(err) => {
            assert_eq!(err.code, ControlStatus::InvalidRequest);
            assert!(err.message.contains("invalid json"), "message: {}", err.message);
        }
        other => panic!("expected invalid request, got {other:?}"),
    }

    // Wrong-shape JSON deserializes into a frame but not into ControlRequest.
    write_raw_json(&mut raw, br#"{"totally_unknown":1}"#);
    match read_response(&mut raw) {
        ControlResponse::Err(err) => assert_eq!(err.code, ControlStatus::InvalidRequest),
        other => panic!("expected invalid request, got {other:?}"),
    }

    write_frame(&mut raw, &ControlRequest::Ping).unwrap();
    match read_response(&mut raw) {
        ControlResponse::Ok {
            payload: ControlSuccess::Pong { .. },
        } => {}
        other => panic!("expected pong on aligned connection, got {other:?}"),
    }
    running.shutdown_and_join();
}

#[test]
fn client_crash_mid_frame_and_half_close_are_survived() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::new());

    // Partial frame then abrupt close.
    {
        let mut raw = raw_handshake(&running.addr);
        raw.write_all(&1000u32.to_be_bytes()).unwrap();
        raw.write_all(b"partial").unwrap();
        raw.flush().unwrap();
        drop(raw);
    }
    // Partial handshake then abrupt close.
    {
        let mut raw = UnixStream::connect(&running.addr).unwrap();
        raw.write_all(&[0, 0, 0, 50, b'{']).unwrap();
        drop(raw);
    }
    // Clean half-close after handshake.
    {
        let raw = raw_handshake(&running.addr);
        raw.shutdown(std::net::Shutdown::Write).unwrap();
        thread::sleep(Duration::from_millis(30));
    }
    // Client that died before reading its response.
    {
        let mut raw = raw_handshake(&running.addr);
        write_frame(&mut raw, &ControlRequest::Ping).unwrap();
        drop(raw);
    }
    thread::sleep(Duration::from_millis(50));

    let mut client = ControlClient::connect(&running.addr).unwrap();
    assert!(client.ping().is_ok());
    running.shutdown_and_join();
}

#[test]
fn shutdown_request_cleans_up_socket() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::new());
    let addr = running.addr.clone();
    let mut client = ControlClient::connect(&addr).unwrap();
    let response = client.request(ControlRequest::Shutdown).unwrap();
    assert!(matches!(
        response,
        ControlResponse::Ok {
            payload: ControlSuccess::Ack
        }
    ));
    wait_for_removal(&addr);
    running.join.unwrap().join().unwrap().unwrap();
    assert!(running.handle.local_addr() == addr);
    // No listener remains: connecting now fails.
    assert!(ControlClient::connect(&addr).is_err());
}

#[test]
fn handle_shutdown_stops_server_and_cleans_socket() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::new());
    let mut client = ControlClient::connect(&running.addr).unwrap();
    assert!(client.ping().is_ok());
    let addr = running.addr.clone();
    running.handle.shutdown();
    wait_for_removal(&addr);
    running.join.unwrap().join().unwrap().unwrap();
    // Idle connection was woken and closed by shutdown.
    assert!(client.request(ControlRequest::Ping).is_err());
}

#[test]
fn slow_handler_causes_client_timeout_then_reconnect_succeeds() {
    let dir = TempDir::new();
    let running = start_server(&dir, TestHandler::with_delay(Duration::from_millis(300)));
    let mut client = ControlClient::connect(&running.addr).unwrap();

    let started = Instant::now();
    let err = client
        .request_timeout(ControlRequest::Ping, Duration::from_millis(60))
        .expect_err("slow handler must time out");
    assert!(matches!(err, IpcError::Timeout(_)), "err: {err:?}");
    assert!(started.elapsed() < Duration::from_millis(290));

    // The client drops the desynchronized stream and reconnects on the next request. The slow
    // handler still owns the mutex briefly, so give the retry enough time.
    let pong = client
        .request_timeout(ControlRequest::Ping, Duration::from_secs(3))
        .expect("second request should succeed after reconnect");
    assert!(matches!(
        pong,
        ControlResponse::Ok {
            payload: ControlSuccess::Pong { .. }
        }
    ));
    running.shutdown_and_join();
}

#[test]
fn client_survives_idle_server_close() {
    let dir = TempDir::new();
    let config = ServerConfig {
        read_timeout: Duration::from_millis(120),
        ..ServerConfig::default()
    };
    let running = start_server_with(&dir, config, TestHandler::new());
    let mut client = ControlClient::connect(&running.addr).unwrap();
    assert!(client.ping().is_ok());
    thread::sleep(Duration::from_millis(300));
    // Server closed the idle connection; the client retries on a fresh one.
    assert!(client.ping().is_ok());
    running.shutdown_and_join();
}
