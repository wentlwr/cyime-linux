use crate::backend::Backend;
use crate::builtin::segment_pinyin;
use cyime_protocol::{Candidate, CandidateSource, SentenceEditCommand, SentenceEditorState};

#[derive(Clone, Debug)]
pub(crate) struct SentenceEditor {
    pub state: SentenceEditorState,
    committed_already: bool,
    original_len: usize,
    source_candidates: Vec<Candidate>,
}

fn derive_readings(sentence: &str, comment: Option<&str>, input: &str) -> Vec<String> {
    let n = sentence.chars().count();
    if n == 0 {
        return Vec::new();
    }
    if let Some(comment) = comment {
        let parts: Vec<String> = comment
            .split_whitespace()
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase()))
            .collect();
        if parts.len() == n {
            return parts;
        }
    }
    let clean: String = input.chars().filter(|c| c.is_ascii_lowercase()).collect();
    if let Some(parts) = segment_pinyin(&clean) {
        if parts.len() == n {
            return parts;
        }
    }
    if n == 1 && !clean.is_empty() {
        return vec![clean];
    }
    vec![String::new(); n]
}

impl SentenceEditor {
    fn build(
        sentence: String,
        input: String,
        comment: Option<&str>,
        candidates: &[Candidate],
        schema: &str,
        committed_already: bool,
    ) -> Self {
        let n = sentence.chars().count();
        let readings = derive_readings(&sentence, comment, &input);
        let state = SentenceEditorState {
            active: true,
            input,
            sentence,
            readings,
            boundaries: (0..=n).collect(),
            selection_start: 0,
            selection_end: n,
            candidates: Vec::new(),
            selected_candidate: 0,
            schema: schema.to_string(),
        };
        let mut editor = SentenceEditor {
            state,
            committed_already,
            original_len: n,
            source_candidates: candidates.to_vec(),
        };
        // Span alternatives are pulled lazily first with an empty backend; the engine refreshes
        // them with the real backend right after construction.
        editor.refresh_source_alternatives();
        editor
    }

    pub fn from_composition(
        sentence: String,
        input: String,
        comment: Option<&str>,
        candidates: &[Candidate],
        schema: &str,
    ) -> Self {
        Self::build(sentence, input, comment, candidates, schema, false)
    }

    pub fn from_committed(
        text: &str,
        input: &str,
        comment: Option<&str>,
        candidates: &[Candidate],
        schema: &str,
    ) -> Self {
        Self::build(
            text.to_string(),
            input.to_string(),
            comment,
            candidates,
            schema,
            true,
        )
    }

    pub fn delete_before(&self) -> usize {
        if self.committed_already {
            self.original_len
        } else {
            0
        }
    }

    fn chars(&self) -> Vec<char> {
        self.state.sentence.chars().collect()
    }

    fn span_text(&self) -> String {
        let chars = self.chars();
        let n = chars.len();
        let s = self.state.selection_start.min(n);
        let e = self.state.selection_end.min(n).max(s);
        chars[s..e].iter().collect()
    }

    fn push_unique(list: &mut Vec<Candidate>, text: String, comment: Option<String>) {
        if text.is_empty() || list.iter().any(|c| c.text == text) {
            return;
        }
        list.push(Candidate {
            text,
            comment,
            source: CandidateSource::SentenceEdit,
            ..Default::default()
        });
    }

    fn refresh_source_alternatives(&mut self) {
        let total = self.chars().len();
        let s = self.state.selection_start.min(total);
        let e = self.state.selection_end.min(total).max(s);
        let span_len = e - s;
        let original = self.span_text();
        let mut list = vec![Candidate {
            text: original,
            source: CandidateSource::SentenceEdit,
            ..Default::default()
        }];
        if span_len == 0 {
            self.state.candidates = list;
            self.state.selected_candidate = 0;
            return;
        }
        for c in &self.source_candidates {
            let chars: Vec<char> = c.text.chars().collect();
            if chars.len() != total || e > chars.len() {
                continue;
            }
            let alt: String = chars[s..e].iter().collect();
            if alt.chars().count() == span_len {
                Self::push_unique(&mut list, alt, None);
            }
        }
        self.state.candidates = list;
        self.state.selected_candidate = 0;
    }

    pub fn refresh_candidates(&mut self, backend: &dyn Backend) {
        self.refresh_source_alternatives();
        let total = self.chars().len();
        let s = self.state.selection_start.min(total);
        let e = self.state.selection_end.min(total).max(s);
        let span_len = e - s;
        if span_len == 0 || self.state.readings.len() < e || s >= self.state.readings.len() {
            return;
        }
        let readings = &self.state.readings[s..e];
        let alts = backend.sentence_candidates(readings, span_len);
        for alt in alts {
            if alt.chars().count() == span_len {
                Self::push_unique(&mut self.state.candidates, alt, None);
            }
        }
    }

    fn apply_selected(&mut self) {
        let Some(cand) = self.state.candidates.get(self.state.selected_candidate) else {
            return;
        };
        let replacement: Vec<char> = cand.text.chars().collect();
        let chars = self.chars();
        let s = self.state.selection_start.min(chars.len());
        let e = self.state.selection_end.min(chars.len()).max(s);
        if replacement.len() != e - s {
            return;
        }
        let mut out = String::new();
        out.extend(chars[..s].iter());
        out.extend(replacement.iter());
        out.extend(chars[e..].iter());
        self.state.sentence = out;
    }

    fn set_span(&mut self, s: usize, e: usize, backend: &dyn Backend) {
        let total = self.chars().len();
        let s = s.min(total);
        let e = e.min(total).max(s);
        self.state.selection_start = s;
        self.state.selection_end = e;
        self.refresh_candidates(backend);
    }

    pub fn move_left(&mut self, backend: &dyn Backend) {
        let len = self
            .state
            .selection_end
            .saturating_sub(self.state.selection_start);
        let total = self.chars().len();
        let s = self.state.selection_start;
        if s == 0 || len == 0 {
            return;
        }
        let new_s = s - 1;
        self.set_span(new_s, (new_s + len).min(total), backend);
    }

    pub fn move_right(&mut self, backend: &dyn Backend) {
        let len = self
            .state
            .selection_end
            .saturating_sub(self.state.selection_start);
        let total = self.chars().len();
        let e = self.state.selection_end;
        if len == 0 || e >= total {
            return;
        }
        let new_s = self.state.selection_start + 1;
        self.set_span(new_s, (new_s + len).min(total), backend);
    }

    pub fn shrink_left(&mut self, backend: &dyn Backend) {
        let s = self.state.selection_start;
        let e = self.state.selection_end;
        if s + 1 < e {
            self.set_span(s + 1, e, backend);
        }
    }

    pub fn extend_left(&mut self, backend: &dyn Backend) {
        let s = self.state.selection_start;
        let e = self.state.selection_end;
        if s > 0 {
            self.set_span(s - 1, e, backend);
        }
    }

    pub fn shrink_right(&mut self, backend: &dyn Backend) {
        let s = self.state.selection_start;
        let e = self.state.selection_end;
        if e > s + 1 {
            self.set_span(s, e - 1, backend);
        }
    }

    pub fn extend_right(&mut self, backend: &dyn Backend) {
        let s = self.state.selection_start;
        let e = self.state.selection_end;
        let total = self.chars().len();
        if e < total {
            self.set_span(s, e + 1, backend);
        }
    }

    pub fn next_candidate(&mut self) {
        let len = self.state.candidates.len();
        if len == 0 {
            return;
        }
        self.state.selected_candidate = (self.state.selected_candidate + 1) % len;
        self.apply_selected();
    }

    pub fn prev_candidate(&mut self) {
        let len = self.state.candidates.len();
        if len == 0 {
            return;
        }
        self.state.selected_candidate = (self.state.selected_candidate + len - 1) % len;
        self.apply_selected();
    }

    pub fn select(&mut self, index: usize) {
        if index < self.state.candidates.len() {
            self.state.selected_candidate = index;
            self.apply_selected();
        }
    }

    pub fn apply_command(&mut self, cmd: SentenceEditCommand, backend: &dyn Backend) {
        match cmd {
            SentenceEditCommand::MoveLeft => self.move_left(backend),
            SentenceEditCommand::MoveRight => self.move_right(backend),
            SentenceEditCommand::ShrinkLeft => self.shrink_left(backend),
            SentenceEditCommand::ExtendLeft => self.extend_left(backend),
            SentenceEditCommand::ShrinkRight => self.shrink_right(backend),
            SentenceEditCommand::ExtendRight => self.extend_right(backend),
            SentenceEditCommand::NextCandidate => self.next_candidate(),
            SentenceEditCommand::PrevCandidate => self.prev_candidate(),
            SentenceEditCommand::Select { index } => self.select(index),
            SentenceEditCommand::Commit | SentenceEditCommand::Cancel => {}
        }
    }
}
