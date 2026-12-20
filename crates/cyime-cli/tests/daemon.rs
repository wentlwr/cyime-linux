//! Integration tests for the cyime daemon and CLI (offline, no display/network).

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cyime_cli::EngineHost;
use cyime_ipc::{ControlClient, ControlHandler, ControlServer};
use cyime_protocol::*;
use serde_json::{json, Value};

fn bind_in_process(paths: XdgPaths) -> (ControlClient, std::sync::Arc<std::sync::atomic::AtomicBool>, thread::JoinHandle<()>) {
    let socket = paths.control_socket();
    let host = EngineHost::new_fixture_speech(paths, true);
    let shutdown = host.shutdown_flag();
    let handler: Arc<Mutex<dyn ControlHandler>> = Arc::new(Mutex::new(host));
    let server = ControlServer::bind(&socket, handler).expect("bind control server");
    let handle = server.handle();
    let join = thread::spawn(move || {
        let _ = server.run();
    });
    // Wait until the socket answers.
    let deadline = Instant::now() + Duration::from_secs(5);
    let client = loop {
        match ControlClient::connect(&socket) {
            Ok(c) => break c,
            Err(e) => {
                if Instant::now() > deadline {
                    panic!("server did not come up: {e}");
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let _ = handle;
    (client, shutdown, join)
}

fn ok_payload(client: &mut ControlClient, req: ControlRequest) -> ControlSuccess {
    match client.request(req).expect("io") {
        ControlResponse::Ok { payload } => payload,
        ControlResponse::Err(e) => panic!("control error: {:?} {}", e.code, e.message),
    }
}

#[test]
fn control_plane_engine_backup_dictation() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = XdgPaths::under(tmp.path());
    paths.ensure_dirs().unwrap();
    let (mut client, _shutdown, join) = bind_in_process(paths.clone());

    // Ping
    match ok_payload(&mut client, ControlRequest::Ping) {
        ControlSuccess::Pong { version, protocol_version, .. } => {
            assert_eq!(version, env!("CARGO_PKG_VERSION"));
            assert_eq!(protocol_version, PROTOCOL_VERSION);
        }
        other => panic!("unexpected ping reply: {other:?}"),
    }

    // SendCommand: key "n" accepted and snapshot updated
    let snapshot = match ok_payload(&mut client, ControlRequest::GetSnapshot) {
        ControlSuccess::Snapshot(s) => s,
        other => panic!("unexpected snapshot reply: {other:?}"),
    };
    let envelope: CommandEnvelope = serde_json::from_value(json!({
        "revision": snapshot.revision,
        "command": {"type": "key", "code": "n", "mods": []}
    }))
    .expect("envelope json");
    let reply = match ok_payload(&mut client, ControlRequest::SendCommand { envelope }) {
        ControlSuccess::Reply(reply) => reply,
        other => panic!("unexpected reply: {other:?}"),
    };
    assert!(reply.accepted, "key command should be accepted");
    assert!(reply.snapshot.revision > snapshot.revision);
    let after = match ok_payload(&mut client, ControlRequest::GetSnapshot) {
        ControlSuccess::Snapshot(s) => s,
        other => panic!("unexpected snapshot reply: {other:?}"),
    };
    assert_eq!(after.input_code, "n");
    assert!(after.revision > snapshot.revision);

    // Backup create + verify
    let backup_path = tmp.path().join("backup.zip");
    let report = match ok_payload(&mut client, ControlRequest::BackupCreate { scope: BackupScope::Settings, dest: Some(backup_path.display().to_string()) }) {
        ControlSuccess::Backup(r) => r,
        other => panic!("unexpected backup reply: {other:?}"),
    };
    assert!(backup_path.is_file(), "backup file should exist: {}", report.archive_path);
    match ok_payload(&mut client, ControlRequest::BackupVerify { path: backup_path.display().to_string() }) {
        ControlSuccess::Verify(v) => assert!(v.ok, "backup verify problems: {:?}", v.problems),
        other => panic!("unexpected verify reply: {other:?}"),
    }

    // Dictation with the fixture backend
    let sid = match ok_payload(&mut client, ControlRequest::DictationStart { mode: SpeechMode::Dictation, language: None }) {
        ControlSuccess::DictationStarted(r) => r.session_id,
        other => panic!("unexpected dictation start reply: {other:?}"),
    };
    let pcm = cyime_protocol::speech::encode_pcm(&vec![1200i16; 16000]);
    let ev = ok_payload(&mut client, ControlRequest::DictationChunk { session_id: sid, pcm_s16le_b64: pcm });
    assert!(matches!(ev, ControlSuccess::DictationEvents { .. }));
    {
        // Simulate the stop reply being lost (e.g. the caller times out while the model is still
        // finalizing): send stop on a throwaway connection and close it without reading.
        use std::os::unix::net::UnixStream;
        let mut raw = UnixStream::connect(paths.control_socket()).expect("raw control connect");
        let hello = Hello::new("lost-stop-reply-test", CYIME_VERSION, Vec::<String>::new());
        client_handshake(&mut raw, &hello).expect("raw control handshake");
        write_frame(&mut raw, &ControlRequest::DictationStop { session_id: sid }).expect("raw stop");
        drop(raw);
    }
    let mut events: Vec<SpeechEvent> = Vec::new();
    for _ in 0..20 {
        if events.iter().any(|e| matches!(e, SpeechEvent::Final { .. })) {
            break;
        }
        if let ControlSuccess::DictationEvents { events: more } = ok_payload(&mut client, ControlRequest::DictationPoll { session_id: sid }) {
            events.extend(more);
        }
        thread::sleep(Duration::from_millis(20));
    }
    let final_text = events.iter().rev().find_map(|e| match e {
        SpeechEvent::Final { text, .. } => Some(text.clone()),
        _ => None,
    });
    assert!(final_text.is_some(), "fixture dictation should produce Final, got {events:?}");
    let last = ok_payload(&mut client, ControlRequest::DictationPoll { session_id: sid });
    match last {
        ControlSuccess::DictationEvents { events } => assert!(events.is_empty(), "poll drains the event queue"),
        other => panic!("unexpected poll reply: {other:?}"),
    }

    // Shutdown
    match ok_payload(&mut client, ControlRequest::Shutdown) {
        ControlSuccess::Ack => {}
        other => panic!("unexpected shutdown reply: {other:?}"),
    }
    drop(client);
    join.join().expect("server thread joins");
    let _ = std::fs::remove_file(paths.control_socket());
}

#[test]
fn dictation_start_recovers_from_abandoned_active_session() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = XdgPaths::under(tmp.path());
    paths.ensure_dirs().unwrap();
    let (mut client, _shutdown, join) = bind_in_process(paths.clone());

    let first = match ok_payload(&mut client, ControlRequest::DictationStart { mode: SpeechMode::Dictation, language: None }) {
        ControlSuccess::DictationStarted(r) => r.session_id,
        other => panic!("unexpected dictation start reply: {other:?}"),
    };
    let pcm = cyime_protocol::speech::encode_pcm(&vec![1200i16; 16000]);
    let first_events = match ok_payload(&mut client, ControlRequest::DictationChunk { session_id: first, pcm_s16le_b64: pcm.clone() }) {
        ControlSuccess::DictationEvents { events } => events,
        other => panic!("unexpected chunk reply: {other:?}"),
    };
    assert!(
        !first_events.iter().any(|e| matches!(e, SpeechEvent::Error { .. })),
        "first session should start cleanly: {first_events:?}"
    );

    // Abandon the first session without stop/cancel (e.g. the client that owned it timed out).
    let second = match ok_payload(&mut client, ControlRequest::DictationStart { mode: SpeechMode::Dictation, language: None }) {
        ControlSuccess::DictationStarted(r) => r.session_id,
        other => panic!("unexpected dictation start reply: {other:?}"),
    };
    assert_ne!(second, first);
    match ok_payload(&mut client, ControlRequest::DictationPoll { session_id: first }) {
        ControlSuccess::DictationEvents { events } => assert!(
            events.iter().any(|e| matches!(
                e,
                SpeechEvent::SessionState { session_id, state: SpeechSessionState::Cancelled } if *session_id == first
            )),
            "abandoned session should be cancelled, got {events:?}"
        ),
        other => panic!("unexpected poll reply: {other:?}"),
    }

    let second_events = match ok_payload(&mut client, ControlRequest::DictationChunk { session_id: second, pcm_s16le_b64: pcm }) {
        ControlSuccess::DictationEvents { events } => events,
        other => panic!("unexpected chunk reply: {other:?}"),
    };
    assert!(
        !second_events.iter().any(|e| matches!(e, SpeechEvent::Error { .. })),
        "new session should not inherit session_active error: {second_events:?}"
    );

    let stop_events = match ok_payload(&mut client, ControlRequest::DictationStop { session_id: second }) {
        ControlSuccess::DictationEvents { events } => events,
        other => panic!("unexpected stop reply: {other:?}"),
    };
    let mut events = second_events;
    events.extend(stop_events);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !events.iter().any(|e| matches!(e, SpeechEvent::Final { .. })) && Instant::now() < deadline {
        if let ControlSuccess::DictationEvents { events: more } = ok_payload(&mut client, ControlRequest::DictationPoll { session_id: second }) {
            events.extend(more);
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        events.iter().any(|e| matches!(e, SpeechEvent::Final { .. })),
        "new session should finish after preempting abandoned one, got {events:?}"
    );

    let _ = ok_payload(&mut client, ControlRequest::Shutdown);
    drop(client);
    join.join().expect("server thread joins");
    let _ = std::fs::remove_file(paths.control_socket());
}

fn run_cli(home: &std::path::Path, socket: &std::path::Path, args: &[&str]) -> (bool, Value, String) {
    let bin = env!("CARGO_BIN_EXE_cyime");
    let mut full = vec!["--json", "--socket", socket.to_str().unwrap()];
    full.extend_from_slice(args);
    let out = Command::new(bin)
        .args(&full)
        .env("CYIME_HOME", home)
        .env("CYIME_OFFLINE", "1")
        .output()
        .expect("run cyime");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let value = serde_json::from_str::<Value>(&stdout).unwrap_or(Value::Null);
    (out.status.success(), value, stdout)
}

#[test]
fn cli_daemon_end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let socket = home.join("control.sock");
    let bin = env!("CARGO_BIN_EXE_cyime");
    let mut child = Command::new(bin)
        .args(["daemon", "--foreground", "--offline", "--socket", socket.to_str().unwrap()])
        .env("CYIME_HOME", home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");

    // Wait for ping.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut ready = false;
    while Instant::now() < deadline {
        let (ok, value, _) = run_cli(home, &socket, &["ping"]);
        if ok && value["version"].is_string() {
            ready = true;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert!(ready, "daemon did not answer ping");

    // status
    let (ok, status, _) = run_cli(home, &socket, &["status"]);
    assert!(ok);
    assert_eq!(status["running"], true);
    assert_eq!(status["schema"], "rime_ice");

    // config get/set roundtrip
    let (ok, set, _) = run_cli(home, &socket, &["config", "set", "page_size", "4"]);
    assert!(ok, "config set failed: {set}");
    assert_eq!(set["path"], "page_size");
    assert_eq!(set["value"], 4);
    let (ok, got, _) = run_cli(home, &socket, &["config", "get", "page_size"]);
    assert!(ok);
    assert_eq!(got, 4);
    let (ok, full, _) = run_cli(home, &socket, &["config", "get"]);
    assert!(ok);
    assert_eq!(full["page_size"], 4);
    assert!(full.get("keymap").is_some());

    // schema list/set
    let (ok, list, _) = run_cli(home, &socket, &["schema", "list"]);
    assert!(ok, "schema list failed: {list}");
    let schemas = list["schemas"].as_array().expect("schemas array").clone();
    assert!(!schemas.is_empty());
    let current = list["active"].as_str().unwrap_or("rime_ice").to_string();
    let other = schemas.iter().find_map(|s| s["id"].as_str().filter(|id| *id != current).map(|s| s.to_string()));
    if let Some(id) = other {
        let (ok, set, _) = run_cli(home, &socket, &["schema", "set", &id]);
        assert!(ok, "schema set failed: {set}");
        assert_eq!(set["active"], id.as_str());
        let (_, list2, _) = run_cli(home, &socket, &["schema", "list"]);
        assert_eq!(list2["active"], id.as_str());
    }

    // backup create --full + verify
    let backup = home.join("test-backup.zip");
    let (ok, created, _) = run_cli(home, &socket, &["backup", "create", "--full", backup.to_str().unwrap()]);
    assert!(ok, "backup create failed: {created}");
    assert!(backup.is_file());
    let (ok, verified, _) = run_cli(home, &socket, &["backup", "verify", backup.to_str().unwrap()]);
    assert!(ok, "backup verify failed: {verified}");
    assert_eq!(verified["ok"], true);

    // dictation through the daemon control plane (fixture backend)
    let (ok, dictated, _) = run_cli(home, &socket, &["dictate", "--seconds", "1"]);
    assert!(ok, "dictate failed: {dictated}");
    assert!(dictated["session_id"].is_number());
    assert!(!dictated["events"].as_array().unwrap().is_empty(), "dictation events expected");

    // stats
    let (ok, stats, _) = run_cli(home, &socket, &["stats"]);
    assert!(ok);
    assert!(stats["uptime_ms"].as_u64().is_some());
    assert!(stats.get("plugin_invocations").is_none(), "plugin_invocations was removed from stats: {stats}");

    // diagnostics / audit / models (offline, local)
    let (ok, diag, _) = run_cli(home, &socket, &["diagnose"]);
    assert!(ok, "diagnose failed: {diag}");
    assert_eq!(diag["daemon"]["running"], true);
    let (ok, models, _) = run_cli(home, &socket, &["models", "list"]);
    assert!(ok, "models list failed: {models}");
    assert!(!models.as_array().unwrap().is_empty());
    let (ok, audit, _) = run_cli(home, &socket, &["audit"]);
    assert!(ok);
    let migrated = audit["migrated"].as_array().expect("migrated crates array");
    assert!(!migrated.iter().any(|c| c == "clipboard" || c == "plugin-host"), "removed crates listed: {migrated:?}");
    assert!(audit.get("excluded_capabilities").is_none());

    // graceful shutdown via SIGTERM
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait().unwrap() {
            Some(s) => break s,
            None => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    panic!("daemon did not exit after SIGTERM");
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    };
    assert!(status.success(), "daemon exit status: {status:?}");
    assert!(!socket.exists(), "socket should be removed on graceful exit");
    let _: PathBuf = socket;
    let _ = tmp;
}
