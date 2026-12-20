//! Speech request/event state machine and the worker main loop.

use std::collections::HashSet;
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

struct ActiveSession {
    session_id: u64,
    mode: SpeechMode,
    processed_samples: u64,
    max_samples: u64,
    vad: StreamingVad,
    vad_enabled: bool,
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
    shutting_down: bool,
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
            shutting_down: false,
        }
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

    fn fail_new_session(events: &mut Vec<SpeechEvent>, session_id: u64, code: &str, message: impl Into<String>) {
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
            } => self.handle_start_session(session_id, mode, sample_rate, channels, language, &mut events),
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
            events.push(Self::state(active.session_id, SpeechSessionState::Cancelled));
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
            events.push(Self::state(active.session_id, SpeechSessionState::Cancelled));
        }
        self.backend.unload();
        let model_dir = self.model_config.take().map(|c| c.model_dir).unwrap_or_default();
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
            self.config.vad.max_utterance_ms.max(DICTATION_MAX_MS)
        } else {
            self.config.vad.max_utterance_ms.max(1)
        };
        let max_samples = ((AUDIO_SAMPLE_RATE as u64 * max_ms) / 1000).max(1);
        self.used_ids.insert(session_id);
        self.active = Some(ActiveSession {
            session_id,
            mode,
            processed_samples: 0,
            max_samples,
            vad: StreamingVad::new(self.config.vad.clone()),
            vad_enabled,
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
                events.push(Self::error(Some(session_id), "backend_error", err.to_string()));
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

        if let Some(text) = self.backend.partial(session_id) {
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
            events.push(Self::state(active.session_id, SpeechSessionState::Cancelled));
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
                events.push(Self::error(Some(session_id), "backend_error", err.to_string()));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::FixtureBackend;
    use cyime_protocol::encode_pcm;

    fn model_config() -> SpeechModelConfig {
        SpeechModelConfig {
            model_dir: "fixture-model".into(),
            language: "zh".into(),
            punctuation: true,
            vad: true,
        }
    }

    fn tone(ms: u64, amp: i16) -> Vec<i16> {
        let n = (AUDIO_SAMPLE_RATE as u64 * ms / 1000) as usize;
        (0..n)
            .map(|i| {
                let phase = i as f32 / AUDIO_SAMPLE_RATE as f32 * 440.0 * std::f32::consts::TAU;
                (phase.sin() * amp as f32) as i16
            })
            .collect()
    }

    fn loaded_worker() -> SpeechWorker<FixtureBackend> {
        let mut worker = SpeechWorker::new(FixtureBackend::new());
        let events = worker.handle(SpeechRequest::LoadModel(model_config()));
        assert!(matches!(
            events.as_slice(),
            [SpeechEvent::ModelState { loaded: true, .. }]
        ));
        worker
    }

    fn start(worker: &mut SpeechWorker<FixtureBackend>, id: u64, mode: SpeechMode) -> Vec<SpeechEvent> {
        worker.handle(SpeechRequest::StartSession {
            session_id: id,
            mode,
            sample_rate: AUDIO_SAMPLE_RATE,
            channels: AUDIO_CHANNELS,
            language: "zh".into(),
        })
    }

    fn audio(worker: &mut SpeechWorker<FixtureBackend>, id: u64, samples: &[i16]) -> Vec<SpeechEvent> {
        worker.handle(SpeechRequest::Audio {
            session_id: id,
            pcm_s16le_b64: encode_pcm(samples),
        })
    }

    fn error_code(events: &[SpeechEvent]) -> Option<&str> {
        events.iter().find_map(|e| match e {
            SpeechEvent::Error { code, .. } => Some(code.as_str()),
            _ => None,
        })
    }

    fn has_state(events: &[SpeechEvent], id: u64, want: SpeechSessionState) -> bool {
        events.iter().any(|e| {
            matches!(e, SpeechEvent::SessionState { session_id, state } if *session_id == id && *state == want)
        })
    }

    fn final_of(events: &[SpeechEvent]) -> Option<(&str, SpeechMode, u64, u64, &str)> {
        events.iter().find_map(|e| match e {
            SpeechEvent::Final {
                text,
                mode,
                duration_ms,
                latency_ms,
                engine,
                ..
            } => Some((text.as_str(), *mode, *duration_ms, *latency_ms, engine.as_str())),
            _ => None,
        })
    }

    #[test]
    fn load_model_emits_model_state() {
        let mut worker = SpeechWorker::new(FixtureBackend::new());
        let events = worker.handle(SpeechRequest::LoadModel(model_config()));
        assert_eq!(events.len(), 1);
        match &events[0] {
            SpeechEvent::ModelState {
                loaded,
                backend,
                model_dir,
                message,
            } => {
                assert!(*loaded);
                assert_eq!(backend, "fixture");
                assert_eq!(model_dir, "fixture-model");
                assert!(message.is_none());
            }
            other => panic!("unexpected event: {other:?}"),
        }
        assert!(worker.model_loaded());
        assert_eq!(worker.backend().loaded_config(), Some(&model_config()));
    }

    #[test]
    fn failed_model_load_blocks_sessions() {
        let mut worker = SpeechWorker::new(FixtureBackend::new().with_failing_load("missing model"));
        let events = worker.handle(SpeechRequest::LoadModel(model_config()));
        match &events[0] {
            SpeechEvent::ModelState { loaded, message, .. } => {
                assert!(!loaded);
                let message = message.as_deref().unwrap_or("");
                assert!(message.contains("missing model"), "message was {message}");
            }
            other => panic!("unexpected event: {other:?}"),
        }
        let events = start(&mut worker, 1, SpeechMode::Dictation);
        assert_eq!(error_code(&events), Some("model_not_loaded"));
        assert!(has_state(&events, 1, SpeechSessionState::Failed));
    }

    #[test]
    fn session_parameter_validation() {
        let mut worker = loaded_worker();

        let events = worker.handle(SpeechRequest::StartSession {
            session_id: 1,
            mode: SpeechMode::Dictation,
            sample_rate: 8000,
            channels: 1,
            language: "zh".into(),
        });
        assert_eq!(error_code(&events), Some("unsupported_sample_rate"));
        assert!(has_state(&events, 1, SpeechSessionState::Failed));

        let events = worker.handle(SpeechRequest::StartSession {
            session_id: 2,
            mode: SpeechMode::Dictation,
            sample_rate: 16000,
            channels: 2,
            language: "zh".into(),
        });
        assert_eq!(error_code(&events), Some("unsupported_channels"));
        assert!(has_state(&events, 2, SpeechSessionState::Failed));
        assert!(worker.active_session_id().is_none());
    }

    #[test]
    fn dictation_flow_emits_level_partial_and_single_final() {
        let mut worker = loaded_worker();
        let events = start(&mut worker, 10, SpeechMode::Dictation);
        assert!(matches!(
            events.as_slice(),
            [
                SpeechEvent::SessionState { state: SpeechSessionState::Started, .. },
                SpeechEvent::SessionState { state: SpeechSessionState::Listening, .. },
            ]
        ));

        let samples = tone(100, 8000);
        let events = audio(&mut worker, 10, &samples);
        assert!(events.iter().any(|e| matches!(e, SpeechEvent::Level { rms, .. } if *rms > 0.05)));
        assert!(events.iter().any(|e| matches!(e, SpeechEvent::Partial { text, .. } if !text.is_empty())));
        assert!(has_state(&events, 10, SpeechSessionState::Listening) == false);

        let events = worker.handle(SpeechRequest::Stop { session_id: 10 });
        assert!(has_state(&events, 10, SpeechSessionState::Processing));
        let (text, mode, duration, latency, engine) = final_of(&events).expect("final event");
        assert_eq!(text, "fixture:1600 samples");
        assert_eq!(mode, SpeechMode::Dictation);
        assert_eq!(duration, 100);
        assert!(latency <= 1000, "latency {latency} unexpectedly large");
        assert_eq!(engine, "fixture");
        assert!(has_state(&events, 10, SpeechSessionState::Finished));
        assert_eq!(worker.active_session_id(), None);

        // Final only once: second stop and more audio see no active session.
        let events = worker.handle(SpeechRequest::Stop { session_id: 10 });
        assert_eq!(error_code(&events), Some("unknown_session"));
        assert!(final_of(&events).is_none());
        let events = audio(&mut worker, 10, &samples);
        assert_eq!(error_code(&events), Some("unknown_session"));
    }

    #[test]
    fn final_echoes_transcribe_mode_and_custom_engine_reply() {
        let mut worker = SpeechWorker::new(FixtureBackend::new().with_reply("你好世界").with_engine("my-fixture"));
        worker.handle(SpeechRequest::LoadModel(model_config()));
        let events = start(&mut worker, 3, SpeechMode::Transcribe);
        assert!(has_state(&events, 3, SpeechSessionState::Listening));
        audio(&mut worker, 3, &tone(50, 6000));
        let events = worker.handle(SpeechRequest::Stop { session_id: 3 });
        let (text, mode, duration, _, engine) = final_of(&events).unwrap();
        assert_eq!(text, "你好世界");
        assert_eq!(mode, SpeechMode::Transcribe);
        assert_eq!(duration, 50);
        assert_eq!(engine, "my-fixture");
    }

    #[test]
    fn cancel_ends_session_and_unknown_ids_are_robust() {
        let mut worker = loaded_worker();
        let events = worker.handle(SpeechRequest::Audio {
            session_id: 42,
            pcm_s16le_b64: encode_pcm(&tone(20, 1000)),
        });
        assert_eq!(error_code(&events), Some("unknown_session"));
        let events = worker.handle(SpeechRequest::Stop { session_id: 42 });
        assert_eq!(error_code(&events), Some("unknown_session"));
        let events = worker.handle(SpeechRequest::Cancel { session_id: 42 });
        assert_eq!(error_code(&events), Some("unknown_session"));

        start(&mut worker, 5, SpeechMode::Dictation);
        audio(&mut worker, 5, &tone(100, 6000));
        let events = worker.handle(SpeechRequest::Cancel { session_id: 5 });
        assert!(has_state(&events, 5, SpeechSessionState::Cancelled));
        assert!(final_of(&events).is_none());
        assert_eq!(worker.active_session_id(), None);
        let events = audio(&mut worker, 5, &tone(20, 1000));
        assert_eq!(error_code(&events), Some("unknown_session"));
        // A new session id still works after cancel.
        let events = start(&mut worker, 6, SpeechMode::Dictation);
        assert!(has_state(&events, 6, SpeechSessionState::Listening));
    }

    #[test]
    fn out_of_order_and_duplicate_requests_are_robust() {
        let mut worker = loaded_worker();
        start(&mut worker, 7, SpeechMode::Dictation);
        // Duplicate start while active is rejected without breaking the active session.
        let events = start(&mut worker, 7, SpeechMode::Dictation);
        assert_eq!(error_code(&events), Some("duplicate_session"));
        assert_eq!(worker.active_session_id(), Some(7));
        // A start for another id while one is active is also a duplicate-style rejection.
        let events = start(&mut worker, 8, SpeechMode::Dictation);
        assert!(error_code(&events).is_some());
        assert_eq!(worker.active_session_id(), Some(7));
        // Audio for the wrong active id is rejected.
        let events = audio(&mut worker, 99, &tone(20, 6000));
        assert_eq!(error_code(&events), Some("unknown_session"));
        // Invalid audio keeps the session usable.
        let events = worker.handle(SpeechRequest::Audio {
            session_id: 7,
            pcm_s16le_b64: "!!!not-base64!!!".into(),
        });
        assert_eq!(error_code(&events), Some("invalid_audio"));
        let events = audio(&mut worker, 7, &tone(50, 6000));
        assert!(final_of(&events).is_none());
        let events = worker.handle(SpeechRequest::Stop { session_id: 7 });
        assert!(final_of(&events).is_some());
        assert!(has_state(&events, 7, SpeechSessionState::Finished));
        // Reusing an id after finish is refused.
        let events = start(&mut worker, 7, SpeechMode::Dictation);
        assert_eq!(error_code(&events), Some("duplicate_session"));
    }

    #[test]
    fn vad_silence_end_auto_finalizes_transcribe() {
        let mut worker = loaded_worker();
        start(&mut worker, 11, SpeechMode::Transcribe);
        let events = audio(&mut worker, 11, &tone(300, 8000));
        assert!(final_of(&events).is_none(), "300ms of speech must not finalize");

        let events = audio(&mut worker, 11, &vec![0i16; 16000 * 700 / 1000]);
        assert!(events.iter().any(|e| matches!(e, SpeechEvent::Level { .. })));
        let (text, mode, duration, _, _) = final_of(&events).expect("VAD silence should finalize");
        assert_eq!(text, "fixture:16000 samples");
        assert_eq!(mode, SpeechMode::Transcribe);
        assert_eq!(duration, 1000);
        assert!(has_state(&events, 11, SpeechSessionState::Processing));
        assert!(has_state(&events, 11, SpeechSessionState::Finished));
        assert_eq!(worker.active_session_id(), None);
    }

    #[test]
    fn dictation_ignores_vad_silence_until_release() {
        let mut worker = loaded_worker();
        start(&mut worker, 21, SpeechMode::Dictation);
        let events = audio(&mut worker, 21, &tone(300, 8000));
        assert!(final_of(&events).is_none(), "300ms of speech must not finalize");
        let events = audio(&mut worker, 21, &vec![0i16; 16000 * 1500 / 1000]);
        assert!(
            final_of(&events).is_none(),
            "dictation must keep listening through pauses until the key is released"
        );
        assert_eq!(worker.active_session_id(), Some(21));
        let events = audio(&mut worker, 21, &tone(200, 8000));
        assert!(final_of(&events).is_none());
        let events = worker.handle(SpeechRequest::Stop { session_id: 21 });
        let (text, mode, duration, _, _) = final_of(&events).expect("Stop should finalize");
        assert_eq!(text, "fixture:32000 samples");
        assert_eq!(mode, SpeechMode::Dictation);
        assert_eq!(duration, 2000);
        assert_eq!(worker.active_session_id(), None);
    }

    #[test]
    fn short_noise_burst_does_not_trigger_vad_stop() {
        let mut worker = loaded_worker();
        start(&mut worker, 12, SpeechMode::Dictation);
        let events = audio(&mut worker, 12, &tone(100, 8000));
        assert!(final_of(&events).is_none());
        let events = audio(&mut worker, 12, &vec![0i16; 16000 * 700 / 1000]);
        assert!(final_of(&events).is_none(), "sub-200ms speech must not finalize");
        assert_eq!(worker.active_session_id(), Some(12));
        let events = worker.handle(SpeechRequest::Stop { session_id: 12 });
        assert!(final_of(&events).is_some());
    }

    #[test]
    fn vad_disabled_ignores_silence_end() {
        let mut worker = SpeechWorker::new(FixtureBackend::new());
        let mut cfg = model_config();
        cfg.vad = false;
        worker.handle(SpeechRequest::LoadModel(cfg));
        start(&mut worker, 13, SpeechMode::Dictation);
        audio(&mut worker, 13, &tone(300, 8000));
        let events = audio(&mut worker, 13, &vec![0i16; 16000]);
        assert!(final_of(&events).is_none());
        assert_eq!(worker.active_session_id(), Some(13));
    }

    #[test]
    fn max_utterance_truncates_audio_and_auto_finalizes_transcribe() {
        let mut cfg = WorkerConfig::default();
        cfg.vad.max_utterance_ms = 1000;
        let mut worker = SpeechWorker::with_config(FixtureBackend::new(), cfg);
        worker.handle(SpeechRequest::LoadModel(model_config()));
        start(&mut worker, 14, SpeechMode::Transcribe);
        let events = audio(&mut worker, 14, &tone(1500, 8000));
        let (text, _, duration, _, _) = final_of(&events).expect("limit should finalize");
        assert_eq!(text, "fixture:16000 samples");
        assert_eq!(duration, 1000);
        assert!(has_state(&events, 14, SpeechSessionState::Finished));
        let events = audio(&mut worker, 14, &tone(100, 8000));
        assert_eq!(error_code(&events), Some("unknown_session"));
    }

    #[test]
    fn dictation_extends_cap_for_hold_mode() {
        let mut cfg = WorkerConfig::default();
        cfg.vad.max_utterance_ms = 1000;
        let mut worker = SpeechWorker::with_config(FixtureBackend::new(), cfg);
        worker.handle(SpeechRequest::LoadModel(model_config()));
        start(&mut worker, 22, SpeechMode::Dictation);
        let events = audio(&mut worker, 22, &tone(1500, 8000));
        assert!(
            final_of(&events).is_none(),
            "hold-to-talk must not be cut off by the transcribe utterance cap"
        );
        assert_eq!(worker.active_session_id(), Some(22));
        let events = worker.handle(SpeechRequest::Stop { session_id: 22 });
        let (text, _, duration, _, _) = final_of(&events).expect("Stop should finalize");
        assert_eq!(text, "fixture:24000 samples");
        assert_eq!(duration, 1500);
    }

    #[test]
    fn load_model_while_active_cancels_old_session() {
        let mut worker = loaded_worker();
        start(&mut worker, 15, SpeechMode::Dictation);
        audio(&mut worker, 15, &tone(100, 8000));
        let events = worker.handle(SpeechRequest::LoadModel(model_config()));
        assert_eq!(events.len(), 2);
        assert!(has_state(&events, 15, SpeechSessionState::Cancelled));
        assert!(matches!(events[1], SpeechEvent::ModelState { loaded: true, .. }));
        assert_eq!(worker.active_session_id(), None);
        let events = worker.handle(SpeechRequest::Stop { session_id: 15 });
        assert_eq!(error_code(&events), Some("unknown_session"));
    }

    #[test]
    fn shutdown_cancels_active_session_and_sets_flag() {
        let mut worker = loaded_worker();
        start(&mut worker, 16, SpeechMode::Dictation);
        audio(&mut worker, 16, &tone(100, 8000));
        let events = worker.handle(SpeechRequest::Shutdown);
        assert!(has_state(&events, 16, SpeechSessionState::Cancelled));
        assert!(worker.is_shutdown());
        assert_eq!(worker.active_session_id(), None);
    }

    #[test]
    fn unload_model_cancels_active_session_and_requires_reload() {
        let mut worker = loaded_worker();
        assert!(worker.model_loaded());
        assert!(worker.model_config().is_some());
        start(&mut worker, 17, SpeechMode::Dictation);
        audio(&mut worker, 17, &tone(100, 8000));
        let events = worker.handle(SpeechRequest::UnloadModel);
        assert!(has_state(&events, 17, SpeechSessionState::Cancelled));
        assert!(events.iter().any(|e| matches!(e, SpeechEvent::ModelState { loaded: false, .. })));
        assert!(!worker.model_loaded());
        assert!(worker.model_config().is_none());
        assert_eq!(worker.active_session_id(), None);
        let events = start(&mut worker, 18, SpeechMode::Dictation);
        assert_eq!(error_code(&events), Some("model_not_loaded"));
        let events = worker.handle(SpeechRequest::LoadModel(model_config()));
        assert!(matches!(events.as_slice(), [SpeechEvent::ModelState { loaded: true, .. }]));
    }
}
