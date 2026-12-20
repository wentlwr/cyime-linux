//! Serde data transfer objects matching the JSON contract of `native/cyime-native`
//! (see `native/cyime-native/include/cyime_native.h`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AlgebraRequest {
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(default)]
    pub syllables: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delimiter: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AlgebraResult {
    pub rules_loaded: bool,
    pub applied: bool,
    #[serde(default)]
    pub script: Vec<ScriptEntry>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ScriptEntry {
    pub key: String,
    #[serde(default)]
    pub spellings: Vec<SpellingEntry>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SpellingEntry {
    pub text: String,
    pub kind: String,
    pub end_pos: u64,
    pub credibility: f64,
    pub tips: String,
    pub is_correction: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FullPinyinAuxRequest {
    #[serde(default)]
    pub syllables: Vec<String>,
    #[serde(default)]
    pub checks: Vec<AuxCheck>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AuxCheck {
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FullPinyinAuxResponse {
    pub results: Vec<bool>,
    #[serde(default)]
    pub ok: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FullPinyinTailRequest {
    #[serde(default)]
    pub syllables: Vec<String>,
    #[serde(default)]
    pub inputs: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FullPinyinTailResponse {
    pub shapes: Vec<TailShape>,
    #[serde(default)]
    pub ok: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct TailShape {
    pub matched: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinyin_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_syllables: Option<Vec<(u64, u64)>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Sentence {
    pub text: String,
    #[serde(default)]
    pub components: Vec<Component>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Vec<u32>>,
    #[serde(default)]
    pub word_lengths: Vec<u64>,
    #[serde(default)]
    pub start: u64,
    #[serde(default)]
    pub weight: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Component {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<u32>,
    #[serde(default)]
    pub weight: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TailRow {
    pub key: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<u16>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OfferFullPinyinTailsRequest {
    pub input: String,
    #[serde(default)]
    pub syllables: Vec<String>,
    #[serde(default)]
    pub readings: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub double_pinyin: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub double_pinyin_keys: BTreeMap<String, Vec<u32>>,
    #[serde(default)]
    pub sentences: Vec<Sentence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_rows: Option<Vec<TailRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_model_path: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct OfferFullPinyinTailsResponse {
    pub sentences: Vec<Sentence>,
    #[serde(default)]
    pub ok: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SentenceRescoreRequest {
    pub model_path: String,
    #[serde(default)]
    pub texts: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sentence_start: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SentenceRescoreResponse {
    pub scores: Vec<Option<f64>>,
    #[serde(default)]
    pub ok: bool,
}
