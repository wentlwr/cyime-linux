//! Static configuration model (TOML on disk). Defaults mirror Android `SettingsPreferences` and
//! `rime_ice.custom.yaml` patch semantics. User configuration is patch-based: explicit key paths
//! with JSON values, never whole-file replacement.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CONFIG_VERSION: u32 = 4;
pub const MIN_PAGE_SIZE: usize = 3;
pub const MAX_PAGE_SIZE: usize = 6;
pub const DEFAULT_PAGE_SIZE: usize = 6;

fn default_page_size() -> usize {
    DEFAULT_PAGE_SIZE
}
/// Built-in schema identifiers, including accepted historical aliases.
pub fn canonical_schema(id: &str) -> Option<&'static str> {
    Some(match id {
        "rime_ice" | "luna_pinyin" => "rime_ice",
        "double_pinyin_flypy" => "double_pinyin_flypy",
        "double_pinyin" | "double_pinyin_ziranma" | "double_pinyin_natural" => "double_pinyin",
        "double_pinyin_ms" | "double_pinyin_mspy" | "double_pinyin_microsoft" => "double_pinyin_ms",
        "double_pinyin_ziguang" => "double_pinyin_ziguang",
        "double_pinyin_abc" | "double_pinyin_znabc" => "double_pinyin_abc",
        "wubi86" | "wubi" => "wubi86",
        _ => return None,
    })
}

fn default_schema() -> String {
    "rime_ice".into()
}
fn default_font_size() -> f32 {
    18.0
}
fn default_theme() -> String {
    "aurora".into()
}
fn default_layout() -> String {
    "horizontal".into()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub schema: String,
    pub ascii_mode: bool,
    pub full_width: bool,
    pub simplified_chinese: bool,
    pub emoji_enabled: bool,
    pub page_size: usize,
    pub inline_preedit: bool,
    pub show_code_in_bar: bool,
    pub keymap: KeymapConfig,
    pub punctuation: PunctuationConfig,
    pub candidate: CandidateConfig,
    pub appearance: AppearanceConfig,
    pub engine: EngineConfig,
    pub speech: SpeechConfig,
    pub assistant: AssistantConfig,
    pub backup: BackupConfig,
    pub keys: KeymapConfigPatch,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub legacy: BTreeMap<String, serde_json::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CONFIG_VERSION,
            schema: default_schema(),
            ascii_mode: false,
            full_width: false,
            simplified_chinese: false,
            emoji_enabled: true,
            page_size: default_page_size(),
            inline_preedit: false,
            show_code_in_bar: false,
            keymap: KeymapConfig::default(),
            punctuation: PunctuationConfig::default(),
            candidate: CandidateConfig::default(),
            appearance: AppearanceConfig::default(),
            engine: EngineConfig::default(),
            speech: SpeechConfig::default(),
            assistant: AssistantConfig::default(),
            backup: BackupConfig::default(),
            keys: KeymapConfigPatch::default(),
            legacy: BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != CONFIG_VERSION {
            return Err(format!(
                "version must be {CONFIG_VERSION}, got {}",
                self.version
            ));
        }
        if self.page_size < MIN_PAGE_SIZE || self.page_size > MAX_PAGE_SIZE {
            return Err(format!(
                "page_size must be within {MIN_PAGE_SIZE}..={MAX_PAGE_SIZE}, got {}",
                self.page_size
            ));
        }
        if self.candidate.page_size != self.page_size
            || self.candidate.page_size < MIN_PAGE_SIZE
            || self.candidate.page_size > MAX_PAGE_SIZE
        {
            return Err(format!(
                "candidate.page_size must match page_size ({}) within {MIN_PAGE_SIZE}..={MAX_PAGE_SIZE}, got {}",
                self.page_size, self.candidate.page_size
            ));
        }
        if self.candidate.max_visible_rows == 0 || self.candidate.max_visible_rows > 20 {
            return Err(format!(
                "candidate.max_visible_rows must be within 1..=20, got {}",
                self.candidate.max_visible_rows
            ));
        }
        if !self.appearance.font_size.is_finite()
            || !(6.0..=96.0).contains(&self.appearance.font_size)
            || !self.appearance.candidate_font_size.is_finite()
            || !(6.0..=96.0).contains(&self.appearance.candidate_font_size)
        {
            return Err("appearance font sizes must be finite and within 6..=96".into());
        }
        if !self.appearance.opacity.is_finite() || !(0.0..=1.0).contains(&self.appearance.opacity) {
            return Err("appearance.opacity must be finite and within 0.0..=1.0".into());
        }
        if self.appearance.corner_radius > 64 {
            return Err("appearance.corner_radius must be <= 64".into());
        }
        if self.engine.max_candidates == 0 || self.engine.max_candidates > 1000 {
            return Err("engine.max_candidates must be within 1..=1000".into());
        }
        if self.engine.max_sentence_length == 0 || self.engine.max_sentence_length > 128 {
            return Err("engine.max_sentence_length must be within 1..=128".into());
        }
        if self.speech.sample_rate != crate::AUDIO_SAMPLE_RATE
            || self.speech.channels != crate::AUDIO_CHANNELS
            || self.speech.max_seconds == 0
            || self.speech.max_seconds > 600
        {
            return Err("speech requires 16000 Hz mono and max_seconds within 1..=600".into());
        }
        if self.assistant.timeout_ms == 0
            || self.assistant.timeout_ms > 600_000
            || self.assistant.max_tokens == 0
            || self.assistant.max_tokens > 8192
            || self.assistant.temperature_milli > 2000
        {
            return Err("assistant timeout_ms/max_tokens/temperature_milli out of range".into());
        }
        if canonical_schema(&self.schema).is_none() {
            return Err(format!("unknown schema: {}", self.schema));
        }
        if let Some(trigger) = self.keymap.voice_trigger.as_deref() {
            if trigger.is_empty() {
                return Err("voice_trigger must not be empty".into());
            }
        }
        self.keymap.validate()?;
        let mut effective_keymap = self.keymap.clone();
        self.keys
            .apply(&mut effective_keymap)
            .map_err(|e| format!("keys: {e}"))?;
        effective_keymap.validate()?;
        Ok(())
    }
    /// Clamp out-of-range presentation values instead of failing hard when reading old files.
    pub fn sanitize(&mut self) {
        self.page_size = self.page_size.clamp(MIN_PAGE_SIZE, MAX_PAGE_SIZE);
        self.candidate.page_size = self.page_size;
        if self.candidate.max_visible_rows == 0 || self.candidate.max_visible_rows > 20 {
            self.candidate.max_visible_rows = DEFAULT_PAGE_SIZE;
        }
        if !self.appearance.font_size.is_finite() {
            self.appearance.font_size = default_font_size();
        }
        self.appearance.font_size = self.appearance.font_size.clamp(6.0, 96.0);
        if !self.appearance.candidate_font_size.is_finite() {
            self.appearance.candidate_font_size = 20.0;
        }
        self.appearance.candidate_font_size = self.appearance.candidate_font_size.clamp(6.0, 96.0);
        if !self.appearance.opacity.is_finite() {
            self.appearance.opacity = 0.97;
        }
        self.appearance.opacity = self.appearance.opacity.clamp(0.0, 1.0);
        self.appearance.corner_radius = self.appearance.corner_radius.min(64);
        self.engine.max_candidates = self.engine.max_candidates.clamp(1, 1000);
        self.engine.max_sentence_length = self.engine.max_sentence_length.clamp(1, 128);
        if self.speech.sample_rate != crate::AUDIO_SAMPLE_RATE {
            self.speech.sample_rate = 16000;
        }
        if self.speech.channels != crate::AUDIO_CHANNELS {
            self.speech.channels = 1;
        }
        if self.speech.max_seconds == 0 || self.speech.max_seconds > 600 {
            self.speech.max_seconds = 60;
        }
        if self.assistant.timeout_ms == 0 || self.assistant.timeout_ms > 600_000 {
            self.assistant.timeout_ms = 30_000;
        }
        if self.assistant.max_tokens == 0 || self.assistant.max_tokens > 8192 {
            self.assistant.max_tokens = 512;
        }
        self.assistant.temperature_milli = self.assistant.temperature_milli.min(2000);
        if canonical_schema(&self.schema).is_none() {
            self.schema = default_schema();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeymapConfig {
    /// Key name ("Control_R", "Alt_R", "F9", ...) used for hold-to-talk when no candidate window
    /// is composing. `None` disables hold-to-talk.
    pub voice_trigger: Option<String>,
    pub voice_trigger_mode: VoiceTriggerMode,
    pub previous_page: Vec<String>,
    pub next_page: Vec<String>,
    pub select_candidate: Vec<String>,
    pub forget_candidate: Vec<String>,
    pub toggle_sentence_editor: Vec<String>,
    /// Extra keys that always go to the application untouched.
    pub passthrough: Vec<String>,
}

impl Default for KeymapConfig {
    fn default() -> Self {
        KeymapConfig {
            voice_trigger: None,
            voice_trigger_mode: VoiceTriggerMode::Hold,
            previous_page: vec!["minus".into(), "Up".into(), "Page_Up".into()],
            next_page: vec![
                "equal".into(),
                "plus".into(),
                "Down".into(),
                "Page_Down".into(),
            ],
            select_candidate: vec![
                "1".into(),
                "2".into(),
                "3".into(),
                "4".into(),
                "5".into(),
                "6".into(),
            ],
            forget_candidate: vec!["shift+Delete".into()],
            toggle_sentence_editor: vec!["ctrl+Return".into()],
            passthrough: Vec::new(),
        }
    }
}

impl KeymapConfig {
    pub fn validate(&self) -> Result<(), String> {
        for (field, keys) in [
            ("previous_page", &self.previous_page),
            ("next_page", &self.next_page),
            ("select_candidate", &self.select_candidate),
            ("forget_candidate", &self.forget_candidate),
            ("toggle_sentence_editor", &self.toggle_sentence_editor),
            ("passthrough", &self.passthrough),
        ] {
            for spec in keys {
                parse_key_spec(spec).map_err(|e| format!("{field}: {e}"))?;
            }
        }
        if let Some(t) = &self.voice_trigger {
            parse_key_spec(t).map_err(|e| format!("voice_trigger: {e}"))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceTriggerMode {
    #[default]
    Hold,
    Toggle,
}

/// Explicit per-key overrides applied after `KeymapConfig` defaults (patch semantics).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeymapConfigPatch {
    pub set: BTreeMap<String, Vec<String>>,
    pub clear: Vec<String>,
}

impl KeymapConfigPatch {
    pub fn apply(&self, keymap: &mut KeymapConfig) -> Result<(), String> {
        for (key, value) in &self.set {
            match key.as_str() {
                "voice_trigger" => {
                    keymap.voice_trigger = value.first().cloned();
                }
                "voice_trigger_mode" => {
                    keymap.voice_trigger_mode = match value.first().map(String::as_str) {
                        Some("toggle") => VoiceTriggerMode::Toggle,
                        Some("hold") | None => VoiceTriggerMode::Hold,
                        Some(other) => return Err(format!("unknown voice_trigger_mode: {other}")),
                    };
                }
                "previous_page" => keymap.previous_page = value.clone(),
                "next_page" => keymap.next_page = value.clone(),
                "select_candidate" => keymap.select_candidate = value.clone(),
                "forget_candidate" => keymap.forget_candidate = value.clone(),
                "toggle_sentence_editor" => keymap.toggle_sentence_editor = value.clone(),
                "passthrough" => keymap.passthrough = value.clone(),
                other => return Err(format!("unknown keymap key: {other}")),
            }
        }
        for key in &self.clear {
            match key.as_str() {
                "voice_trigger" => keymap.voice_trigger = None,
                "previous_page" => keymap.previous_page.clear(),
                "next_page" => keymap.next_page.clear(),
                "select_candidate" => keymap.select_candidate.clear(),
                "forget_candidate" => keymap.forget_candidate.clear(),
                "toggle_sentence_editor" => keymap.toggle_sentence_editor.clear(),
                "passthrough" => keymap.passthrough.clear(),
                other => return Err(format!("unknown keymap key: {other}")),
            }
        }
        Ok(())
    }
}

/// Parse a key spec such as `"a"`, `"Return"`, `"ctrl+shift+f"`, `"shift+Delete"` into
/// (modifiers, key code). Modifier tokens: ctrl, shift, alt, super/meta, lock.
pub fn parse_key_spec(spec: &str) -> Result<(crate::Modifiers, crate::KeyCode), String> {
    let parts: Vec<&str> = spec.split('+').collect();
    let (last, mods) = parts
        .split_last()
        .ok_or_else(|| "empty key spec".to_string())?;
    if last.is_empty() {
        return Err(format!("empty key in spec: {spec}"));
    }
    let mut mods = crate::Modifiers::from_names(mods.iter().copied())?;
    let mut key = if let Some(named) = crate::NamedKey::parse(last) {
        crate::KeyCode::Named(named)
    } else {
        let mut chars = last.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => crate::KeyCode::Char(c),
            _ => return Err(format!("unknown key in spec: {spec}")),
        }
    };
    if key == crate::KeyCode::Named(crate::NamedKey::Equal)
        && mods.contains(crate::Modifiers::SHIFT)
    {
        mods = crate::Modifiers(mods.0 & !crate::Modifiers::SHIFT.0);
        key = crate::KeyCode::Named(crate::NamedKey::Plus);
    }
    if matches!(key, crate::KeyCode::Char(c) if c.is_ascii_uppercase()) {
        return Err(format!(
            "use lower-case character keys with shift modifier: {spec}"
        ));
    }
    Ok((mods, key))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PunctuationConfig {
    pub mode: PunctuationMode,
    /// ASCII punctuation → full-width punctuation in Chinese mode.
    pub full_width_map: BTreeMap<String, String>,
    /// Per-schema disable list (schema ids for which full-width mapping is skipped).
    pub disabled_schemas: Vec<String>,
}

impl Default for PunctuationConfig {
    fn default() -> Self {
        let mut full_width_map = BTreeMap::new();
        for (a, b) in [
            (",", "，"),
            (".", "。"),
            ("?", "？"),
            ("!", "！"),
            (":", "："),
            (";", "；"),
            ("'", "'"),
            ("\"", "\""),
            ("(", "（"),
            (")", "）"),
            ("[", "【"),
            ("]", "】"),
            ("<", "《"),
            (">", "》"),
            ("\\", "、"),
        ] {
            full_width_map.insert(a.to_string(), b.to_string());
        }
        PunctuationConfig {
            mode: PunctuationMode::FollowMode,
            full_width_map,
            disabled_schemas: vec!["luna_pinyin".into(), "wubi86".into()],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PunctuationMode {
    #[default]
    FollowMode,
    FullWidth,
    Ascii,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CandidateConfig {
    /// Page size for the candidate window (also mirrored in top-level `page_size`).
    pub page_size: usize,
    pub show_comment: bool,
    pub show_source_badge: bool,
    /// Digits select candidates; when off only arrow keys + Enter select.
    pub digits_select: bool,
    pub max_visible_rows: usize,
}

impl Default for CandidateConfig {
    fn default() -> Self {
        CandidateConfig {
            page_size: DEFAULT_PAGE_SIZE,
            show_comment: true,
            show_source_badge: true,
            digits_select: true,
            max_visible_rows: DEFAULT_PAGE_SIZE,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: String,
    pub dark_mode: bool,
    pub font_family: String,
    pub font_size: f32,
    pub candidate_font_size: f32,
    pub layout: String,
    pub opacity: f32,
    pub corner_radius: u32,
    pub show_vertical_candidates: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        AppearanceConfig {
            theme: default_theme(),
            dark_mode: false,
            font_family: "Noto Sans CJK SC".into(),
            font_size: default_font_size(),
            candidate_font_size: 20.0,
            layout: default_layout(),
            opacity: 0.97,
            corner_radius: 12,
            show_vertical_candidates: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    pub rime_user_dir: String,
    pub rime_shared_dir: String,
    pub rime_log_dir: String,
    /// Decode/encode throughput cap (characters/sec) for heavy transforms; 0 = unlimited.
    pub max_throughput_cps: u32,
    pub max_candidates: usize,
    pub max_sentence_length: usize,
    pub sentence_rescore: bool,
    pub user_dict_predict: bool,
    pub learn_punctuation: bool,
    pub locale: String,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig {
            rime_user_dir: "~/.local/share/cyime/rime".into(),
            rime_shared_dir: "/usr/share/rime-data".into(),
            rime_log_dir: "~/.local/state/cyime/rime".into(),
            max_throughput_cps: 0,
            max_candidates: 100,
            max_sentence_length: 32,
            sentence_rescore: true,
            user_dict_predict: true,
            learn_punctuation: false,
            locale: "zh-CN".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechConfig {
    pub enabled: bool,
    pub model_dir: String,
    pub language: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub max_seconds: u32,
    pub vad: bool,
    pub punctuation: bool,
    pub partial_results: bool,
    pub trigger: String,
    pub engine: String,
}

impl Default for SpeechConfig {
    fn default() -> Self {
        SpeechConfig {
            enabled: true,
            model_dir: String::new(),
            language: "zh".into(),
            sample_rate: 16000,
            channels: 1,
            max_seconds: 60,
            vad: true,
            punctuation: true,
            partial_results: true,
            trigger: "hold_to_talk".into(),
            engine: "sherpa-onnx-sensevoice".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantConfig {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key_env: String,
    pub timeout_ms: u64,
    pub max_tokens: u32,
    pub temperature_milli: u32,
    pub reply_language: String,
    pub rewrite_styles: Vec<String>,
    pub translate_targets: Vec<String>,
    pub stream: bool,
}

impl Default for AssistantConfig {
    fn default() -> Self {
        AssistantConfig {
            enabled: false,
            provider: "openai-compatible".into(),
            base_url: "http://127.0.0.1:8080/v1".into(),
            model: "local".into(),
            api_key_env: "CYIME_ASSISTANT_API_KEY".into(),
            timeout_ms: 30000,
            max_tokens: 512,
            temperature_milli: 700,
            reply_language: "zh-CN".into(),
            rewrite_styles: vec![
                "polish".into(),
                "formal".into(),
                "casual".into(),
                "concise".into(),
                "expand".into(),
            ],
            translate_targets: vec!["en".into(), "zh-Hans".into(), "ja".into()],
            stream: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupConfig {
    pub dir: String,
    pub include_rime_user: bool,
    pub include_settings: bool,
    pub include_speech_config: bool,
}

impl Default for BackupConfig {
    fn default() -> Self {
        BackupConfig {
            dir: "~/.local/share/cyime/backups".into(),
            include_rime_user: true,
            include_settings: true,
            include_speech_config: true,
        }
    }
}
