use cyime_protocol::{Candidate, KeyEvent, SchemaKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendOptions {
    pub ascii_mode: bool,
    pub full_width: bool,
    pub simplified_chinese: bool,
    pub emoji_enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendReply {
    pub consumed: bool,
    pub commit: Option<String>,
    pub notify: Option<String>,
    pub changed: bool,
}

pub trait Backend: Send {
    fn set_schema(&mut self, schema_id: &str) -> Result<(), String>;
    fn schema_id(&self) -> &str;
    fn schema_name(&self) -> String;
    fn schema_kind(&self) -> SchemaKind;
    fn set_options(&mut self, opts: &BackendOptions);
    fn options(&self) -> BackendOptions;
    fn process_key(&mut self, key: &KeyEvent) -> BackendReply;
    /// Apply a tone digit (1..=4) to the syllable currently being composed.
    /// Backends without tone input leave `consumed` false.
    fn input_tone(&mut self, _tone: u8) -> BackendReply {
        BackendReply::default()
    }
    fn select_candidate(&mut self, global_index: usize) -> BackendReply;
    fn forget_candidate(&mut self, global_index: usize) -> Result<(), String>;
    fn undo_forget(&mut self) -> bool;
    fn clear(&mut self);
    fn input(&self) -> String;
    fn preedit(&self) -> String;
    fn candidates(&self) -> Vec<Candidate>;
    fn is_composing(&self) -> bool;
    /// True while the current candidates are English word suggestions for a
    /// letter-only input that produced no Chinese candidates.
    fn is_english_suggestion(&self) -> bool {
        false
    }
    /// True when `;` is part of the active double-pinyin scheme's code alphabet.
    fn semicolon_is_code(&self) -> bool {
        self.schema_kind() == SchemaKind::DoublePinyin
    }
    fn commit_raw(&mut self) -> Option<String>;
    fn candidate_count(&self) -> usize {
        self.candidates().len()
    }

    /// Optional span alternatives for the sentence editor, in reading order; each item must
    /// have the same char count as the span.
    fn sentence_candidates(&self, _readings: &[String], _span_len: usize) -> Vec<String> {
        Vec::new()
    }

    fn pin_candidate(&mut self, _global_index: usize, _pin: bool) -> bool {
        false
    }

    /// Optional JSON user dictionary location; backends without a user dictionary ignore it.
    fn set_user_dict_path(&mut self, _path: std::path::PathBuf) {}
}

pub trait SentenceRescorer: Send {
    fn rescore(&mut self, input: &str, schema: &str, candidates: &mut Vec<Candidate>);
}
