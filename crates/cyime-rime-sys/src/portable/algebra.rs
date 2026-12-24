//! Pure-Rust port of the librime algebra subset used by CyIME
//! (`spelling.cc`, `calculus.cc`, `algebra.cc`, `algebra_by_part.cc`).

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;

use crate::types::{AlgebraRequest, AlgebraResult, ScriptEntry, SpellingEntry};

pub const K_ABBREVIATION_PENALTY: f64 = -0.6931471805599453;
pub const K_FUZZY_SPELLING_PENALTY: f64 = -0.6931471805599453;
pub const K_CORRECTION_PENALTY: f64 = -4.605170185988091;

/// `cyime::algo::SpellingType`; declaration order is significant because
/// `SpellingProperties::Compose`/`Update` compare types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpellingType {
    #[default]
    Normal = 0,
    Fuzzy = 1,
    Abbreviation = 2,
    Completion = 3,
    Ambiguous = 4,
    Invalid = 5,
}

impl SpellingType {
    pub fn as_str(self) -> &'static str {
        match self {
            SpellingType::Normal => "normal",
            SpellingType::Fuzzy => "fuzzy",
            SpellingType::Abbreviation => "abbreviation",
            SpellingType::Completion => "completion",
            SpellingType::Ambiguous => "ambiguous",
            SpellingType::Invalid => "invalid",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpellingProperties {
    pub kind: SpellingType,
    pub end_pos: usize,
    pub credibility: f64,
    pub tips: String,
    pub is_correction: bool,
}

impl SpellingProperties {
    pub fn compose(&mut self, delta: &SpellingProperties) {
        if delta.kind > self.kind {
            self.kind = delta.kind;
        }
        self.credibility += delta.credibility;
        if delta.is_correction {
            self.is_correction = true;
        }
        if !delta.tips.is_empty() {
            self.tips = delta.tips.clone();
        }
    }

    pub fn update(&mut self, other: &SpellingProperties) {
        if self.kind == other.kind {
            self.is_correction = self.is_correction && other.is_correction;
        } else if other.kind < self.kind {
            self.kind = other.kind;
            self.is_correction = other.is_correction;
        }
        if other.credibility > self.credibility {
            self.credibility = other.credibility;
        }
        self.tips.clear();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spelling {
    pub str: String,
    pub properties: SpellingProperties,
}

impl Spelling {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            str: text.into(),
            properties: SpellingProperties::default(),
        }
    }
}

pub type Script = BTreeMap<String, Vec<Spelling>>;

fn utf8_next_unchecked(bytes: &[u8], pos: &mut usize) -> u32 {
    let first = bytes[*pos];
    if first == 0 {
        return 0;
    }
    if first < 0x80 {
        *pos += 1;
        return u32::from(first);
    }
    if first & 0xE0 == 0xC0 {
        if *pos + 2 > bytes.len() {
            *pos = bytes.len();
            return u32::from(first);
        }
        let cp = (u32::from(first) & 0x1F) << 6 | (u32::from(bytes[*pos + 1]) & 0x3F);
        *pos += 2;
        return cp;
    }
    if first & 0xF0 == 0xE0 {
        if *pos + 3 > bytes.len() {
            *pos = bytes.len();
            return u32::from(first);
        }
        let cp = (u32::from(first) & 0x0F) << 12
            | (u32::from(bytes[*pos + 1]) & 0x3F) << 6
            | (u32::from(bytes[*pos + 2]) & 0x3F);
        *pos += 3;
        return cp;
    }
    if first & 0xF8 == 0xF0 {
        if *pos + 4 > bytes.len() {
            *pos = bytes.len();
            return u32::from(first);
        }
        let cp = (u32::from(first) & 0x07) << 18
            | (u32::from(bytes[*pos + 1]) & 0x3F) << 12
            | (u32::from(bytes[*pos + 2]) & 0x3F) << 6
            | (u32::from(bytes[*pos + 3]) & 0x3F);
        *pos += 4;
        return cp;
    }
    *pos += 1;
    u32::from(first)
}

fn utf8_append(out: &mut Vec<u8>, cp: u32) {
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
}

fn decode_codepoints(text: &str) -> Vec<u32> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let cp = utf8_next_unchecked(bytes, &mut pos);
        if cp == 0 {
            break;
        }
        out.push(cp);
    }
    out
}

/// Convert to librime's `std::regex_replace` format (`$1` -> `${1}`, `$&` -> `${0}`).
fn translate_replacement(replacement: &str) -> String {
    let chars: Vec<char> = replacement.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '$' {
            out.push(c);
            i += 1;
            continue;
        }
        if i + 1 >= chars.len() {
            out.push('$');
            i += 1;
            continue;
        }
        let next = chars[i + 1];
        match next {
            '$' => {
                out.push_str("$$");
                i += 2;
            }
            '&' => {
                out.push_str("${0}");
                i += 2;
            }
            '0'..='9' => {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                out.push_str("${");
                for &digit in &chars[i + 1..j] {
                    out.push(digit);
                }
                out.push('}');
                i = j;
            }
            '{' => {
                let mut j = i + 2;
                while j < chars.len() && chars[j] != '}' {
                    j += 1;
                }
                if j < chars.len() {
                    for &ch in &chars[i + 1..=j] {
                        out.push(ch);
                    }
                    i = j + 1;
                } else {
                    out.push('$');
                    i += 1;
                }
            }
            _ => {
                out.push('$');
                i += 1;
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeriveTag {
    Plain,
    Fuzzing,
    Abbreviation,
    Correction,
}

#[derive(Clone, Debug)]
enum CalcKind {
    Transliteration(BTreeMap<u32, u32>),
    Transformation {
        pattern: Regex,
        replacement: String,
    },
    Derivation {
        pattern: Regex,
        replacement: String,
        tag: DeriveTag,
    },
    Erasion {
        pattern: Regex,
    },
}

#[derive(Clone, Debug)]
struct Calculation {
    kind: CalcKind,
    addition: bool,
    deletion: bool,
}

impl Calculation {
    fn apply(&self, spelling: &mut Spelling) -> bool {
        if spelling.str.is_empty() {
            return false;
        }
        match &self.kind {
            CalcKind::Transliteration(char_map) => {
                let bytes = spelling.str.as_bytes();
                let mut pos = 0usize;
                let mut out: Vec<u8> = Vec::new();
                let mut modified = false;
                while pos < bytes.len() {
                    let c = utf8_next_unchecked(bytes, &mut pos);
                    if c == 0 {
                        break;
                    }
                    // librime caps the rewritten spelling at 249 bytes (256-byte buffer).
                    if out.len() > 256 - 7 {
                        modified = false;
                        break;
                    }
                    let c = match char_map.get(&c) {
                        Some(&mapped) => {
                            modified = true;
                            mapped
                        }
                        None => c,
                    };
                    utf8_append(&mut out, c);
                }
                if modified {
                    spelling.str = String::from_utf8_lossy(&out).into_owned();
                }
                modified
            }
            CalcKind::Transformation {
                pattern,
                replacement,
            } => {
                let result = pattern.replace_all(&spelling.str, replacement.as_str());
                if result == spelling.str {
                    return false;
                }
                spelling.str = result.into_owned();
                true
            }
            CalcKind::Derivation {
                pattern,
                replacement,
                tag,
            } => {
                let result = pattern.replace_all(&spelling.str, replacement.as_str());
                if result == spelling.str {
                    return false;
                }
                spelling.str = result.into_owned();
                match tag {
                    DeriveTag::Plain => {}
                    DeriveTag::Fuzzing => {
                        spelling.properties.kind = SpellingType::Fuzzy;
                        spelling.properties.credibility += K_FUZZY_SPELLING_PENALTY;
                    }
                    DeriveTag::Abbreviation => {
                        spelling.properties.kind = SpellingType::Abbreviation;
                        spelling.properties.credibility += K_ABBREVIATION_PENALTY;
                    }
                    DeriveTag::Correction => {
                        spelling.properties.is_correction = true;
                        spelling.properties.credibility += K_CORRECTION_PENALTY;
                    }
                }
                true
            }
            CalcKind::Erasion { pattern } => {
                if !pattern.is_match(&spelling.str) {
                    return false;
                }
                spelling.str.clear();
                true
            }
        }
    }
}

pub struct Calculus;

impl Calculus {
    fn parse(definition: &str) -> Option<Calculation> {
        let bytes = definition.as_bytes();
        let separator = bytes
            .iter()
            .position(|&b| !b.is_ascii_lowercase())?;
        let separator = bytes[separator];
        let mut args: Vec<String> = Vec::new();
        let mut start = 0usize;
        loop {
            match bytes[start..].iter().position(|&b| b == separator) {
                None => {
                    args.push(std::str::from_utf8(&bytes[start..]).ok()?.to_string());
                    break;
                }
                Some(rel) => {
                    let pos = start + rel;
                    args.push(std::str::from_utf8(&bytes[start..pos]).ok()?.to_string());
                    start = pos + 1;
                }
            }
        }
        if args.is_empty() {
            return None;
        }
        match args[0].as_str() {
            "xlit" => Self::parse_transliteration(&args),
            "xform" => Self::parse_transformation(&args),
            "erase" => Self::parse_erasion(&args),
            "derive" => Self::parse_derivation(&args),
            "fuzz" => Self::parse_derivation_tagged(&args, DeriveTag::Fuzzing),
            "abbrev" => Self::parse_derivation_tagged(&args, DeriveTag::Abbreviation),
            _ => None,
        }
    }

    fn parse_transliteration(args: &[String]) -> Option<Calculation> {
        if args.len() < 3 {
            return None;
        }
        let left = decode_codepoints(&args[1]);
        let right = decode_codepoints(&args[2]);
        if left.len() != right.len() {
            return None;
        }
        let mut char_map = BTreeMap::new();
        for (&l, &r) in left.iter().zip(right.iter()) {
            char_map.insert(l, r);
        }
        Some(Calculation {
            kind: CalcKind::Transliteration(char_map),
            addition: true,
            deletion: true,
        })
    }

    fn compile(pattern: &str) -> Option<Regex> {
        Regex::new(pattern).ok()
    }

    fn compile_full(pattern: &str) -> Option<Regex> {
        Regex::new(&format!(r"\A(?:{})\z", pattern)).ok()
    }

    fn parse_transformation(args: &[String]) -> Option<Calculation> {
        if args.len() < 3 || args[1].is_empty() {
            return None;
        }
        let pattern = Self::compile(&args[1])?;
        Some(Calculation {
            kind: CalcKind::Transformation {
                pattern,
                replacement: translate_replacement(&args[2]),
            },
            addition: true,
            deletion: true,
        })
    }

    fn parse_erasion(args: &[String]) -> Option<Calculation> {
        if args.len() < 2 || args[1].is_empty() {
            return None;
        }
        let pattern = Self::compile_full(&args[1])?;
        Some(Calculation {
            kind: CalcKind::Erasion { pattern },
            addition: false,
            deletion: true,
        })
    }

    fn parse_derivation(args: &[String]) -> Option<Calculation> {
        if args.len() < 3 || args[1].is_empty() {
            return None;
        }
        let tag = if args.len() > 3 {
            match args[3].as_str() {
                "correction" => DeriveTag::Correction,
                "abbrev" => DeriveTag::Abbreviation,
                "fuzz" => DeriveTag::Fuzzing,
                _ => DeriveTag::Plain,
            }
        } else {
            DeriveTag::Plain
        };
        let pattern = Self::compile(&args[1])?;
        Some(Calculation {
            kind: CalcKind::Derivation {
                pattern,
                replacement: translate_replacement(&args[2]),
                tag,
            },
            addition: true,
            deletion: false,
        })
    }

    fn parse_derivation_tagged(args: &[String], tag: DeriveTag) -> Option<Calculation> {
        if args.len() < 3 || args[1].is_empty() {
            return None;
        }
        let pattern = Self::compile(&args[1])?;
        Some(Calculation {
            kind: CalcKind::Derivation {
                pattern,
                replacement: translate_replacement(&args[2]),
                tag,
            },
            addition: true,
            deletion: false,
        })
    }
}

fn add_syllable(script: &mut Script, syllable: &str) -> bool {
    if script.contains_key(syllable) {
        return false;
    }
    script.insert(syllable.to_string(), vec![Spelling::new(syllable)]);
    true
}

fn merge_script(
    script: &mut Script,
    s: &str,
    sp: &SpellingProperties,
    spellings: &[Spelling],
) {
    let entry = script.entry(s.to_string()).or_default();
    for x in spellings {
        let mut y = x.clone();
        y.properties.compose(sp);
        if let Some(existing) = entry.iter_mut().find(|e| e.str == x.str) {
            existing.properties.update(&y.properties);
        } else {
            entry.push(y);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Projection {
    calculations: Vec<Calculation>,
}

impl Projection {
    /// All-or-nothing rule loading, matching `Projection::Load`.
    pub fn load(rules: &[String]) -> Option<Projection> {
        let mut calculations = Vec::with_capacity(rules.len());
        for rule in rules {
            let Some(calculation) = Calculus::parse(rule) else {
                return None;
            };
            calculations.push(calculation);
        }
        Some(Projection { calculations })
    }

    pub fn is_empty(&self) -> bool {
        self.calculations.is_empty()
    }

    pub fn apply_string(&self, value: &mut String) -> bool {
        if value.is_empty() {
            return false;
        }
        let mut modified = false;
        let mut spelling = Spelling::new(value.as_str());
        for calculation in &self.calculations {
            if calculation.apply(&mut spelling) {
                modified = true;
            }
        }
        if modified {
            *value = spelling.str;
        }
        modified
    }

    pub fn apply(&self, value: &mut Script) -> bool {
        if value.is_empty() {
            return false;
        }
        let mut modified = false;
        for calculation in &self.calculations {
            let mut temp = Script::new();
            for (key, spellings) in value.iter() {
                let mut spelling = Spelling::new(key.as_str());
                let applied = calculation.apply(&mut spelling);
                if applied {
                    modified = true;
                    if !calculation.deletion {
                        merge_script(
                            &mut temp,
                            key,
                            &SpellingProperties::default(),
                            spellings,
                        );
                    }
                    if calculation.addition && !spelling.str.is_empty() {
                        merge_script(&mut temp, &spelling.str, &spelling.properties, spellings);
                    }
                } else {
                    merge_script(&mut temp, key, &SpellingProperties::default(), spellings);
                }
            }
            *value = temp;
        }
        modified
    }
}

pub fn split_parts(text: &str, delimiter: &str) -> Vec<String> {
    let mut parts = Vec::new();
    if text.is_empty() {
        return parts;
    }
    if delimiter.is_empty() {
        parts.push(text.to_string());
        return parts;
    }
    let mut start = 0usize;
    loop {
        match text[start..].find(delimiter) {
            None => {
                parts.push(text[start..].to_string());
                break;
            }
            Some(rel) => {
                let pos = start + rel;
                parts.push(text[start..pos].to_string());
                start = pos + delimiter.len();
            }
        }
    }
    parts
}

/// Port of `cyime::algebra::ApplyAlgebraByPart`.
pub fn apply_algebra_by_part(
    projection: &Projection,
    syllables: &BTreeSet<String>,
    delimiter: &str,
    script: &mut Script,
) -> bool {
    script.clear();
    if delimiter.is_empty() {
        return false;
    }
    let mut parts = Script::new();
    for syllable in syllables {
        for part in split_parts(syllable, delimiter) {
            if !part.is_empty() {
                add_syllable(&mut parts, &part);
            }
        }
    }
    if !projection.apply(&mut parts) {
        return false;
    }
    let mut spellings: BTreeMap<String, Vec<Spelling>> = BTreeMap::new();
    for (typed, readings) in &parts {
        for reading in readings {
            let mut typed_sp = Spelling::new(typed.as_str());
            typed_sp.properties = reading.properties.clone();
            spellings
                .entry(reading.str.clone())
                .or_default()
                .push(typed_sp);
        }
    }
    for syllable in syllables {
        let mut joined: Vec<Spelling> = vec![Spelling::default()];
        for part in split_parts(syllable, delimiter) {
            if part.is_empty() {
                continue;
            }
            let mut longer = Vec::new();
            if let Some(typed_list) = spellings.get(&part) {
                for typed in typed_list {
                    for prefix in &joined {
                        let mut next = prefix.clone();
                        next.str.push_str(&typed.str);
                        next.properties.compose(&typed.properties);
                        longer.push(next);
                    }
                }
            }
            joined = longer;
        }
        for typed in &joined {
            if typed.str.is_empty() {
                continue;
            }
            let original = vec![Spelling::new(syllable.as_str())];
            merge_script(script, &typed.str, &typed.properties, &original);
        }
    }
    true
}

pub fn algebra_by_part(request: &AlgebraRequest) -> AlgebraResult {
    let Some(projection) = Projection::load(&request.rules) else {
        return AlgebraResult {
            rules_loaded: false,
            applied: false,
            script: Vec::new(),
        };
    };
    let syllables: BTreeSet<String> = request.syllables.iter().cloned().collect();
    let delimiter = request
        .delimiter
        .clone()
        .unwrap_or_else(|| "'".to_string());
    let mut script = Script::new();
    let applied = apply_algebra_by_part(&projection, &syllables, &delimiter, &mut script);
    AlgebraResult {
        rules_loaded: true,
        applied,
        script: script
            .into_iter()
            .map(|(key, spellings)| ScriptEntry {
                key,
                spellings: spellings
                    .into_iter()
                    .map(|spelling| SpellingEntry {
                        text: spelling.str,
                        kind: spelling.properties.kind.as_str().to_string(),
                        end_pos: spelling.properties.end_pos as u64,
                        credibility: spelling.properties.credibility,
                        tips: spelling.properties.tips,
                        is_correction: spelling.properties.is_correction,
                    })
                    .collect(),
            })
            .collect(),
    }
}
