//! ASR backend abstraction plus the deterministic fixture backend used in tests.

use cyime_protocol::{SpeechMode, SpeechModelConfig};

/// Errors surfaced by an [`AsrBackend`]. They are turned into `SpeechEvent::Error`
/// by the worker so a misbehaving model never kills the worker loop.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    #[error("model not loaded")]
    ModelNotLoaded,
    #[error("backend unavailable: {0}")]
    Unavailable(String),
    #[error("model error: {0}")]
    Model(String),
    #[error("session error: {0}")]
    Session(String),
    #[error("decode error: {0}")]
    Decode(String),
}

/// Per-session parameters passed to the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionConfig {
    pub session_id: u64,
    pub mode: SpeechMode,
    pub sample_rate: u32,
    pub channels: u16,
    pub language: String,
}

/// Consumer-facing recognition backend. The worker owns one backend value and drives it
/// synchronously; backends may accumulate samples internally until [`AsrBackend::finish`].
pub trait AsrBackend: Send {
    /// Stable engine identifier reported in `ModelState` and `SpeechEvent::Final`.
    fn name(&self) -> &str;

    /// Load (or reload) the model. Must succeed before `begin_session` on real backends.
    fn load(&mut self, config: &SpeechModelConfig) -> Result<(), BackendError>;

    /// Release the loaded model and any session state.
    fn unload(&mut self) {}

    /// Start a new recognition session. Only one session is active at a time.
    fn begin_session(&mut self, config: &SessionConfig) -> Result<(), BackendError>;

    /// Feed 16-bit mono PCM at 16 kHz. May be called many times per session.
    fn feed(&mut self, session_id: u64, samples: &[i16]) -> Result<(), BackendError>;

    /// Optional partial hypothesis for what has been fed so far.
    fn partial(&mut self, _session_id: u64) -> Option<String> {
        None
    }

    /// Finish the session and return the final text.
    fn finish(&mut self, session_id: u64) -> Result<String, BackendError>;

    /// Abandon the session and drop all buffered audio.
    fn cancel(&mut self, session_id: u64);
}

/// Deterministic backend for tests and for running the worker without a model.
///
/// The final text is either the fixed `reply` from configuration or
/// `fixture:<sample_count> samples`, so it only depends on the number of 16-bit samples
/// that were fed to the session.
#[derive(Debug, Clone)]
pub struct FixtureBackend {
    reply: Option<String>,
    engine: String,
    fail_load: bool,
    fail_message: Option<String>,
    loaded: Option<SpeechModelConfig>,
    session: Option<(u64, Vec<i16>)>,
}

impl Default for FixtureBackend {
    fn default() -> Self {
        FixtureBackend {
            reply: None,
            engine: "fixture".to_string(),
            fail_load: false,
            fail_message: None,
            loaded: None,
            session: None,
        }
    }
}

impl FixtureBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Use a fixed reply for every final result (default is derived from the sample count).
    pub fn with_reply(mut self, reply: impl Into<String>) -> Self {
        self.reply = Some(reply.into());
        self
    }

    /// Override the reported engine / backend name.
    pub fn with_engine(mut self, engine: impl Into<String>) -> Self {
        self.engine = engine.into();
        self
    }

    /// Make `load` fail with the given message, to exercise the error path.
    pub fn with_failing_load(mut self, message: impl Into<String>) -> Self {
        self.fail_load = true;
        self.fail_message = Some(message.into());
        self
    }

    /// Number of samples fed into the currently active session (0 when idle).
    pub fn buffered_len(&self) -> usize {
        self.session.as_ref().map(|(_, s)| s.len()).unwrap_or(0)
    }

    /// Whether a session is currently open.
    pub fn has_session(&self) -> bool {
        self.session.is_some()
    }

    /// Last model config passed to `load`.
    pub fn loaded_config(&self) -> Option<&SpeechModelConfig> {
        self.loaded.as_ref()
    }

    fn final_text(&self, sample_count: usize) -> String {
        match &self.reply {
            Some(reply) => reply.clone(),
            None => format!("fixture:{sample_count} samples"),
        }
    }
}

impl AsrBackend for FixtureBackend {
    fn name(&self) -> &str {
        &self.engine
    }

    fn load(&mut self, config: &SpeechModelConfig) -> Result<(), BackendError> {
        if self.fail_load {
            return Err(BackendError::Model(
                self.fail_message
                    .clone()
                    .unwrap_or_else(|| "fixture load failure".to_string()),
            ));
        }
        self.loaded = Some(config.clone());
        Ok(())
    }

    fn begin_session(&mut self, config: &SessionConfig) -> Result<(), BackendError> {
        if self.session.is_some() {
            self.session = None;
        }
        self.session = Some((config.session_id, Vec::new()));
        Ok(())
    }

    fn feed(&mut self, session_id: u64, samples: &[i16]) -> Result<(), BackendError> {
        match self.session.as_mut() {
            Some((id, buf)) if *id == session_id => {
                buf.extend_from_slice(samples);
                Ok(())
            }
            _ => Err(BackendError::Session(format!(
                "no active fixture session for id {session_id}"
            ))),
        }
    }

    fn partial(&mut self, session_id: u64) -> Option<String> {
        match self.session.as_ref() {
            Some((id, buf)) if *id == session_id && !buf.is_empty() => {
                Some(format!("{}…", self.final_text(buf.len())))
            }
            _ => None,
        }
    }

    fn finish(&mut self, session_id: u64) -> Result<String, BackendError> {
        match self.session.take() {
            Some((id, buf)) if id == session_id => Ok(self.final_text(buf.len())),
            Some(other) => {
                self.session = Some(other);
                Err(BackendError::Session(format!(
                    "fixture session id mismatch: got {session_id}"
                )))
            }
            None => Err(BackendError::Session(format!(
                "no active fixture session for id {session_id}"
            ))),
        }
    }

    fn cancel(&mut self, _session_id: u64) {
        self.session = None;
    }
}
