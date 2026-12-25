//! Speech request/event state machine and the worker main loop.

use std::collections::{HashSet, VecDeque};
use std::io::{Read, Write};
use std::time::Instant;

use cyime_protocol::{
    decode_pcm, duration_ms, FrameError, Hello, SpeechEvent, SpeechMode, SpeechModelConfig,
    SpeechRequest, SpeechSessionState, SpeechWire, Welcome, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE,
    DICTATION_MAX_MS, PROTOCOL_VERSION,
};

use crate::backend::{AsrBackend, SessionConfig};
use crate::vad::{rms_normalized, StreamingVad, VadConfig};

/// Worker-level configuration (VAD thresholds and utterance limits).
#[derive(Debug, Clone, Default)]
pub struct WorkerConfig {
    pub vad: VadConfig,
}

const MAX_TRACKED_IDS: usize = 4096;

struct ActiveSession {
    session_id: u64,
    mode: SpeechMode,
    processed_samples: u64,
    max_samples: u64,
    vad: StreamingVad,
    vad_enabled: bool,
    partial_results: bool,
    last_partial: Option<String>,
}

/// State machine turning `SpeechRequest` into `SpeechEvent`s for one backend.
pub struct SpeechWorker<B: AsrBackend> {
    backend: B,
    config: WorkerConfig,
    model_loaded: bool,
    model_config: Option<SpeechModelConfig>,
    active: Option<ActiveSession>,
    used_ids: HashSet<u64>,
    used_order: VecDeque<u64>,
    shutting_down: bool,
    dictation_max_ms: u64,
    partial_results: bool,
}

impl<B: AsrBackend> SpeechWorker<B> {
    pub fn new(backend: B) -> Self {
        Self::with_config(backend, WorkerConfig::default())
    }

    pub fn with_config(backend: B, config: WorkerConfig) -> Self {
        SpeechWorker {
            backend,
            config,
            model_loaded: false,
            model_config: None,
            active: None,
            used_ids: HashSet::new(),
            used_order: VecDeque::new(),
            shutting_down: false,
            dictation_max_ms: DICTATION_MAX_MS,
            partial_results: true,
        }
    }

    /// Options are captured at session start and never extend an active recording.
    pub fn set_dictation_options(&mut self, max_seconds: u32, partial_results: bool) {
        self.dictation_max_ms = (u64::from(max_seconds) * 1000).clamp(1, DICTATION_MAX_MS);
        self.partial_results = partial_results;
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn model_loaded(&self) -> bool {
        self.model_loaded
    }

    /// Configuration of the currently loaded model, when one is loaded.
    pub fn model_config(&self) -> Option<&SpeechModelConfig> {
        self.model_config.as_ref()
    }

    pub fn active_session_id(&self) -> Option<u64> {
        self.active.as_ref().map(|a| a.session_id)
    }

    pub fn is_shutdown(&self) -> bool {
        self.shutting_down
    }

    fn error(session_id: Option<u64>, code: &str, message: impl Into<String>) -> SpeechEvent {
        SpeechEvent::Error {
            session_id,
            code: code.to_string(),
            message: message.into(),
        }
    }

    fn state(session_id: u64, state: SpeechSessionState) -> SpeechEvent {
        SpeechEvent::SessionState { session_id, state }
    }

    fn fail_new_session(
        events: &mut Vec<SpeechEvent>,
        session_id: u64,
        code: &str,
        message: impl Into<String>,
    ) {
        events.push(Self::error(Some(session_id), code, message));
        events.push(Self::state(session_id, SpeechSessionState::Failed));
    }

    /// Process one request, returning the events to send back in order.
    pub fn handle(&mut self, request: SpeechRequest) -> Vec<SpeechEvent> {
        let mut events = Vec::new();
        match request {
            SpeechRequest::LoadModel(config) => self.handle_load_model(config, &mut events),
            SpeechRequest::UnloadModel => self.handle_unload_model(&mut events),
            SpeechRequest::StartSession {
                session_id,
                mode,
                sample_rate,
                channels,
                language,
            } => self.handle_start_session(
                session_id,
                mode,
                sample_rate,
                channels,
                language,
                &mut events,
            ),
            SpeechRequest::Audio {
                session_id,
                pcm_s16le_b64,
            } => self.handle_audio(session_id, &pcm_s16le_b64, &mut events),
            SpeechRequest::Stop { session_id } => self.handle_stop(session_id, &mut events),
            SpeechRequest::Cancel { session_id } => self.handle_cancel(session_id, &mut events),
            SpeechRequest::Shutdown => self.handle_shutdown(&mut events),
        }
        events
    }

    fn handle_load_model(&mut self, config: SpeechModelConfig, events: &mut Vec<SpeechEvent>) {
        if let Some(active) = self.active.take() {
            self.backend.cancel(active.session_id);
            events.push(Self::state(
                active.session_id,
                SpeechSessionState::Cancelled,
            ));
        }
        match self.backend.load(&config) {
            Ok(()) => {
                self.model_loaded = true;
                self.model_config = Some(config.clone());
                events.push(SpeechEvent::ModelState {
                    loaded: true,
                    backend: self.backend.name().to_string(),
                    model_dir: config.model_dir,
                    message: None,
                });
            }
            Err(err) => {
                self.model_loaded = false;
                self.model_config = None;
                events.push(SpeechEvent::ModelState {
                    loaded: false,
                    backend: self.backend.name().to_string(),
                    model_dir: config.model_dir,
                    message: Some(err.to_string()),
                });
            }
        }
    }

    fn handle_unload_model(&mut self, events: &mut Vec<SpeechEvent>) {
        if let Some(active) = self.active.take() {
            self.backend.cancel(active.session_id);
            events.push(Self::state(
                active.session_id,
                SpeechSessionState::Cancelled,
            ));
        }
        self.backend.unload();
        let model_dir = self
            .model_config
            .take()
            .map(|c| c.model_dir)
            .unwrap_or_default();
        self.model_loaded = false;
        events.push(SpeechEvent::ModelState {
            loaded: false,
            backend: self.backend.name().to_string(),
            model_dir,
            message: None,
        });
    }

    fn handle_start_session(
        &mut self,
        session_id: u64,
        mode: SpeechMode,
        sample_rate: u32,
        channels: u16,
        language: String,
        events: &mut Vec<SpeechEvent>,
    ) {
        if sample_rate != AUDIO_SAMPLE_RATE {
            Self::fail_new_session(
                events,
                session_id,
                "unsupported_sample_rate",
                format!("sample_rate must be {AUDIO_SAMPLE_RATE}, got {sample_rate}"),
            );
            return;
        }
        if channels != AUDIO_CHANNELS {
            Self::fail_new_session(
                events,
                session_id,
                "unsupported_channels",
                format!("channels must be {AUDIO_CHANNELS}, got {channels}"),
            );
            return;
        }
        if !self.model_loaded {
            Self::fail_new_session(
                events,
                session_id,
                "model_not_loaded",
                "load a speech model before starting a session",
            );
            return;
        }
        if let Some(active) = self.active.as_ref() {
            if active.session_id == session_id {
                events.push(Self::error(
                    Some(session_id),
                    "duplicate_session",
                    format!("session id {session_id} is already active"),
                ));
            } else {
                events.push(Self::error(
                    Some(session_id),
                    "session_active",
                    format!(
                        "session {} is still active; stop or cancel it first",
                        active.session_id
                    ),
                ));
            }
            return;
        }
        if self.used_ids.contains(&session_id) {
            events.push(Self::error(
                Some(session_id),
                "duplicate_session",
                format!("session id {session_id} was already used"),
            ));
            return;
        }

        let language = if language.trim().is_empty() {
            self.model_config
                .as_ref()
                .map(|c| c.language.clone())
                .unwrap_or_else(|| "auto".to_string())
        } else {
            language
        };
        let vad_enabled = self.model_config.as_ref().map(|c| c.vad).unwrap_or(true);
        let session_config = SessionConfig {
            session_id,
            mode,
            sample_rate,
            channels,
            language,
        };
        if let Err(err) = self.backend.begin_session(&session_config) {
            Self::fail_new_session(events, session_id, "backend_error", err.to_string());
            return;
        }

        let max_ms = if mode == SpeechMode::Dictation {
            self.dictation_max_ms
        } else {
            self.config.vad.max_utterance_ms.max(1)
        };
        let max_samples = ((AUDIO_SAMPLE_RATE as u64 * max_ms) / 1000).max(1);
        self.used_ids.insert(session_id);
        self.used_order.push_back(session_id);
        while self.used_order.len() > MAX_TRACKED_IDS {
            if let Some(old) = self.used_order.pop_front() {
                self.used_ids.remove(&old);
            }
        }
        self.active = Some(ActiveSession {
            session_id,
            mode,
            processed_samples: 0,
            max_samples,
            vad: StreamingVad::new(self.config.vad.clone()),
            vad_enabled,
            partial_results: self.partial_results,
            last_partial: None,
        });
        events.push(Self::state(session_id, SpeechSessionState::Started));
        events.push(Self::state(session_id, SpeechSessionState::Listening));
    }

    fn handle_audio(&mut self, session_id: u64, pcm_b64: &str, events: &mut Vec<SpeechEvent>) {
        let Some(active) = self.active.as_ref() else {
            events.push(Self::error(
                Some(session_id),
                "unknown_session",
                format!("no active session with id {session_id}"),
            ));
            return;
        };
        if active.session_id != session_id {
            events.push(Self::error(
                Some(session_id),
                "unknown_session",
                format!("no active session with id {session_id}"),
            ));
            return;
        }

        let samples = match decode_pcm(pcm_b64) {
            Ok(samples) => samples,
            Err(err) => {
                events.push(Self::error(Some(session_id), "invalid_audio", err));
                return;
            }
        };

        let rms = rms_normalized(&samples);
        events.push(SpeechEvent::Level { session_id, rms });

        let remaining = {
            let active = self.active.as_ref().expect("checked above");
            active.max_samples.saturating_sub(active.processed_samples)
        };
        let take = (samples.len() as u64).min(remaining) as usize;
        let feed_part = &samples[..take];

        let mut silence_end = false;
        if take > 0 {
            if let Err(err) = self.backend.feed(session_id, feed_part) {
                self.backend.cancel(session_id);
                self.active = None;
                events.push(Self::error(
                    Some(session_id),
                    "backend_error",
                    err.to_string(),
                ));
                events.push(Self::state(session_id, SpeechSessionState::Failed));
                return;
            }
            if let Some(active) = self.active.as_mut() {
                active.processed_samples += take as u64;
                if active.vad_enabled {
                    let step = active.vad.feed(feed_part);
                    silence_end = step.silence_end;
                }
            }
        }

        if let Some(text) = self
            .active
            .as_ref()
            .filter(|a| a.partial_results)
            .and_then(|_| self.backend.partial(session_id))
        {
            if let Some(active) = self.active.as_mut() {
                if !text.is_empty() && active.last_partial.as_deref() != Some(text.as_str()) {
                    active.last_partial = Some(text.clone());
                    events.push(SpeechEvent::Partial { session_id, text });
                }
            }
        }

        let limit_reached = self
            .active
            .as_ref()
            .map(|a| a.processed_samples >= a.max_samples)
            .unwrap_or(false);
        let is_dictation = self
            .active
            .as_ref()
            .map(|a| a.mode == SpeechMode::Dictation)
            .unwrap_or(false);
        if limit_reached || (silence_end && !is_dictation) {
            self.finalize(events);
        }
    }

    fn handle_stop(&mut self, session_id: u64, events: &mut Vec<SpeechEvent>) {
        match self.active.as_ref() {
            Some(active) if active.session_id == session_id => self.finalize(events),
            _ => events.push(Self::error(
                Some(session_id),
                "unknown_session",
                format!("no active session with id {session_id}"),
            )),
        }
    }

    fn handle_cancel(&mut self, session_id: u64, events: &mut Vec<SpeechEvent>) {
        match self.active.take() {
            Some(active) if active.session_id == session_id => {
                self.backend.cancel(session_id);
                events.push(Self::state(session_id, SpeechSessionState::Cancelled));
            }
            Some(other) => {
                self.active = Some(other);
                events.push(Self::error(
                    Some(session_id),
                    "unknown_session",
                    format!("no active session with id {session_id}"),
                ));
            }
            None => events.push(Self::error(
                Some(session_id),
                "unknown_session",
                format!("no active session with id {session_id}"),
            )),
        }
    }

    fn handle_shutdown(&mut self, events: &mut Vec<SpeechEvent>) {
        self.shutting_down = true;
        if let Some(active) = self.active.take() {
            self.backend.cancel(active.session_id);
            events.push(Self::state(
                active.session_id,
                SpeechSessionState::Cancelled,
            ));
        }
    }

    /// Finish the active session (if any): Processing → Final (once) → Finished.
    fn finalize(&mut self, events: &mut Vec<SpeechEvent>) {
        let Some(active) = self.active.take() else {
            return;
        };
        let session_id = active.session_id;
        events.push(Self::state(session_id, SpeechSessionState::Processing));
        let started = Instant::now();
        match self.backend.finish(session_id) {
            Ok(text) => {
                let latency_ms = started.elapsed().as_millis() as u64;
                events.push(SpeechEvent::Final {
                    session_id,
                    text,
                    mode: active.mode,
                    duration_ms: duration_ms(active.processed_samples as usize, AUDIO_SAMPLE_RATE),
                    latency_ms,
                    engine: self.backend.name().to_string(),
                });
                events.push(Self::state(session_id, SpeechSessionState::Finished));
            }
            Err(err) => {
                events.push(Self::error(
                    Some(session_id),
                    "backend_error",
                    err.to_string(),
                ));
                events.push(Self::state(session_id, SpeechSessionState::Failed));
            }
        }
    }
}

/// Serve the speech worker protocol over `reader`/`writer` until `Shutdown`, EOF or a fatal
/// framing error. Begins with the standard `Hello` → `Welcome` handshake.
///
/// Peer disconnects, oversized frames and EOF end the loop cleanly (`Ok(())`); malformed
/// JSON frames produce a `SpeechEvent::Error { code: "invalid_request" }` and processing
/// continues.
pub fn run_worker<R: Read, W: Write, B: AsrBackend>(
    mut reader: R,
    mut writer: W,
    backend: B,
) -> Result<(), FrameError> {
    let hello: Option<Hello> = match SpeechWire::read(&mut reader) {
        Ok(hello) => hello,
        Err(FrameError::Io(_)) | Err(FrameError::Json(_)) | Err(FrameError::TooLarge(_)) => {
            return Ok(());
        }
        Err(err) => return Err(err),
    };
    let Some(hello) = hello else {
        return Ok(());
    };
    if hello.protocol_version != PROTOCOL_VERSION {
        let reject = Welcome::reject(format!(
            "protocol version mismatch: peer={} local={PROTOCOL_VERSION}",
            hello.protocol_version
        ));
        let _ = SpeechWire::write(&mut writer, &reject);
        return Ok(());
    }
    if SpeechWire::write(&mut writer, &SpeechWire::welcome()).is_err() {
        return Ok(());
    }

    let mut worker = SpeechWorker::new(backend);
    loop {
        match SpeechWire::read::<_, SpeechRequest>(&mut reader) {
            Ok(Some(request)) => {
                let events = worker.handle(request);
                for event in &events {
                    if SpeechWire::write(&mut writer, event).is_err() {
                        return Ok(());
                    }
                }
                if worker.is_shutdown() {
                    break;
                }
            }
            Ok(None) => break,
            Err(FrameError::Json(err)) => {
                let event = SpeechEvent::Error {
                    session_id: None,
                    code: "invalid_request".to_string(),
                    message: err.to_string(),
                };
                if SpeechWire::write(&mut writer, &event).is_err() {
                    break;
                }
            }
            Err(FrameError::Io(_))
            | Err(FrameError::TooLarge(_))
            | Err(FrameError::VersionMismatch { .. }) => break,
        }
    }
    Ok(())
}
