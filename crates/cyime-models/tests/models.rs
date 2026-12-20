use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use cyime_models::{
    sha256_hex, Downloader, HttpDownloader, InstallReport, LocalFileDownloader, ModelCatalog,
    ModelCategory, ModelError, ModelManager, ModelState,
};
use cyime_protocol::XdgPaths;
use sha2::{Digest, Sha256};

fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner())
}

fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn temp_paths() -> (tempfile::TempDir, XdgPaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = XdgPaths::under(tmp.path().to_path_buf());
    (tmp, paths)
}

// ---------------------------------------------------------------------------------------
// Minimal local HTTP server
// ---------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct TestRequest {
    path: String,
    range: Option<String>,
}

type Handler = Arc<dyn Fn(&TestRequest, &mut TcpStream, usize) + Send + Sync>;

struct TestServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    log: Arc<Mutex<Vec<TestRequest>>>,
    handle: Option<JoinHandle<()>>,
}

impl TestServer {
    fn start(handler: impl Fn(&TestRequest, &mut TcpStream, usize) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let log = Arc::new(Mutex::new(Vec::new()));
        let handler: Handler = Arc::new(handler);
        let stop_thread = stop.clone();
        let log_thread = log.clone();
        let handle = std::thread::spawn(move || {
            let mut count = 0usize;
            while !stop_thread.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                        if let Some(req) = read_request(&mut stream) {
                            log_thread.lock().unwrap().push(req.clone());
                            handler(&req, &mut stream, count);
                            count += 1;
                        }
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { addr, stop, log, handle: Some(handle) }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    fn requests(&self) -> Vec<TestRequest> {
        self.log.lock().unwrap().clone()
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut s) = TcpStream::connect(self.addr) {
            let _ = s.write_all(b"GET /__stop HTTP/1.0\r\n\r\n");
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Option<TestRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16 * 1024 {
                    break;
                }
            }
            Err(_) => return None,
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines = text.split("\r\n");
    let first = lines.next()?;
    let path = first.split_whitespace().nth(1)?.to_string();
    let mut range = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            }
        }
    }
    Some(TestRequest { path, range })
}

fn respond(stream: &mut TcpStream, status: &str, body: &[u8], content_range: Option<&str>) {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(cr) = content_range {
        head.push_str(&format!("Content-Range: {cr}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn parse_range(header: &str, total: usize) -> Option<(usize, usize)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let (start, end) = spec.split_once('-')?;
    let start: usize = start.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end.is_empty() { total - 1 } else { end.parse::<usize>().ok()? };
    Some((start, end.min(total - 1)))
}

fn serve_payload(
    path: &'static str,
    payload: Arc<Vec<u8>>,
) -> impl Fn(&TestRequest, &mut TcpStream, usize) + Send + Sync + 'static {
    move |req, stream, _count| {
        if req.path != path {
            respond(stream, "404 Not Found", b"not found", None);
            return;
        }
        if let Some(header) = &req.range {
            match parse_range(header, payload.len()) {
                Some((start, end)) => {
                    let cr = format!("bytes {start}-{end}/{}", payload.len());
                    respond(stream, "206 Partial Content", &payload[start..=end], Some(&cr));
                }
                None => respond(stream, "416 Range Not Satisfiable", b"", None),
            }
        } else {
            respond(stream, "200 OK", &payload, None);
        }
    }
}

// ---------------------------------------------------------------------------------------
// Catalog helpers
// ---------------------------------------------------------------------------------------

fn single_entry_json(id: &str, version: &str, url: &str, payload: &[u8]) -> String {
    format!(
        r#"{{"schema":1,"models":[{{"id":"{id}","name":"Test model {id}","version":"{version}","size_bytes":{},"sha256":"{}","urls":["{url}"],"mirrors":[],"category":"speech","runtime":"onnx","files":["model.bin"],"description":"test"}}]}}"#,
        payload.len(),
        sha(payload)
    )
}

fn manager_with(
    paths: &XdgPaths,
    catalog: ModelCatalog,
    downloader: Box<dyn Downloader>,
    offline: bool,
) -> ModelManager {
    ModelManager::new(paths.clone(), catalog, downloader, offline)
}

fn part_path(mgr: &ModelManager, id: &str, version: &str) -> PathBuf {
    mgr.paths().cache_dir().join("model-downloads").join(id).join(format!("{version}.part"))
}

fn payload_of(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| ((i as u32 * 31 + seed as u32) % 251) as u8).collect()
}

// ---------------------------------------------------------------------------------------
// 1. Catalog validation and forbidden entries
// ---------------------------------------------------------------------------------------

#[test]
fn catalog_is_validated_and_forbidden_entries_are_rejected() {
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models/catalog.json");
    let catalog = ModelCatalog::load(&shipped).expect("shipped catalog must validate");
    assert!(catalog.models.len() >= 4);
    let categories: Vec<ModelCategory> = catalog.models.iter().map(|m| m.category).collect();
    assert!(categories.contains(&ModelCategory::Speech));
    assert!(categories.contains(&ModelCategory::SentenceRescore));
    assert!(categories.contains(&ModelCategory::CandidateGloss));
    assert!(categories.contains(&ModelCategory::Translation));
    let rescore = catalog.get("sentence-rescore-26key").unwrap();
    let mut files = rescore.files.clone();
    files.sort();
    assert_eq!(files, vec!["t9_ngram.lm", "t9_rerank.onnx", "t9_rerank.vocab"]);

    // Disabled / forbidden markers in id, category, file name and description.
    let base = single_entry_json("ok-model", "v1", "https://example.invalid/m.bin", b"abcd");
    assert!(ModelCatalog::from_json_str(&base).is_ok());
    for bad in [
        base.replace("ok-model", "speech-ocr"),
        base.replace("ok-model", "handwriting-model"),
        base.replace("ok-model", "speech-glide"),
        base.replace("ok-model", "speech-speaker"),
        base.replace("ok-model", "caption-model"),
        base.replace("ok-model", "soft_keyboard-model"),
        base.replace("ok-model", "speech-mobile"),
        base.replace("ok-model", "speech-android"),
        base.replace("\"model.bin\"", "\"t9_sentence.onnx\""),
        base.replace("\"model.bin\"", "\"t9_pinyin.onnx\""),
        base.replace("\"model.bin\"", "\"ocr-model.onnx\""),
        base.replace("\"model.bin\"", "\"t9_regular.onnx\""),
        base.replace("\"category\":\"speech\"", "\"category\":\"handwriting\""),
        base.replace("\"category\":\"speech\"", "\"category\":\"speech\",\"disabled\":true"),
        base.replace("https://example.invalid/m.bin", "https://example.invalid/ocr-model.onnx"),
    ] {
        assert!(ModelCatalog::from_json_str(&bad).is_err(), "must reject: {bad}");
    }
    // Unknown category and malformed checksum are rejected too.
    assert!(ModelCatalog::from_json_str(&base.replace("\"speech\"", "\"camera\"")).is_err());
    assert!(ModelCatalog::from_json_str(&base.replace(&sha(b"abcd"), "deadbeef")).is_err());
    // Duplicate ids.
    let one = &base[..base.len() - 2];
    let dup = format!("{} ,{}]", &one[..one.len()], &base[base.find("\"id\"").unwrap()..base.len() - 2]);
    assert!(ModelCatalog::from_json_str(&dup).is_err());

    // A non-sentence_rescore entry may not use the sentence-rescore files.
    let wrong_cat = format!(
        r#"{{"schema":1,"models":[{{"id":"speech-thing","name":"x","version":"v1","size_bytes":4,"sha256":"{}","urls":["https://example.invalid/x"],"category":"speech","runtime":"onnx","files":["t9_rerank.onnx"],"description":"x"}}]}}"#,
        sha(b"abcd")
    );
    assert!(ModelCatalog::from_json_str(&wrong_cat).is_err());
    // Sentence rescore must be the exact triple.
    let partial = format!(
        r#"{{"schema":1,"models":[{{"id":"sentence-rescore-x","name":"x","version":"v1","size_bytes":4,"sha256":"{}","urls":["https://example.invalid/x"],"category":"sentence_rescore","runtime":"onnx","files":["t9_rerank.onnx","t9_ngram.lm"],"description":"x"}}]}}"#,
        sha(b"abcd")
    );
    assert!(ModelCatalog::from_json_str(&partial).is_err());
}

// ---------------------------------------------------------------------------------------
// 2. HTTP Range resume against a local TcpListener server
// ---------------------------------------------------------------------------------------

#[test]
fn http_download_resumes_from_partial_file_using_range() {
    let _guard = env_lock();
    let payload = Arc::new(payload_of(64 * 1024 + 123, 7));
    let server = TestServer::start(serve_payload("/model.bin", payload.clone()));
    let (_tmp, paths) = temp_paths();
    let url = server.url("/model.bin");
    let catalog = ModelCatalog::from_json_str(&single_entry_json("resume-model", "v1", &url, &payload)).unwrap();
    let mut mgr = manager_with(&paths, catalog, Box::new(HttpDownloader::new()), false);

    // Pre-seed the .part file with the first 10000 bytes.
    let part = part_path(&mgr, "resume-model", "v1");
    fs::create_dir_all(part.parent().unwrap()).unwrap();
    fs::write(&part, &payload[..10_000]).unwrap();

    let report: InstallReport = mgr.install("resume-model").unwrap();
    assert_eq!(report.resumed_from, 10_000);
    assert_eq!(report.version, "v1");
    assert_eq!(fs::read(report.path.join("model.bin")).unwrap(), *payload);
    assert!(!part.exists(), "part file is removed after a successful install");

    let requests = server.requests();
    let ranged: Vec<_> = requests.iter().filter(|r| r.path == "/model.bin").collect();
    assert!(!ranged.is_empty());
    assert_eq!(ranged[0].range.as_deref(), Some("bytes=10000-"));

    let verify = mgr.verify("resume-model").unwrap();
    assert!(verify.ok, "{:?}", verify.problems);
    assert_eq!(verify.checked_files, 1);
    assert_eq!(verify.manifest_version, 1);

    let listed = mgr.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, ModelState::Installed);
    assert_eq!(listed[0].installed_version.as_deref(), Some("v1"));

    // Metadata and directory permissions: dirs 0700, files 0600.
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&mgr.paths().models_dir()), 0o700);
    assert_eq!(mode(&report.path), 0o700);
    assert_eq!(mode(&report.path.join("model.bin")), 0o600);
    assert_eq!(mode(&mgr.paths().models_dir().join("installed.json")), 0o600);
}

// ---------------------------------------------------------------------------------------
// 3. sha256 mismatch cleans the partial file and leaves the previous state untouched
// ---------------------------------------------------------------------------------------

#[test]
fn checksum_mismatch_removes_part_and_reports_error() {
    let _guard = env_lock();
    let good = payload_of(4096, 1);
    let mut corrupt = good.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0xff;
    let server = TestServer::start(serve_payload("/model.bin", Arc::new(corrupt)));
    let (_tmp, paths) = temp_paths();
    let url = server.url("/model.bin");
    let catalog = ModelCatalog::from_json_str(&single_entry_json("bad-sha", "v1", &url, &good)).unwrap();
    let mut mgr = manager_with(&paths, catalog, Box::new(HttpDownloader::new()), false);
    let part = part_path(&mgr, "bad-sha", "v1");
    let err = mgr.install("bad-sha").unwrap_err();
    assert!(matches!(err, ModelError::ChecksumMismatch { .. }), "unexpected error: {err}");
    assert!(!part.exists(), "corrupt partial download must be removed");
    assert!(!mgr.paths().models_dir().join("bad-sha").exists());
    assert_eq!(mgr.list()[0].status, ModelState::Available);
    assert!(mgr.verify("bad-sha").is_err());
    // No retries beyond one attempt per URL for a checksum mismatch: exactly one request.
    assert_eq!(server.requests().len(), 1);
}

// ---------------------------------------------------------------------------------------
// 4. Mirror fallback when the primary URL fails
// ---------------------------------------------------------------------------------------

#[test]
fn mirror_fallback_after_primary_failure() {
    let _guard = env_lock();
    let payload = Arc::new(payload_of(8192, 3));
    let server = TestServer::start(serve_payload("/mirror.bin", payload.clone()));
    let (_tmp, paths) = temp_paths();
    let good = server.url("/mirror.bin");
    let bad = server.url("/missing.bin");
    let json = format!(
        r#"{{"schema":1,"models":[{{"id":"mirrored","name":"Mirrored","version":"v1","size_bytes":{},"sha256":"{}","urls":["{bad}"],"mirrors":["{good}"],"category":"speech","runtime":"onnx","files":["model.bin"],"description":"test"}}]}}"#,
        payload.len(),
        sha(&payload)
    );
    let catalog = ModelCatalog::from_json_str(&json).unwrap();
    let mut mgr = manager_with(&paths, catalog, Box::new(HttpDownloader::new()), false);
    let report = mgr.install("mirrored").unwrap();
    assert_eq!(fs::read(report.path.join("model.bin")).unwrap(), *payload);
    let paths_seen: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(paths_seen, vec!["/missing.bin", "/mirror.bin"]);
}

// ---------------------------------------------------------------------------------------
// 5. install / verify / uninstall / rollback lifecycle (two catalog versions)
// ---------------------------------------------------------------------------------------

#[test]
fn install_verify_uninstall_and_rollback() {
    let _guard = env_lock();
    let v1 = payload_of(3000, 11);
    let v2 = payload_of(3000, 22);
    let (_tmp, paths) = temp_paths();
    let dir = tempfile::tempdir().unwrap();
    let src_v1 = dir.path().join("v1");
    let src_v2 = dir.path().join("v2");
    fs::create_dir_all(&src_v1).unwrap();
    fs::create_dir_all(&src_v2).unwrap();
    fs::write(src_v1.join("model.bin"), &v1).unwrap();
    fs::write(src_v2.join("model.bin"), &v2).unwrap();

    let cat_v1 = ModelCatalog::from_json_str(&single_entry_json(
        "lifecycle",
        "v1",
        "https://example.invalid/v1.bin",
        &v1,
    ))
    .unwrap();
    let cat_v2 = ModelCatalog::from_json_str(&single_entry_json(
        "lifecycle",
        "v2",
        "https://example.invalid/v2.bin",
        &v2,
    ))
    .unwrap();

    let mut m1 = manager_with(&paths, cat_v1, Box::new(LocalFileDownloader::new()), true);
    let r1 = m1.install_from_dir("lifecycle", &src_v1).unwrap();
    assert_eq!(r1.version, "v1");
    assert!(r1.previous_version.is_none());

    // Catalog v2 shows an update; install v2 from dir keeps v1 on disk.
    let mut m2 = manager_with(&paths, cat_v2, Box::new(LocalFileDownloader::new()), true);
    assert_eq!(m2.list()[0].status, ModelState::UpdateAvailable);
    let r2 = m2.install_from_dir("lifecycle", &src_v2).unwrap();
    assert_eq!(r2.previous_version.as_deref(), Some("v1"));
    assert!(r2.path.join("model.bin").is_file());
    assert!(m2.paths().models_dir().join("lifecycle/v1/model.bin").is_file());
    let v = m2.verify("lifecycle").unwrap();
    assert!(v.ok, "{:?}", v.problems);

    // Corrupt the current file: verify must fail with a problem entry.
    fs::write(r2.path.join("model.bin"), b"corrupted").unwrap();
    let bad = m2.verify("lifecycle").unwrap();
    assert!(!bad.ok);
    assert!(!bad.problems.is_empty());
    // Reinstall v2 restores a good copy.
    m2.install_from_dir("lifecycle", &src_v2).unwrap();
    assert!(m2.verify("lifecycle").unwrap().ok);

    // Rollback switches current back to v1 and keeps v2 as previous.
    m2.rollback("lifecycle").unwrap();
    let state_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(m2.paths().models_dir().join("installed.json")).unwrap()).unwrap();
    assert_eq!(state_json["models"]["lifecycle"]["current"], "v1");
    assert_eq!(state_json["models"]["lifecycle"]["previous"], "v2");
    assert_eq!(fs::read(m2.paths().models_dir().join("lifecycle/v1/model.bin")).unwrap(), v1);

    // Uninstall removes all versions and installed.json state.
    m2.uninstall("lifecycle").unwrap();
    assert!(!m2.paths().models_dir().join("lifecycle").exists());
    assert!(matches!(m2.verify("lifecycle"), Err(ModelError::NotInstalled(_))));
    assert!(matches!(m2.rollback("lifecycle"), Err(ModelError::NotInstalled(_))));
    assert!(matches!(m2.uninstall("lifecycle"), Err(ModelError::NotInstalled(_))));
    assert_eq!(m2.list()[0].status, ModelState::Available);
}

// ---------------------------------------------------------------------------------------
// 6. Offline mode: install fails clearly, local operations still work
// ---------------------------------------------------------------------------------------

#[test]
fn offline_mode_rejects_install_but_allows_local_install_and_env_override() {
    let _guard = env_lock();
    let data = payload_of(2048, 5);
    let src = tempfile::tempdir().unwrap();
    fs::write(src.path().join("model.bin"), &data).unwrap();
    let (_tmp, paths) = temp_paths();
    let catalog =
        ModelCatalog::from_json_str(&single_entry_json("offline-model", "v1", "http://127.0.0.1:1/x", &data)).unwrap();

    let mut mgr = manager_with(&paths, catalog, Box::new(LocalFileDownloader::new()), true);
    assert!(mgr.is_offline());
    let err = mgr.install("offline-model").unwrap_err();
    assert!(matches!(err, ModelError::Offline(_)), "unexpected error: {err}");
    assert!(err.to_string().contains("offline"));

    // install_from_dir / verify / rollback / uninstall still work offline.
    mgr.install_from_dir("offline-model", src.path()).unwrap();
    assert!(mgr.verify("offline-model").unwrap().ok);
    mgr.uninstall("offline-model").unwrap();

    // Environment variable CYIME_OFFLINE=1 also enables offline mode.
    let catalog2 =
        ModelCatalog::from_json_str(&single_entry_json("env-offline", "v1", "http://127.0.0.1:1/x", &data)).unwrap();
    let mut mgr2 = manager_with(&paths, catalog2, Box::new(LocalFileDownloader::new()), false);
    assert!(!mgr2.is_offline());
    std::env::set_var("CYIME_OFFLINE", "1");
    let offline = mgr2.is_offline();
    let result = mgr2.install("env-offline");
    std::env::remove_var("CYIME_OFFLINE");
    assert!(offline);
    assert!(matches!(result, Err(ModelError::Offline(_))));
}

// ---------------------------------------------------------------------------------------
// 7. install_from_dir with catalog file_hashes and with manifest.json
// ---------------------------------------------------------------------------------------

fn bundled_entry_json(id: &str, version: &str, payload: &[u8]) -> String {
    format!(
        r#"{{"schema":1,"models":[{{"id":"{id}","name":"Bundled speech","version":"{version}","size_bytes":{},"category":"speech","runtime":"onnx","files":["model.bin"],"file_hashes":{{"model.bin":"{}"}},"bundled":true,"description":"bundled test"}}]}}"#,
        payload.len(),
        sha(payload)
    )
}

#[test]
fn bundled_model_is_available_without_copying_and_cannot_be_removed() {
    let _guard = env_lock();
    let payload = payload_of(512, 7);
    let (tmp, paths) = temp_paths();
    let catalog = ModelCatalog::from_json_str(&bundled_entry_json("bundled-speech", "v1", &payload)).unwrap();
    let root = tmp.path().join("bundle-root");
    let bundled_dir = root.join("bundled-speech").join("v1");
    fs::create_dir_all(&bundled_dir).unwrap();
    fs::write(bundled_dir.join("model.bin"), &payload).unwrap();

    let mut mgr = ModelManager::new(paths.clone(), catalog, Box::new(LocalFileDownloader::new()), true)
        .with_resource_root(root);
    let list = mgr.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, ModelState::Installed);
    assert!(list[0].bundled);
    assert_eq!(list[0].installed_version.as_deref(), Some("v1"));
    assert_eq!(list[0].installed_path.as_deref(), Some(bundled_dir.as_path()));
    assert!(mgr.verify("bundled-speech").unwrap().ok);

    let report = mgr.install("bundled-speech").unwrap();
    assert_eq!(report.path, bundled_dir);
    assert!(!paths.models_dir().join("bundled-speech").exists());
    let from_dir = mgr.install_from_dir("bundled-speech", Path::new("/nonexistent")).unwrap();
    assert_eq!(from_dir.path, bundled_dir);
    assert!(!paths.models_dir().join("bundled-speech").exists());

    fs::write(bundled_dir.join("model.bin"), b"corrupted").unwrap();
    let bad = mgr.verify("bundled-speech").unwrap();
    assert!(!bad.ok);
    assert!(!bad.problems.is_empty());
    fs::write(bundled_dir.join("model.bin"), &payload).unwrap();

    assert!(matches!(mgr.uninstall("bundled-speech"), Err(ModelError::Bundled(_))));
    assert!(bundled_dir.join("model.bin").is_file());

    fs::remove_file(bundled_dir.join("model.bin")).unwrap();
    assert_eq!(mgr.list()[0].status, ModelState::Available);
    assert!(matches!(mgr.install("bundled-speech"), Err(ModelError::MissingFile(_))));
    assert!(matches!(mgr.verify("bundled-speech"), Err(ModelError::NotInstalled(_))));
}

#[test]
fn install_from_dir_checks_catalog_hashes_or_manifest() {
    let _guard = env_lock();
    let (_tmp, paths) = temp_paths();
    let a = payload_of(1500, 41);
    let b = payload_of(900, 42);

    // (a) Catalog provides per-file hashes.
    let json = format!(
        r#"{{"schema":1,"models":[{{"id":"dir-model","name":"Dir model","version":"v1","urls":["https://example.invalid/x"],"category":"association","runtime":"onnx","files":["a.bin","b.bin"],"description":"test","file_hashes":{{"a.bin":"{}","b.bin":"{}"}}}}]}}"#,
        sha(&a),
        sha(&b)
    );
    let catalog = ModelCatalog::from_json_str(&json).unwrap();
    let mut mgr = manager_with(&paths, catalog, Box::new(LocalFileDownloader::new()), true);
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(mgr.install_from_dir("dir-model", dir.path()), Err(ModelError::MissingFile(_))));
    fs::write(dir.path().join("a.bin"), &a).unwrap();
    fs::write(dir.path().join("b.bin"), &b).unwrap();
    let report = mgr.install_from_dir("dir-model", dir.path()).unwrap();
    assert_eq!(report.files.len(), 2);
    assert_eq!(report.total_bytes, a.len() as u64 + b.len() as u64);
    assert!(mgr.verify("dir-model").unwrap().ok);

    // Tampering with b.bin is detected by sha256.
    fs::write(dir.path().join("b.bin"), b"tampered").unwrap();
    let before = fs::read(mgr.paths().models_dir().join("dir-model/v1/b.bin")).unwrap();
    assert!(matches!(
        mgr.install_from_dir("dir-model", dir.path()),
        Err(ModelError::ChecksumMismatch { .. })
    ));
    // Failed reinstall keeps the previously installed version untouched.
    assert_eq!(fs::read(mgr.paths().models_dir().join("dir-model/v1/b.bin")).unwrap(), before);

    // (b) No catalog hashes: manifest.json is required and verified.
    let json2 = r#"{"schema":1,"models":[{"id":"manifest-model","name":"Manifest model","version":"v1","size_bytes":100,"sha256":"0000000000000000000000000000000000000000000000000000000000000000","urls":["https://example.invalid/x"],"category":"speech","runtime":"onnx","files":["a.bin"],"description":"test","archive":"zip"}]}"#;
    let catalog2 = ModelCatalog::from_json_str(json2).unwrap();
    let mut mgr2 = manager_with(&paths, catalog2, Box::new(LocalFileDownloader::new()), true);
    let dir2 = tempfile::tempdir().unwrap();
    fs::write(dir2.path().join("a.bin"), &a).unwrap();
    let err = mgr2.install_from_dir("manifest-model", dir2.path()).unwrap_err();
    assert!(matches!(err, ModelError::InvalidManifest(_)), "unexpected error: {err}");
    let manifest = serde_json::json!({
        "schema": 1,
        "files": [{"path": "a.bin", "bytes": a.len(), "sha256": sha(&a)}]
    });
    fs::write(dir2.path().join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
    let r = mgr2.install_from_dir("manifest-model", dir2.path()).unwrap();
    assert_eq!(r.files[0].sha256, sha(&a));
    assert!(!r.path.join("manifest.json").exists(), "manifest.json is not installed");
    // A manifest with a wrong digest fails.
    let bad_manifest = serde_json::json!({
        "schema": 1,
        "files": [{"path": "a.bin", "bytes": a.len(), "sha256": sha(b"other")}]
    });
    fs::write(dir2.path().join("manifest.json"), serde_json::to_vec(&bad_manifest).unwrap()).unwrap();
    assert!(matches!(
        mgr2.install_from_dir("manifest-model", dir2.path()),
        Err(ModelError::ChecksumMismatch { .. })
    ));
}

// ---------------------------------------------------------------------------------------
// 8. Per-file downloads (Android-style ModelFile list) with resume + mirror
// ---------------------------------------------------------------------------------------

#[test]
fn per_file_download_installs_all_files_with_verification() {
    let _guard = env_lock();
    let a = Arc::new(payload_of(20_000, 61));
    let b = Arc::new(payload_of(7_000, 62));
    let server = TestServer::start(serve_payload("/b.bin", b.clone()));
    let (_tmp, paths) = temp_paths();
    let a_url = server.url("/a.bin"); // served? no -> fallback uses mirror
    let a_mirror = {
        let path = paths.cache_dir().join("src-a.bin");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &*a).unwrap();
        format!("file://{}", path.display())
    };
    let b_url = server.url("/b.bin");
    let json = format!(
        r#"{{"schema":1,"models":[{{"id":"per-file","name":"Per file","version":"v2","category":"speech","runtime":"onnx","files":["a.bin","sub/b.bin"],"description":"test","downloads":[{{"file":"a.bin","urls":["{a_url}"],"mirrors":["{a_mirror}"],"sha256":"{}","size_bytes":{}}},{{"file":"sub/b.bin","urls":["{b_url}"],"mirrors":[],"sha256":"{}","size_bytes":{}}}]}}]}}"#,
        sha(&a),
        a.len(),
        sha(&b),
        b.len()
    );
    let catalog = ModelCatalog::from_json_str(&json).unwrap();
    // Local mirror is a file:// URL, so the HTTP downloader fails on it; use a combined
    // downloader that tries HTTP first and falls back to local files.
    struct Hybrid {
        http: HttpDownloader,
        local: LocalFileDownloader,
    }
    impl Downloader for Hybrid {
        fn fetch(
            &self,
            url: &str,
            range: Option<(u64, u64)>,
            sink: &mut dyn Write,
        ) -> Result<cyime_models::DownloadResponse, cyime_models::DownloadError> {
            if url.starts_with("http") {
                self.http.fetch(url, range, sink)
            } else {
                self.local.fetch(url, range, sink)
            }
        }
    }
    let mut mgr = manager_with(
        &paths,
        catalog,
        Box::new(Hybrid { http: HttpDownloader::new(), local: LocalFileDownloader::new() }),
        false,
    );
    let report = mgr.install("per-file").unwrap();
    assert_eq!(report.files.len(), 2);
    assert_eq!(fs::read(report.path.join("a.bin")).unwrap(), *a);
    assert_eq!(fs::read(report.path.join("sub/b.bin")).unwrap(), *b);
    assert!(mgr.verify("per-file").unwrap().ok);
    let seen: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(seen, vec!["/a.bin", "/b.bin"]);

    // installed.json records the previous=None and both files.
    let state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(mgr.paths().models_dir().join("installed.json")).unwrap()).unwrap();
    assert_eq!(state["models"]["per-file"]["current"], "v2");
    assert_eq!(state["models"]["per-file"]["files"].as_array().unwrap().len(), 2);
}

// ---------------------------------------------------------------------------------------
// 9. ZIP bundle install: safe extraction, hash verification and traversal rejection
// ---------------------------------------------------------------------------------------

fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = fs::File::create(path).unwrap();
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        zw.start_file(*name, opts).unwrap();
        zw.write_all(data).unwrap();
    }
    zw.finish().unwrap();
}

#[test]
fn zip_bundle_installs_and_rejects_unsafe_archives() {
    let _guard = env_lock();
    let a = payload_of(5000, 71);
    let b = payload_of(2500, 72);
    let dir = tempfile::tempdir().unwrap();
    let zip_path = dir.path().join("bundle.zip");
    let manifest = serde_json::to_vec(&serde_json::json!({
        "schema": 1,
        "files": [
            {"path": "a.bin", "bytes": a.len(), "sha256": sha(&a)},
            {"path": "nested/b.bin", "bytes": b.len(), "sha256": sha(&b)}
        ]
    }))
    .unwrap();
    make_zip(
        &zip_path,
        &[
            ("a.bin", &a),
            ("nested/b.bin", &b),
            ("manifest.json", manifest.as_slice()),
            ("nested/", b""),
        ],
    );
    let zip_bytes = fs::read(&zip_path).unwrap();
    let (_tmp, paths) = temp_paths();
    let url = format!("file://{}", zip_path.display());
    let json = format!(
        r#"{{"schema":1,"models":[{{"id":"zip-model","name":"Zip model","version":"v1","size_bytes":{},"sha256":"{}","urls":["{url}"],"category":"speech","runtime":"onnx","files":["a.bin","nested/b.bin"],"description":"test","archive":"zip"}}]}}"#,
        zip_bytes.len(),
        sha(&zip_bytes)
    );
    let catalog = ModelCatalog::from_json_str(&json).unwrap();
    let mut mgr = manager_with(&paths, catalog, Box::new(LocalFileDownloader::new()), false);
    let report = mgr.install("zip-model").unwrap();
    assert_eq!(fs::read(report.path.join("a.bin")).unwrap(), a);
    assert_eq!(fs::read(report.path.join("nested/b.bin")).unwrap(), b);
    assert!(!report.path.join("manifest.json").exists());
    assert!(mgr.verify("zip-model").unwrap().ok);

    // A zip containing a path-traversal entry is rejected and nothing is installed.
    let evil = dir.path().join("evil.zip");
    make_zip(&evil, &[("../escape.txt", b"evil")]);
    let evil_bytes = fs::read(&evil).unwrap();
    let json2 = format!(
        r#"{{"schema":1,"models":[{{"id":"evil-zip","name":"Evil","version":"v1","size_bytes":{},"sha256":"{}","urls":["file://{}"],"category":"speech","runtime":"onnx","files":["escape.txt"],"description":"test","archive":"zip"}}]}}"#,
        evil_bytes.len(),
        sha(&evil_bytes),
        evil.display()
    );
    let catalog2 = ModelCatalog::from_json_str(&json2).unwrap();
    let mut mgr2 = manager_with(&paths, catalog2, Box::new(LocalFileDownloader::new()), false);
    let err = mgr2.install("evil-zip").unwrap_err();
    assert!(matches!(err, ModelError::InvalidManifest(_)), "unexpected error: {err}");
    assert!(!mgr2.paths().models_dir().join("evil-zip/v1").exists());
    assert_eq!(mgr2.list().iter().filter(|s| s.id == "evil-zip").next().unwrap().status, ModelState::Available);
    let _ = (HashMap::<u8, u8>::new(), sha256_hex(b"x"));
}
