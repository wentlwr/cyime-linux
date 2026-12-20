//! Speech/media worker for CyIME Linux.
//!
//! * [`worker::SpeechWorker`] implements the `SpeechRequest`/`SpeechEvent` state machine and
//!   [`worker::run_worker`] drives it over any `Read`/`Write` framing pair (e.g. stdio).
//! * [`backend::AsrBackend`] abstracts the recognizer: [`backend::FixtureBackend`] is
//!   deterministic for tests; [`sherpa::SherpaBackend`] links sherpa-onnx when the `sherpa`
//!   cargo feature is enabled.
//! * [`audio`] decodes WAV (and ffmpeg-supported files) to 16 kHz mono, provides an external
//!   process microphone source and file transcription with SRT export.
//! * [`hold`] is the pure hold-to-talk/toggle state machine.
//! * [`speech_tuning`] stores hotwords and speech settings as JSON under
//!   `XdgPaths::speech_tuning_dir()` with 0700/0600 permissions and atomic writes.

pub mod audio;
pub mod backend;
pub mod hold;
pub mod sherpa;
pub mod speech_tuning;
pub mod vad;
pub mod worker;

pub use audio::{
    decode_wav, decode_wav_bytes, default_mic_command, load_audio_16k, resample_linear, to_srt,
    transcribe_file, AudioError, DecodedAudio, MicSource, ProcessMic, Transcript,
    TranscriptSegment, TARGET_SAMPLE_RATE,
};
pub use backend::{AsrBackend, BackendError, FixtureBackend, SessionConfig};
pub use hold::{
    HoldAction, HoldConfig, HoldInput, HoldMode, HoldState, HoldToTalk, KeyCode, KeyEvent,
    KEY_ESCAPE, KEY_RIGHT_ALT, KEY_RIGHT_CTRL,
};
pub use sherpa::{SherpaBackend, ENGINE_NAME as SHERPA_ENGINE_NAME};
pub use speech_tuning::{
    load_hotwords, load_speech_config, load_speech_tuning, load_tuning, save_hotwords,
    save_speech_config, save_speech_tuning, save_tuning, SpeechTuning, SpeechTuningConfig,
    TuningError,
};
pub use vad::{
    rms_normalized, speech_regions, StreamingVad, VadConfig, VadStep, DEFAULT_FRAME_MS,
    DEFAULT_SILENCE_END_MS, DEFAULT_VAD_THRESHOLD,
};
pub use worker::{run_worker, SpeechWorker, WorkerConfig};
