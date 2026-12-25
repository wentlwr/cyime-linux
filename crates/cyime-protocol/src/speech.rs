//! Speech worker protocol and shared speech DTOs. Two paths exist:
//! 1. Hold-to-talk dictation: audio comes from the local microphone (PipeWire/Pulse via `parec`
//!    or provided PCM fixtures in tests) and the final transcript is committed to the focused
//!    input context.
//! 2. Audio-file transcription: user selects a local audio file in the control center; the worker
//!    runs the same backend in `Transcribe` mode.
//! Both use SenseVoice-small (sherpa-onnx) with punctuation; no cloud speech and no online
//! translation service.

use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::FrameError;
use crate::{read_frame, write_frame, Hello, Welcome};

pub const AUDIO_SAMPLE_RATE: u32 = 16000;
pub const AUDIO_CHANNELS: u16 = 1;
pub const AUDIO_SAMPLE_BYTES: u16 = 2;
pub const SPEECH_ENGINE_ID: &str = "sherpa-onnx-sensevoice";
pub const SPEECH_MODEL_FILES: &[&str] = &[
    "sense-voice.onnx",
    "sense-voice-encoder.int8.onnx",
    "tokens.txt",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechMode {
    /// Microphone hold-to-talk; final text is committed to the focused input context.
    Dictation,
    /// Local audio file transcription; final text is shown in the control center.
    Transcribe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechSessionState {
    Started,
    Listening,
    Processing,
    Finished,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeechModelConfig {
    pub model_dir: String,
    pub language: String,
    pub punctuation: bool,
    pub vad: bool,
}

impl Default for SpeechModelConfig {
    fn default() -> Self {
        SpeechModelConfig {
            model_dir: String::new(),
            language: "zh".into(),
            punctuation: true,
            vad: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpeechRequest {
    LoadModel(SpeechModelConfig),
    /// Release the currently loaded model so the next session reloads the selected one.
    UnloadModel,
    StartSession {
        session_id: u64,
        mode: SpeechMode,
        sample_rate: u32,
        channels: u16,
        language: String,
    },
    /// PCM signed 16-bit little-endian, base64-encoded (mono, `sample_rate` Hz).
    Audio {
        session_id: u64,
        pcm_s16le_b64: String,
    },
    /// End of audio; worker finalizes and emits `Final`.
    Stop {
        session_id: u64,
    },
    Cancel {
        session_id: u64,
    },
    Shutdown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpeechEvent {
    ModelState {
        loaded: bool,
        backend: String,
        model_dir: String,
        message: Option<String>,
    },
    SessionState {
        session_id: u64,
        state: SpeechSessionState,
    },
    Partial {
        session_id: u64,
        text: String,
    },
    Final {
        session_id: u64,
        text: String,
        mode: SpeechMode,
        duration_ms: u64,
        latency_ms: u64,
        engine: String,
    },
    Level {
        session_id: u64,
        rms: f32,
    },
    Error {
        session_id: Option<u64>,
        code: String,
        message: String,
    },
}

impl PartialEq for SpeechEvent {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                SpeechEvent::ModelState {
                    loaded: l1,
                    backend: b1,
                    model_dir: d1,
                    message: m1,
                },
                SpeechEvent::ModelState {
                    loaded: l2,
                    backend: b2,
                    model_dir: d2,
                    message: m2,
                },
            ) => l1 == l2 && b1 == b2 && d1 == d2 && m1 == m2,
            (
                SpeechEvent::SessionState {
                    session_id: a,
                    state: s1,
                },
                SpeechEvent::SessionState {
                    session_id: b,
                    state: s2,
                },
            ) => a == b && s1 == s2,
            (
                SpeechEvent::Partial {
                    session_id: a,
                    text: t1,
                },
                SpeechEvent::Partial {
                    session_id: b,
                    text: t2,
                },
            ) => a == b && t1 == t2,
            (
                SpeechEvent::Final {
                    session_id: a,
                    text: t1,
                    mode: m1,
                    duration_ms: du1,
                    latency_ms: la1,
                    engine: e1,
                },
                SpeechEvent::Final {
                    session_id: b,
                    text: t2,
                    mode: m2,
                    duration_ms: du2,
                    latency_ms: la2,
                    engine: e2,
                },
            ) => a == b && t1 == t2 && m1 == m2 && du1 == du2 && la1 == la2 && e1 == e2,
            (
                SpeechEvent::Level {
                    session_id: a,
                    rms: x,
                },
                SpeechEvent::Level {
                    session_id: b,
                    rms: y,
                },
            ) => a == b && x.to_bits() == y.to_bits(),
            (
                SpeechEvent::Error {
                    session_id: a,
                    code: c1,
                    message: m1,
                },
                SpeechEvent::Error {
                    session_id: b,
                    code: c2,
                    message: m2,
                },
            ) => a == b && c1 == c2 && m1 == m2,
            _ => false,
        }
    }
}
impl Eq for SpeechEvent {}

/// Small self-contained base64 (RFC 4648 standard alphabet, padded).
pub mod b64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[(n >> 18) as usize & 63] as char);
            out.push(ALPHABET[(n >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(n >> 6) as usize & 63] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[n as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    pub fn decode(s: &str) -> Result<Vec<u8>, String> {
        let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        if clean.len() % 4 != 0 {
            return Err("base64 length must be a multiple of 4".into());
        }
        let val = |c: u8| -> Result<u32, String> {
            match c {
                b'A'..=b'Z' => Ok((c - b'A') as u32),
                b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
                b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
                b'+' => Ok(62),
                b'/' => Ok(63),
                _ => Err(format!("invalid base64 byte: {c}")),
            }
        };
        let mut out = Vec::with_capacity(clean.len() / 4 * 3);
        for (i, chunk) in clean.chunks(4).enumerate() {
            let last = i + 1 == clean.len() / 4;
            let pad = chunk.iter().filter(|&&c| c == b'=').count();
            if pad > 2 || (pad > 0 && !last) {
                return Err("invalid base64 padding".into());
            }
            let a = val(chunk[0])?;
            let b = val(chunk[1])?;
            let c = if chunk[2] == b'=' { 0 } else { val(chunk[2])? };
            let d = if chunk[3] == b'=' { 0 } else { val(chunk[3])? };
            let n = (a << 18) | (b << 12) | (c << 6) | d;
            out.push((n >> 16) as u8);
            if pad < 2 {
                out.push((n >> 8) as u8);
            }
            if pad < 1 {
                out.push(n as u8);
            }
        }
        Ok(out)
    }
}

/// Encode i16 PCM samples as base64 of little-endian bytes.
pub fn encode_pcm(samples: &[i16]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    b64::encode(&bytes)
}

/// Decode base64 PCM into i16 samples; rejects odd byte counts.
pub fn decode_pcm(s: &str) -> Result<Vec<i16>, String> {
    let bytes = b64::decode(s)?;
    if bytes.len() % 2 != 0 {
        return Err("PCM payload has odd byte count".into());
    }
    Ok(bytes
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect())
}

/// Root-mean-square level normalized to 0.0..=1.0 (for the microphone level meter).
pub fn rms_level(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples
        .iter()
        .map(|&s| {
            let v = s as f64 / 32768.0;
            v * v
        })
        .sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// Minimum voiced duration after VAD; clips shorter than this are reported as empty.
pub const MIN_SPEECH_MS: u64 = 200;
/// Maximum single utterance enforced by the worker (`ms`).
pub const MAX_UTTERANCE_MS: u64 = 60_000;
/// Hard cap for one hold-to-talk dictation session (`ms`); releasing the key stops it sooner.
pub const DICTATION_MAX_MS: u64 = 600_000;

pub fn duration_ms(samples: usize, sample_rate: u32) -> u64 {
    if sample_rate == 0 {
        return 0;
    }
    (samples as u64 * 1000) / sample_rate as u64
}

/// Speech worker wire helpers (uses the same framing/handshake as `ipc`).
pub struct SpeechWire;

impl SpeechWire {
    pub fn write<W: std::io::Write, T: Serialize>(w: &mut W, msg: &T) -> Result<(), FrameError> {
        write_frame(w, msg)
    }
    pub fn read<R: std::io::Read, T: serde::de::DeserializeOwned>(
        r: &mut R,
    ) -> Result<Option<T>, FrameError> {
        read_frame(r)
    }
    pub fn hello(version: &str) -> Hello {
        Hello::new(
            "cyime-media-speech",
            version,
            [SPEECH_ENGINE_ID.to_string()],
        )
    }
    pub fn welcome() -> Welcome {
        Welcome::accept(crate::CYIME_VERSION, vec![SPEECH_ENGINE_ID.to_string()])
    }
}

/// Timeout for a transcription request (whole-file transcription may take a while).
pub const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(600);
