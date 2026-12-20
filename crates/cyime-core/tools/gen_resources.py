#!/usr/bin/env python3
"""Build compact TSV resources for cyime-core from the CyIME source tree.

Sources:
  * CyIME/app/data/rime_ice_{8105,base,ext,tencent}_weights.tsv.gz and the
    shared filters / weight floors (same pipeline as Android
    app/build-logic/tasks-chinese.gradle.kts, including Rime's ScriptEncoder
    auto-phoneticization for the tencent table)
  * cyime-linux/data/rime-ice-src (upstream rime-ice others.dict.yaml,
    cn_en.txt, 8105.dict.yaml; commit 9e66b0729083b37d217312294f6d516c8d7234be)
  * wubi86.dict.yaml (cyime-linux/data/rime-system-src): word, wubi86 code
  * cyime_aux_flypy.dict.yaml (CyIME/app/src/main/assets/rime_chinese): char, shape code
"""
import gzip
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
CYIME = os.path.join(ROOT, "CyIME")
CYIME_DATA = os.path.join(CYIME, "app", "data")
CYIME_ASSETS = os.path.join(CYIME, "app", "src", "main", "assets")
LINUX = os.path.join(ROOT, "cyime-linux")
OUT = os.path.abspath(os.path.join(HERE, "..", "resources"))
RIME_SRC = os.path.join(LINUX, "data", "rime-ice-src")

MAX_SYLLABLES = 32
MAX_PHRASE_LENGTH = 32
ENCODER_DFS_LIMIT = 32
RESULT_QUESTION = re.compile(r"^.{1,3}(?:完了|好了)(?:吗|没)$")
PINYIN_TOKEN = re.compile(r"^[a-z]+$")


def read_weight_rows(name: str):
    """Yield (word, code, weight); tencent rows use an empty code."""
    path = os.path.join(CYIME_DATA, name)
    with gzip.open(path, "rt", encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\r\n")
            if not line:
                continue
            parts = line.split("\t")
            if len(parts) == 3:
                try:
                    weight = int(parts[2])
                except ValueError:
                    continue
                yield parts[0], parts[1], weight
            elif len(parts) == 2:
                try:
                    weight = int(parts[1])
                except ValueError:
                    continue
                yield parts[0], "", weight


def load_removed() -> set:
    removed = set()
    with gzip.open(os.path.join(CYIME_DATA, "cyime_removed_words.txt.gz"), "rt", encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\r\n")
            if line.strip():
                removed.add(line)
    for name in (
        "cyime_removed_names.txt",
        "cyime_removed_poetry.txt",
        "cyime_removed_fragments.txt",
        "cyime_removed_particle_homophones.txt",
    ):
        with open(os.path.join(CYIME_DATA, name), encoding="utf-8") as f:
            for line in f:
                line = line.rstrip("\r\n")
                if line.strip() and not line.startswith("#"):
                    removed.add(line.strip())
    return removed


def merge_floor(floors: dict, key: str, floor: int) -> None:
    prev = floors.get(key)
    if prev is None or floor > prev:
        floors[key] = floor


def load_domain_floors() -> dict:
    floors = {}
    for name in (
        "cyime_domain_terms.tsv",
        "cyime_user_fixes.tsv",
        "cyime_new_words.tsv",
        "cyime_spoken_phrases.tsv",
    ):
        with open(os.path.join(CYIME_DATA, name), encoding="utf-8") as f:
            for line in f:
                line = line.rstrip("\r\n")
                if not line.strip() or line.startswith("#"):
                    continue
                fields = line.split("\t")
                floors[fields[0] + "\t" + fields[1]] = int(fields[2])
    return floors


def load_measure_words() -> set:
    measure = set()
    with open(os.path.join(CYIME_DATA, "sentence_measure_words.txt"), encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\r\n").strip()
            if line and not line.startswith("#"):
                measure.add(line)
    measure.update(["几", "些", "一"])
    return measure


def load_japanese():
    chars = set()
    words = set()
    with open(os.path.join(CYIME_DATA, "cyime_japanese_kanji.txt"), encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\r\n").strip()
            if not line or line.startswith("#"):
                continue
            if line.startswith("|"):
                words.add(line[1:])
            else:
                chars.update(line)
    return chars, words


def read_lines(path: str):
    with open(path, encoding="utf-8") as f:
        for line in f:
            yield line.rstrip("\r\n")


def load_dict_body_rows(path: str):
    """Raw body rows (list of fields) of an upstream rime-ice dict file."""
    rows = []
    body = False
    for line in read_lines(path):
        if not body:
            if line.strip() == "...":
                body = True
            continue
        if not line or line.startswith("#"):
            continue
        rows.append(line.split("\t"))
    return rows


def load_han_readings():
    readings = {}
    body = False
    for line in read_lines(os.path.join(RIME_SRC, "8105.dict.yaml")):
        if line.strip() == "...":
            body = True
            continue
        if not body:
            continue
        fields = line.split("\t")
        if len(fields) >= 2 and len(fields[0]) == 1 and PINYIN_TOKEN.match(fields[1]):
            bucket = readings.setdefault(ord(fields[0]), [])
            if fields[1] not in bucket:
                bucket.append(fields[1])
    return readings


def is_ideographic(ch: str) -> bool:
    cp = ord(ch)
    return (
        0x4E00 <= cp <= 0x9FFF
        or 0x3400 <= cp <= 0x4DBF
        or 0x20000 <= cp <= 0x2FA1F
        or cp in (0x3006, 0x3007)
    )


def capital_syllables(text: str, code: str, han_readings: dict):
    points = list(text)

    def walk(i: int, at: int):
        if i == len(points):
            return [] if at == len(code) else None
        ch = points[i]
        if "A" <= ch <= "Z":
            if at >= len(code) or code[at] != ch.lower():
                return None
            rest = walk(i + 1, at + 1)
            return None if rest is None else [ch] + rest
        for syllable in han_readings.get(ord(ch), ()):
            if code.startswith(syllable, at):
                rest = walk(i + 1, at + len(syllable))
                if rest is not None:
                    return [syllable] + rest
        return None

    pieces = walk(0, 0)
    if pieces is None:
        return None
    syllables = []
    capitals = ""
    for piece in pieces:
        if "A" <= piece[0] <= "Z":
            capitals += piece
        else:
            syllables.append(capitals + piece)
            capitals = ""
    if capitals:
        if syllables:
            syllables[-1] += capitals
        else:
            syllables.append(capitals)
    return " ".join(syllables)


def load_mixed_weights() -> dict:
    path = os.path.join(CYIME_DATA, "cyime_mixed_word_counts.tsv")
    lines = list(read_lines(path))
    scale = subs = None
    for line in lines:
        if line.startswith("#! lccc_scale\t"):
            scale = float(line.split("\t", 1)[1].strip())
        elif line.startswith("#! subs_to_lccc\t"):
            subs = float(line.split("\t", 1)[1].strip())
    if scale is None or subs is None:
        raise RuntimeError("mixed word count factors missing")
    weights = {}
    for line in lines:
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split("\t")
        weights[fields[0]] = max(1, int(scale * (int(fields[1]) + subs * int(fields[2])) + 0.5))
    return weights


def load_extra_mixed():
    path = os.path.join(CYIME_DATA, "cyime_mixed_words.tsv")
    rows = []
    for line in read_lines(path):
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split("\t")
        if len(fields) != 3 or not all("a" <= c <= "z" for c in fields[1]) or int(fields[2]) <= 0:
            raise RuntimeError(f"Bad row in {path}: {line}")
        rows.append((fields[0], fields[1], int(fields[2])))
    return rows


def build_mixed_sentence_rows():
    mixed_weights = load_mixed_weights()
    extra = load_extra_mixed()
    mixed_floors = {text: weight for text, _code, weight in extra}

    def mixed_weight(word: str) -> int:
        return max(mixed_weights.get(word, 1), mixed_floors.get(word, 1))

    source_lines = list(read_lines(os.path.join(RIME_SRC, "cn_en.txt")))
    source_lines.extend(f"{text}\t{code}" for text, code, _weight in extra)

    cn_en_rows = []
    seen = set()
    for line in source_lines:
        if line.startswith("#"):
            continue
        fields = line.split("\t")
        if (
            len(fields) < 2
            or not fields[0].strip()
            or not (2 <= len(fields[1]) <= 64)
            or not all(("A" <= c <= "Z") or ("a" <= c <= "z") for c in fields[1])
        ):
            continue
        weight = mixed_weight(fields[0])
        key = f"{fields[0]}\t{fields[1]}\t{weight}"
        if key not in seen:
            seen.add(key)
            cn_en_rows.append((fields[0], fields[1], weight))

    readings = load_han_readings()
    alone_only = {"ACG", "UED", "CET", "OOC"}
    sentence_rows = []
    seen_sentence = set()
    for text, code, weight in cn_en_rows:
        if text in alone_only:
            continue
        acronym = len(text) >= 2 and all("A" <= c <= "Z" for c in text)
        if code != code.lower() or not any("A" <= c <= "Z" for c in text):
            continue
        if not (acronym or any(is_ideographic(c) for c in text)):
            continue
        syllables = capital_syllables(text, code, readings)
        if syllables is None or not syllables or not ("A" <= syllables[0] <= "Z"):
            continue
        if not all(
            ("A" <= part[0] <= "Z") or not any("A" <= c <= "Z" for c in part)
            for part in syllables.split(" ")
        ):
            continue
        row = f"{text}\t{syllables}\t{weight}"
        if row not in seen_sentence:
            seen_sentence.add(row)
            sentence_rows.append((text, syllables, weight))
    if not any(text == "B站" and syllables == "Bzhan" for text, syllables, _w in sentence_rows):
        raise RuntimeError("Mixed words for sentences missing B站")
    print(f"mixed: {len(cn_en_rows)} cn_en rows, {len(sentence_rows)} sentence rows")
    return sentence_rows


def build_terms(floors: dict, domain_present: set):
    terms = [
        ("浮窗", "fu chuang", 10000),
        ("悬浮工具栏", "xuan fu gong ju lan", 5000),
        ("语音上屏", "yu yin shang ping", 5000),
        ("自动互联", "zi dong hu lian", 5000),
        ("候选窗", "hou xuan chuang", 5000),
        ("候选框", "hou xuan kuang", 5000),
        ("流式识别", "liu shi shi bie", 5000),
        ("语音转写", "yu yin zhuan xie", 5000),
        ("九宫格输入", "jiu gong ge shu ru", 5000),
        ("数字小键盘", "shu zi xiao jian pan", 5000),
        ("语言键", "yu yan jian", 5000),
        ("换行键", "huan hang jian", 5000),
        ("表情键", "biao qing jian", 5000),
        ("中英键", "zhong ying jian", 5000),
        ("上档键", "shang dang jian", 5000),
        ("大小写键", "da xiao xie jian", 5000),
        ("逗号键", "dou hao jian", 5000),
        ("句号键", "ju hao jian", 5000),
        ("剪贴板键", "jian tie ban jian", 5000),
        ("收起键", "shou qi jian", 5000),
        ("全选键", "quan xuan jian", 5000),
        ("撤销键", "che xiao jian", 5000),
        ("拼音键", "pin yin jian", 5000),
        ("手写键", "shou xie jian", 5000),
        ("地球键", "di qiu jian", 5000),
        ("搜索键", "sou suo jian", 5000),
        ("十四键", "shi si jian", 5000),
        ("悬浮键盘", "xuan fu jian pan", 5000),
        ("单手键盘", "dan shou jian pan", 5000),
        ("键盘高度", "jian pan gao du", 5000),
        ("雫", "na", 1),
        ("吔屎", "ye shi", 10),
        ("蚵仔煎", "ke zai jian", 50),
        ("吔", "ye", 1),
        ("蚵", "ke", 1),
        ("喰", "can", 1),
        ("喰", "qi", 1),
        ("喰", "sun", 1),
    ]
    for key, floor in floors.items():
        if key not in domain_present:
            word, code = key.split("\t", 1)
            terms.append((word, code, floor))
    return terms


def build_di_variants(base, ext):
    variants = []
    seen = set()
    for rows in (base, ext):
        for word, code, weight in rows:
            if len(word) >= 2 and word.endswith("地") and code.endswith(" de"):
                new_code = code[:-2] + "di"
                key = (word, new_code, weight)
                if key in seen:
                    continue
                seen.add(key)
                variants.append((word, new_code, weight))
    return variants


def collect_rime_entries(chars, base, ext, tencent, others_rows, terms, di_rows, mixed_rows):
    entries = []
    words = {}
    word_codes = {}
    total_weight = {}
    queue = []

    def add_explicit(word: str, code: str, weight: int):
        tokens = code.split()
        if not tokens:
            queue.append((word, weight))
            return
        code_str = " ".join(tokens)
        if len(tokens) == 1:
            codes = word_codes.setdefault(word, set())
            if code_str in codes:
                return
            codes.add(code_str)
            words.setdefault(word, []).append((code_str, weight))
            total_weight[word] = total_weight.get(word, 0.0) + weight
        entries.append((word, code_str, weight))

    for word, code, weight in chars:
        add_explicit(word, code, weight)
    for word, code, weight in base:
        add_explicit(word, code, weight)
    for word, code, weight in ext:
        add_explicit(word, code, weight)
    for word, _code, weight in tencent:
        queue.append((word, weight))
    explicit_others = []
    auto_others = []
    for fields in others_rows:
        word = fields[0]
        if len(fields) >= 2:
            code = fields[1]
            weight = 0
            if len(fields) >= 3:
                try:
                    weight = int(fields[2])
                except ValueError:
                    weight = 0
            if code.strip():
                explicit_others.append((word, code, weight))
            else:
                auto_others.append((word, weight))
        else:
            auto_others.append((word, 0))
    for row in explicit_others:
        add_explicit(*row)
    for row in terms:
        add_explicit(*row)
    for row in di_rows:
        add_explicit(*row)
    for row in mixed_rows:
        add_explicit(*row)
    queue.extend(auto_others)

    trans = {}
    for word, pairs in words.items():
        min_weight = total_weight[word] * 0.05
        trans[word] = sorted(code for code, weight in pairs if weight >= min_weight)

    def encode(phrase: str, weight: int):
        if len(phrase) > MAX_PHRASE_LENGTH:
            return False
        points = list(phrase)
        limit = [ENCODER_DFS_LIMIT]
        code_parts = []

        def dfs(start: int) -> bool:
            if start == len(points):
                limit[0] -= 1
                entries.append((phrase, " ".join(code_parts), weight))
                return True
            ret = False
            for length in range(len(points) - start, 0, -1):
                word = "".join(points[start:start + length])
                translations = trans.get(word)
                if translations:
                    for translation in translations:
                        code_parts.append(translation)
                        ok = dfs(start + length)
                        ret = ret or ok
                        code_parts.pop()
                        if limit[0] <= 0:
                            return ret
            return ret

        return dfs(0)

    encoded = 0
    failed = 0
    for phrase, weight in queue:
        if encode(phrase, weight):
            encoded += 1
        else:
            failed += 1
    print(
        f"rime: {len(entries)} entries, {len(queue)} auto-queued phrases "
        f"({encoded} phrases encoded, {failed} failed), {len(words)} one-syllable words"
    )
    return entries


def merge_linux_entries(entries):
    merged = {}
    dropped = 0
    long_count = 0
    for word, code, weight in entries:
        if not word:
            dropped += 1
            continue
        tokens = code.lower().split()
        if not tokens or len(tokens) > MAX_SYLLABLES or not all(PINYIN_TOKEN.match(t) for t in tokens):
            dropped += 1
            continue
        if len(tokens) > 8:
            long_count += 1
        norm = " ".join(tokens)
        key = (word, norm)
        prev = merged.get(key)
        if prev is None or weight > prev:
            merged[key] = weight
    print(f"merge: {len(merged)} unique (word, pinyin) entries, {dropped} dropped, {long_count} entries >8 syllables")
    return merged


def build_pinyin():
    chars = list(read_weight_rows("rime_ice_8105_weights.tsv.gz"))
    base = list(read_weight_rows("rime_ice_base_weights.tsv.gz"))
    ext = list(read_weight_rows("rime_ice_ext_weights.tsv.gz"))
    tencent = list(read_weight_rows("rime_ice_tencent_weights.tsv.gz"))
    removed = load_removed()
    floors = load_domain_floors()

    for rows in (base, ext):
        for word, code, _weight in rows:
            if RESULT_QUESTION.fullmatch(word):
                floor = 1000 if word.endswith("吗") else 500
                merge_floor(floors, word + "\t" + code, floor)

    measure = load_measure_words()
    na = {}
    for rows in (base, ext, tencent):
        for word, code, weight in rows:
            if "哪" not in word and "那" not in word:
                continue
            known = na.get(word)
            if known is None or known[1] < weight:
                new_code = code if code else (known[0] if known is not None else "")
                na[word] = (new_code, weight)
    for text, (code, weight) in na.items():
        at = text.find("哪")
        if at < 0 or at + 1 >= len(text) or text[at + 1] not in measure:
            continue
        that = text[:at] + "那" + text[at + 1:]
        other = na.get(that)
        if other is None:
            continue
        other_code, other_weight = other
        resolved_code = code if code else other_code
        if not resolved_code or that in removed or other_weight * 20 < weight or other_weight > weight:
            continue
        merge_floor(floors, that + "\t" + resolved_code, weight + 1)

    domain_texts = {}
    for key in floors:
        domain_texts[key.split("\t", 1)[0]] = key
    domain_present = set()

    def apply_domain(rows, table_name: str):
        out = []
        for word, code, weight in rows:
            if table_name != "8105" and word in removed:
                continue
            if table_name == "tencent":
                key = domain_texts.get(word)
            else:
                key = word + "\t" + code if code else None
            floor = floors.get(key) if key is not None else None
            if floor is not None:
                domain_present.add(key)
                if weight < floor:
                    weight = floor
            out.append((word, code, weight))
        return out

    chars = apply_domain(chars, "8105")
    base = apply_domain(base, "base")
    ext = apply_domain(ext, "ext")
    tencent = apply_domain(tencent, "tencent")

    mixed_rows = build_mixed_sentence_rows()
    terms = build_terms(floors, domain_present)
    di_rows = build_di_variants(base, ext)
    print(f"terms: {len(terms)}, di: {len(di_rows)}")

    best = {}
    for word, _code, weight in chars:
        if word not in best or weight > best[word]:
            best[word] = weight
    kept_chars = []
    faint = 0
    for row in chars:
        word, _code, weight = row
        if weight * 10000 < best[word]:
            faint += 1
            continue
        kept_chars.append(row)
    chars = kept_chars
    print(f"faint: removed {faint} rows, {len(chars)} remain")

    jp_chars, jp_words = load_japanese()
    moved = set()

    def filter_japanese(rows):
        kept = []
        for word, code, weight in rows:
            if word in jp_words or any(c in jp_chars for c in word):
                moved.add(word)
                continue
            kept.append((word, code, weight))
        return kept

    base = filter_japanese(base)
    ext = filter_japanese(ext)
    tencent = filter_japanese(tencent)
    others_rows = load_dict_body_rows(os.path.join(RIME_SRC, "others.dict.yaml"))
    kept_others = []
    for fields in others_rows:
        word = fields[0]
        japanese = len(fields) >= 2 and (word in jp_words or any(c in jp_chars for c in word))
        if japanese:
            moved.add(word)
            continue
        kept_others.append(fields)
    others_rows = kept_others
    if moved != jp_words:
        raise RuntimeError(
            f"Japanese words mismatch: not listed {moved - jp_words}, not found {jp_words - moved}"
        )

    entries = collect_rime_entries(chars, base, ext, tencent, others_rows, terms, di_rows, mixed_rows)
    merged = merge_linux_entries(entries)

    rows = sorted(
        ((weight, word, pinyin) for (word, pinyin), weight in merged.items()),
        key=lambda r: (-r[0], r[1], r[2]),
    )
    path = os.path.join(OUT, "pinyin_dict.tsv")
    with open(path, "w", encoding="utf-8") as out:
        out.write("# word\tpinyin\tweight\ttones\n")
        for weight, word, pinyin in rows:
            out.write(f"{word}\t{pinyin}\t{weight}\n")
    tone_tool = os.path.join(HERE, "gen_tone_data.py")
    if os.path.exists(tone_tool):
        subprocess.run([sys.executable, tone_tool, "--dict", path], check=True)
    return path, len(rows)


def build_wubi():
    src = os.path.join(LINUX, "data", "rime-system-src", "wubi86.dict.yaml")
    rows = []
    seen = set()
    for line in open(src, encoding="utf-8"):
        if not line or line.startswith("#") or line.startswith(" ") or "\t" not in line:
            continue
        word, code = line.rstrip("\n").split("\t", 1)[0], line.rstrip("\n").split("\t", 1)[1].split("\t")[0]
        if not word or not code:
            continue
        if not ("\u4e00" <= word[0] <= "\u9fff"):
            continue
        if not all("a" <= c <= "z" for c in code):
            continue
        if len(word) > 6 or len(code) > 4:
            continue
        key = (word, code)
        if key in seen:
            continue
        seen.add(key)
        rows.append((word, code))
    path = os.path.join(OUT, "wubi86_dict.tsv")
    with open(path, "w", encoding="utf-8") as out:
        out.write("# word\twubi86_code\n")
        for word, code in rows:
            out.write(f"{word}\t{code}\n")
    return path, len(rows)


def build_aux():
    src = os.path.join(CYIME_ASSETS, "rime_chinese", "cyime_aux_flypy.dict.yaml")
    rows = []
    started = False
    for line in open(src, encoding="utf-8"):
        if line.startswith("..."):
            started = True
            continue
        if not started or line.startswith("#") or "\t" not in line:
            continue
        char, code = line.rstrip("\n").split("\t", 1)
        if len(char) != 1 or not ("\u4e00" <= char <= "\u9fff"):
            continue
        code = code.split("\t")[0].split(" ")[0]
        if code and all("a" <= c <= "z" for c in code):
            rows.append((char, code))
    path = os.path.join(OUT, "aux_flypy.tsv")
    with open(path, "w", encoding="utf-8") as out:
        out.write("# char\taux_code\n")
        for char, code in rows:
            out.write(f"{char}\t{code}\n")
    return path, len(rows)


def main():
    os.makedirs(OUT, exist_ok=True)
    total = 0
    for name, fn in (("pinyin", build_pinyin), ("wubi", build_wubi), ("aux", build_aux)):
        path, count = fn()
        size = os.path.getsize(path)
        total += size
        print(f"{name}: {count} entries, {size} bytes -> {path}")
    print(f"total {total} bytes")


if __name__ == "__main__":
    main()
