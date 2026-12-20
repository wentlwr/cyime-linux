//! sherpa-onnx offline ASR backend.
//!
//! Enabled with the `sherpa` cargo feature. `build.rs` requires `CYIME_SHERPA_LIB_DIR` to point
//! at the directory containing `libsherpa-onnx-c-api.so` and links against it. The FFI layout
//! follows the sherpa-onnx 2.0.3 C API (`SherpaOnnxOfflineRecognizerConfig` and friends).
//! Without the feature, [`SherpaBackend`] is a stub whose `load` reports `Unavailable`.

/// Engine identifier reported by the sherpa backend.
pub const ENGINE_NAME: &str = "sherpa-onnx";

#[cfg(feature = "sherpa")]
mod imp {
    use std::ffi::{CStr, CString};
    use std::path::{Path, PathBuf};

    use cyime_protocol::{SpeechModelConfig, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};

    use super::ENGINE_NAME;
    use crate::backend::{AsrBackend, BackendError, SessionConfig};

    #[allow(non_camel_case_types)]
    mod ffi {
        use std::os::raw::c_char;

        #[repr(C)]
        pub struct SherpaOnnxOfflineRecognizer {
            _private: [u8; 0],
        }

        #[repr(C)]
        pub struct SherpaOnnxOfflineStream {
            _private: [u8; 0],
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxFeatureConfig {
            pub sample_rate: i32,
            pub feature_dim: i32,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineTransducerModelConfig {
            pub encoder: *const c_char,
            pub decoder: *const c_char,
            pub joiner: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineParaformerModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineNemoEncDecCtcModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineWhisperModelConfig {
            pub encoder: *const c_char,
            pub decoder: *const c_char,
            pub language: *const c_char,
            pub task: *const c_char,
            pub tail_paddings: i32,
            pub enable_token_timestamps: i32,
            pub enable_segment_timestamps: i32,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineTdnnModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineSenseVoiceModelConfig {
            pub model: *const c_char,
            pub language: *const c_char,
            pub use_itn: i32,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineMoonshineModelConfig {
            pub preprocessor: *const c_char,
            pub encoder: *const c_char,
            pub uncached_decoder: *const c_char,
            pub cached_decoder: *const c_char,
            pub merged_decoder: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineFireRedAsrModelConfig {
            pub encoder: *const c_char,
            pub decoder: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineDolphinModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineZipformerCtcModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineCanaryModelConfig {
            pub encoder: *const c_char,
            pub decoder: *const c_char,
            pub src_lang: *const c_char,
            pub tgt_lang: *const c_char,
            pub use_pnc: i32,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineWenetCtcModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineOmnilingualAsrCtcModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineMedAsrCtcModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineFunASRNanoModelConfig {
            pub encoder_adaptor: *const c_char,
            pub llm: *const c_char,
            pub embedding: *const c_char,
            pub tokenizer: *const c_char,
            pub system_prompt: *const c_char,
            pub user_prompt: *const c_char,
            pub max_new_tokens: i32,
            pub temperature: f32,
            pub top_p: f32,
            pub seed: i32,
            pub language: *const c_char,
            pub itn: i32,
            pub hotwords: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineFireRedAsrCtcModelConfig {
            pub model: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineQwen3ASRModelConfig {
            pub conv_frontend: *const c_char,
            pub encoder: *const c_char,
            pub decoder: *const c_char,
            pub tokenizer: *const c_char,
            pub max_total_len: i32,
            pub max_new_tokens: i32,
            pub temperature: f32,
            pub top_p: f32,
            pub seed: i32,
            pub hotwords: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineCohereTranscribeModelConfig {
            pub encoder: *const c_char,
            pub decoder: *const c_char,
            pub language: *const c_char,
            pub use_punct: i32,
            pub use_itn: i32,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineModelConfig {
            pub transducer: SherpaOnnxOfflineTransducerModelConfig,
            pub paraformer: SherpaOnnxOfflineParaformerModelConfig,
            pub nemo_ctc: SherpaOnnxOfflineNemoEncDecCtcModelConfig,
            pub whisper: SherpaOnnxOfflineWhisperModelConfig,
            pub tdnn: SherpaOnnxOfflineTdnnModelConfig,
            pub tokens: *const c_char,
            pub num_threads: i32,
            pub debug: i32,
            pub provider: *const c_char,
            pub model_type: *const c_char,
            pub modeling_unit: *const c_char,
            pub bpe_vocab: *const c_char,
            pub telespeech_ctc: *const c_char,
            pub sense_voice: SherpaOnnxOfflineSenseVoiceModelConfig,
            pub moonshine: SherpaOnnxOfflineMoonshineModelConfig,
            pub fire_red_asr: SherpaOnnxOfflineFireRedAsrModelConfig,
            pub dolphin: SherpaOnnxOfflineDolphinModelConfig,
            pub zipformer_ctc: SherpaOnnxOfflineZipformerCtcModelConfig,
            pub canary: SherpaOnnxOfflineCanaryModelConfig,
            pub wenet_ctc: SherpaOnnxOfflineWenetCtcModelConfig,
            pub omnilingual: SherpaOnnxOfflineOmnilingualAsrCtcModelConfig,
            pub medasr: SherpaOnnxOfflineMedAsrCtcModelConfig,
            pub funasr_nano: SherpaOnnxOfflineFunASRNanoModelConfig,
            pub fire_red_asr_ctc: SherpaOnnxOfflineFireRedAsrCtcModelConfig,
            pub qwen3_asr: SherpaOnnxOfflineQwen3ASRModelConfig,
            pub cohere_transcribe: SherpaOnnxOfflineCohereTranscribeModelConfig,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineLMConfig {
            pub model: *const c_char,
            pub scale: f32,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxHomophoneReplacerConfig {
            pub dict_dir: *const c_char,
            pub lexicon: *const c_char,
            pub rule_fsts: *const c_char,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineCtcFstDecoderConfig {
            pub graph: *const c_char,
            pub max_active: i32,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct SherpaOnnxOfflineRecognizerConfig {
            pub feat_config: SherpaOnnxFeatureConfig,
            pub model_config: SherpaOnnxOfflineModelConfig,
            pub lm_config: SherpaOnnxOfflineLMConfig,
            pub decoding_method: *const c_char,
            pub max_active_paths: i32,
            pub hotwords_file: *const c_char,
            pub hotwords_score: f32,
            pub rule_fsts: *const c_char,
            pub rule_fars: *const c_char,
            pub blank_penalty: f32,
            pub hr: SherpaOnnxHomophoneReplacerConfig,
            pub ctc_fst_decoder_config: SherpaOnnxOfflineCtcFstDecoderConfig,
        }

        #[repr(C)]
        pub struct SherpaOnnxOfflineRecognizerResult {
            pub text: *const c_char,
            pub timestamps: *mut f32,
            pub count: i32,
            pub tokens: *const c_char,
            pub tokens_arr: *const *const c_char,
            pub json: *const c_char,
            pub lang: *const c_char,
            pub emotion: *const c_char,
            pub event: *const c_char,
            pub durations: *mut f32,
            pub ys_log_probs: *mut f32,
            pub segment_timestamps: *const f32,
            pub segment_durations: *const f32,
            pub segment_texts: *const c_char,
            pub segment_texts_arr: *const *const c_char,
            pub segment_count: i32,
        }

        extern "C" {
            pub fn SherpaOnnxCreateOfflineRecognizer(
                config: *const SherpaOnnxOfflineRecognizerConfig,
            ) -> *const SherpaOnnxOfflineRecognizer;
            pub fn SherpaOnnxDestroyOfflineRecognizer(
                recognizer: *const SherpaOnnxOfflineRecognizer,
            );
            pub fn SherpaOnnxCreateOfflineStream(
                recognizer: *const SherpaOnnxOfflineRecognizer,
            ) -> *const SherpaOnnxOfflineStream;
            pub fn SherpaOnnxDestroyOfflineStream(stream: *const SherpaOnnxOfflineStream);
            pub fn SherpaOnnxAcceptWaveformOffline(
                stream: *const SherpaOnnxOfflineStream,
                sample_rate: i32,
                samples: *const f32,
                n: i32,
            );
            pub fn SherpaOnnxDecodeOfflineStream(
                recognizer: *const SherpaOnnxOfflineRecognizer,
                stream: *const SherpaOnnxOfflineStream,
            );
            pub fn SherpaOnnxGetOfflineStreamResult(
                stream: *const SherpaOnnxOfflineStream,
            ) -> *const SherpaOnnxOfflineRecognizerResult;
            pub fn SherpaOnnxDestroyOfflineRecognizerResult(
                r: *const SherpaOnnxOfflineRecognizerResult,
            );
        }
    }

    struct RecognizerHandle(*const ffi::SherpaOnnxOfflineRecognizer);

    unsafe impl Send for RecognizerHandle {}

    impl Drop for RecognizerHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ffi::SherpaOnnxDestroyOfflineRecognizer(self.0) };
            }
        }
    }

    struct StreamGuard(*const ffi::SherpaOnnxOfflineStream);

    impl Drop for StreamGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ffi::SherpaOnnxDestroyOfflineStream(self.0) };
            }
        }
    }

    struct ResultGuard(*const ffi::SherpaOnnxOfflineRecognizerResult);

    impl Drop for ResultGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ffi::SherpaOnnxDestroyOfflineRecognizerResult(self.0) };
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ModelArch {
        SenseVoice,
        Paraformer,
        Transducer,
    }

    #[derive(Debug, Clone, PartialEq)]
    struct TransducerFiles {
        encoder: PathBuf,
        decoder: PathBuf,
        joiner: PathBuf,
        modeling_unit: Option<String>,
        bpe_vocab: Option<PathBuf>,
        decoding_method: String,
        max_active_paths: i32,
        blank_penalty: f32,
        hotwords_score: f32,
    }

    #[derive(Debug)]
    struct ModelFiles {
        model: PathBuf,
        tokens: PathBuf,
        arch: ModelArch,
        transducer: Option<TransducerFiles>,
    }

    fn simple_model_files(model: PathBuf, tokens: PathBuf, arch: ModelArch) -> ModelFiles {
        ModelFiles {
            model,
            tokens,
            arch,
            transducer: None,
        }
    }

    fn transducer_metadata(base: &Path) -> Option<(PathBuf, TransducerFiles)> {
        let text = std::fs::read_to_string(base.join("vinput-model.json")).ok()?;
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        let model = &value["model"];
        let transducer = &model["transducer"];
        let join = |name: &str| base.join(name);
        let encoder = join(transducer["encoder"].as_str()?);
        let decoder = join(transducer["decoder"].as_str()?);
        let joiner = join(transducer["joiner"].as_str()?);
        let tokens = join(model["tokens"].as_str().unwrap_or("tokens.txt"));
        if !encoder.is_file() || !decoder.is_file() || !joiner.is_file() || !tokens.is_file() {
            return None;
        }
        let bpe_vocab = model["bpe_vocab"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(join)
            .filter(|p| p.is_file());
        let modeling_unit = model["modeling_unit"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let recognizer = &value["recognizer"];
        let decoding_method = recognizer["decoding_method"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("modified_beam_search")
            .to_string();
        let max_active_paths = recognizer["max_active_paths"]
            .as_i64()
            .unwrap_or(4)
            .max(1) as i32;
        let blank_penalty = recognizer["blank_penalty"].as_f64().unwrap_or(0.0) as f32;
        let hotwords_score = recognizer["hotwords_score"].as_f64().unwrap_or(1.5) as f32;
        Some((
            tokens,
            TransducerFiles {
                encoder,
                decoder,
                joiner,
                modeling_unit,
                bpe_vocab,
                decoding_method,
                max_active_paths,
                blank_penalty,
                hotwords_score,
            },
        ))
    }

    fn onnx_with_prefix(base: &Path, prefix: &str) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = std::fs::read_dir(base)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    return false;
                };
                path.is_file() && name.starts_with(prefix) && name.ends_with(".onnx")
            })
            .collect();
        candidates.sort_by_key(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            (!name.contains("int8"), path.clone())
        });
        candidates.into_iter().next()
    }

    fn transducer_scan(base: &Path) -> Option<(PathBuf, TransducerFiles)> {
        let tokens = base.join("tokens.txt");
        if !tokens.is_file() {
            return None;
        }
        let encoder = onnx_with_prefix(base, "encoder")?;
        let decoder = onnx_with_prefix(base, "decoder")?;
        let joiner = onnx_with_prefix(base, "joiner")?;
        let bpe_vocab = Some(base.join("bpe.vocab")).filter(|path| path.is_file());
        let modeling_unit = bpe_vocab.as_ref().map(|_| "bpe".to_string());
        Some((
            tokens,
            TransducerFiles {
                encoder,
                decoder,
                joiner,
                modeling_unit,
                bpe_vocab,
                decoding_method: "modified_beam_search".to_string(),
                max_active_paths: 4,
                blank_penalty: 0.0,
                hotwords_score: 1.5,
            },
        ))
    }

    fn transducer_layout(base: &Path) -> Option<(PathBuf, TransducerFiles)> {
        transducer_metadata(base).or_else(|| transducer_scan(base))
    }

    fn expand_tilde(dir: &str) -> PathBuf {
        if let Some(rest) = dir.strip_prefix("~/") {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home).join(rest);
            }
        }
        PathBuf::from(dir)
    }

    fn first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
        candidates.iter().find(|p| p.is_file()).cloned()
    }

    fn model_candidates(base: &Path) -> Vec<PathBuf> {
        vec![
            base.join("model.onnx"),
            base.join("model.int8.onnx"),
        ]
    }

    fn tokens_candidates(base: &Path) -> Vec<PathBuf> {
        vec![base.join("tokens.txt")]
    }

    fn detect_model_files(dir: &Path) -> Result<ModelFiles, BackendError> {
        if !dir.exists() {
            return Err(BackendError::Model(format!(
                "model directory not found: {}",
                dir.display()
            )));
        }
        if dir.is_file() {
            let model = dir.to_path_buf();
            let parent = model
                .parent()
                .ok_or_else(|| BackendError::Model("model file has no parent directory".into()))?;
            let tokens = first_existing(&tokens_candidates(parent)).ok_or_else(|| {
                BackendError::Model(format!("tokens.txt not found in {}", parent.display()))
            })?;
            let lower = model.to_string_lossy().to_lowercase();
            let arch = if lower.contains("paraformer") {
                ModelArch::Paraformer
            } else {
                ModelArch::SenseVoice
            };
            return Ok(simple_model_files(model, tokens, arch));
        }

        // Explicit vinput-style metadata takes precedence when it points at valid files.
        if let Some((tokens, transducer)) = transducer_metadata(dir) {
            return Ok(ModelFiles {
                model: transducer.encoder.clone(),
                tokens,
                arch: ModelArch::Transducer,
                transducer: Some(transducer),
            });
        }

        // Prefer explicit per-architecture subdirectories.
        for (sub, arch) in [
            ("sensevoice", ModelArch::SenseVoice),
            ("paraformer", ModelArch::Paraformer),
        ] {
            let base = dir.join(sub);
            if let Some(model) = first_existing(&model_candidates(&base)) {
                let tokens = first_existing(&tokens_candidates(&base)).ok_or_else(|| {
                    BackendError::Model(format!("tokens.txt not found in {}", base.display()))
                })?;
                return Ok(simple_model_files(model, tokens, arch));
            }
        }

        for sub in ["transducer", "zipformer"] {
            let base = dir.join(sub);
            if let Some((tokens, transducer)) = transducer_layout(&base) {
                return Ok(ModelFiles {
                    model: transducer.encoder.clone(),
                    tokens,
                    arch: ModelArch::Transducer,
                    transducer: Some(transducer),
                });
            }
        }

        if let Some((tokens, transducer)) = transducer_scan(dir) {
            return Ok(ModelFiles {
                model: transducer.encoder.clone(),
                tokens,
                arch: ModelArch::Transducer,
                transducer: Some(transducer),
            });
        }

        // Models placed directly in the model directory.
        if let Some(model) = first_existing(&model_candidates(dir)) {
            let tokens = first_existing(&tokens_candidates(dir)).ok_or_else(|| {
                BackendError::Model(format!("tokens.txt not found in {}", dir.display()))
            })?;
            let lower = dir.to_string_lossy().to_lowercase();
            let arch = if lower.contains("paraformer") {
                ModelArch::Paraformer
            } else {
                ModelArch::SenseVoice
            };
            return Ok(simple_model_files(model, tokens, arch));
        }

        Err(BackendError::Model(format!(
            "speech model not found in {} (expected model.onnx/model.int8.onnx, encoder/decoder/joiner .onnx + tokens.txt, or vinput-model.json)",
            dir.display()
        )))
    }

    struct Session {
        session_id: u64,
        samples: Vec<f32>,
        last_partial_samples: usize,
    }

    const PARTIAL_INTERVAL_SAMPLES: usize = 48_000;
    const PARTIAL_MAX_SAMPLES: usize = 16_000 * 15;

    /// sherpa-onnx offline recognizer backend (SenseVoice / Paraformer).
    pub struct SherpaBackend {
        recognizer: Option<RecognizerHandle>,
        loaded: Option<SpeechModelConfig>,
        session: Option<Session>,
    }

    // The C recognizer is only touched through `&mut self`, so moving the handle across threads
    // is safe as long as no two threads use it concurrently.
    unsafe impl Send for SherpaBackend {}

    impl SherpaBackend {
        pub fn new() -> Self {
            SherpaBackend {
                recognizer: None,
                loaded: None,
                session: None,
            }
        }

        /// The model config currently loaded, if any.
        pub fn loaded_config(&self) -> Option<&SpeechModelConfig> {
            self.loaded.as_ref()
        }

        fn release(&mut self) {
            self.session = None;
            self.recognizer = None;
            self.loaded = None;
        }

        fn decode_samples(
            recognizer: &RecognizerHandle,
            samples: &[f32],
        ) -> Result<String, BackendError> {
            if samples.is_empty() {
                return Ok(String::new());
            }
            unsafe {
                let stream = StreamGuard(ffi::SherpaOnnxCreateOfflineStream(recognizer.0));
                if stream.0.is_null() {
                    return Err(BackendError::Decode(
                        "failed to create offline stream".into(),
                    ));
                }
                ffi::SherpaOnnxAcceptWaveformOffline(
                    stream.0,
                    AUDIO_SAMPLE_RATE as i32,
                    samples.as_ptr(),
                    samples.len() as i32,
                );
                ffi::SherpaOnnxDecodeOfflineStream(recognizer.0, stream.0);
                let result = ResultGuard(ffi::SherpaOnnxGetOfflineStreamResult(stream.0));
                if result.0.is_null() {
                    return Err(BackendError::Decode(
                        "sherpa-onnx returned no recognition result".into(),
                    ));
                }
                let text = (*result.0).text;
                if text.is_null() {
                    return Ok(String::new());
                }
                Ok(CStr::from_ptr(text).to_string_lossy().trim().to_string())
            }
        }
    }

    fn is_punctuation_only(text: &str) -> bool {
        !text.is_empty()
            && text.chars().all(|c| {
                c.is_whitespace()
                    || c.is_ascii_punctuation()
                    || "，。！？；：、,.!?;:“”‘’（）《》【】…—".contains(c)
            })
    }

    fn cstring_ptr(
        value: &str,
        what: &str,
        keep: &mut Vec<CString>,
    ) -> Result<*const std::os::raw::c_char, BackendError> {
        let c = CString::new(value)
            .map_err(|_| BackendError::Model(format!("{what} contains NUL")))?;
        let ptr = c.as_ptr();
        keep.push(c);
        Ok(ptr)
    }

    fn path_ptr(
        path: &Path,
        what: &str,
        keep: &mut Vec<CString>,
    ) -> Result<*const std::os::raw::c_char, BackendError> {
        cstring_ptr(&path.to_string_lossy(), what, keep)
    }

    impl Default for SherpaBackend {
        fn default() -> Self {
            Self::new()
        }
    }

    impl AsrBackend for SherpaBackend {
        fn name(&self) -> &str {
            ENGINE_NAME
        }

        fn unload(&mut self) {
            self.release();
        }

        fn load(&mut self, config: &SpeechModelConfig) -> Result<(), BackendError> {
            // Reloading drops any existing recognizer and session.
            self.release();

            let dir = expand_tilde(&config.model_dir);
            let files = detect_model_files(&dir)?;

            let language = if config.language.trim().is_empty() {
                "auto".to_string()
            } else {
                config.language.trim().to_string()
            };

            // Every CString lives in `keep` until SherpaOnnxCreateOfflineRecognizer returns.
            let mut keep: Vec<CString> = Vec::new();
            let tokens_ptr = path_ptr(&files.tokens, "tokens path", &mut keep)?;
            let language_ptr = cstring_ptr(&language, "language", &mut keep)?;
            let provider_ptr = cstring_ptr("cpu", "provider", &mut keep)?;

            let mut cfg: ffi::SherpaOnnxOfflineRecognizerConfig =
                unsafe { std::mem::zeroed() };
            cfg.feat_config = ffi::SherpaOnnxFeatureConfig {
                sample_rate: AUDIO_SAMPLE_RATE as i32,
                feature_dim: 80,
            };
            cfg.model_config.tokens = tokens_ptr;
            cfg.model_config.num_threads = 2;
            cfg.model_config.debug = 0;
            cfg.model_config.provider = provider_ptr;
            match files.arch {
                ModelArch::SenseVoice => {
                    let model_ptr = path_ptr(&files.model, "model path", &mut keep)?;
                    cfg.model_config.sense_voice = ffi::SherpaOnnxOfflineSenseVoiceModelConfig {
                        model: model_ptr,
                        language: language_ptr,
                        use_itn: if config.punctuation { 1 } else { 0 },
                    };
                    cfg.decoding_method =
                        cstring_ptr("greedy_search", "decoding method", &mut keep)?;
                    cfg.max_active_paths = 4;
                    cfg.hotwords_score = 1.5;
                }
                ModelArch::Paraformer => {
                    let model_ptr = path_ptr(&files.model, "model path", &mut keep)?;
                    cfg.model_config.paraformer = ffi::SherpaOnnxOfflineParaformerModelConfig {
                        model: model_ptr,
                    };
                    cfg.decoding_method =
                        cstring_ptr("greedy_search", "decoding method", &mut keep)?;
                    cfg.max_active_paths = 4;
                    cfg.hotwords_score = 1.5;
                }
                ModelArch::Transducer => {
                    let transducer = files.transducer.as_ref().ok_or_else(|| {
                        BackendError::Model("transducer files are missing".into())
                    })?;
                    let encoder_ptr =
                        path_ptr(&transducer.encoder, "encoder path", &mut keep)?;
                    let decoder_ptr =
                        path_ptr(&transducer.decoder, "decoder path", &mut keep)?;
                    let joiner_ptr = path_ptr(&transducer.joiner, "joiner path", &mut keep)?;
                    cfg.model_config.transducer =
                        ffi::SherpaOnnxOfflineTransducerModelConfig {
                            encoder: encoder_ptr,
                            decoder: decoder_ptr,
                            joiner: joiner_ptr,
                        };
                    if let Some(unit) = &transducer.modeling_unit {
                        cfg.model_config.modeling_unit =
                            cstring_ptr(unit, "modeling unit", &mut keep)?;
                    }
                    if let Some(bpe_vocab) = &transducer.bpe_vocab {
                        cfg.model_config.bpe_vocab =
                            path_ptr(bpe_vocab, "bpe vocab path", &mut keep)?;
                    }
                    cfg.decoding_method = cstring_ptr(
                        &transducer.decoding_method,
                        "decoding method",
                        &mut keep,
                    )?;
                    cfg.max_active_paths = transducer.max_active_paths;
                    cfg.blank_penalty = transducer.blank_penalty;
                    cfg.hotwords_score = transducer.hotwords_score;
                }
            }

            let raw = unsafe { ffi::SherpaOnnxCreateOfflineRecognizer(&cfg) };
            if raw.is_null() {
                return Err(BackendError::Model(format!(
                    "failed to create sherpa-onnx offline recognizer from {}",
                    dir.display()
                )));
            }
            self.recognizer = Some(RecognizerHandle(raw));
            self.loaded = Some(config.clone());
            Ok(())
        }

        fn begin_session(&mut self, config: &SessionConfig) -> Result<(), BackendError> {
            if self.recognizer.is_none() {
                return Err(BackendError::ModelNotLoaded);
            }
            if config.sample_rate != AUDIO_SAMPLE_RATE {
                return Err(BackendError::Session(format!(
                    "unsupported sample rate {} (expected {AUDIO_SAMPLE_RATE})",
                    config.sample_rate
                )));
            }
            if config.channels != AUDIO_CHANNELS {
                return Err(BackendError::Session(format!(
                    "unsupported channel count {} (expected {AUDIO_CHANNELS})",
                    config.channels
                )));
            }
            self.session = Some(Session {
                session_id: config.session_id,
                samples: Vec::new(),
                last_partial_samples: 0,
            });
            Ok(())
        }

        fn feed(&mut self, session_id: u64, samples: &[i16]) -> Result<(), BackendError> {
            let Some(session) = self.session.as_mut() else {
                return Err(BackendError::Session(format!(
                    "no active session with id {session_id}"
                )));
            };
            if session.session_id != session_id {
                return Err(BackendError::Session(format!(
                    "no active session with id {session_id}"
                )));
            }
            session
                .samples
                .extend(samples.iter().map(|&s| s as f32 / 32768.0));
            Ok(())
        }

        fn partial(&mut self, session_id: u64) -> Option<String> {
            let recognizer = self.recognizer.as_ref()?;
            let session = self.session.as_mut()?;
            if session.session_id != session_id {
                return None;
            }
            let count = session.samples.len();
            if count < PARTIAL_INTERVAL_SAMPLES || count > PARTIAL_MAX_SAMPLES {
                return None;
            }
            if count < session.last_partial_samples + PARTIAL_INTERVAL_SAMPLES {
                return None;
            }
            session.last_partial_samples = count;
            let text = Self::decode_samples(recognizer, &session.samples).ok()?;
            if text.is_empty() || is_punctuation_only(&text) {
                None
            } else {
                Some(text)
            }
        }

        fn finish(&mut self, session_id: u64) -> Result<String, BackendError> {
            match self.session.as_ref() {
                Some(session) if session.session_id == session_id => {}
                _ => {
                    return Err(BackendError::Session(format!(
                        "no active session with id {session_id}"
                    )))
                }
            }
            let session = self.session.take().expect("checked above");
            let Some(recognizer) = self.recognizer.as_ref() else {
                return Err(BackendError::ModelNotLoaded);
            };
            Self::decode_samples(recognizer, &session.samples)
        }

        fn cancel(&mut self, session_id: u64) {
            if self
                .session
                .as_ref()
                .is_some_and(|s| s.session_id == session_id)
            {
                self.session = None;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn load_missing_directory_reports_model_error() {
            let mut backend = SherpaBackend::new();
            let err = backend
                .load(&SpeechModelConfig {
                    model_dir: "/nonexistent/cyime-model-dir".into(),
                    ..Default::default()
                })
                .unwrap_err();
            assert!(matches!(err, BackendError::Model(_)), "{err:?}");
        }

        #[test]
        fn begin_session_before_load_is_model_not_loaded() {
            let mut backend = SherpaBackend::new();
            let err = backend
                .begin_session(&SessionConfig {
                    session_id: 1,
                    mode: cyime_protocol::SpeechMode::Dictation,
                    sample_rate: AUDIO_SAMPLE_RATE,
                    channels: AUDIO_CHANNELS,
                    language: "zh".into(),
                })
                .unwrap_err();
            assert_eq!(err, BackendError::ModelNotLoaded);
        }

        #[test]
        fn detect_model_files_prefers_sensevoice_subdir_and_finds_tokens() {
            let root = std::env::temp_dir().join(format!("cyime-sherpa-detect-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let sv = root.join("sensevoice");
            std::fs::create_dir_all(&sv).unwrap();
            std::fs::write(sv.join("model.onnx"), b"x").unwrap();
            std::fs::write(sv.join("tokens.txt"), b"a\n").unwrap();
            let files = detect_model_files(&root).unwrap();
            assert_eq!(files.arch, ModelArch::SenseVoice);
            assert_eq!(files.model, sv.join("model.onnx"));
            assert_eq!(files.tokens, sv.join("tokens.txt"));
            std::fs::remove_dir_all(&root).ok();

            // Paraformer subdir only.
            let root = std::env::temp_dir().join(format!("cyime-sherpa-detect-p-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let pf = root.join("paraformer");
            std::fs::create_dir_all(&pf).unwrap();
            std::fs::write(pf.join("model.int8.onnx"), b"x").unwrap();
            std::fs::write(pf.join("tokens.txt"), b"a\n").unwrap();
            let files = detect_model_files(&root).unwrap();
            assert_eq!(files.arch, ModelArch::Paraformer);
            assert_eq!(files.model, pf.join("model.int8.onnx"));
            std::fs::remove_dir_all(&root).ok();
        }

        #[test]
        fn detect_model_files_reads_vinput_transducer_metadata() {
            let root = std::env::temp_dir().join(format!(
                "cyime-sherpa-detect-tr-meta-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            for name in [
                "encoder-epoch-99-avg-1.int8.onnx",
                "decoder-epoch-99-avg-1.onnx",
                "joiner-epoch-99-avg-1.int8.onnx",
                "tokens.txt",
                "bpe.vocab",
            ] {
                std::fs::write(root.join(name), b"x").unwrap();
            }
            std::fs::write(
                root.join("vinput-model.json"),
                r#"{
                  "model": {
                    "tokens": "tokens.txt",
                    "modeling_unit": "bpe",
                    "bpe_vocab": "bpe.vocab",
                    "transducer": {
                      "encoder": "encoder-epoch-99-avg-1.int8.onnx",
                      "decoder": "decoder-epoch-99-avg-1.onnx",
                      "joiner": "joiner-epoch-99-avg-1.int8.onnx"
                    }
                  },
                  "recognizer": {
                    "decoding_method": "modified_beam_search",
                    "max_active_paths": 4,
                    "blank_penalty": 0.0,
                    "hotwords_score": 1.5
                  }
                }"#,
            )
            .unwrap();
            let files = detect_model_files(&root).unwrap();
            assert_eq!(files.arch, ModelArch::Transducer);
            assert_eq!(
                files.tokens,
                root.join("tokens.txt")
            );
            let transducer = files.transducer.as_ref().unwrap();
            assert_eq!(
                transducer.encoder,
                root.join("encoder-epoch-99-avg-1.int8.onnx")
            );
            assert_eq!(
                transducer.joiner,
                root.join("joiner-epoch-99-avg-1.int8.onnx")
            );
            assert_eq!(transducer.modeling_unit.as_deref(), Some("bpe"));
            assert_eq!(transducer.bpe_vocab, Some(root.join("bpe.vocab")));
            assert_eq!(transducer.decoding_method, "modified_beam_search");
            assert_eq!(transducer.max_active_paths, 4);
            std::fs::remove_dir_all(&root).ok();
        }

        #[test]
        fn detect_model_files_scans_transducer_without_metadata() {
            let root = std::env::temp_dir().join(format!(
                "cyime-sherpa-detect-tr-scan-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            let sub = root.join("transducer");
            std::fs::create_dir_all(&sub).unwrap();
            for name in [
                "encoder.onnx",
                "decoder.onnx",
                "joiner.onnx",
                "tokens.txt",
            ] {
                std::fs::write(sub.join(name), b"x").unwrap();
            }
            let files = detect_model_files(&root).unwrap();
            assert_eq!(files.arch, ModelArch::Transducer);
            let transducer = files.transducer.as_ref().unwrap();
            assert_eq!(transducer.encoder, sub.join("encoder.onnx"));
            assert_eq!(transducer.bpe_vocab, None);
            std::fs::remove_dir_all(&root).ok();
        }

        #[test]
        fn detect_model_files_requires_tokens() {
            let root = std::env::temp_dir().join(format!("cyime-sherpa-detect-notok-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("model.onnx"), b"x").unwrap();
            let err = detect_model_files(&root).unwrap_err();
            assert!(matches!(err, BackendError::Model(ref m) if m.contains("tokens.txt")), "{err:?}");
            std::fs::remove_dir_all(&root).ok();
        }
    }
}

#[cfg(feature = "sherpa")]
pub use imp::SherpaBackend;

#[cfg(not(feature = "sherpa"))]
mod unavailable {
    use cyime_protocol::SpeechModelConfig;

    use super::ENGINE_NAME;
    use crate::backend::{AsrBackend, BackendError, SessionConfig};

    /// Stub used when the crate is built without the `sherpa` feature.
    #[derive(Debug, Default)]
    pub struct SherpaBackend;

    impl SherpaBackend {
        pub fn new() -> Self {
            SherpaBackend
        }

        fn unavailable() -> BackendError {
            BackendError::Unavailable(
                "sherpa backend is unavailable: rebuild cyime-media-speech with --features sherpa and CYIME_SHERPA_LIB_DIR pointing at libsherpa-onnx-c-api.so".into(),
            )
        }
    }

    impl AsrBackend for SherpaBackend {
        fn name(&self) -> &str {
            ENGINE_NAME
        }

        fn unload(&mut self) {}

        fn load(&mut self, _config: &SpeechModelConfig) -> Result<(), BackendError> {
            Err(Self::unavailable())
        }

        fn begin_session(&mut self, _config: &SessionConfig) -> Result<(), BackendError> {
            Err(Self::unavailable())
        }

        fn feed(&mut self, _session_id: u64, _samples: &[i16]) -> Result<(), BackendError> {
            Err(Self::unavailable())
        }

        fn partial(&mut self, _session_id: u64) -> Option<String> {
            None
        }

        fn finish(&mut self, _session_id: u64) -> Result<String, BackendError> {
            Err(Self::unavailable())
        }

        fn cancel(&mut self, _session_id: u64) {}
    }
}

#[cfg(not(feature = "sherpa"))]
pub use unavailable::SherpaBackend;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::AsrBackend;
    #[cfg(not(feature = "sherpa"))]
    use cyime_protocol::SpeechModelConfig;

    #[test]
    fn engine_name_is_stable() {
        let backend = SherpaBackend::new();
        assert_eq!(backend.name(), ENGINE_NAME);
    }

    #[cfg(not(feature = "sherpa"))]
    #[test]
    fn without_feature_load_reports_unavailable() {
        let mut backend = SherpaBackend::new();
        let err = backend
            .load(&SpeechModelConfig {
                model_dir: "/tmp/model".into(),
                ..Default::default()
            })
            .unwrap_err();
        match err {
            crate::backend::BackendError::Unavailable(msg) => {
                assert!(msg.contains("sherpa"), "{msg}");
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }
}
