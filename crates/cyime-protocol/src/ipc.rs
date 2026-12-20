//! Framed JSON IPC shared by all out-of-process workers and the Unix control socket.
//! Frame layout: `u32` big-endian payload length (<= MAX_FRAME_BYTES) followed by UTF-8 JSON.
//! Every connection starts with `Hello` → `Welcome`; a protocol version mismatch closes the
//! connection instead of trying to negotiate silently.

use crate::{
    CommandEnvelope, Config, EngineReply, EngineSnapshot, SchemaKind, SpeechEvent,
    SpeechMode, PROTOCOL_VERSION,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::time::Duration;

pub const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;
pub const DEFAULT_SOCKET_DIR: &str = "~/.local/run/cyime";

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("frame too large: {0} bytes (max {MAX_FRAME_BYTES})")]
    TooLarge(usize),
    #[error("invalid json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("protocol version mismatch: peer={peer}, local={local}")]
    VersionMismatch { peer: u32, local: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol_version: u32,
    pub component: String,
    pub version: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub pid: Option<u32>,
}

impl Hello {
    pub fn new(component: &str, version: &str, capabilities: impl IntoIterator<Item = String>) -> Self {
        Hello {
            protocol_version: PROTOCOL_VERSION,
            component: component.to_string(),
            version: version.to_string(),
            capabilities: capabilities.into_iter().collect(),
            pid: Some(std::process::id()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol_version: u32,
    pub server_version: String,
    pub accepted: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

impl Welcome {
    pub fn accept(server_version: &str, capabilities: Vec<String>) -> Self {
        Welcome {
            protocol_version: PROTOCOL_VERSION,
            server_version: server_version.to_string(),
            accepted: true,
            message: None,
            capabilities,
        }
    }
    pub fn reject(message: impl Into<String>) -> Self {
        Welcome {
            protocol_version: PROTOCOL_VERSION,
            server_version: crate::CYIME_VERSION.to_string(),
            accepted: false,
            message: Some(message.into()),
            capabilities: Vec::new(),
        }
    }
}

pub fn write_frame<W: Write, T: Serialize>(w: &mut W, msg: &T) -> Result<(), FrameError> {
    let payload = serde_json::to_vec(msg)?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge(payload.len()));
    }
    w.write_all(&(payload.len() as u32).to_be_bytes())?;
    w.write_all(&payload)?;
    w.flush()?;
    Ok(())
}

/// Returns `Ok(None)` on a clean EOF before any byte of the length prefix.
pub fn read_frame<R: Read, T: DeserializeOwned>(r: &mut R) -> Result<Option<T>, FrameError> {
    let mut len_buf = [0u8; 4];
    match r.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(FrameError::Io(e)),
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge(len));
    }
    let mut buf = Vec::new();
    let mut limited = (&mut *r).take(len as u64);
    limited.read_to_end(&mut buf)?;
    if buf.len() != len {
        return Err(FrameError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated frame payload",
        )));
    }
    Ok(Some(serde_json::from_slice(&buf)?))
}

/// Client-side handshake helper: send `hello`, read `welcome`, verify acceptance + version.
pub fn client_handshake<S: Read + Write>(stream: &mut S, hello: &Hello) -> Result<Welcome, FrameError> {
    write_frame(stream, hello)?;
    let welcome: Option<Welcome> = read_frame(stream)?;
    let welcome = welcome.ok_or_else(|| {
        FrameError::Io(io::Error::new(io::ErrorKind::UnexpectedEof, "peer closed during handshake"))
    })?;
    if !welcome.accepted || welcome.protocol_version != PROTOCOL_VERSION {
        return Err(FrameError::VersionMismatch {
            peer: welcome.protocol_version,
            local: PROTOCOL_VERSION,
        });
    }
    Ok(welcome)
}

/// Server-side handshake helper: read `hello`, validate, send `welcome`.
pub fn server_handshake<S: Read + Write>(
    stream: &mut S,
    server_version: &str,
    capabilities: Vec<String>,
) -> Result<Hello, FrameError> {
    let hello: Option<Hello> = read_frame(stream)?;
    let Some(hello) = hello else {
        return Err(FrameError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "peer closed before hello",
        )));
    };
    if hello.protocol_version != PROTOCOL_VERSION {
        let _ = write_frame(
            stream,
            &Welcome::reject(format!(
                "protocol version mismatch: peer={} local={PROTOCOL_VERSION}",
                hello.protocol_version
            )),
        );
        return Err(FrameError::VersionMismatch {
            peer: hello.protocol_version,
            local: PROTOCOL_VERSION,
        });
    }
    write_frame(stream, &Welcome::accept(server_version, capabilities))?;
    Ok(hello)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlStatus {
    Ok,
    InvalidRequest,
    NotFound,
    Busy,
    Unsupported,
    InternalError,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlError {
    pub code: ControlStatus,
    pub message: String,
}

impl ControlError {
    pub fn new(code: ControlStatus, message: impl Into<String>) -> Self {
        ControlError {
            code,
            message: message.into(),
        }
    }
}

pub type ControlResult<T> = Result<T, ControlError>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SchemaInfo {
    pub id: String,
    pub name: String,
    pub kind: SchemaKind,
    pub enabled: bool,
    pub builtin: bool,
    pub sentence_rescore: bool,
    pub double_pinyin: Option<String>,
    pub description: String,
}

impl Default for SchemaInfo {
    fn default() -> Self {
        SchemaInfo {
            id: String::new(),
            name: String::new(),
            kind: SchemaKind::Other,
            enabled: false,
            builtin: false,
            sentence_rescore: false,
            double_pinyin: None,
            description: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CapabilityReport {
    pub cyime_version: String,
    pub protocol_version: u32,
    pub platform: String,
    pub arch: String,
    pub input_scope: Vec<String>,
    pub schemas: Vec<SchemaInfo>,
    pub sentence_rescore_schemas: Vec<String>,
    pub excluded_features: Vec<String>,
    pub rime_ready: bool,
    pub rime_version: Option<String>,
    pub speech_ready: bool,
    pub assistant_ready: bool,
}

impl Default for CapabilityReport {
    fn default() -> Self {
        CapabilityReport {
            cyime_version: crate::CYIME_VERSION.to_string(),
            protocol_version: PROTOCOL_VERSION,
            platform: "linux".into(),
            arch: std::env::consts::ARCH.into(),
            input_scope: Vec::new(),
            schemas: Vec::new(),
            sentence_rescore_schemas: crate::SENTENCE_RESCORE_SCHEMAS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            excluded_features: Vec::new(),
            rime_ready: false,
            rime_version: None,
            speech_ready: false,
            assistant_ready: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub uptime_ms: u64,
    pub keys_routed: u64,
    pub commits: u64,
    pub candidates_committed: u64,
    pub sentence_edits: u64,
    pub forgets: u64,
    pub asr_sessions: u64,
    pub stale_commands_rejected: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BackupScope {
    All,
    Settings,
    RimeUser,
    SpeechConfig,
    Models,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupFileEntry {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupReport {
    pub archive_path: String,
    pub manifest_version: u32,
    pub files: Vec<BackupFileEntry>,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyReport {
    pub ok: bool,
    pub manifest_version: u32,
    pub checked_files: usize,
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreReport {
    pub dry_run: bool,
    pub restored_files: Vec<String>,
    pub skipped_files: Vec<String>,
    pub conflicts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictationStartResult {
    pub session_id: u64,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictationControlRequest {
    pub session_id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlRequest {
    Ping,
    GetCapabilities,
    GetConfig,
    SetConfig { config: Config },
    PatchConfig { patch: serde_json::Value },
    ListSchemas,
    SetSchema { schema: String },
    GetStats,
    GetSnapshot,
    SendCommand { envelope: CommandEnvelope },
    Deactivate,
    ReloadConfig,
    BackupCreate { scope: BackupScope, dest: Option<String> },
    BackupVerify { path: String },
    BackupRestore { path: String, dry_run: bool },
    DictationStart { mode: SpeechMode, language: Option<String> },
    DictationChunk { session_id: u64, pcm_s16le_b64: String },
    DictationStop { session_id: u64 },
    DictationCancel { session_id: u64 },
    DictationPoll { session_id: u64 },
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlSuccess {
    Pong { version: String, protocol_version: u32, rime_ready: bool, uptime_ms: u64 },
    Capabilities(CapabilityReport),
    Config(Config),
    Schemas { active: String, schemas: Vec<SchemaInfo> },
    Stats(Stats),
    Snapshot(EngineSnapshot),
    Reply(EngineReply),
    Backup(BackupReport),
    Verify(VerifyReport),
    Restore(RestoreReport),
    DictationStarted(DictationStartResult),
    DictationEvents { events: Vec<SpeechEvent> },
    Ack,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlResponse {
    Ok { payload: ControlSuccess },
    Err(ControlError),
}

impl ControlResponse {
    pub fn ok(payload: ControlSuccess) -> Self {
        ControlResponse::Ok { payload }
    }
    pub fn err(code: ControlStatus, message: impl Into<String>) -> Self {
        ControlResponse::Err(ControlError::new(code, message))
    }
    pub fn into_result(self) -> ControlResult<ControlSuccess> {
        match self {
            ControlResponse::Ok { payload } => Ok(payload),
            ControlResponse::Err(e) => Err(e),
        }
    }
}

/// Key/value view of a TOML/JSON config patch used by `PatchConfig` and the CLI.
pub type ConfigPatchMap = BTreeMap<String, serde_json::Value>;

/// Request timeout conventions for socket clients.
pub const DEFAULT_RPC_TIMEOUT: Duration = Duration::from_secs(10);
pub const BACKUP_RPC_TIMEOUT: Duration = Duration::from_secs(300);

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frame_roundtrip_and_eof() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &Hello::new("test", "1.0", ["a".to_string()])).unwrap();
        write_frame(&mut buf, &Welcome::accept("1.0", vec!["x".into()])).unwrap();
        let mut cur = Cursor::new(buf);
        let h: Hello = read_frame(&mut cur).unwrap().unwrap();
        assert_eq!(h.component, "test");
        let w: Welcome = read_frame(&mut cur).unwrap().unwrap();
        assert!(w.accepted);
        let none: Option<Hello> = read_frame(&mut cur).unwrap();
        assert!(none.is_none());
    }

    #[test]
    fn oversized_frame_is_rejected_before_allocation() {
        let mut cur = Cursor::new(((MAX_FRAME_BYTES + 1) as u32).to_be_bytes().to_vec());
        let r: Result<Option<Hello>, _> = read_frame(&mut cur);
        assert!(matches!(r, Err(FrameError::TooLarge(_))));
    }

    #[test]
    fn handshake_rejects_version_mismatch() {
        let mut buf = Vec::new();
        let mut bad = Hello::new("old", "0.1", Vec::<String>::new());
        bad.protocol_version = 1;
        write_frame(&mut buf, &bad).unwrap();
        let mut cur = Cursor::new(buf);
        let err = server_handshake(&mut cur, "1.0", vec![]).unwrap_err();
        assert!(matches!(err, FrameError::VersionMismatch { peer: 1, .. }));
        cur.set_position(0);
        let _ = read_frame::<_, Hello>(&mut cur).unwrap();
        let buf2 = cur.into_inner();
        // The rejection frame was appended after the request bytes.
        let mut cur = Cursor::new(buf2);
        let _req: Hello = read_frame(&mut cur).unwrap().unwrap();
        let welcome: Welcome = read_frame(&mut cur).unwrap().unwrap();
        assert!(!welcome.accepted);
    }

    #[test]
    fn control_roundtrip_shape() {
        let req = ControlRequest::Ping;
        let js = serde_json::to_string(&req).unwrap();
        assert_eq!(js, r#"{"type":"ping"}"#);
        let resp = ControlResponse::ok(ControlSuccess::Ack);
        let js = serde_json::to_string(&resp).unwrap();
        assert!(js.contains(r#""type":"ok""#));
    }

    #[test]
    fn list_variants_serialize_as_tagged_objects() {
        let js = serde_json::to_value(ControlSuccess::DictationEvents { events: vec![] }).unwrap();
        assert_eq!(js, serde_json::json!({"type": "dictation_events", "events": []}));
        let back: ControlSuccess = serde_json::from_value(js).unwrap();
        assert_eq!(back, ControlSuccess::DictationEvents { events: vec![] });
    }
}
