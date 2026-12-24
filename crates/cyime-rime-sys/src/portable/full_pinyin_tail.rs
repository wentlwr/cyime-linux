//! Pure-Rust port of `full_pinyin_tail.{h,cc}`.

use std::collections::BTreeMap;
use std::path::Path;

use crate::types::{
    Component, OfferFullPinyinTailsRequest, OfferFullPinyinTailsResponse, Sentence, TailRow,
};
use crate::NativeError;

const K_MAX_TAIL_BYTES: u64 = 8 * 1024 * 1024;
const TAIL_ROW_BYTES: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComponentModel {
    pub text: String,
    pub code: Vec<u32>,
    pub weight: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SentenceModel {
    pub text: String,
    pub components: Vec<ComponentModel>,
    pub code: Vec<u32>,
    pub word_lengths: Vec<usize>,
    pub start: usize,
    pub weight: f64,
}

impl SentenceModel {
    pub fn length(&self) -> usize {
        self.word_lengths.iter().sum()
    }

    pub fn extend(&mut self, entry: &ComponentModel, end_pos: usize, new_weight: f64) {
        let current = self.length();
        if end_pos < current {
            return;
        }
        self.text.push_str(&entry.text);
        self.components.push(entry.clone());
        self.code.extend_from_slice(&entry.code);
        self.word_lengths.push(end_pos - current);
        self.weight = new_weight;
    }
}

fn decode_cjk(bytes: &[u8]) -> Option<u32> {
    if bytes.len() != 3 {
        return None;
    }
    if bytes[0] < 0xE0 || bytes[0] > 0xEF {
        return None;
    }
    if (bytes[1] & 0xC0) != 0x80 || (bytes[2] & 0xC0) != 0x80 {
        return None;
    }
    Some(
        (u32::from(bytes[0] & 0x0F) << 12)
            | (u32::from(bytes[1] & 0x3F) << 6)
            | u32::from(bytes[2] & 0x3F),
    )
}

fn append_utf8(cp: u32) -> String {
    let mut out = Vec::with_capacity(4);
    if cp < 0x80 {
        out.push(cp as u8);
    } else if cp < 0x800 {
        out.push(0xC0 | (cp >> 6) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else if cp < 0x10000 {
        out.push(0xE0 | (cp >> 12) as u8);
        out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else {
        out.push(0xF0 | (cp >> 18) as u8);
        out.push(0x80 | ((cp >> 12) & 0x3F) as u8);
        out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    }
    String::from_utf8(out).unwrap_or_default()
}

fn find_tails(rows: &[TailRow], key: u64) -> Option<&TailRow> {
    let index = rows.partition_point(|row| row.key < key);
    rows.get(index).filter(|row| row.key == key)
}

/// Load the binary `CYTAIL1` tail model; malformed or missing files yield no rows.
pub fn load_tail_rows(path: &Path) -> Vec<TailRow> {
    let Ok(metadata) = std::fs::metadata(path) else {
        return Vec::new();
    };
    let size = metadata.len();
    if size < 8 || size > K_MAX_TAIL_BYTES || (size - 8) % TAIL_ROW_BYTES as u64 != 0 {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    if bytes.len() < 8
        || bytes.len() as u64 > K_MAX_TAIL_BYTES
        || (bytes.len() - 8) % TAIL_ROW_BYTES != 0
        || &bytes[..8] != b"CYTAIL1\0"
    {
        return Vec::new();
    }
    let count = (bytes.len() - 8) / TAIL_ROW_BYTES;
    let mut rows = Vec::with_capacity(count);
    for i in 0..count {
        let p = 8 + i * TAIL_ROW_BYTES;
        let key = u64::from_le_bytes(bytes[p..p + 8].try_into().expect("8 bytes"));
        let mut choices = [0u16; 4];
        for (c, choice) in choices.iter_mut().enumerate() {
            let offset = p + 8 + c * 2;
            *choice = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        }
        rows.push(TailRow {
            key,
            choices: choices.to_vec(),
        });
    }
    rows
}

pub fn offer_full_pinyin_tails_model(
    rows: &[TailRow],
    input: &str,
    sentences: &[SentenceModel],
    readings: &[String],
    double_pinyin: bool,
    double_pinyin_keys: &BTreeMap<String, Vec<u32>>,
) -> Vec<SentenceModel> {
    let mut result: Vec<SentenceModel> = sentences.to_vec();
    if result.is_empty() || result.len() >= 3 {
        return result;
    }
    let lead = result[0].clone();
    let words = &lead.components;
    if words.len() < 2
        || lead.code.len() < 3
        || words[words.len() - 1].code.len() != 1
        || lead.length() != input.len()
        || words[words.len() - 1].text.len() != 3
        || words.len() > lead.word_lengths.len()
        || readings.len() != lead.code.len()
        || readings.is_empty()
    {
        return result;
    }
    let prefix = &words[words.len() - 2].text;
    if prefix.len() < 3 {
        return result;
    }
    let Some(previous) = decode_cjk(&prefix.as_bytes()[prefix.len() - 3..]) else {
        return result;
    };
    if !(0x4e00..=0x9fff).contains(&previous) {
        return result;
    }

    let input_bytes = input.as_bytes();
    let mut pos = 0usize;
    for i in 0..readings.len() {
        if pos != 0 && pos < input.len() && input_bytes[pos] == b'\'' {
            pos += 1;
        }
        if !double_pinyin {
            if pos > input.len() || !input[pos..].starts_with(readings[i].as_str()) {
                return result;
            }
            pos += readings[i].len();
            continue;
        }
        if pos + 2 > input.len() {
            return result;
        }
        let key = std::str::from_utf8(&input_bytes[pos..pos + 2]).ok();
        let Some(ids) = key.and_then(|key| double_pinyin_keys.get(key)) else {
            return result;
        };
        let syllable = lead.code[i];
        if !ids.contains(&syllable) {
            return result;
        }
        pos += 2;
    }
    if pos != input.len() || readings[readings.len() - 1].len() > 6 {
        return result;
    }
    let mut key: u64 = 0;
    for &c in readings[readings.len() - 1].as_bytes() {
        if !c.is_ascii_lowercase() {
            return result;
        }
        key = key
            .wrapping_mul(27)
            .wrapping_add(u64::from(c - b'a' + 1));
    }
    let key = key.wrapping_shl(16);

    let tail_word = &words[words.len() - 1].text;
    if lead.text.len() < tail_word.len() || !lead.text.ends_with(tail_word.as_str()) {
        return result;
    }
    let stem = &lead.text[..lead.text.len() - tail_word.len()];
    for bucket in [key.wrapping_add(u64::from(previous)), key] {
        let Some(row) = find_tails(rows, bucket) else {
            continue;
        };
        for &ch in &row.choices {
            if !(0x4e00..=0x9fff).contains(&u32::from(ch)) {
                continue;
            }
            let text = append_utf8(u32::from(ch));
            let complete = format!("{}{}", stem, text);
            if result.iter().any(|sentence| sentence.text == complete) {
                continue;
            }
            let mut alternate = SentenceModel::default();
            let mut stop = 0usize;
            for i in 0..words.len() - 1 {
                stop += lead.word_lengths[i];
                alternate.extend(&words[i], stop, lead.weight);
            }
            let tail = ComponentModel {
                code: words[words.len() - 1].code.clone(),
                text,
                weight: words[words.len() - 1].weight,
            };
            alternate.extend(&tail, input.len(), lead.weight);
            alternate.start = lead.start;
            result.push(alternate);
            if result.len() == 3 {
                return result;
            }
        }
    }
    result
}

fn sentence_from_dto(sentence: &Sentence) -> Result<SentenceModel, NativeError> {
    let mut word_lengths = Vec::with_capacity(sentence.word_lengths.len());
    for &length in &sentence.word_lengths {
        if length > (1u64 << 30) {
            return Err(NativeError::Request(
                "array 'word_lengths' must hold non-negative integers".into(),
            ));
        }
        word_lengths.push(length as usize);
    }
    if sentence.start > (1u64 << 30) {
        return Err(NativeError::Request("bad sentence 'start'".into()));
    }
    let code = match &sentence.code {
        Some(code) => code.clone(),
        None => sentence
            .components
            .iter()
            .flat_map(|component| component.code.iter().copied())
            .collect(),
    };
    Ok(SentenceModel {
        text: sentence.text.clone(),
        components: sentence
            .components
            .iter()
            .map(|component| ComponentModel {
                text: component.text.clone(),
                code: component.code.clone(),
                weight: component.weight,
            })
            .collect(),
        code,
        word_lengths,
        start: sentence.start as usize,
        weight: sentence.weight,
    })
}

fn sentence_to_dto(sentence: &SentenceModel) -> Sentence {
    Sentence {
        text: sentence.text.clone(),
        components: sentence
            .components
            .iter()
            .map(|component| Component {
                text: component.text.clone(),
                code: component.code.clone(),
                weight: component.weight,
            })
            .collect(),
        code: Some(sentence.code.clone()),
        word_lengths: sentence.word_lengths.iter().map(|&n| n as u64).collect(),
        start: sentence.start as u64,
        weight: sentence.weight,
    }
}

pub fn offer_full_pinyin_tails_request(
    request: &OfferFullPinyinTailsRequest,
) -> Result<OfferFullPinyinTailsResponse, NativeError> {
    let mut sentences = Vec::with_capacity(request.sentences.len());
    for sentence in &request.sentences {
        sentences.push(sentence_from_dto(sentence)?);
    }
    let rows: Vec<TailRow> = if let Some(rows) = &request.tail_rows {
        rows.iter()
            .map(|row| {
                let mut choices = [0u16; 4];
                for (slot, value) in choices.iter_mut().zip(row.choices.iter()) {
                    *slot = *value;
                }
                TailRow {
                    key: row.key,
                    choices: choices.to_vec(),
                }
            })
            .collect()
    } else if let Some(path) = &request.tail_model_path {
        load_tail_rows(Path::new(path))
    } else {
        Vec::new()
    };
    let result = offer_full_pinyin_tails_model(
        &rows,
        &request.input,
        &sentences,
        &request.readings,
        request.double_pinyin,
        &request.double_pinyin_keys,
    );
    Ok(OfferFullPinyinTailsResponse {
        sentences: result.iter().map(sentence_to_dto).collect(),
        ok: true,
    })
}
