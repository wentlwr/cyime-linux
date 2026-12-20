#!/usr/bin/env python3
"""Append per-syllable tone digits (1-4, 5 neutral, 0 unknown) to pinyin_dict.tsv.

Tone sources come from the Android CyIME assets:
  app/src/main/assets/handwriting/hanzi_pinyin.tsv  # audit-allow: tone reading source
  app/src/main/assets/pinyin/tone_words.tsv
"""
import argparse
import os
import unicodedata

TONE_MARKS = {"\u0304": 1, "\u0301": 2, "\u030c": 3, "\u0300": 4}
NEUTRAL = set("的地得了着过吗呢吧啊啦嘛呀哇哪么们呗喽咯罢哩噢")


def strip_tone(reading: str) -> str:
    nfd = unicodedata.normalize("NFD", reading)
    kept = "".join(ch for ch in nfd if ch not in TONE_MARKS)
    return unicodedata.normalize("NFC", kept).lower().replace("ü", "v")


def tone_of(reading: str) -> int:
    for ch in unicodedata.normalize("NFD", reading):
        if ch in TONE_MARKS:
            return TONE_MARKS[ch]
    return 5


def load_hanzi(path: str):
    chars = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            ch, _, readings = line.partition("\t")
            chars[ch] = [r for r in readings.split("/") if r]
    return chars


def load_tone_words(path: str):
    words = {}
    if not os.path.exists(path):
        return words
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            word, _, readings = line.partition("\t")
            parts = readings.split()
            if word and parts:
                words[word] = parts
    return words


def phrase_readings(letters, words, max_len):
    n = len(letters)
    out = [None] * n
    i = 0
    while i < n:
        matched = 0
        for length in range(min(max_len, n - i), 0, -1):
            seg = "".join(letters[i:i + length])
            readings = words.get(seg)
            if readings is not None and len(readings) == length:
                for off, reading in enumerate(readings):
                    out[i + off] = reading
                matched = length
                break
        i += matched if matched else 1
    return out


def build_char_tones(chars):
    table = {}
    for ch, readings in chars.items():
        by_syllable = {}
        for reading in readings:
            syl = strip_tone(reading)
            tone = tone_of(reading)
            if syl not in by_syllable:
                by_syllable[syl] = tone
            elif ch not in NEUTRAL and by_syllable[syl] == 5 and tone != 5:
                by_syllable[syl] = tone
        table[ch] = by_syllable
    return table


def tones_for(word: str, pinyin: str, char_tones, words, max_len):
    syllables = pinyin.split()
    letters = list(word)
    if len(letters) != len(syllables):
        return [0] * len(syllables)
    phr = phrase_readings(letters, words, max_len)
    tones = []
    for ch, syl, pr in zip(letters, syllables, phr):
        if pr is not None and strip_tone(pr) == syl:
            tones.append(tone_of(pr))
        else:
            # No matching reading means the tone is unknown; a wrong tone would
            # filter out the correct candidate when the user types tone digits.
            tones.append(char_tones.get(ch, {}).get(syl, 0))
    return tones


def main():
    parser = argparse.ArgumentParser()
    default_android = os.environ.get(
        "CYIME_ANDROID_ASSETS",
        os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "..", "CyIME", "app", "src", "main", "assets"),
    )
    parser.add_argument("--cyime-android", default=default_android)
    parser.add_argument(
        "--dict",
        default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "resources", "pinyin_dict.tsv"),
    )
    args = parser.parse_args()
    chars = load_hanzi(os.path.join(args.cyime_android, "handwriting", "hanzi_pinyin.tsv"))  # audit-allow: tone reading source
    char_tones = build_char_tones(chars)
    words = load_tone_words(os.path.join(args.cyime_android, "pinyin", "tone_words.tsv"))
    max_len = max((len(w) for w in words), default=1)

    rows = []
    with open(args.dict, encoding="utf-8") as f:
        for line in f:
            raw = line.rstrip("\n")
            if not raw or raw.startswith("#"):
                rows.append(raw)
                continue
            parts = raw.split("\t")
            word, pinyin, weight = parts[0], parts[1], parts[2]
            tones = tones_for(word, pinyin, char_tones, words, max_len)
            rows.append("\t".join([word, pinyin, weight, " ".join(str(t) for t in tones)]))

    tmp = args.dict + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        for row in rows:
            f.write(row + "\n")
    os.replace(tmp, args.dict)


if __name__ == "__main__":
    main()
