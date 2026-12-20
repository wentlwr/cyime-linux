//! Download backends for model artifacts: HTTP(S) via `ureq` and local files for tests/offline.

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

/// Real HTTP(S) downloader built on `ureq`. Proxies are picked up from the environment
/// (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`) via `ureq`'s `try_proxy_from_env`.
#[derive(Clone, Debug)]
pub struct HttpDownloader {
    timeout_connect: Duration,
    timeout_read: Duration,
    timeout_write: Duration,
}

impl Default for HttpDownloader {
    fn default() -> Self {
        Self {
            timeout_connect: Duration::from_secs(20),
            timeout_read: Duration::from_secs(60),
            timeout_write: Duration::from_secs(60),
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
        ureq::AgentBuilder::new()
            .timeout_connect(self.timeout_connect)
            .timeout_read(self.timeout_read)
            .timeout_write(self.timeout_write)
            .try_proxy_from_env(true)
            .build()
    }
}

impl Downloader for HttpDownloader {
    fn fetch(
        &self,
        url: &str,
        range: Option<ByteRange>,
        sink: &mut dyn Write,
    ) -> Result<DownloadResponse, DownloadError> {
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) {
            return Err(DownloadError::InvalidUrl(url.to_string()));
        }
        let agent = self.agent();
        let mut request = agent.get(url);
        if let Some(range) = range {
            request = request.set("Range", &range_header(range));
        }
        let response = match request.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(416, _)) => return Err(DownloadError::RangeNotSatisfiable),
            Err(ureq::Error::Status(code, _)) => return Err(DownloadError::Status(code)),
            Err(e) => return Err(DownloadError::Http(e.to_string())),
        };
        let status = response.status();
        let content_range = response.header("Content-Range").map(|s| s.to_string());
        let content_length = response.header("Content-Length").and_then(|v| v.trim().parse::<u64>().ok());
        let mut reader = response.into_reader();
        let written = io::copy(&mut reader, sink)?;
        let total_bytes = match (&content_range, content_length) {
            (Some(cr), _) => parse_content_range(cr).and_then(|p| p.total),
            (None, Some(len)) => Some(len),
            (None, None) => None,
        };
        Ok(DownloadResponse { status, content_range, total_bytes, bytes_written: written })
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
        Self { root: Some(root.into()) }
    }

    fn resolve(&self, url: &str) -> Result<PathBuf, DownloadError> {
        if let Some(rest) = url.strip_prefix("file://") {
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            if rest.is_empty() {
                return Err(DownloadError::InvalidUrl(url.to_string()));
            }
            return Ok(PathBuf::from(rest));
        }
        if url.contains("://") {
            return Err(DownloadError::InvalidUrl(url.to_string()));
        }
        let path = Path::new(url);
        if path.is_absolute() || self.root.is_none() {
            Ok(path.to_path_buf())
        } else {
            Ok(self.root.as_ref().expect("checked").join(path))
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
                let end = if end == u64::MAX { total.saturating_sub(1) } else { end.min(total.saturating_sub(1)) };
                file.seek(SeekFrom::Start(start))?;
                let want = end.saturating_sub(start) + 1;
                let written = io::copy(&mut file.take(want), sink)?;
                let last = if written == 0 { start } else { start + written - 1 };
                (206, Some(format!("bytes {start}-{last}/{total}")), written)
            }
            None => {
                let written = io::copy(&mut file, sink)?;
                (200, None, written)
            }
        };
        Ok(DownloadResponse { status, content_range, total_bytes: Some(total), bytes_written: written })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_range() {
        let p = parse_content_range("bytes 100-199/1234").unwrap();
        assert_eq!(p, ParsedContentRange { start: 100, end: 199, total: Some(1234) });
        assert_eq!(parse_content_range("bytes 0-0/*").unwrap().total, None);
        assert!(parse_content_range("bytes 9-2/10").is_none());
        assert!(parse_content_range("items 0-1/2").is_none());
    }

    #[test]
    fn local_downloader_supports_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blob.bin");
        std::fs::write(&path, b"0123456789").unwrap();
        let dl = LocalFileDownloader::new();
        let mut sink = Vec::new();
        let resp = dl.fetch(&format!("file://{}", path.display()), None, &mut sink).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(sink, b"0123456789");
        assert_eq!(resp.total_bytes, Some(10));

        let mut sink = Vec::new();
        let url = path.display().to_string();
        let resp = dl.fetch(&url, Some((4, u64::MAX)), &mut sink).unwrap();
        assert_eq!(resp.status, 206);
        assert_eq!(sink, b"456789");
        assert_eq!(parse_content_range(resp.content_range.as_deref().unwrap()).unwrap().start, 4);
    }
}
