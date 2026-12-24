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
const MIN_SOURCE_SAMPLE_RATE: u32 = 8_000;
const MAX_SOURCE_SAMPLE_RATE: u32 = 192_000;
const MAX_DECODED_SAMPLES: usize = TARGET_SAMPLE_RATE as usize * 60 * 60;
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
    if spec.sample_rate < MIN_SOURCE_SAMPLE_RATE || spec.sample_rate > MAX_SOURCE_SAMPLE_RATE {
        return Err(AudioError::Unsupported(format!(
            "WAV sample rate {} Hz is outside the supported range {MIN_SOURCE_SAMPLE_RATE}-{MAX_SOURCE_SAMPLE_RATE} Hz",
            spec.sample_rate
        )));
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
    let samples = resample_linear(&mono, spec.sample_rate, TARGET_SAMPLE_RATE)?;
    Ok(DecodedAudio {
        samples,
        source_rate: spec.sample_rate,
        source_channels: spec.channels,
    })
}

/// Minimal linear-interpolation resampler. Returns a copy when the rates are equal.
/// Rejects output longer than one hour at [`TARGET_SAMPLE_RATE`].
pub fn resample_linear(
    samples: &[i16],
    from_rate: u32,
    to_rate: u32,
) -> Result<Vec<i16>, AudioError> {
    if samples.is_empty() {
        return Ok(Vec::new());
    }
    let copy_only = from_rate == to_rate || from_rate == 0 || to_rate == 0;
    let ratio = from_rate as f64 / to_rate as f64;
    let out_len_f = if copy_only {
        samples.len() as f64
    } else {
        ((samples.len() as f64) * to_rate as f64 / from_rate as f64).round()
    };
    if !out_len_f.is_finite() || out_len_f > MAX_DECODED_SAMPLES as f64 {
        return Err(AudioError::Unsupported(format!(
            "resampled audio is too long (limit {} seconds at {TARGET_SAMPLE_RATE} Hz)",
            MAX_DECODED_SAMPLES / TARGET_SAMPLE_RATE as usize
        )));
    }
    if copy_only {
        return Ok(samples.to_vec());
    }
    let out_len = out_len_f as usize;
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
    Ok(out)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_bytes(sample_rate: u32) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
            writer.write_sample(0i16).unwrap();
            writer.finalize().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn rejects_sample_rate_below_supported_range() {
        let err = decode_wav_bytes(&wav_bytes(1)).unwrap_err();
        assert!(matches!(err, AudioError::Unsupported(_)));
        assert!(err.to_string().contains("sample rate"));
    }

    #[test]
    fn resample_rejects_excessive_output_length() {
        let err = resample_linear(&[0, 0], 1, u32::MAX).unwrap_err();
        assert!(matches!(err, AudioError::Unsupported(_)));
        assert!(err.to_string().contains("too long"));
    }

    #[test]
    fn resample_accepts_normal_conversion() {
        let out = resample_linear(&[0, 100, 200], 8_000, 16_000).unwrap();
        assert_eq!(out.len(), 6);
    }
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
