//! Download backends for model artifacts: HTTP(S) via `ureq` and local files for offline use.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use thiserror::Error;

/// Inclusive byte range request. `end == u64::MAX` means "from start to end of file", sent
/// as an open-ended `Range: bytes=start-` header.
pub type ByteRange = (u64, u64);

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("http request failed: {0}")]
    Http(String),
    #[error("unexpected http status {0}")]
    Status(u16),
    #[error("range not satisfiable (http 416)")]
    RangeNotSatisfiable,
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    #[error("local file not found: {0}")]
    NotFound(String),
}

/// Result of one download attempt. `bytes_written` is the number of bytes streamed to the sink.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DownloadResponse {
    pub status: u16,
    pub content_range: Option<String>,
    pub total_bytes: Option<u64>,
    pub bytes_written: u64,
}

/// Streams a URL (optionally a byte range) into `sink`. Tests substitute this trait with a
/// local file backend or local HTTP server.
pub trait Downloader: Send {
    /// Fetch `url`. When `range` is `Some((start, end))`, request the inclusive byte range
    /// `start..=end` (use `u64::MAX` for an open-ended range).
    fn fetch(
        &self,
        url: &str,
        range: Option<ByteRange>,
        sink: &mut dyn Write,
    ) -> Result<DownloadResponse, DownloadError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedContentRange {
    pub start: u64,
    pub end: u64,
    pub total: Option<u64>,
}

/// Parse an HTTP `Content-Range` header such as `bytes 100-199/1234` or `bytes 100-199/*`.
pub fn parse_content_range(header: &str) -> Option<ParsedContentRange> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?;
    if end < start {
        return None;
    }
    let total = if total.trim() == "*" {
        None
    } else {
        Some(total.trim().parse::<u64>().ok()?)
    };
    Some(ParsedContentRange { start, end, total })
}

fn range_header(range: ByteRange) -> String {
    let (start, end) = range;
    if end == u64::MAX {
        format!("bytes={start}-")
    } else {
        format!("bytes={start}-{end}")
    }
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn url_host_is_local(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return true;
    }
    let trimmed = host.trim_start_matches('[').trim_end_matches(']');
    match trimmed.parse::<std::net::IpAddr>() {
        Ok(ip) => match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
            }
            std::net::IpAddr::V6(v6) => {
                let segs = v6.segments();
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (segs[0] & 0xfe00) == 0xfc00
                    || (segs[0] & 0xffc0) == 0xfe80
            }
        },
        Err(_) => false,
    }
}

/// Resolve and validate one redirect hop. Rejects non-HTTP(S) targets, HTTPS downgrades,
/// embedded credentials, and redirects from a public host into a local/private network.
fn validate_redirect(current: &str, location: &str) -> Result<String, DownloadError> {
    let current_url = url::Url::parse(current)
        .map_err(|e| DownloadError::InvalidUrl(format!("{current}: {e}")))?;
    let next = current_url
        .join(location)
        .map_err(|e| DownloadError::InvalidUrl(format!("redirect {location}: {e}")))?;
    if !matches!(next.scheme(), "http" | "https") {
        return Err(DownloadError::InvalidUrl(format!(
            "redirect to unsupported scheme: {next}"
        )));
    }
    if current_url.scheme() == "https" && next.scheme() == "http" {
        return Err(DownloadError::InvalidUrl(format!(
            "redirect downgrades https to http: {next}"
        )));
    }
    if !next.username().is_empty() || next.password().is_some() {
        return Err(DownloadError::InvalidUrl(format!(
            "redirect contains credentials: {next}"
        )));
    }
    let current_host = current_url.host_str().unwrap_or("");
    let next_host = next.host_str().unwrap_or("");
    if !url_host_is_local(current_host) && url_host_is_local(next_host) {
        return Err(DownloadError::InvalidUrl(format!(
            "redirect to local/private host rejected: {next}"
        )));
    }
    Ok(next.to_string())
}

/// Real HTTP(S) downloader built on `ureq`. Proxies are picked up from the environment
/// (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`) via `ureq`'s `try_proxy_from_env`.
#[derive(Clone, Debug)]
pub struct HttpDownloader {
    timeout_connect: Duration,
    timeout_read: Duration,
    timeout_write: Duration,
    #[cfg(test)]
    test_tls: Option<std::sync::Arc<rustls::ClientConfig>>,
}

impl Default for HttpDownloader {
    fn default() -> Self {
        Self {
            timeout_connect: Duration::from_secs(20),
            timeout_read: Duration::from_secs(60),
            timeout_write: Duration::from_secs(60),
            #[cfg(test)]
            test_tls: None,
        }
    }
}

impl HttpDownloader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout_connect = timeout;
        self.timeout_read = timeout;
        self.timeout_write = timeout;
        self
    }

    fn agent(&self) -> ureq::Agent {
        let builder = ureq::AgentBuilder::new()
            .timeout_connect(self.timeout_connect)
            .timeout_read(self.timeout_read)
            .timeout_write(self.timeout_write)
            .redirects(0)
            .try_proxy_from_env(!cfg!(test));
        #[cfg(test)]
        if let Some(config) = &self.test_tls {
            return builder.tls_config(config.clone()).build();
        }
        builder.build()
    }
}

impl Downloader for HttpDownloader {
    fn fetch(
        &self,
        url: &str,
        range: Option<ByteRange>,
        sink: &mut dyn Write,
    ) -> Result<DownloadResponse, DownloadError> {
        let agent = self.agent();
        let mut current = url.to_string();
        let mut response = None;
        for hop in 0..=5u8 {
            let parsed = url::Url::parse(&current)
                .map_err(|e| DownloadError::InvalidUrl(format!("{current}: {e}")))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(DownloadError::InvalidUrl(current));
            }
            let mut request = agent.get(&current);
            if let Some(range) = range {
                request = request.set("Range", &range_header(range));
            }
            let result = match request.call() {
                Ok(r) => r,
                Err(ureq::Error::Status(416, _)) => return Err(DownloadError::RangeNotSatisfiable),
                Err(ureq::Error::Status(code, r)) if is_redirect(code) => {
                    if hop == 5 {
                        return Err(DownloadError::InvalidUrl(format!(
                            "too many redirects from {url}"
                        )));
                    }
                    let location = r.header("Location").ok_or_else(|| {
                        DownloadError::InvalidUrl(format!(
                            "redirect {code} without Location from {current}"
                        ))
                    })?;
                    current = validate_redirect(&current, location)?;
                    continue;
                }
                Err(ureq::Error::Status(code, _)) => return Err(DownloadError::Status(code)),
                Err(e) => return Err(DownloadError::Http(e.to_string())),
            };
            if is_redirect(result.status()) {
                if hop == 5 {
                    return Err(DownloadError::InvalidUrl(format!(
                        "too many redirects from {url}"
                    )));
                }
                let location = result.header("Location").ok_or_else(|| {
                    DownloadError::InvalidUrl(format!(
                        "redirect {} without Location from {current}",
                        result.status()
                    ))
                })?;
                current = validate_redirect(&current, location)?;
                continue;
            }
            response = Some(result);
            break;
        }
        let response = response
            .ok_or_else(|| DownloadError::InvalidUrl(format!("too many redirects from {url}")))?;
        let status = response.status();
        let content_range = response.header("Content-Range").map(|s| s.to_string());
        let content_length = response
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok());
        let mut reader = response.into_reader();
        let written = io::copy(&mut reader, sink)?;
        let total_bytes = match (&content_range, content_length) {
            (Some(cr), _) => parse_content_range(cr).and_then(|p| p.total),
            (None, Some(len)) if status == 200 => Some(len),
            _ => None,
        };
        Ok(DownloadResponse {
            status,
            content_range,
            total_bytes,
            bytes_written: written,
        })
    }
}

/// Local backend for tests and offline installs. Accepts `file://` URLs or plain paths.
/// When constructed with [`LocalFileDownloader::rooted`], relative paths resolve under `root`.
#[derive(Clone, Debug, Default)]
pub struct LocalFileDownloader {
    root: Option<PathBuf>,
}

impl LocalFileDownloader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rooted(root: impl Into<PathBuf>) -> Self {
        Self {
            root: Some(root.into()),
        }
    }

    fn resolve(&self, url: &str) -> Result<PathBuf, DownloadError> {
        let raw = if let Some(rest) = url.strip_prefix("file://") {
            let stripped = rest
                .strip_prefix("localhost")
                .filter(|tail| tail.is_empty() || tail.starts_with('/'))
                .unwrap_or(rest);
            if stripped.is_empty() {
                return Err(DownloadError::InvalidUrl(url.to_string()));
            }
            stripped
        } else {
            if url.contains("://") {
                return Err(DownloadError::InvalidUrl(url.to_string()));
            }
            url
        };
        let path = Path::new(raw);
        if path.is_absolute() {
            if self.root.is_some() {
                return Err(DownloadError::InvalidUrl(format!(
                    "absolute path rejected for rooted downloader: {url}"
                )));
            }
            return Ok(path.to_path_buf());
        }
        match &self.root {
            Some(root) => {
                let mut rel = PathBuf::new();
                for component in path.components() {
                    match component {
                        std::path::Component::Normal(part) => rel.push(part),
                        std::path::Component::CurDir => {}
                        _ => {
                            return Err(DownloadError::InvalidUrl(format!(
                                "unsafe relative path for rooted downloader: {url}"
                            )))
                        }
                    }
                }
                if rel.as_os_str().is_empty() {
                    return Err(DownloadError::InvalidUrl(url.to_string()));
                }
                Ok(root.join(rel))
            }
            None => Ok(path.to_path_buf()),
        }
    }
}

impl Downloader for LocalFileDownloader {
    fn fetch(
        &self,
        url: &str,
        range: Option<ByteRange>,
        sink: &mut dyn Write,
    ) -> Result<DownloadResponse, DownloadError> {
        let path = self.resolve(url)?;
        let mut file = File::open(&path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                DownloadError::NotFound(path.display().to_string())
            } else {
                DownloadError::Io(e)
            }
        })?;
        let total = file.metadata().map_err(DownloadError::Io)?.len();
        let (status, content_range, written) = match range {
            Some((start, end)) => {
                if start > total || (end != u64::MAX && end >= total && start >= total) {
                    return Err(DownloadError::RangeNotSatisfiable);
                }
                let end = if end == u64::MAX {
                    total.saturating_sub(1)
                } else {
                    end.min(total.saturating_sub(1))
                };
                file.seek(SeekFrom::Start(start))?;
                let want = end.saturating_sub(start) + 1;
                let written = io::copy(&mut file.take(want), sink)?;
                let last = if written == 0 {
                    start
                } else {
                    start + written - 1
                };
                (206, Some(format!("bytes {start}-{last}/{total}")), written)
            }
            None => {
                let written = io::copy(&mut file, sink)?;
                (200, None, written)
            }
        };
        Ok(DownloadResponse {
            status,
            content_range,
            total_bytes: Some(total),
            bytes_written: written,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sha256_hex, ModelCatalog, ModelError, ModelManager};
    use cyime_protocol::XdgPaths;
    use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
    use rustls::{ClientConfig, RootCertStore, ServerConfig, ServerConnection, StreamOwned};
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::process::Command;
    use std::sync::Arc;

    #[allow(deprecated)]
    fn test_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
        Arc::new(rustls::crypto::ring::default_provider())
    }

    // The issuing certificate and key exist only in this test's temporary
    // directory. Neither the machine trust store nor release clients change.
    #[test]
    fn https_install_integrity_and_offline_import() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("key.pem");
        let cert = dir.path().join("local.pem");
        let output = Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=localhost",
                "-addext",
                "subjectAltName=IP:127.0.0.1",
                "-addext",
                "basicConstraints=critical,CA:FALSE",
                "-keyout",
            ])
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .output()
            .unwrap();
        assert!(output.status.success(), "unable to create test certificate");
        let cert = CertificateDer::from_pem_file(cert).unwrap();
        let key = PrivateKeyDer::from_pem_file(key).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(cert.clone()).unwrap();
        let provider = test_crypto_provider();
        let tls = Arc::new(
            ClientConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        );
        let server = Arc::new(
            ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![cert], key)
                .unwrap(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}/fixture.bin", listener.local_addr().unwrap());
        let body = b"test-model";
        let hash = sha256_hex(body);
        let make = |name: &str, digest: &str, offline: bool| {
            let catalog = ModelCatalog::from_json_str(&serde_json::json!({"models":[{
                "id":"fixture", "name":"fixture", "version":"v1", "category":"association",
                "runtime":"local", "files":["fixture.bin"],
                "downloads":[{"file":"fixture.bin", "urls":[url], "size_bytes":body.len(), "sha256":digest}]
            }]}).to_string()).unwrap();
            let mut http = HttpDownloader::new().with_timeout(Duration::from_secs(3));
            http.test_tls = Some(tls.clone());
            ModelManager::new(
                XdgPaths::under(dir.path().join(name)),
                catalog,
                Box::new(http),
                offline,
            )
        };
        let mut offline = make("offline", &hash, true);
        assert!(matches!(
            offline.install("fixture"),
            Err(ModelError::Offline(_))
        ));
        let local = dir.path().join("local");
        std::fs::create_dir(&local).unwrap();
        std::fs::write(local.join("fixture.bin"), body).unwrap();
        offline.install_from_dir("fixture", &local).unwrap();
        assert!(offline.verify("fixture").unwrap().ok);

        let mut online = make("online", &hash, false);
        let mut mismatch = make("mismatch", &sha256_hex(b"other"), false);
        let serve = std::thread::spawn(move || {
            for _ in 0..2 {
                let (socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let conn = ServerConnection::new(server.clone()).unwrap();
                let mut stream = StreamOwned::new(conn, socket);
                let mut request = BufReader::new(&mut stream);
                let mut line = String::new();
                loop {
                    line.clear();
                    assert!(request.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(body).unwrap();
                stream.flush().unwrap();
            }
        });
        online.install("fixture").unwrap();
        assert!(online.verify("fixture").unwrap().ok);
        let err = mismatch.install("fixture").unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"), "{err}");
        assert!(mismatch.installed_dir("fixture").is_none());
        serve.join().unwrap();
    }
}
