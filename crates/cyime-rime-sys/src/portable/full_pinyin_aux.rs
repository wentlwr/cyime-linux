//! Pure-Rust port of `full_pinyin_aux.{h,cc}`.

use std::collections::HashSet;

use crate::types::{FullPinyinAuxRequest, FullPinyinAuxResponse, FullPinyinTailRequest, FullPinyinTailResponse, TailShape};
use crate::NativeError;

pub const K_MAX_SYLLABLE_LENGTH: usize = 6;
pub const K_SHAPE_LENGTH: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrailingShape {
    pub pinyin_length: usize,
    pub code: String,
    pub last_syllables: Vec<(usize, usize)>,
}

fn is_letter(byte: u8) -> bool {
    byte.is_ascii_lowercase()
}

fn reach(input: &str, end: usize, spelling: &impl Fn(usize, usize) -> bool) -> Vec<bool> {
    let bytes = input.as_bytes();
    let mut reach = vec![false; end + 1];
    reach[0] = true;
    for i in 0..end {
        if !reach[i] {
            continue;
        }
        if bytes[i] == b'\'' {
            reach[i + 1] = true;
            continue;
        }
        for len in 1..=K_MAX_SYLLABLE_LENGTH {
            if i + len > end {
                break;
            }
            if !is_letter(bytes[i + len - 1]) {
                break;
            }
            if spelling(i, len) {
                reach[i + len] = true;
            }
        }
    }
    reach
}

pub fn splits_into_syllables(
    input: &str,
    end: usize,
    spelling: &impl Fn(usize, usize) -> bool,
) -> bool {
    if end == 0 || end > input.len() {
        return false;
    }
    reach(input, end, spelling)[end]
}

pub fn find_trailing_shape(
    input: &str,
    spelling: &impl Fn(usize, usize) -> bool,
    starts_syllable: &impl Fn(&str) -> bool,
) -> Option<TrailingShape> {
    let n = input.len();
    if n < K_SHAPE_LENGTH + 1 {
        return None;
    }
    let bytes = input.as_bytes();
    if !bytes.iter().all(|&b| is_letter(b) || b == b'\'') {
        return None;
    }
    let pinyin = n - K_SHAPE_LENGTH;
    if !is_letter(bytes[n - 1]) || !is_letter(bytes[n - 2]) || bytes[pinyin - 1] == b'\'' {
        return None;
    }
    if splits_into_syllables(input, n, spelling) {
        return None;
    }
    let code = &input[pinyin..];
    if starts_syllable(code) {
        return None;
    }
    let reach = reach(input, pinyin, spelling);
    if !reach[pinyin] {
        return None;
    }
    let mut found = TrailingShape {
        pinyin_length: pinyin,
        code: code.to_string(),
        last_syllables: Vec::new(),
    };
    for len in 1..=K_MAX_SYLLABLE_LENGTH {
        if len > pinyin {
            break;
        }
        let start = pinyin - len;
        if reach[start] && spelling(start, len) {
            found.last_syllables.push((start, len));
        }
    }
    if found.last_syllables.is_empty() {
        return None;
    }
    Some(found)
}

fn syllable_closure<'a>(
    input: &'a str,
    syllables: &'a HashSet<String>,
) -> impl Fn(usize, usize) -> bool + 'a {
    move |pos: usize, len: usize| {
        pos <= input.len()
            && len <= input.len() - pos
            && input
                .get(pos..pos + len)
                .is_some_and(|candidate| syllables.contains(candidate))
    }
}

pub fn full_pinyin_aux_request(
    request: &FullPinyinAuxRequest,
) -> Result<FullPinyinAuxResponse, NativeError> {
    let syllables: HashSet<String> = request.syllables.iter().cloned().collect();
    let mut results = Vec::with_capacity(request.checks.len());
    for check in &request.checks {
        let end = match check.end {
            Some(value) => {
                if value > (1u64 << 30) {
                    return Err(NativeError::Request("bad check 'end'".into()));
                }
                value as usize
            }
            None => check.input.len(),
        };
        let spelling = syllable_closure(&check.input, &syllables);
        results.push(splits_into_syllables(&check.input, end, &spelling));
    }
    Ok(FullPinyinAuxResponse { results, ok: true })
}

pub fn full_pinyin_tail_request(
    request: &FullPinyinTailRequest,
) -> FullPinyinTailResponse {
    let syllables: HashSet<String> = request.syllables.iter().cloned().collect();
    let mut shapes = Vec::with_capacity(request.inputs.len());
    for input in &request.inputs {
        let spelling = syllable_closure(input, &syllables);
        let starts_syllable = |code: &str| {
            request
                .syllables
                .iter()
                .any(|syllable| syllable.len() >= code.len() && syllable.as_bytes().starts_with(code.as_bytes()))
        };
        let shape = find_trailing_shape(input, &spelling, &starts_syllable);
        shapes.push(match shape {
            Some(shape) => TailShape {
                matched: true,
                pinyin_length: Some(shape.pinyin_length as u64),
                code: Some(shape.code),
                last_syllables: Some(
                    shape
                        .last_syllables
                        .into_iter()
                        .map(|(start, len)| (start as u64, len as u64))
                        .collect(),
                ),
            },
            None => TailShape {
                matched: false,
                pinyin_length: None,
                code: None,
                last_syllables: None,
            },
        });
    }
    FullPinyinTailResponse { shapes, ok: true }
}
