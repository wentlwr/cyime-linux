//! Audio input helpers: WAV decoding, linear resampling, external microphone processes,
//! file transcription and SRT export.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use cyime_protocol::speech::{duration_ms, SpeechMode, AUDIO_SAMPLE_RATE};
use serde::{Deserialize, Serialize};

use crate::backend::{AsrBackend, BackendError, SessionConfig};
use crate::vad::{speech_regions, VadConfig};

/// Sample rate expected by the speech pipeline (Hz).
pub const TARGET_SAMPLE_RATE: u32 = AUDIO_SAMPLE_RATE;

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("wav decode error: {0}")]
    Wav(#[from] hound::Error),
    #[error("unsupported audio format: {0}")]
    Unsupported(String),
    #[error("ffmpeg unavailable: {0}")]
    FfmpegUnavailable(String),
    #[error("backend error: {0}")]
    Backend(#[from] BackendError),
    #[error("microphone error: {0}")]
    Mic(String),
}

/// Decoded audio resampled to the pipeline's 16 kHz mono format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedAudio {
    pub samples: Vec<i16>,
    pub source_rate: u32,
    pub source_channels: u16,
}

const MAX_AUDIO_FILE_BYTES: u64 = 256 * 1024 * 1024;
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(60);

/// Decode a 16-bit PCM WAV file into 16 kHz mono samples.
pub fn decode_wav(path: &Path) -> Result<DecodedAudio, AudioError> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_AUDIO_FILE_BYTES {
        return Err(AudioError::Unsupported(format!(
            "audio file is too large ({} bytes, limit {MAX_AUDIO_FILE_BYTES})",
            meta.len()
        )));
    }
    let bytes = std::fs::read(path)?;
    decode_wav_bytes(&bytes)
}

/// Decode a 16-bit PCM WAV byte buffer into 16 kHz mono samples.
///
/// Multi-channel input is downmixed to mono by averaging; non-16 kHz input is resampled with
/// linear interpolation. Only integer 16-bit PCM is accepted.
pub fn decode_wav_bytes(bytes: &[u8]) -> Result<DecodedAudio, AudioError> {
    if bytes.len() as u64 > MAX_AUDIO_FILE_BYTES {
        return Err(AudioError::Unsupported(format!(
            "audio data is too large ({} bytes, limit {MAX_AUDIO_FILE_BYTES})",
            bytes.len()
        )));
    }
    let mut reader = hound::WavReader::new(Cursor::new(bytes))?;
    let spec = reader.spec();
    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 {
        return Err(AudioError::Unsupported(format!(
            "only 16-bit integer PCM WAV is supported (got {:?}, {}-bit)",
            spec.sample_format, spec.bits_per_sample
        )));
    }
    if spec.channels == 0 {
        return Err(AudioError::Unsupported("WAV has zero channels".into()));
    }
    if spec.sample_rate == 0 {
        return Err(AudioError::Unsupported("WAV has zero sample rate".into()));
    }
    let raw: Vec<i16> = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(AudioError::Wav)?;
    let channels = spec.channels as usize;
    let mono: Vec<i16> = if channels == 1 {
        raw
    } else {
        raw.chunks_exact(channels)
            .map(|frame| {
                let sum: i32 = frame.iter().map(|&s| s as i32).sum();
                (sum / channels as i32).clamp(i16::MIN as i32, i16::MAX as i32) as i16
            })
            .collect()
    };
    let samples = resample_linear(&mono, spec.sample_rate, TARGET_SAMPLE_RATE);
    Ok(DecodedAudio {
        samples,
        source_rate: spec.sample_rate,
        source_channels: spec.channels,
    })
}

/// Minimal linear-interpolation resampler. Returns a copy when the rates are equal.
pub fn resample_linear(samples: &[i16], from_rate: u32, to_rate: u32) -> Vec<i16> {
    if samples.is_empty() {
        return Vec::new();
    }
    if from_rate == to_rate || from_rate == 0 || to_rate == 0 {
        return samples.to_vec();
    }
    let ratio = from_rate as f64 / to_rate as f64;
    let out_len = ((samples.len() as f64) * to_rate as f64 / from_rate as f64).round() as usize;
    let last = samples.len() - 1;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = pos - idx as f64;
        let a = samples[idx.min(last)] as f64;
        let b = samples[(idx + 1).min(last)] as f64;
        let v = a + (b - a) * frac;
        out.push(v.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16);
    }
    out
}

/// A source of 16 kHz mono signed 16-bit little-endian PCM.
pub trait MicSource: Send {
    /// Fill up to `buf.len()` bytes. `Ok(0)` signals end of stream.
    fn read_chunk(&mut self, buf: &mut [u8]) -> Result<usize, AudioError>;
    /// Stop capture and reap any child process.
    fn stop(&mut self);
}

/// Default external recorder command. Requires PipeWire's `pw-record`.
pub fn default_mic_command() -> Vec<String> {
    ["pw-record", "--format", "s16", "--rate", "16000", "--channels", "1", "-"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Microphone source backed by an external recording process.
///
/// The child's stdout is read as raw s16le/16k/mono PCM. Dropping or stopping kills and reaps
/// the child, and EOF (or a dead child) is detected on read.
pub struct ProcessMic {
    child: Option<Child>,
    stdout: Option<ChildStdout>,
    argv: Vec<String>,
}

impl ProcessMic {
    /// Spawn `argv[0]` with the remaining arguments. An empty argv uses [`default_mic_command`].
    pub fn new(argv: Vec<String>) -> Result<Self, AudioError> {
        let argv = if argv.is_empty() {
            default_mic_command()
        } else {
            argv
        };
        let (program, args) = argv
            .split_first()
            .ok_or_else(|| AudioError::Mic("empty microphone command".into()))?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| AudioError::Mic(format!("failed to start microphone command `{program}`: {e}")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AudioError::Mic("microphone child has no stdout".into()))?;
        Ok(ProcessMic {
            child: Some(child),
            stdout: Some(stdout),
            argv,
        })
    }

    /// Spawn the default `pw-record` capture command.
    pub fn with_default_command() -> Result<Self, AudioError> {
        Self::new(default_mic_command())
    }

    /// The argv used to launch the recorder.
    pub fn command(&self) -> &[String] {
        &self.argv
    }

    /// PID of the running recorder, if still owned.
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.id())
    }

    fn reap(&mut self) {
        self.stdout.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl MicSource for ProcessMic {
    fn read_chunk(&mut self, buf: &mut [u8]) -> Result<usize, AudioError> {
        let Some(stdout) = self.stdout.as_mut() else {
            return Ok(0);
        };
        let n = stdout.read(buf).map_err(AudioError::Io)?;
        if n == 0 {
            // Child exited or closed its stdout: reap and report EOF.
            self.reap();
        }
        Ok(n)
    }

    fn stop(&mut self) {
        self.reap();
    }
}

impl Drop for ProcessMic {
    fn drop(&mut self) {
        self.reap();
    }
}

/// One recognized segment of a transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Result of [`transcribe_file`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    pub segments: Vec<TranscriptSegment>,
    pub text: String,
    pub duration_ms: u64,
    pub latency_ms: u64,
    pub engine: String,
}

fn format_srt_time(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms / 60_000) % 60;
    let seconds = (ms / 1000) % 60;
    let millis = ms % 1000;
    format!("{hours:02}:{minutes:02}:{seconds:02},{millis:03}")
}

impl Transcript {
    /// Render the transcript as SubRip (SRT) text.
    pub fn to_srt(&self) -> String {
        let mut out = String::new();
        for (index, segment) in self.segments.iter().enumerate() {
            out.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                index + 1,
                format_srt_time(segment.start_ms),
                format_srt_time(segment.end_ms),
                segment.text
            ));
        }
        out
    }

    /// Write the transcript as SRT to `path`.
    pub fn write_srt(&self, path: &Path) -> Result<(), AudioError> {
        std::fs::write(path, self.to_srt())?;
        Ok(())
    }
}

/// Export a transcript as SRT text.
pub fn to_srt(transcript: &Transcript) -> String {
    transcript.to_srt()
}

fn ffmpeg_binary() -> String {
    std::env::var("CYIME_FFMPEG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "ffmpeg".to_string())
}

fn read_limited_pipe<R: Read + Send + 'static>(
    mut reader: R,
    limit: u64,
) -> std::thread::JoinHandle<std::io::Result<Vec<u8>>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = (&mut reader).take(limit.saturating_add(1));
        limited.read_to_end(&mut buf)?;
        if buf.len() as u64 > limit {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "process output exceeded the size limit",
            ));
        }
        Ok(buf)
    })
}

/// Convert any audio file ffmpeg understands into 16 kHz mono PCM using ffmpeg's stdout.
fn convert_with_ffmpeg(path: &Path) -> Result<DecodedAudio, AudioError> {
    let ffmpeg = ffmpeg_binary();
    let mut child = Command::new(&ffmpeg)
        .arg("-v")
        .arg("error")
        .arg("-nostdin")
        .arg("-i")
        .arg(path)
        .arg("-f")
        .arg("wav")
        .arg("-acodec")
        .arg("pcm_s16le")
        .arg("-ac")
        .arg("1")
        .arg("-ar")
        .arg("16000")
        .arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                AudioError::FfmpegUnavailable(format!(
                    "`{ffmpeg}` was not found on PATH; install ffmpeg or provide a 16-bit PCM WAV file"
                ))
            } else {
                AudioError::Io(e)
            }
        })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AudioError::Unsupported("ffmpeg stdout was not captured".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AudioError::Unsupported("ffmpeg stderr was not captured".into()))?;
    let stdout_reader = read_limited_pipe(stdout, MAX_AUDIO_FILE_BYTES);
    let stderr_reader = read_limited_pipe(stderr, 64 * 1024);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AudioError::Io(e));
            }
        }
        if started.elapsed() > FFMPEG_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AudioError::Unsupported(format!(
                "ffmpeg timed out after {} seconds converting {}",
                FFMPEG_TIMEOUT.as_secs(),
                path.display()
            )));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| AudioError::Unsupported("ffmpeg stdout reader panicked".into()))??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| AudioError::Unsupported("ffmpeg stderr reader panicked".into()))??;
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        let msg = stderr.trim();
        return Err(AudioError::Unsupported(format!(
            "ffmpeg failed to convert {}: {}",
            path.display(),
            if msg.is_empty() {
                "unknown error"
            } else {
                msg
            }
        )));
    }
    decode_wav_bytes(&stdout)
}

/// Load an audio file as 16 kHz mono samples. WAV files are decoded with hound; any other
/// container is converted through ffmpeg (a clear error is returned when ffmpeg is missing).
pub fn load_audio_16k(path: &Path) -> Result<DecodedAudio, AudioError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "wav" || ext == "wave" {
        decode_wav(path)
    } else {
        convert_with_ffmpeg(path)
    }
}

/// Transcribe an audio file with the given backend.
///
/// The file is decoded to 16 kHz mono PCM, split into utterances at silences (using the default
/// VAD, with the maximum utterance length as a hard cap), and each utterance is fed to the
/// backend as its own session. The backend should already have a model loaded (fixture backends
/// do not require it).
pub fn transcribe_file<B: AsrBackend + ?Sized>(
    path: &Path,
    backend: &mut B,
) -> Result<Transcript, AudioError> {
    let started = Instant::now();
    let audio = load_audio_16k(path)?;
    let samples = audio.samples;
    let total_ms = duration_ms(samples.len(), TARGET_SAMPLE_RATE);
    let engine = backend.name().to_string();

    if samples.is_empty() {
        return Ok(Transcript {
            segments: Vec::new(),
            text: String::new(),
            duration_ms: 0,
            latency_ms: started.elapsed().as_millis() as u64,
            engine,
        });
    }

    let vad_config = VadConfig::default();
    let mut regions = speech_regions(&samples, &vad_config);
    if regions.is_empty() {
        // No frame crossed the speech threshold: transcribe the whole file as one segment.
        regions.push((0, samples.len()));
    }

    let mut segments = Vec::new();
    for (index, (start, end)) in regions.into_iter().enumerate() {
        let session_id = index as u64 + 1;
        let config = SessionConfig {
            session_id,
            mode: SpeechMode::Transcribe,
            sample_rate: TARGET_SAMPLE_RATE,
            channels: 1,
            language: String::new(),
        };
        if let Err(err) = backend.begin_session(&config) {
            return Err(AudioError::Backend(err));
        }
        for chunk in samples[start..end].chunks(3200) {
            if let Err(err) = backend.feed(session_id, chunk) {
                backend.cancel(session_id);
                return Err(AudioError::Backend(err));
            }
        }
        match backend.finish(session_id) {
            Ok(text) => {
                if !text.trim().is_empty() {
                    segments.push(TranscriptSegment {
                        start_ms: duration_ms(start, TARGET_SAMPLE_RATE),
                        end_ms: duration_ms(end, TARGET_SAMPLE_RATE),
                        text,
                    });
                }
            }
            Err(err) => {
                backend.cancel(session_id);
                return Err(AudioError::Backend(err));
            }
        }
    }

    let text = segments
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Transcript {
        segments,
        text,
        duration_ms: total_ms,
        latency_ms: started.elapsed().as_millis() as u64,
        engine,
    })
}

/// Path helper reserved for callers that store user-provided audio next to tuning data.
pub fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::FixtureBackend;
    use hound::{SampleFormat, WavSpec, WavWriter};
    use std::f32::consts::PI;

    fn write_wav(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
        let spec = WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec).unwrap();
        for &s in samples {
            writer.write_sample(s).unwrap();
        }
        writer.finalize().unwrap();
    }

    fn wav_bytes(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let spec = WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = WavWriter::new(&mut cursor, spec).unwrap();
            for &s in samples {
                writer.write_sample(s).unwrap();
            }
            writer.finalize().unwrap();
        }
        cursor.into_inner()
    }

    fn tone(rate: u32, ms: u64, freq: f32) -> Vec<i16> {
        let n = (rate as u64 * ms / 1000) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (0.6 * (2.0 * PI * freq * t).sin() * i16::MAX as f32) as i16
            })
            .collect()
    }

    #[test]
    fn resample_linear_identity_and_doubling() {
        let samples = vec![0i16, 1000, 2000, 3000];
        assert_eq!(resample_linear(&samples, 16000, 16000), samples);
        let doubled = resample_linear(&samples, 8000, 16000);
        assert_eq!(doubled.len(), 8);
        assert_eq!(doubled[0], 0);
        assert_eq!(doubled[1], 500);
        assert_eq!(doubled[2], 1000);
        assert_eq!(doubled[7], 3000);
        let down = resample_linear(&samples, 32000, 16000);
        assert_eq!(down, vec![0, 2000]);
        assert!(resample_linear(&[], 8000, 16000).is_empty());
    }

    #[test]
    fn decode_wav_mono_16k_preserves_samples() {
        let samples = vec![1i16, -2, 300, -400];
        let bytes = wav_bytes(16000, 1, &samples);
        let decoded = decode_wav_bytes(&bytes).unwrap();
        assert_eq!(decoded.samples, samples);
        assert_eq!(decoded.source_rate, 16000);
        assert_eq!(decoded.source_channels, 1);
    }

    #[test]
    fn decode_wav_stereo_downmixes_to_mono() {
        // Frame 1: (100, 300) -> 200; Frame 2: (-100, -300) -> -200.
        let bytes = wav_bytes(16000, 2, &[100, 300, -100, -300]);
        let decoded = decode_wav_bytes(&bytes).unwrap();
        assert_eq!(decoded.samples, vec![200, -200]);
        assert_eq!(decoded.source_channels, 2);
    }

    #[test]
    fn decode_wav_resamples_to_16k() {
        let samples = vec![0i16, 1000, 2000, 3000];
        let bytes = wav_bytes(8000, 1, &samples);
        let decoded = decode_wav_bytes(&bytes).unwrap();
        assert_eq!(decoded.source_rate, 8000);
        assert_eq!(decoded.samples.len(), 8);
        assert_eq!(decoded.samples[0], 0);
        assert_eq!(decoded.samples[2], 1000);
    }

    #[test]
    fn decode_wav_rejects_non_16_bit_pcm() {
        let spec = WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 8,
            sample_format: SampleFormat::Int,
        };
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = WavWriter::new(&mut cursor, spec).unwrap();
            writer.write_sample(1i8).unwrap();
            writer.finalize().unwrap();
        }
        let err = decode_wav_bytes(&cursor.into_inner()).unwrap_err();
        assert!(matches!(err, AudioError::Unsupported(_)), "got {err:?}");
    }

    #[test]
    fn decode_wav_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cyime-audio-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        let samples = tone(16000, 200, 440.0);
        write_wav(&path, 16000, 1, &samples);
        let decoded = decode_wav(&path).unwrap();
        assert_eq!(decoded.samples.len(), samples.len());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn process_mic_streams_external_command_and_detects_eof() {
        // Emit 4 zero bytes then exit.
        let argv = vec![
            "sh".to_string(),
            "-c".to_string(),
            "head -c 4 /dev/zero".to_string(),
        ];
        let mut mic = ProcessMic::new(argv).unwrap();
        assert_eq!(mic.command().len(), 3);
        let mut buf = [0u8; 8];
        let mut total = 0;
        loop {
            let n = mic.read_chunk(&mut buf[total..]).unwrap();
            if n == 0 {
                break;
            }
            total += n;
        }
        assert_eq!(total, 4);
        // Child has been reaped and stdin closed.
        assert!(mic.pid().is_none());
    }

    #[test]
    fn process_mic_stop_kills_and_reaps_child() {
        let argv = vec!["sh".to_string(), "-c".to_string(), "sleep 30".to_string()];
        let mut mic = ProcessMic::new(argv).unwrap();
        let pid = mic.pid().unwrap() as libc::pid_t;
        assert_eq!(unsafe { libc::kill(pid, 0) }, 0);
        mic.stop();
        assert!(mic.pid().is_none());
        // After kill+wait the process is gone.
        let alive = unsafe { libc::kill(pid, 0) };
        assert_eq!(alive, -1);
    }

    #[test]
    fn process_mic_reports_missing_command() {
        let err = ProcessMic::new(vec!["/nonexistent/cyime-recorder-xyz".to_string()]);
        assert!(matches!(err, Err(AudioError::Mic(_))));
    }

    #[test]
    fn transcribe_file_splits_on_silence_and_builds_text() {
        let dir = std::env::temp_dir().join(format!("cyime-transcribe-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two-bursts.wav");
        let sample_rate = 16000u32;
        let mut samples = Vec::new();
        // Burst 1: 700ms tone, then 1200ms silence, then burst 2: 800ms tone.
        samples.extend(tone(sample_rate, 700, 440.0));
        samples.extend(std::iter::repeat(0i16).take(sample_rate as usize * 1200 / 1000));
        samples.extend(tone(sample_rate, 800, 660.0));
        write_wav(&path, sample_rate, 1, &samples);

        let mut backend = FixtureBackend::new();
        let transcript = transcribe_file(&path, &mut backend).unwrap();
        assert_eq!(transcript.engine, "fixture");
        assert_eq!(transcript.segments.len(), 2, "{transcript:?}");
        let first = &transcript.segments[0];
        let second = &transcript.segments[1];
        assert!(first.start_ms < 100, "first starts near 0: {first:?}");
        assert!(first.end_ms >= 500 && first.end_ms <= 900, "{first:?}");
        assert!(second.start_ms >= 1700, "{second:?}");
        assert!(second.end_ms <= transcript.duration_ms + 50);
        assert!(second.start_ms < second.end_ms);
        assert!(first.text.starts_with("fixture:"));
        assert!(second.text.starts_with("fixture:"));
        assert_eq!(
            transcript.text,
            format!("{}\n{}", first.text, second.text)
        );
        assert!(transcript.duration_ms >= 2600 && transcript.duration_ms <= 2750);
        assert_eq!(backend.loaded_config(), None);

        let srt = transcript.to_srt();
        assert!(srt.starts_with("1\n00:00:00,000 --> "), "{srt}");
        assert!(srt.contains("\n2\n"));
        assert!(srt.ends_with("\n\n"));
        let expected_first = format!(
            "1\n{} --> {}\n{}\n\n",
            format_srt_time(first.start_ms),
            format_srt_time(first.end_ms),
            first.text
        );
        assert!(srt.starts_with(&expected_first));

        let srt_path = dir.join("out.srt");
        transcript.write_srt(&srt_path).unwrap();
        assert_eq!(std::fs::read_to_string(&srt_path).unwrap(), srt);
        assert_eq!(to_srt(&transcript), srt);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn transcribe_file_empty_audio_yields_empty_transcript() {
        let dir = std::env::temp_dir().join(format!("cyime-empty-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("empty.wav");
        write_wav(&path, 16000, 1, &[]);
        let mut backend = FixtureBackend::new();
        let transcript = transcribe_file(&path, &mut backend).unwrap();
        assert!(transcript.segments.is_empty());
        assert_eq!(transcript.text, "");
        assert_eq!(transcript.duration_ms, 0);
        assert_eq!(transcript.to_srt(), "");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn transcribe_file_quiet_audio_falls_back_to_whole_file() {
        let dir = std::env::temp_dir().join(format!("cyime-quiet-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("quiet.wav");
        let samples = vec![1i16; 16000];
        write_wav(&path, 16000, 1, &samples);
        let mut backend = FixtureBackend::new();
        let transcript = transcribe_file(&path, &mut backend).unwrap();
        assert_eq!(transcript.segments.len(), 1);
        assert_eq!(transcript.segments[0].start_ms, 0);
        assert_eq!(transcript.segments[0].end_ms, 1000);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn non_wav_without_ffmpeg_reports_clear_error() {
        let dir = std::env::temp_dir().join(format!("cyime-nonwav-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.mp3");
        std::fs::write(&path, b"not really audio").unwrap();
        // Force a missing ffmpeg binary so the test is deterministic regardless of the host.
        let old = std::env::var_os("CYIME_FFMPEG");
        std::env::set_var("CYIME_FFMPEG", "/nonexistent/cyime-ffmpeg-xyz");
        let err = load_audio_16k(&path).unwrap_err();
        match old {
            Some(v) => std::env::set_var("CYIME_FFMPEG", v),
            None => std::env::remove_var("CYIME_FFMPEG"),
        }
        match err {
            AudioError::FfmpegUnavailable(msg) => {
                assert!(msg.contains("ffmpeg"), "{msg}");
                assert!(msg.contains("WAV"), "{msg}");
            }
            other => panic!("expected FfmpegUnavailable, got {other:?}"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn srt_time_formatting() {
        assert_eq!(format_srt_time(0), "00:00:00,000");
        assert_eq!(format_srt_time(1234), "00:00:01,234");
        assert_eq!(format_srt_time(3_723_456), "01:02:03,456");
    }

    #[test]
    fn process_mic_uses_default_command_when_empty() {
        // Spawning pw-record may fail on CI; only validate command selection when it succeeds.
        let cmd = default_mic_command();
        assert_eq!(cmd[0], "pw-record");
        assert!(cmd.contains(&"--rate".to_string()));
        assert!(cmd.contains(&"16000".to_string()));
        if let Ok(mic) = ProcessMic::new(Vec::new()) {
            assert_eq!(mic.command(), cmd.as_slice());
        }
    }
}
