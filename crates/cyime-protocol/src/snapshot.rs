//! The single source of truth rendered by every front end: `EngineSnapshot`.
//! Front-end declaration (plan v3.2 §4.4): the UI renders `EngineSnapshot` only; it owns
//! presentation/interaction state and never produces `KeyEvent` from text, candidate text,
//! preedit or decoration characters.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaKind {
    #[default]
    FullPinyin,
    DoublePinyin,
    Wubi,
    Stroke,
    Bopomofo,
    Japanese,
    English,
    Other,
}

impl SchemaKind {
    /// Android `RimeSchema.isT9Schema`-style family tag used by shared vocabulary features.
    /// Desktop scope only has 26-key full pinyin and double pinyin families.
    pub fn is_shared_vocab_family(self) -> bool {
        matches!(self, SchemaKind::FullPinyin | SchemaKind::DoublePinyin)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateSource {
    #[default]
    Engine,
    Association,
    SentenceEdit,
    DigitPhrase,
    Calculator,
    Learning,
    Symbol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateAction {
    Commit,
    Forget,
    Delete,
    Pin,
    Unpin,
    OpenSentenceEditor,
    Separator,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub learned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<String>,
    #[serde(default)]
    pub source: CandidateSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<CandidateAction>,
}

impl Candidate {
    pub fn new(text: impl Into<String>) -> Self {
        Candidate {
            text: text.into(),
            ..Default::default()
        }
    }
    pub fn with_comment(mut self, c: impl Into<String>) -> Self {
        self.comment = Some(c.into());
        self
    }
    pub fn engine(text: impl Into<String>, index: i32) -> Self {
        Candidate {
            text: text.into(),
            engine_index: Some(index),
            ..Default::default()
        }
    }
    /// Effective text: a correction candidate displays `text` and commits `correction`.
    pub fn effective_commit(&self) -> &str {
        self.correction.as_deref().unwrap_or(&self.text)
    }
    pub fn is_selectable(&self) -> bool {
        self.action != Some(CandidateAction::Separator)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreeditStyle {
    #[default]
    Hidden,
    Composition,
    Inline,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preedit {
    pub text: String,
    /// Caret offset in Unicode scalar values (chars) inside `text`.
    pub caret: usize,
    pub style: PreeditStyle,
    #[serde(default)]
    pub show_code_in_bar: bool,
}

impl Preedit {
    pub fn empty() -> Self {
        Preedit::default()
    }
    pub fn composition(text: impl Into<String>) -> Self {
        let text = text.into();
        let caret = text.chars().count();
        Preedit {
            text,
            caret,
            style: PreeditStyle::Composition,
            show_code_in_bar: false,
        }
    }
    /// Presentation projection (pure): "idle" (no preedit), "pending" (code root, not yet
    /// displayed as composition), "active" (composition/inline preedit visible) or "committed".
    pub fn demonstration_state(&self, committing: bool) -> &'static str {
        if committing {
            "committed"
        } else if self.text.is_empty() || self.style == PreeditStyle::Hidden {
            "idle"
        } else if self.style == PreeditStyle::Inline {
            "pending"
        } else {
            "active"
        }
    }
    pub fn clamped_caret(&self) -> usize {
        self.caret.min(self.text.chars().count())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageState {
    /// 0-based page index.
    pub page: usize,
    pub page_size: usize,
    pub total: usize,
    pub has_prev: bool,
    pub has_next: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuxKind {
    #[default]
    None,
    Pinyin,
    Japanese,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuxState {
    pub open: bool,
    #[serde(default)]
    pub kind: AuxKind,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub active_filter: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentenceEditorState {
    pub active: bool,
    #[serde(default)]
    pub input: String,
    #[serde(default)]
    pub sentence: String,
    #[serde(default)]
    pub readings: Vec<String>,
    /// Character boundary indices inside `sentence` (chars), always starts with 0 if present.
    #[serde(default)]
    pub boundaries: Vec<usize>,
    #[serde(default)]
    pub selection_start: usize,
    #[serde(default)]
    pub selection_end: usize,
    #[serde(default)]
    pub candidates: Vec<Candidate>,
    #[serde(default)]
    pub selected_candidate: usize,
    #[serde(default)]
    pub schema: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusLevel {
    #[default]
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusMessage {
    pub text: String,
    #[serde(default)]
    pub level: StatusLevel,
    #[serde(default)]
    pub transient: bool,
}

/// Complete UI state. The addon (candidate popup, status area, preedit overlay) and the
/// standalone preview window render exactly this struct.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub context_id: u64,
    #[serde(default = "default_schema_id")]
    pub schema_id: String,
    #[serde(default)]
    pub schema_name: String,
    #[serde(default)]
    pub schema_kind: SchemaKind,
    #[serde(default)]
    pub ascii_mode: bool,
    #[serde(default)]
    pub full_width: bool,
    #[serde(default)]
    pub simplified_chinese: bool,
    #[serde(default)]
    pub emoji_enabled: bool,
    #[serde(default)]
    pub composing: bool,
    #[serde(default)]
    pub input_code: String,
    #[serde(default)]
    pub preedit: Preedit,
    #[serde(default)]
    pub candidates: Vec<Candidate>,
    #[serde(default)]
    pub highlight: usize,
    #[serde(default)]
    pub page: PageState,
    #[serde(default)]
    pub aux: AuxState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentence_editor: Option<SentenceEditorState>,
    #[serde(default)]
    pub sentence_rescore_allowed: bool,
    #[serde(default)]
    pub rime_ready: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_messages: Vec<StatusMessage>,
}

pub fn default_schema_id() -> String {
    "rime_ice".to_string()
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        EngineSnapshot {
            revision: 0,
            context_id: 0,
            schema_id: default_schema_id(),
            schema_name: "朙月拼音".to_string(),
            schema_kind: SchemaKind::FullPinyin,
            ascii_mode: false,
            full_width: false,
            simplified_chinese: false,
            emoji_enabled: true,
            composing: false,
            input_code: String::new(),
            preedit: Preedit::empty(),
            candidates: Vec::new(),
            highlight: 0,
            page: PageState {
                page: 0,
                page_size: 6,
                total: 0,
                has_prev: false,
                has_next: false,
            },
            aux: AuxState::default(),
            sentence_editor: None,
            sentence_rescore_allowed: true,
            rime_ready: false,
            status_messages: Vec::new(),
        }
    }
}

impl EngineSnapshot {
    /// Recompute page flags from `candidates`, `page.page` and `page.page_size`.
    pub fn refresh_page_flags(&mut self) {
        let total = self.candidates.len();
        let size = self.page.page_size.max(1);
        let pages = total.div_ceil(size).max(1);
        if self.page.page >= pages {
            self.page.page = pages - 1;
        }
        self.page.total = total;
        self.page.has_prev = self.page.page > 0;
        self.page.has_next = self.page.page + 1 < pages;
    }
    /// Candidates that are currently visible on the active page.
    pub fn page_candidates(&self) -> &[Candidate] {
        let size = self.page.page_size.max(1);
        let start = self.page.page.saturating_mul(size);
        if start >= self.candidates.len() {
            return &[];
        }
        let end = (start + size).min(self.candidates.len());
        &self.candidates[start..end]
    }
    /// Visible candidate count cap per page (default 6, configurable 3–6; a sentence
    /// editor/short page never pads with empty rows).
    pub const MIN_PAGE_SIZE: usize = 3;
    pub const MAX_PAGE_SIZE: usize = 6;
    pub const DEFAULT_PAGE_SIZE: usize = 6;
}
