#!/usr/bin/env python3
"""Generate the media test fixtures used by cyime-media-speech tests.

Produces 16 kHz, 16-bit signed little-endian, mono PCM WAV files using only the
Python standard library:

  speech-fixture.wav   1.5 s: 0.25 s silence + 1.0 s dual-tone (440 Hz + 880 Hz) + 0.25 s silence
  silence-1s.wav       1.0 s of digital silence
  tone-440hz-1s.wav    1.0 s 440 Hz sine at -6 dBFS

Run from the repository root:

  python3 tests/media/generate_wav.py

The script is deterministic: regenerating overwrites the checked-in files with
byte-identical output.
"""

from __future__ import annotations

import math
import struct
import sys
import wave
from pathlib import Path

SAMPLE_RATE = 16000
SAMPLE_WIDTH = 2
CHANNELS = 1
AMPLITUDE = 0.5 * 32767


def frame(seconds: float) -> int:
    return int(round(seconds * SAMPLE_RATE))


def silence(frames: int) -> list[int]:
    return [0] * frames


def sine(freqs: list[float], seconds: float, amp: float = AMPLITUDE) -> list[int]:
    total = frame(seconds)
    scale = amp / len(freqs)
    out: list[int] = []
    for i in range(total):
        t = i / SAMPLE_RATE
        value = sum(math.sin(2.0 * math.pi * f * t) for f in freqs) * scale
        out.append(max(-32768, min(32767, int(round(value)))))
    return out


def write_wav(path: Path, samples: list[int]) -> None:
    with wave.open(str(path), "wb") as w:
        w.setnchannels(CHANNELS)
        w.setsampwidth(SAMPLE_WIDTH)
        w.setframerate(SAMPLE_RATE)
        w.writeframes(struct.pack("<%dh" % len(samples), *samples))


def main() -> int:
    out_dir = Path(__file__).resolve().parent
    write_wav(
        out_dir / "speech-fixture.wav",
        silence(frame(0.25)) + sine([440.0, 880.0], 1.0) + silence(frame(0.25)),
    )
    write_wav(out_dir / "silence-1s.wav", silence(frame(1.0)))
    write_wav(out_dir / "tone-440hz-1s.wav", sine([440.0], 1.0))
    for name in ("speech-fixture.wav", "silence-1s.wav", "tone-440hz-1s.wav"):
        path = out_dir / name
        print(f"wrote {path} ({path.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
