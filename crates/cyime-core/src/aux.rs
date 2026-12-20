use cyime_protocol::{AuxKind, AuxState, Candidate, SchemaKind};
use std::collections::HashMap;
use std::sync::OnceLock;

const AUX_TSV: &str = include_str!("../resources/aux_flypy.tsv");

pub(crate) struct AuxTable {
    codes: HashMap<char, Vec<String>>,
}

impl AuxTable {
    fn load() -> Self {
        let mut codes: HashMap<char, Vec<String>> = HashMap::new();
        for line in AUX_TSV.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut parts = line.split('\t');
            let (Some(ch), Some(code)) = (parts.next(), parts.next()) else {
                continue;
            };
            let mut chars = ch.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                continue;
            };
            let code = code.trim();
            if code.is_empty() {
                continue;
            }
            codes.entry(c).or_default().push(code.to_string());
        }
        AuxTable { codes }
    }

    fn char_matches(&self, ch: char, filter: &str) -> bool {
        self.codes
            .get(&ch)
            .map(|list| list.iter().any(|code| code.starts_with(filter)))
            .unwrap_or(false)
    }

    /// A candidate matches when any of its characters has a shape code starting with the
    /// filter; multi-char words stay visible when only one of their characters matches.
    fn candidate_matches(&self, candidate: &Candidate, filter: &str) -> bool {
        candidate
            .text
            .chars()
            .any(|ch| self.char_matches(ch, filter))
    }

    pub fn filter_candidates(&self, candidates: &[Candidate], filter: &str) -> Vec<Candidate> {
        if filter.is_empty() {
            return candidates.to_vec();
        }
        let mut out = Vec::new();
        for c in candidates {
            if self.candidate_matches(c, filter) && !out.iter().any(|x: &Candidate| x.text == c.text) {
                out.push(c.clone());
            }
        }
        out
    }
}

pub(crate) fn aux_table() -> &'static AuxTable {
    static TABLE: OnceLock<AuxTable> = OnceLock::new();
    TABLE.get_or_init(AuxTable::load)
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AuxSession {
    pub open: bool,
    pub filter: String,
}

impl AuxSession {
    pub fn open_filter(&mut self) {
        self.open = true;
        self.filter.clear();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.filter.clear();
    }

    pub fn push(&mut self, c: char) -> bool {
        if !c.is_ascii_lowercase() || self.filter.len() >= 4 {
            return false;
        }
        self.filter.push(c);
        true
    }

    pub fn pop(&mut self) {
        if self.filter.pop().is_none() {
            self.open = false;
        }
    }

    pub fn state(&self, schema_kind: SchemaKind) -> AuxState {
        if !self.open {
            return AuxState::default();
        }
        let kind = if schema_kind == SchemaKind::DoublePinyin {
            AuxKind::Pinyin
        } else {
            AuxKind::None
        };
        AuxState {
            open: true,
            kind,
            label: if self.filter.is_empty() {
                "辅".to_string()
            } else {
                format!("辅 {}", self.filter)
            },
            active_filter: if self.filter.is_empty() {
                None
            } else {
                Some(self.filter.clone())
            },
        }
    }

    pub fn active(&self) -> bool {
        self.open && !self.filter.is_empty()
    }
}
