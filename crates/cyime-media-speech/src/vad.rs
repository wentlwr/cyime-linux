//! Energy-based voice activity detection shared by the streaming worker and file transcriber.

use cyime_protocol::{AUDIO_SAMPLE_RATE, MAX_UTTERANCE_MS, MIN_SPEECH_MS};

/// Normalized RMS below this is treated as silence.
pub const DEFAULT_VAD_THRESHOLD: f32 = 0.02;
/// Trailing silence (after speech was confirmed) that closes an utterance.
pub const DEFAULT_SILENCE_END_MS: u64 = 600;
/// Analysis frame size in milliseconds.
pub const DEFAULT_FRAME_MS: u64 = 20;

/// Tunables for the streaming VAD.
#[derive(Debug, Clone)]
pub struct VadConfig {
    /// Normalized RMS threshold in `[0, 1]`.
    pub threshold: f32,
    /// Frame duration; frames smaller than this accumulate into the next frame.
    pub frame_ms: u64,
    /// Voiced audio required before an utterance counts as speech.
    pub min_speech_ms: u64,
    /// Silence after confirmed speech that ends the utterance.
    pub silence_end_ms: u64,
    /// Hard cap per utterance; audio beyond it is truncated.
    pub max_utterance_ms: u64,
}

impl Default for VadConfig {
    fn default() -> Self {
        VadConfig {
            threshold: DEFAULT_VAD_THRESHOLD,
            frame_ms: DEFAULT_FRAME_MS,
            min_speech_ms: MIN_SPEECH_MS,
            silence_end_ms: DEFAULT_SILENCE_END_MS,
            max_utterance_ms: MAX_UTTERANCE_MS,
        }
    }
}

impl VadConfig {
    /// Samples per analysis frame at 16 kHz.
    pub fn frame_samples(&self) -> usize {
        ((AUDIO_SAMPLE_RATE as u64 * self.frame_ms.max(1)) / 1000).max(1) as usize
    }
}

/// Normalized RMS of 16-bit PCM: `sqrt(mean(x^2)) / 32768`.
pub fn rms_normalized(samples: &[i16]) -> f32 {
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

/// Result of feeding one chunk into [`StreamingVad`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadStep {
    /// RMS of the whole fed chunk (for `SpeechEvent::Level`).
    pub rms: f32,
    /// Total voiced milliseconds seen so far for the current utterance.
    pub speech_ms: u64,
    /// Trailing silence milliseconds after the last voiced frame.
    pub trailing_silence_ms: u64,
    /// Speech reached `min_speech_ms` during this chunk (fires once).
    pub speech_confirmed: bool,
    /// Confirmed speech followed by at least `silence_end_ms` of silence.
    pub silence_end: bool,
}

/// Streaming energy VAD. Frame accounting carries partial frames across chunks so callers
/// may feed arbitrary chunk sizes.
#[derive(Debug, Clone)]
pub struct StreamingVad {
    config: VadConfig,
    carry: Vec<i16>,
    speech_ms: u64,
    silence_ms: u64,
    confirmed: bool,
}

impl StreamingVad {
    pub fn new(config: VadConfig) -> Self {
        StreamingVad {
            config,
            carry: Vec::new(),
            speech_ms: 0,
            silence_ms: 0,
            confirmed: false,
        }
    }

    pub fn config(&self) -> &VadConfig {
        &self.config
    }

    /// Whether enough voiced audio has accumulated to count as speech.
    pub fn is_confirmed(&self) -> bool {
        self.confirmed
    }

    /// Clears all accumulated state (used when a new utterance starts).
    pub fn reset(&mut self) {
        self.carry.clear();
        self.speech_ms = 0;
        self.silence_ms = 0;
        self.confirmed = false;
    }

    pub fn feed(&mut self, samples: &[i16]) -> VadStep {
        let rms = rms_normalized(samples);
        let frame_samples = self.config.frame_samples();
        let frame_ms = self.config.frame_ms.max(1);

        let mut combined = Vec::with_capacity(self.carry.len() + samples.len());
        combined.extend_from_slice(&self.carry);
        combined.extend_from_slice(samples);
        let full = combined.len() / frame_samples * frame_samples;

        let mut speech_confirmed = false;
        let mut silence_end = false;
        for frame in combined[..full].chunks_exact(frame_samples) {
            let frame_rms = rms_normalized(frame);
            if frame_rms >= self.config.threshold {
                self.speech_ms += frame_ms;
                self.silence_ms = 0;
                if !self.confirmed && self.speech_ms >= self.config.min_speech_ms {
                    self.confirmed = true;
                    speech_confirmed = true;
                }
            } else {
                self.silence_ms += frame_ms;
                if !self.confirmed {
                    // Noise burst never reached min_speech_ms: forget it.
                    if self.silence_ms >= self.config.silence_end_ms {
                        self.speech_ms = 0;
                        self.silence_ms = 0;
                    }
                } else if self.silence_ms >= self.config.silence_end_ms {
                    silence_end = true;
                }
            }
        }
        self.carry = combined[full..].to_vec();
        VadStep {
            rms,
            speech_ms: self.speech_ms,
            trailing_silence_ms: self.silence_ms,
            speech_confirmed,
            silence_end,
        }
    }
}

/// Split 16 kHz mono PCM into speech regions using energy VAD. Regions separated by at
/// least `config.silence_end_ms` of silence are distinct; regions longer than
/// `config.max_utterance_ms` are cut on frame boundaries; regions shorter than
/// `config.min_speech_ms` are dropped. Returns `[start, end)` sample ranges.
pub fn speech_regions(samples: &[i16], config: &VadConfig) -> Vec<(usize, usize)> {
    let frame_samples = config.frame_samples();
    let frame_ms = config.frame_ms.max(1);
    let silence_end_frames = (config.silence_end_ms / frame_ms).max(1) as usize;
    let min_speech_frames = (config.min_speech_ms / frame_ms).max(1) as usize;
    let max_frames = (config.max_utterance_ms / frame_ms).max(1) as usize;

    let frames: Vec<bool> = samples
        .chunks(frame_samples)
        .map(|frame| rms_normalized(frame) >= config.threshold)
        .collect();

    let mut regions: Vec<(usize, usize)> = Vec::new();
    let mut region_start: Option<usize> = None;
    let mut last_voiced: usize = 0;
    for (idx, &voiced) in frames.iter().enumerate() {
        if voiced {
            if region_start.is_none() {
                region_start = Some(idx);
            }
            last_voiced = idx;
        } else if let Some(start) = region_start {
            if idx - last_voiced >= silence_end_frames {
                push_region(&mut regions, start, last_voiced + 1, min_speech_frames, max_frames, frame_samples);
                region_start = None;
            }
        }
    }
    if let Some(start) = region_start {
        push_region(&mut regions, start, last_voiced + 1, min_speech_frames, max_frames, frame_samples);
    }

    let total = samples.len();
    regions
        .into_iter()
        .filter_map(|(start_frame, end_frame)| {
            let start = start_frame * frame_samples;
            let end = (end_frame * frame_samples).min(total);
            if end > start {
                Some((start, end))
            } else {
                None
            }
        })
        .collect()
}

fn push_region(
    regions: &mut Vec<(usize, usize)>,
    start_frame: usize,
    end_frame: usize,
    min_speech_frames: usize,
    max_frames: usize,
    _frame_samples: usize,
) {
    if end_frame <= start_frame || end_frame - start_frame < min_speech_frames {
        return;
    }
    let mut cursor = start_frame;
    while cursor < end_frame {
        let end = (cursor + max_frames).min(end_frame);
        if end - cursor >= 1 {
            regions.push((cursor, end));
        }
        cursor = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: u64, amp: i16) -> Vec<i16> {
        let n = (AUDIO_SAMPLE_RATE as u64 * ms / 1000) as usize;
        let mut out: Vec<i16> = (0..n)
            .map(|i| {
                let phase = i as f32 / AUDIO_SAMPLE_RATE as f32 * 440.0 * std::f32::consts::TAU;
                (phase.sin() * amp as f32) as i16
            })
            .collect();
        if out.is_empty() {
            out.push(0);
        }
        out
    }

    fn silence(ms: u64) -> Vec<i16> {
        vec![0; (AUDIO_SAMPLE_RATE as u64 * ms / 1000) as usize]
    }

    #[test]
    fn rms_matches_protocol_semantics() {
        assert_eq!(rms_normalized(&[]), 0.0);
        assert!((rms_normalized(&[1000, -1000]) - 1000.0 / 32768.0).abs() < 1e-4);
        assert!(rms_normalized(&tone(20, 3000)) > 0.02);
    }

    #[test]
    fn short_noise_is_not_confirmed() {
        let mut vad = StreamingVad::new(VadConfig::default());
        let step = vad.feed(&tone(100, 4000));
        assert!(!step.speech_confirmed);
        assert!(!vad.is_confirmed());
        // Long silence resets the noise burst.
        let step = vad.feed(&silence(600));
        assert!(!step.silence_end);
        assert_eq!(step.speech_ms, 0);
        assert_eq!(step.trailing_silence_ms, 0);
    }

    #[test]
    fn speech_then_silence_ends_utterance() {
        let mut vad = StreamingVad::new(VadConfig::default());
        let step = vad.feed(&tone(300, 6000));
        assert!(step.speech_confirmed);
        assert!(!step.silence_end);
        let step = vad.feed(&silence(640));
        assert!(step.silence_end);
    }

    #[test]
    fn speech_regions_split_and_filter() {
        let mut audio = Vec::new();
        audio.extend(tone(100, 5000)); // too short, dropped
        audio.extend(silence(700));
        audio.extend(tone(500, 5000));
        audio.extend(silence(700));
        audio.extend(tone(400, 5000));
        let regions = speech_regions(&audio, &VadConfig::default());
        assert_eq!(regions.len(), 2);
        let first = &regions[0];
        let second = &regions[1];
        assert!(first.1 - first.0 >= 500 * 16);
        assert!(second.1 - second.0 >= 400 * 16);
        assert!(second.0 > first.1);
    }

    #[test]
    fn speech_regions_truncate_long_audio() {
        let mut cfg = VadConfig::default();
        cfg.max_utterance_ms = 1000;
        let audio = tone(2500, 5000);
        let regions = speech_regions(&audio, &cfg);
        assert_eq!(regions.len(), 3);
        assert!(regions.iter().all(|(s, e)| e - s <= 16000));
    }
}
