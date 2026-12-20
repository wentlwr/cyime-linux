//! UI → engine commands. Every command carries the `revision` of the snapshot the UI was
//! looking at; the engine rejects stale commands (`accepted=false`) without mutating state.

use crate::{AuxState, Candidate, CandidateSource, EngineSnapshot, KeyEvent, Preedit};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub revision: u64,
    pub command: UiCommand,
}

impl CommandEnvelope {
    pub fn new(revision: u64, command: UiCommand) -> Self {
        CommandEnvelope { revision, command }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeToggle {
    Ascii,
    FullWidth,
    SimplifiedChinese,
    Emoji,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SentenceEditCommand {
    MoveLeft,
    MoveRight,
    ShrinkLeft,
    ExtendLeft,
    ShrinkRight,
    ExtendRight,
    NextCandidate,
    PrevCandidate,
    Select { index: usize },
    Commit,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiCommand {
    /// Physical key press (the core only consumes presses; releases are filtered by the addon
    /// or ignored here).
    Key(KeyEvent),
    /// Select by index within the visible page.
    SelectCandidate { index: usize },
    /// Select by index within the whole candidate list.
    SelectCandidateGlobal { index: usize },
    /// Move page: +1 next, -1 previous.
    Page { delta: i32 },
    CommitRawInput,
    Escape,
    MoveCaret { delta: i32 },
    ToggleMode { mode: ModeToggle },
    SetMode {
        #[serde(default)]
        ascii: Option<bool>,
        #[serde(default)]
        full_width: Option<bool>,
        #[serde(default)]
        simplified_chinese: Option<bool>,
        #[serde(default)]
        emoji_enabled: Option<bool>,
    },
    ForgetCandidate { index: usize },
    UndoForget,
    OpenSentenceEditor {
        #[serde(default)]
        index: Option<usize>,
    },
    SentenceEdit(SentenceEditCommand),
    /// Focus lost / input context reset.
    Deactivate,
    /// Re-read config/schema from disk; keeps current context.
    ReloadConfig,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommitSource {
    #[default]
    Engine,
    SentenceEdit,
    Association,
    DigitPhrase,
    Calculator,
    Symbol,
    RawInput,
    AsciiPassthrough,
}

impl From<CandidateSource> for CommitSource {
    fn from(s: CandidateSource) -> Self {
        match s {
            CandidateSource::Engine | CandidateSource::Learning => CommitSource::Engine,
            CandidateSource::Association => CommitSource::Association,
            CandidateSource::SentenceEdit => CommitSource::SentenceEdit,
            CandidateSource::DigitPhrase => CommitSource::DigitPhrase,
            CandidateSource::Calculator => CommitSource::Calculator,
            CandidateSource::Symbol => CommitSource::Symbol,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EngineEffect {
    /// Insert text at the caret. `source` traces which path produced it.
    Commit { text: String, source: CommitSource },
    /// Delete `before` chars ahead of caret and `after` chars behind it (sentence editor/forget).
    DeleteSurrounding { before: usize, after: usize },
    /// Hand the key back to the application (unconsumed keys, or explicit passthrough).
    ForwardKey(KeyEvent),
    /// User-visible notice (toast/status bar).
    Notify { text: String, level: crate::StatusLevel },
}

/// Presentation-only decoration applied in the candidate window; it must never produce a
/// `KeyEvent`. Included here so front ends agree on the exact badge vocabulary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateDecoration {
    pub index: usize,
    pub label: String,
    pub source: CandidateSource,
    pub selectable: bool,
}

pub fn decorate_candidates(candidates: &[Candidate], offset: usize) -> Vec<CandidateDecoration> {
    candidates
        .iter()
        .enumerate()
        .map(|(i, c)| CandidateDecoration {
            index: offset + i,
            label: c
                .label
                .clone()
                .unwrap_or_else(|| (i + 1).to_string()),
            source: c.source,
            selectable: c.is_selectable(),
        })
        .collect()
}

/// Result of applying one command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineReply {
    /// false when `envelope.revision` did not match the current snapshot revision.
    pub accepted: bool,
    pub snapshot: EngineSnapshot,
    pub effects: Vec<EngineEffect>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuxSnapshot {
    pub aux: AuxState,
    pub preedit: Preedit,
    pub candidates: Vec<Candidate>,
    pub input_code: String,
}
