//! Golden session corpus format shared by replay tests, the CLI `golden` command and xtask.
//! A case is a schema + event list + expected per-step UI state. Expected state is described
//! only by observable snapshot fields, never by internal engine structure.

use crate::{default_schema_id, KeyCode, KeyEvent, Modifiers, UiCommand};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum GoldenEvent {
    Key {
        code: KeyCode,
        #[serde(default)]
        mods: Modifiers,
        #[serde(default)]
        release: bool,
        #[serde(default)]
        repeat: bool,
    },
    Select {
        index: usize,
    },
    SelectGlobal {
        index: usize,
    },
    Page {
        delta: i32,
    },
    Command {
        command: UiCommand,
    },
}

impl GoldenEvent {
    pub fn to_command(&self) -> UiCommand {
        match self {
            GoldenEvent::Key {
                code,
                mods,
                release,
                repeat,
            } => UiCommand::Key(KeyEvent {
                code: *code,
                mods: *mods,
                release: *release,
                repeat: *repeat,
            }),
            GoldenEvent::Select { index } => UiCommand::SelectCandidate { index: *index },
            GoldenEvent::SelectGlobal { index } => UiCommand::SelectCandidateGlobal { index: *index },
            GoldenEvent::Page { delta } => UiCommand::Page { delta: *delta },
            GoldenEvent::Command { command } => command.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GoldenStep {
    pub preedit: String,
    pub candidates: Vec<String>,
    pub comments: Vec<String>,
    pub commit: Option<String>,
    pub aux: Option<String>,
    pub sentence: Option<String>,
    /// Keys/commands whose snapshots were not compared (e.g. asynchronous UI steps).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skip: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GoldenExpectation {
    pub steps: Vec<GoldenStep>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoldenCase {
    pub case_id: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_schema_id")]
    pub schema: String,
    /// Sparse config overrides applied on top of `Config::default()`.
    #[serde(default)]
    pub config: serde_json::Value,
    #[serde(default)]
    pub events: Vec<GoldenEvent>,
    pub expect: GoldenExpectation,
}

/// Observable projection of one step, extracted by the replay runner.
pub fn step_from_reply(
    snapshot: &crate::EngineSnapshot,
    effects: &[crate::EngineEffect],
) -> GoldenStep {
    let commit = effects.iter().rev().find_map(|e| match e {
        crate::EngineEffect::Commit { text, .. } => Some(text.clone()),
        _ => None,
    });
    let aux = if snapshot.aux.open {
        Some(format!("{}:{}", snapshot.aux.kind_label(), snapshot.aux.label))
    } else {
        None
    };
    GoldenStep {
        preedit: snapshot.preedit.text.clone(),
        candidates: snapshot
            .candidates
            .iter()
            .map(|c| c.text.clone())
            .collect(),
        comments: snapshot
            .candidates
            .iter()
            .map(|c| c.comment.clone().unwrap_or_default())
            .collect(),
        commit,
        aux,
        sentence: snapshot.sentence_editor.as_ref().map(|s| s.sentence.clone()),
        skip: false,
    }
}

impl crate::AuxState {
    pub fn kind_label(&self) -> &'static str {
        match self.kind {
            crate::AuxKind::None => "none",
            crate::AuxKind::Pinyin => "pinyin",
            crate::AuxKind::Japanese => "japanese",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_event_deserializes() {
        let ev: GoldenEvent = serde_json::from_str(r#"{"op":"key","code":"n"}"#).unwrap();
        assert!(matches!(ev, GoldenEvent::Key { .. }));
        let ev: GoldenEvent = serde_json::from_str(r#"{"op":"select","index":1}"#).unwrap();
        assert_eq!(ev.to_command(), UiCommand::SelectCandidate { index: 1 });
        let ev: GoldenEvent = serde_json::from_str(r#"{"op":"page","delta":1}"#).unwrap();
        assert_eq!(ev.to_command(), UiCommand::Page { delta: 1 });
        let ev: GoldenEvent = serde_json::from_str(r#"{"op":"command","command":{"type":"escape"}}"#).unwrap();
        assert_eq!(ev.to_command(), UiCommand::Escape);
    }
}
