use crate::aux::{aux_table, AuxSession};
use crate::backend::{Backend, BackendOptions, BackendReply, SentenceRescorer};
use crate::builtin::{builtin_schemas, BuiltinBackend};
use crate::keymap::{
    bindings_match, caps_lock_letter, event_char, has_command_modifier, is_bare_shift,
    is_shift_only, CompiledKeymap,
};
use crate::punctuation::{is_punct_char, map_char, should_full_width};
use crate::sentence::SentenceEditor;
use crate::stats::Counters;
use crate::symbols::{symbol_book, SymbolHit, SymbolLevel, SymbolSession};
use cyime_protocol::*;
use std::collections::HashSet;
use std::time::Instant;

#[derive(Clone, Debug)]
struct LastCommit {
    text: String,
    input: String,
    comment: Option<String>,
    candidates: Vec<Candidate>,
}

fn is_url_symbol(ch: char) -> bool {
    matches!(
        ch,
        '-' | '_'
            | '.'
            | '~'
            | ':'
            | '/'
            | '?'
            | '#'
            | '['
            | ']'
            | '@'
            | '!'
            | '$'
            | '&'
            | '\''
            | '('
            | ')'
            | '*'
            | '+'
            | ','
            | ';'
            | '='
            | '%'
            | '\\'
    )
}

fn is_url_connector(ch: char) -> bool {
    matches!(
        ch,
        '-' | '_' | '~' | '/' | '#' | '@' | '$' | '&' | '*' | '+' | '=' | '%'
    )
}

fn is_url_literal_trigger(raw: &str, ch: char) -> bool {
    if raw.is_empty() {
        return false;
    }
    (is_url_prefix(raw) && is_url_symbol(ch))
        || (is_url_connector(ch) && raw.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn is_url_prefix(raw: &str) -> bool {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    matches!(
        raw.to_ascii_lowercase().as_str(),
        "www"
            | "http"
            | "https"
            | "ftp"
            | "ftps"
            | "file"
            | "mailto"
            | "ssh"
            | "git"
            | "ws"
            | "wss"
            | "localhost"
            | "magnet"
            | "data"
            | "tel"
    )
}

pub struct Engine {
    config: Config,
    keymap: CompiledKeymap,
    backend: Box<dyn Backend>,
    schema_id: String,
    schema_name: String,
    schema_kind: SchemaKind,
    revision: u64,
    context_id: u64,
    ascii_mode: bool,
    full_width: bool,
    simplified_chinese: bool,
    emoji_enabled: bool,
    client_supports_inline_preedit: bool,
    rime_ready: bool,
    candidates: Vec<Candidate>,
    literal_input: Option<String>,
    page: usize,
    page_size: usize,
    highlight: usize,
    aux: AuxSession,
    editor: Option<SentenceEditor>,
    symbol: Option<SymbolSession>,
    rescorer: Option<Box<dyn SentenceRescorer>>,
    sentence_model_available: bool,
    last_commit: Option<LastCommit>,
    status_messages: Vec<StatusMessage>,
    stats: Counters,
    start: Instant,
}

impl Engine {
    pub fn new(mut config: Config, mut backend: Box<dyn Backend>) -> Self {
        config.sanitize();
        let keymap = CompiledKeymap::compile(&config.keymap, &config.keys);
        let requested_schema = config.schema.clone();
        let rime_ready = backend.set_schema(&requested_schema).is_ok();
        let schema_id = if rime_ready {
            backend.schema_id().to_string()
        } else {
            requested_schema
        };
        let schema_name = backend.schema_name();
        let schema_kind = backend.schema_kind();
        let page_size = config.page_size.max(1);
        let ascii_mode = config.ascii_mode;
        let full_width = config.full_width;
        let simplified_chinese = config.simplified_chinese;
        let emoji_enabled = config.emoji_enabled;
        backend.set_options(&BackendOptions {
            ascii_mode,
            full_width,
            simplified_chinese,
            emoji_enabled,
        });
        Engine {
            config,
            keymap,
            backend,
            schema_id,
            schema_name,
            schema_kind,
            revision: 0,
            context_id: 0,
            ascii_mode,
            full_width,
            simplified_chinese,
            emoji_enabled,
            client_supports_inline_preedit: false,
            rime_ready,
            candidates: Vec::new(),
            literal_input: None,
            page: 0,
            page_size,
            highlight: 0,
            aux: AuxSession::default(),
            editor: None,
            symbol: None,
            rescorer: None,
            sentence_model_available: false,
            last_commit: None,
            status_messages: Vec::new(),
            stats: Counters::default(),
            start: Instant::now(),
        }
    }

    pub fn with_dicts(config: Config) -> Self {
        Engine::new(config, Box::new(BuiltinBackend::with_builtin_dicts()))
    }

    pub fn with_builtin_dicts(config: Config) -> Self {
        Self::with_dicts(config)
    }

    pub fn set_sentence_rescorer(&mut self, r: Option<Box<dyn SentenceRescorer>>) {
        self.rescorer = r;
    }

    pub fn set_sentence_model_available(&mut self, available: bool) {
        self.sentence_model_available = available;
    }

    pub fn set_user_dict_path(&mut self, path: impl Into<std::path::PathBuf>) {
        self.backend.set_user_dict_path(path.into());
        self.refresh_candidates(false);
    }

    fn sentence_rescore_allowed(&self) -> bool {
        self.config.engine.sentence_rescore
            && self.sentence_model_available
            && schema_allows_sentence_rescore(&self.schema_id, self.schema_kind)
    }

    fn push_status(&mut self, level: StatusLevel, text: impl Into<String>) -> EngineEffect {
        let text = text.into();
        self.status_messages.push(StatusMessage {
            text: text.clone(),
            level,
            transient: true,
        });
        if self.status_messages.len() > 8 {
            let drop = self.status_messages.len() - 8;
            self.status_messages.drain(..drop);
        }
        EngineEffect::Notify { text, level }
    }

    fn notify(&mut self, level: StatusLevel, text: impl Into<String>) -> EngineEffect {
        self.push_status(level, text)
    }

    fn symbol_snapshot(&self, sym: &SymbolSession) -> EngineSnapshot {
        let page_size = self.page_size.max(1);
        let total = sym.hits.len();
        let page = self.page.min(total.div_ceil(page_size).max(1) - 1);
        let candidates = sym
            .hits
            .iter()
            .map(|hit| {
                let mut c = Candidate::new(symbol_book().hit_text(hit));
                c.source = CandidateSource::Symbol;
                if matches!(hit, SymbolHit::Category(_)) {
                    c.comment = Some("分类".to_string());
                }
                c
            })
            .collect();
        let display = sym.display();
        let mut snap = EngineSnapshot {
            revision: self.revision,
            context_id: self.context_id,
            schema_id: self.schema_id.clone(),
            schema_name: self.schema_name.clone(),
            schema_kind: self.schema_kind,
            ascii_mode: self.ascii_mode,
            full_width: self.full_width,
            simplified_chinese: self.simplified_chinese,
            emoji_enabled: self.emoji_enabled,
            composing: true,
            input_code: display.clone(),
            preedit: Preedit {
                text: display.clone(),
                caret: display.chars().count(),
                style: PreeditStyle::Composition,
                show_code_in_bar: false,
            },
            candidates,
            highlight: self.highlight,
            page: PageState {
                page,
                page_size,
                total,
                has_prev: false,
                has_next: false,
            },
            aux: AuxState::default(),
            sentence_editor: None,
            sentence_rescore_allowed: false,
            rime_ready: self.rime_ready,
            status_messages: self.status_messages.clone(),
        };
        snap.refresh_page_flags();
        snap
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        if let Some(sym) = &self.symbol {
            return self.symbol_snapshot(sym);
        }
        let composing = self.is_composing();
        let input_code = self
            .literal_input
            .clone()
            .unwrap_or_else(|| self.backend.input());
        let preedit = if composing {
            let text = self
                .literal_input
                .clone()
                .unwrap_or_else(|| self.backend.preedit());
            let style = if text.is_empty() {
                PreeditStyle::Hidden
            } else if self.config.inline_preedit || self.client_supports_inline_preedit {
                PreeditStyle::Inline
            } else {
                PreeditStyle::Composition
            };
            Preedit {
                text: text.clone(),
                caret: text.chars().count(),
                style,
                show_code_in_bar: self.config.show_code_in_bar,
            }
        } else {
            Preedit::empty()
        };
        let aux = if composing {
            self.aux.state(self.schema_kind)
        } else {
            AuxState::default()
        };
        let mut snap = EngineSnapshot {
            revision: self.revision,
            context_id: self.context_id,
            schema_id: self.schema_id.clone(),
            schema_name: self.schema_name.clone(),
            schema_kind: self.schema_kind,
            ascii_mode: self.ascii_mode,
            full_width: self.full_width,
            simplified_chinese: self.simplified_chinese,
            emoji_enabled: self.emoji_enabled,
            composing,
            input_code,
            preedit,
            candidates: self.candidates.clone(),
            highlight: self.highlight,
            page: PageState {
                page: self.page,
                page_size: self.page_size,
                total: self.candidates.len(),
                has_prev: false,
                has_next: false,
            },
            aux,
            sentence_editor: self.editor.as_ref().map(|e| e.state.clone()),
            sentence_rescore_allowed: self.sentence_rescore_allowed(),
            rime_ready: self.rime_ready,
            status_messages: self.status_messages.clone(),
        };
        snap.refresh_page_flags();
        snap
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn apply(&mut self, envelope: CommandEnvelope) -> EngineReply {
        if envelope.revision != self.revision {
            self.stats.stale_commands_rejected += 1;
            return EngineReply {
                accepted: false,
                snapshot: self.snapshot(),
                effects: Vec::new(),
            };
        }
        let effects = self.execute(envelope.command);
        self.revision += 1;
        EngineReply {
            accepted: true,
            snapshot: self.snapshot(),
            effects,
        }
    }

    pub fn command(&mut self, command: UiCommand) -> EngineReply {
        self.apply(CommandEnvelope::new(self.revision, command))
    }

    pub fn update_config(&mut self, config: Config) -> EngineReply {
        match self.apply_config(config, false) {
            Ok(effects) => {
                self.revision += 1;
                EngineReply {
                    accepted: true,
                    snapshot: self.snapshot(),
                    effects,
                }
            }
            Err(_) => EngineReply {
                accepted: false,
                snapshot: self.snapshot(),
                effects: Vec::new(),
            },
        }
    }

    pub fn set_schema(&mut self, schema_id: &str) -> Result<EngineReply, String> {
        self.backend.set_schema(schema_id)?;
        self.schema_id = self.backend.schema_id().to_string();
        self.schema_name = self.backend.schema_name();
        self.schema_kind = self.backend.schema_kind();
        self.config.schema = self.schema_id.clone();
        self.editor = None;
        self.symbol = None;
        self.aux.close();
        self.clear_composition_state();
        self.sync_backend_options();
        self.refresh_candidates(true);
        self.revision += 1;
        Ok(EngineReply {
            accepted: true,
            snapshot: self.snapshot(),
            effects: Vec::new(),
        })
    }

    pub fn schemas(&self) -> Vec<SchemaInfo> {
        builtin_schemas()
    }

    pub fn aux_snapshot(&self) -> AuxSnapshot {
        let snap = self.snapshot();
        AuxSnapshot {
            aux: snap.aux,
            preedit: snap.preedit,
            candidates: self.candidates.clone(),
            input_code: snap.input_code,
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats.snapshot(self.start)
    }

    pub fn is_composing(&self) -> bool {
        self.symbol.is_some() || self.literal_input.is_some() || self.backend.is_composing()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn set_context_id(&mut self, context_id: u64) {
        self.context_id = context_id;
    }

    pub fn set_client_supports_inline_preedit(&mut self, yes: bool) {
        self.client_supports_inline_preedit = yes;
    }

    pub fn reset(&mut self) -> EngineReply {
        self.reset_state_internal();
        self.revision += 1;
        EngineReply {
            accepted: true,
            snapshot: self.snapshot(),
            effects: Vec::new(),
        }
    }

    fn reset_state_internal(&mut self) {
        self.clear_composition_state();
        self.editor = None;
        self.symbol = None;
    }

    fn sync_backend_options(&mut self) {
        self.backend.set_options(&BackendOptions {
            ascii_mode: self.ascii_mode,
            full_width: self.full_width,
            simplified_chinese: self.simplified_chinese,
            emoji_enabled: self.emoji_enabled,
        });
    }

    fn clear_composition_state(&mut self) {
        self.backend.clear();
        self.candidates.clear();
        self.literal_input = None;
        self.symbol = None;
        self.page = 0;
        self.highlight = 0;
        self.aux.close();
    }

    fn page_count(&self) -> usize {
        self.candidates.len().div_ceil(self.page_size.max(1)).max(1)
    }

    fn clamp_view(&mut self) {
        self.page_size = self.config.page_size.max(1);
        let pages = self.page_count();
        if self.page >= pages {
            self.page = pages - 1;
        }
        if self.candidates.is_empty() {
            self.page = 0;
            self.highlight = 0;
        } else if self.highlight >= self.candidates.len() {
            self.highlight = (self.page * self.page_size).min(self.candidates.len() - 1);
        }
    }

    fn refresh_candidates(&mut self, reset_view: bool) {
        if self.symbol.is_some() {
            self.refresh_symbol();
            return;
        }
        if self.literal_input.is_some() {
            self.candidates.clear();
            self.page = 0;
            self.highlight = 0;
            return;
        }
        if !self.backend.is_composing() {
            self.candidates.clear();
            self.page = 0;
            self.highlight = 0;
            self.aux.close();
            return;
        }
        let input = self.backend.input();
        let mut cands = self.backend.candidates();

        if self.sentence_rescore_allowed() {
            if let Some(rescorer) = self.rescorer.as_mut() {
                rescorer.rescore(&input, &self.schema_id, &mut cands);
            }
        }

        let max_chars = self.config.engine.max_sentence_length;
        if max_chars > 0 {
            cands.retain(|c| c.text.chars().count() <= max_chars);
        }
        let max_cands = self.config.engine.max_candidates.max(1);
        if cands.len() > max_cands {
            cands.truncate(max_cands);
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut deduped: Vec<Candidate> = Vec::with_capacity(cands.len());
        for c in cands {
            if c.text.is_empty() {
                continue;
            }
            if seen.insert(c.text.clone()) {
                deduped.push(c);
            }
        }
        if self.aux.active() {
            let filter = self.aux.filter.clone();
            deduped = aux_table().filter_candidates(&deduped, &filter);
        }
        self.candidates = deduped;
        if reset_view {
            self.page = 0;
            self.highlight = 0;
        }
        self.clamp_view();
    }

    fn handle_backend_reply(
        &mut self,
        reply: BackendReply,
        input_before: String,
        effects: &mut Vec<EngineEffect>,
    ) {
        let had_commit = reply.commit.is_some();
        if let Some(msg) = reply.notify {
            let eff = self.notify(StatusLevel::Info, msg);
            effects.push(eff);
        }
        if let Some(text) = reply.commit {
            let candidates = self.candidates.clone();
            self.stats.commits += 1;
            effects.push(EngineEffect::Commit {
                text: text.clone(),
                source: CommitSource::Engine,
            });
            self.last_commit = Some(LastCommit {
                text: text.clone(),
                input: input_before,
                comment: None,
                candidates,
            });
        }
        if reply.changed || had_commit {
            if self.backend.is_composing() {
                self.refresh_candidates(true);
            } else {
                self.clear_composition_state();
            }
        }
    }

    fn emit_commit(
        &mut self,
        text: String,
        source: CommitSource,
        effects: &mut Vec<EngineEffect>,
    ) {
        if text.is_empty() {
            return;
        }
        self.stats.commits += 1;
        effects.push(EngineEffect::Commit {
            text: text.clone(),
            source,
        });
    }

    fn commit_candidate(&mut self, cand: Candidate, effects: &mut Vec<EngineEffect>) {
        let mut text = cand.effective_commit().to_string();
        let source: CommitSource = cand.source.into();
        let input = self.backend.input();
        let pre_candidates = self.candidates.clone();
        let comment = cand.comment.clone();
        if let Some(idx) = cand.engine_index {
            let reply = self.backend.select_candidate(idx.max(0) as usize);
            if let Some(commit) = reply.commit {
                if !commit.is_empty() {
                    text = commit;
                }
            }
            if let Some(msg) = reply.notify {
                let eff = self.notify(StatusLevel::Info, msg);
                effects.push(eff);
            }
        }
        if text.is_empty() {
            return;
        }
        if self.backend.is_composing() {
            self.refresh_candidates(true);
        } else {
            self.clear_composition_state();
        }
        self.last_commit = Some(LastCommit {
            text: text.clone(),
            input,
            comment,
            candidates: pre_candidates,
        });
        self.stats.candidates_committed += 1;
        self.emit_commit(text, source, effects);
    }

    fn commit_raw(&mut self, effects: &mut Vec<EngineEffect>) -> bool {
        self.commit_raw_with_suffix("", effects)
    }

    fn should_start_literal_input(&self, ch: char) -> bool {
        self.candidates.is_empty() || is_url_literal_trigger(&self.backend.input(), ch)
    }

    fn start_literal_input(&mut self, ch: char) {
        let mut raw = self.backend.input();
        raw.push(ch);
        self.literal_input = Some(raw);
        self.candidates.clear();
        self.page = 0;
        self.highlight = 0;
        self.aux.close();
    }

    fn commit_raw_with_suffix(&mut self, suffix: &str, effects: &mut Vec<EngineEffect>) -> bool {
        let input_before = self
            .literal_input
            .clone()
            .unwrap_or_else(|| self.backend.input());
        let pre_candidates = self.candidates.clone();
        let raw = if let Some(literal) = self.literal_input.take() {
            self.backend.clear();
            Some(literal)
        } else {
            self.backend.commit_raw()
        };
        let Some(raw) = raw else {
            return false;
        };
        self.clear_composition_state();
        let text = format!("{raw}{suffix}");
        self.last_commit = Some(LastCommit {
            text: text.clone(),
            input: input_before,
            comment: None,
            candidates: pre_candidates,
        });
        self.emit_commit(text, CommitSource::RawInput, effects);
        true
    }

    fn punctuation_for(&self, c: char) -> char {
        let full = should_full_width(
            &self.config.punctuation,
            &self.schema_id,
            self.ascii_mode,
            self.full_width,
        );
        map_char(c, full, &self.config.punctuation)
    }

    fn forget_at(&mut self, index: usize, effects: &mut Vec<EngineEffect>) {
        let Some(cand) = self.candidates.get(index).cloned() else {
            return;
        };
        if !cand.is_selectable() {
            return;
        }
        let Some(engine_index) = cand.engine_index else {
            return;
        };
        if engine_index < 0 {
            return;
        }
        match self.backend.forget_candidate(engine_index as usize) {
            Ok(()) => {
                self.stats.forgets += 1;
                self.refresh_candidates(false);
                let eff = self.notify(StatusLevel::Info, format!("已忘记 {}", cand.text));
                effects.push(eff);
            }
            Err(e) => {
                let eff = self.notify(StatusLevel::Warn, e);
                effects.push(eff);
            }
        }
    }

    fn undo_forget(&mut self, effects: &mut Vec<EngineEffect>) {
        if self.backend.undo_forget() {
            self.refresh_candidates(false);
            let eff = self.notify(StatusLevel::Info, "已恢复");
            effects.push(eff);
        }
    }

    fn pin_candidate(&mut self, index: usize, pin: bool, effects: &mut Vec<EngineEffect>) {
        let Some(cand) = self.candidates.get(index).cloned() else {
            return;
        };
        let Some(engine_index) = cand.engine_index else {
            return;
        };
        if self.backend.pin_candidate(engine_index.max(0) as usize, pin) {
            self.refresh_candidates(false);
            let eff = self.notify(
                StatusLevel::Info,
                if pin {
                    format!("已置顶 {}", cand.text)
                } else {
                    format!("已取消置顶 {}", cand.text)
                },
            );
            effects.push(eff);
        }
    }

    fn select_candidate_at(&mut self, global_index: usize, effects: &mut Vec<EngineEffect>) -> bool {
        if let Some(sym) = &self.symbol {
            let Some(hit) = sym.hits.get(global_index).cloned() else {
                return false;
            };
            match hit {
                SymbolHit::Category(cat) => {
                    if let Some(sym) = self.symbol.as_mut() {
                        sym.level = SymbolLevel::Category(cat);
                        sym.query.clear();
                        sym.refresh(self.emoji_enabled);
                    }
                    self.page = 0;
                    self.highlight = 0;
                    return true;
                }
                SymbolHit::Entry { .. } => {
                    let text = symbol_book().hit_text(&hit).to_string();
                    let input = self.symbol.as_ref().map(|s| s.query.clone()).unwrap_or_default();
                    self.symbol = None;
                    self.page = 0;
                    self.highlight = 0;
                    self.emit_commit(text.clone(), CommitSource::Symbol, effects);
                    self.last_commit = Some(LastCommit {
                        text,
                        input,
                        comment: None,
                        candidates: Vec::new(),
                    });
                    return true;
                }
            }
        }
        let Some(cand) = self.candidates.get(global_index).cloned() else {
            return false;
        };
        if !cand.is_selectable() {
            return false;
        }
        match cand.action {
            Some(CandidateAction::Separator) => return false,
            Some(CandidateAction::Forget) | Some(CandidateAction::Delete) => {
                self.forget_at(global_index, effects);
                return true;
            }
            Some(CandidateAction::Pin) => {
                self.pin_candidate(global_index, true, effects);
                return true;
            }
            Some(CandidateAction::Unpin) => {
                self.pin_candidate(global_index, false, effects);
                return true;
            }
            Some(CandidateAction::OpenSentenceEditor) => {
                self.open_sentence_editor(Some(global_index));
                return true;
            }
            _ => {}
        }
        self.commit_candidate(cand, effects);
        true
    }

    fn visible_total(&self) -> usize {
        self.symbol
            .as_ref()
            .map(|s| s.hits.len())
            .unwrap_or(self.candidates.len())
    }

    fn page_move(&mut self, delta: i32) {
        let total = self.visible_total();
        if total == 0 {
            return;
        }
        let pages = total.div_ceil(self.page_size.max(1)) as i64;
        let next = (self.page as i64 + delta as i64).clamp(0, pages - 1);
        self.page = next as usize;
        self.highlight = (self.page * self.page_size).min(total - 1);
    }

    fn move_highlight(&mut self, delta: i32) {
        let total = self.visible_total();
        if total == 0 {
            return;
        }
        let last = total as i64 - 1;
        let next = (self.highlight as i64 + delta as i64).clamp(0, last);
        self.highlight = next as usize;
        self.page = (self.highlight / self.page_size.max(1)).min(total.div_ceil(self.page_size.max(1)) - 1);
    }

    fn open_symbol(&mut self) {
        self.clear_composition_state();
        self.editor = None;
        let mut symbol = SymbolSession::new();
        symbol.refresh(self.emoji_enabled);
        self.symbol = Some(symbol);
        self.page = 0;
        self.highlight = 0;
    }

    fn close_symbol(&mut self) {
        self.symbol = None;
        self.page = 0;
        self.highlight = 0;
    }

    fn refresh_symbol(&mut self) {
        let emoji = self.emoji_enabled;
        if let Some(sym) = self.symbol.as_mut() {
            sym.refresh(emoji);
            let total = sym.hits.len();
            if total == 0 {
                self.page = 0;
                self.highlight = 0;
            } else {
                let pages = total.div_ceil(self.page_size.max(1));
                self.page = self.page.min(pages - 1);
                self.highlight = self.highlight.min(total - 1);
            }
        }
    }

    fn handle_symbol_key(&mut self, ev: KeyEvent) -> Vec<EngineEffect> {
        let mut effects = Vec::new();
        let cmd_mod = has_command_modifier(ev.mods);
        if bindings_match(&self.keymap.toggle_symbol_panel, &ev)
            || matches!(ev.code, KeyCode::Named(NamedKey::Escape))
        {
            self.close_symbol();
            return effects;
        }
        if bindings_match(&self.keymap.previous_page, &ev) {
            self.page_move(-1);
            return effects;
        }
        if bindings_match(&self.keymap.next_page, &ev) {
            self.page_move(1);
            return effects;
        }
        if matches!(
            ev.code,
            KeyCode::Named(NamedKey::Up)
                | KeyCode::Named(NamedKey::Left)
        ) {
            self.move_highlight(-1);
            return effects;
        }
        if matches!(
            ev.code,
            KeyCode::Named(NamedKey::Down)
                | KeyCode::Named(NamedKey::Right)
        ) {
            self.move_highlight(1);
            return effects;
        }
        if self.config.candidate.digits_select {
            if let Some(local) = crate::keymap::binding_index(&self.keymap.select_candidate, &ev) {
                if local < self.page_size {
                    let global = self.page * self.page_size + local;
                    self.select_candidate_at(global, &mut effects);
                }
                return effects;
            }
        }
        match ev.code {
            KeyCode::Named(NamedKey::BackSpace) => {
                let mut close = false;
                let emoji = self.emoji_enabled;
                if let Some(sym) = self.symbol.as_mut() {
                    if !sym.query.is_empty() {
                        sym.query.pop();
                        sym.refresh(emoji);
                    } else if matches!(sym.level, SymbolLevel::Category(_)) {
                        sym.level = SymbolLevel::Root;
                        sym.query.clear();
                        sym.refresh(emoji);
                    } else {
                        close = true;
                    }
                }
                if close {
                    self.close_symbol();
                } else {
                    self.page = 0;
                    self.highlight = 0;
                    self.refresh_symbol();
                }
                effects
            }
            KeyCode::Named(NamedKey::Space)
            | KeyCode::Named(NamedKey::Return)
            | KeyCode::Named(NamedKey::KPEnter) => {
                if let Some(total) = self.symbol.as_ref().map(|s| s.hits.len()) {
                    if total > 0 {
                        let idx = self.highlight.min(total - 1);
                        self.select_candidate_at(idx, &mut effects);
                    }
                }
                effects
            }
            KeyCode::Char(c) if c != ' ' && !cmd_mod && !c.is_control() => {
                if c == '`' {
                    self.close_symbol();
                    return effects;
                }
                let emoji = self.emoji_enabled;
                if let Some(sym) = self.symbol.as_mut() {
                    sym.query.push(c.to_ascii_lowercase());
                    sym.refresh(emoji);
                }
                self.page = 0;
                self.highlight = 0;
                self.refresh_symbol();
                effects
            }
            _ => effects,
        }
    }

    fn toggle_ascii(&mut self) {
        self.ascii_mode = !self.ascii_mode;
        self.config.ascii_mode = self.ascii_mode;
        if self.ascii_mode {
            self.clear_composition_state();
            self.editor = None;
            self.symbol = None;
        }
        self.sync_backend_options();
    }

    fn open_sentence_editor(&mut self, index: Option<usize>) {
        if self.editor.is_some() {
            return;
        }
        if self.backend.is_composing() && !self.candidates.is_empty() {
            let idx = index
                .unwrap_or(self.highlight)
                .min(self.candidates.len() - 1);
            let Some(cand) = self.candidates.get(idx).cloned() else {
                return;
            };
            let text = cand.effective_commit().to_string();
            let input = self.backend.input();
            let schema = self.schema_id.clone();
            let mut editor = SentenceEditor::from_composition(
                text,
                input,
                cand.comment.as_deref(),
                &self.candidates,
                &schema,
            );
            editor.refresh_candidates(self.backend.as_ref());
            self.editor = Some(editor);
        } else if let Some(last) = self.last_commit.clone() {
            let schema = self.schema_id.clone();
            let mut editor = SentenceEditor::from_committed(
                &last.text,
                &last.input,
                last.comment.as_deref(),
                &last.candidates,
                &schema,
            );
            editor.refresh_candidates(self.backend.as_ref());
            self.editor = Some(editor);
        }
    }

    fn apply_sentence_edit(
        &mut self,
        cmd: SentenceEditCommand,
        effects: &mut Vec<EngineEffect>,
    ) {
        if self.editor.is_none() {
            return;
        }
        if matches!(cmd, SentenceEditCommand::Cancel) {
            self.editor = None;
            return;
        }
        if matches!(cmd, SentenceEditCommand::Commit) {
            let Some(editor) = self.editor.take() else {
                return;
            };
            let text = editor.state.sentence.clone();
            let before = editor.delete_before();
            let input = editor.state.input.clone();
            let pre_candidates = self.candidates.clone();
            self.clear_composition_state();
            self.stats.sentence_edits += 1;
            self.stats.commits += 1;
            effects.push(EngineEffect::DeleteSurrounding { before, after: 0 });
            effects.push(EngineEffect::Commit {
                text: text.clone(),
                source: CommitSource::SentenceEdit,
            });
            self.last_commit = Some(LastCommit {
                text: text.clone(),
                input,
                comment: None,
                candidates: pre_candidates,
            });
            return;
        }
        if let Some(editor) = self.editor.as_mut() {
            match cmd {
                SentenceEditCommand::Commit | SentenceEditCommand::Cancel => {}
                other => editor.apply_command(other, self.backend.as_ref()),
            }
        }
    }

    fn handle_escape(&mut self, effects: &mut Vec<EngineEffect>) {
        if self.symbol.is_some() {
            self.close_symbol();
        } else if self.editor.is_some() {
            self.editor = None;
        } else if self.aux.open {
            self.aux.close();
            self.refresh_candidates(true);
        } else if self.backend.is_composing() {
            self.clear_composition_state();
        }
        let _ = effects;
    }

    fn apply_config(&mut self, mut config: Config, keep_context: bool) -> Result<Vec<EngineEffect>, String> {
        config.validate()?;
        config.sanitize();
        let new_schema = config.schema.clone();
        if new_schema != self.schema_id {
            self.backend.set_schema(&new_schema)?;
            self.schema_id = self.backend.schema_id().to_string();
            self.schema_name = self.backend.schema_name();
            self.schema_kind = self.backend.schema_kind();
            self.editor = None;
            self.clear_composition_state();
        }
        self.config = config;
        self.keymap = CompiledKeymap::compile(&self.config.keymap, &self.config.keys);
        self.ascii_mode = self.config.ascii_mode;
        self.full_width = self.config.full_width;
        self.simplified_chinese = self.config.simplified_chinese;
        self.emoji_enabled = self.config.emoji_enabled;
        self.page_size = self.config.page_size.max(1);
        self.sync_backend_options();
        if self.ascii_mode {
            self.clear_composition_state();
            self.editor = None;
        } else {
            self.refresh_candidates(!keep_context);
        }
        Ok(Vec::new())
    }

    fn execute(&mut self, command: UiCommand) -> Vec<EngineEffect> {
        let mut effects: Vec<EngineEffect> = Vec::new();
        match command {
            UiCommand::Key(ev) => return self.handle_key(ev),
            UiCommand::SelectCandidate { index } => {
                let global = self.page * self.page_size + index;
                self.select_candidate_at(global, &mut effects);
            }
            UiCommand::SelectCandidateGlobal { index } => {
                self.select_candidate_at(index, &mut effects);
            }
            UiCommand::Page { delta } => {
                if self.symbol.is_some() || !self.candidates.is_empty() {
                    self.page_move(delta);
                }
            }
            UiCommand::CommitRawInput => {
                self.commit_raw(&mut effects);
            }
            UiCommand::Escape => {
                self.handle_escape(&mut effects);
            }
            UiCommand::MoveCaret { delta } => {
                if self.symbol.is_some() || self.backend.is_composing() {
                    self.move_highlight(delta);
                }
            }
            UiCommand::ToggleMode { mode } => match mode {
                ModeToggle::Ascii => self.toggle_ascii(),
                ModeToggle::FullWidth => {
                    self.full_width = !self.full_width;
                    self.config.full_width = self.full_width;
                    self.sync_backend_options();
                }
                ModeToggle::SimplifiedChinese => {
                    self.simplified_chinese = !self.simplified_chinese;
                    self.config.simplified_chinese = self.simplified_chinese;
                    self.sync_backend_options();
                }
                ModeToggle::Emoji => {
                    self.emoji_enabled = !self.emoji_enabled;
                    self.config.emoji_enabled = self.emoji_enabled;
                    self.sync_backend_options();
                    if self.symbol.is_some() {
                        self.refresh_symbol();
                    }
                }
            },
            UiCommand::SetMode {
                ascii,
                full_width,
                simplified_chinese,
                emoji_enabled,
            } => {
                if let Some(v) = ascii {
                    if v != self.ascii_mode {
                        self.ascii_mode = v;
                        self.config.ascii_mode = v;
                        if v {
                            self.clear_composition_state();
                            self.editor = None;
                        }
                    }
                }
                if let Some(v) = full_width {
                    self.full_width = v;
                    self.config.full_width = v;
                }
                if let Some(v) = simplified_chinese {
                    self.simplified_chinese = v;
                    self.config.simplified_chinese = v;
                }
                if let Some(v) = emoji_enabled {
                    self.emoji_enabled = v;
                    self.config.emoji_enabled = v;
                }
                self.sync_backend_options();
                if self.symbol.is_some() {
                    self.refresh_symbol();
                }
            }
            UiCommand::ForgetCandidate { index } => {
                self.forget_at(index, &mut effects);
            }
            UiCommand::UndoForget => {
                self.undo_forget(&mut effects);
            }
            UiCommand::OpenSentenceEditor { index } => {
                self.open_sentence_editor(index);
            }
            UiCommand::SentenceEdit(cmd) => {
                self.apply_sentence_edit(cmd, &mut effects);
            }
            UiCommand::Deactivate => {
                self.reset_state_internal();
            }
            UiCommand::ReloadConfig => {
                let cfg = self.config.clone();
                if let Err(e) = self.apply_config(cfg, true) {
                    let eff = self.notify(StatusLevel::Warn, e);
                    effects.push(eff);
                }
            }
        }
        effects
    }

    fn handle_key(&mut self, ev: KeyEvent) -> Vec<EngineEffect> {
        if ev.release {
            return Vec::new();
        }
        if ev.repeat {
            let repeat_backspace = ev.code == KeyCode::Named(NamedKey::BackSpace)
                && !has_command_modifier(ev.mods)
                && (self.symbol.is_some()
                    || self.editor.is_some()
                    || self.literal_input.is_some()
                    || self.backend.is_composing());
            if !repeat_backspace {
                return Vec::new();
            }
        }
        self.stats.keys_routed += 1;
        let mut effects: Vec<EngineEffect> = Vec::new();
        let char_opt = event_char(&ev);

        if self.symbol.is_some() {
            return self.handle_symbol_key(ev);
        }

        if self.editor.is_some() {
            let mapped = match ev.code {
                KeyCode::Named(NamedKey::Left) => Some(SentenceEditCommand::MoveLeft),
                KeyCode::Named(NamedKey::Right) => Some(SentenceEditCommand::MoveRight),
                KeyCode::Named(NamedKey::Up) => Some(SentenceEditCommand::PrevCandidate),
                KeyCode::Named(NamedKey::Down) => Some(SentenceEditCommand::NextCandidate),
                KeyCode::Named(NamedKey::Escape) => Some(SentenceEditCommand::Cancel),
                KeyCode::Named(NamedKey::Return) | KeyCode::Named(NamedKey::KPEnter) => {
                    Some(SentenceEditCommand::Commit)
                }
                KeyCode::Named(NamedKey::BackSpace) => Some(SentenceEditCommand::ShrinkRight),
                KeyCode::Char(c) if c.is_ascii_digit() => {
                    let d = c.to_digit(10).unwrap_or(0) as usize;
                    if d >= 1 {
                        Some(SentenceEditCommand::Select { index: d - 1 })
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(cmd) = mapped {
                self.apply_sentence_edit(cmd, &mut effects);
            }
            return effects;
        }

        if bindings_match(&self.keymap.passthrough, &ev) {
            return vec![EngineEffect::ForwardKey(ev)];
        }

        if is_shift_only(&ev) || is_bare_shift(&ev) {
            if self.backend.is_composing() {
                self.commit_raw(&mut effects);
            }
            self.toggle_ascii();
            return effects;
        }

        if let Some(ch) = caps_lock_letter(&ev) {
            if self.literal_input.is_some() {
                let _ = self.commit_raw(&mut effects);
            } else if self.backend.is_composing() {
                if !self.candidates.is_empty() {
                    let idx = self.highlight.min(self.candidates.len() - 1);
                    self.select_candidate_at(idx, &mut effects);
                } else {
                    self.clear_composition_state();
                }
            }
            self.emit_commit(ch.to_string(), CommitSource::Engine, &mut effects);
            return effects;
        }

        if bindings_match(&self.keymap.toggle_symbol_panel, &ev) {
            if self.backend.is_composing() {
                if !self.candidates.is_empty() {
                    let idx = self.highlight.min(self.candidates.len() - 1);
                    self.select_candidate_at(idx, &mut effects);
                } else {
                    let _ = self.commit_raw(&mut effects);
                }
            }
            self.open_symbol();
            return effects;
        }

        let is_backtick = char_opt == Some('`');
        if self.backend.is_composing()
            && self.literal_input.is_none()
            && self.schema_kind == SchemaKind::DoublePinyin
            && is_backtick
        {
            if self.aux.open {
                self.aux.close();
            } else {
                self.aux.open_filter();
            }
            self.refresh_candidates(true);
            return effects;
        }

        if self.ascii_mode && !self.backend.is_composing() {
            return vec![EngineEffect::ForwardKey(ev)];
        }

        let cmd_mod = has_command_modifier(ev.mods);

        if self.literal_input.is_some() {
            if cmd_mod {
                return vec![EngineEffect::ForwardKey(ev)];
            }
            return self.handle_literal_key(ev);
        }

        if self.backend.is_composing() {
            if self.aux.open {
                match ev.code {
                    KeyCode::Named(NamedKey::BackSpace) => {
                        self.aux.pop();
                        self.refresh_candidates(true);
                        return effects;
                    }
                    KeyCode::Named(NamedKey::Escape) => {
                        self.aux.close();
                        self.refresh_candidates(true);
                        return effects;
                    }
                    KeyCode::Char(c) if c.is_ascii_lowercase() && !cmd_mod => {
                        if self.aux.push(c) {
                            self.refresh_candidates(true);
                        }
                        return effects;
                    }
                    _ => {}
                }
            }

            if !cmd_mod {
                if let Some(digit) = crate::keymap::keypad_digit_char(&ev) {
                    if self.commit_raw_with_suffix(&digit.to_string(), &mut effects) {
                        return effects;
                    }
                }
                if ev.code == KeyCode::Named(NamedKey::KPPeriod)
                    && self.commit_raw_with_suffix(".", &mut effects)
                {
                    return effects;
                }
            }

            if !cmd_mod {
                if let Some(ch) = char_opt {
                    let url_prefix_trigger =
                        is_url_symbol(ch) && is_url_prefix(&self.backend.input());
                    let empty_candidates_trigger = self.candidates.is_empty()
                        && is_punct_char(ch)
                        && ch != '`'
                        && !(ch == ';' && self.schema_kind == SchemaKind::DoublePinyin);
                    if url_prefix_trigger || empty_candidates_trigger {
                        self.commit_candidate_then_punct(ch, &mut effects);
                        return effects;
                    }
                }
            }

            if bindings_match(&self.keymap.previous_page, &ev) {
                self.page_move(-1);
                return effects;
            }
            if bindings_match(&self.keymap.next_page, &ev) {
                self.page_move(1);
                return effects;
            }
            if bindings_match(&self.keymap.forget_candidate, &ev) {
                if !self.candidates.is_empty() {
                    let idx = self.highlight.min(self.candidates.len() - 1);
                    self.forget_at(idx, &mut effects);
                }
                return effects;
            }
            if bindings_match(&self.keymap.toggle_sentence_editor, &ev) {
                if !self.candidates.is_empty() {
                    let idx = self.highlight.min(self.candidates.len() - 1);
                    self.open_sentence_editor(Some(idx));
                }
                return effects;
            }
            if !cmd_mod
                && matches!(self.schema_kind, SchemaKind::FullPinyin | SchemaKind::DoublePinyin)
            {
                let tone = match ev.code {
                    KeyCode::Char('7') => Some(1),
                    KeyCode::Char('8') => Some(2),
                    KeyCode::Char('9') => Some(3),
                    KeyCode::Char('0') => Some(4),
                    _ => None,
                };
                if let Some(tone) = tone {
                    let input_before = self.backend.input();
                    let reply = self.backend.input_tone(tone);
                    if reply.consumed {
                        self.handle_backend_reply(reply, input_before, &mut effects);
                        return effects;
                    }
                }
            }
            if self.config.candidate.digits_select {
                if let Some(local) = crate::keymap::binding_index(&self.keymap.select_candidate, &ev) {
                    if local < self.page_size {
                        let global = self.page * self.page_size + local;
                        self.select_candidate_at(global, &mut effects);
                    }
                    return effects;
                }
            }
            if cmd_mod {
                return vec![EngineEffect::ForwardKey(ev)];
            }

            match ev.code {
                KeyCode::Named(NamedKey::Escape) => {
                    self.clear_composition_state();
                    return effects;
                }
                KeyCode::Named(NamedKey::BackSpace) => {
                    let input_before = self.backend.input();
                    let reply = self.backend.process_key(&ev);
                    if reply.consumed {
                        self.handle_backend_reply(reply, input_before, &mut effects);
                    } else {
                        effects.push(EngineEffect::ForwardKey(ev));
                    }
                    return effects;
                }
                KeyCode::Named(NamedKey::Return) | KeyCode::Named(NamedKey::KPEnter) => {
                    if !self.commit_raw(&mut effects) {
                        effects.push(EngineEffect::ForwardKey(ev));
                    }
                    return effects;
                }
                KeyCode::Named(NamedKey::Space) => {
                    return self.handle_space_key(ev);
                }
                KeyCode::Named(NamedKey::Left) => {
                    self.move_highlight(-1);
                    return effects;
                }
                KeyCode::Named(NamedKey::Right) => {
                    self.move_highlight(1);
                    return effects;
                }
                KeyCode::Named(NamedKey::Up) | KeyCode::Named(NamedKey::Down) => {
                    return vec![EngineEffect::ForwardKey(ev)];
                }
                _ => {
                    let Some(ch) = char_opt else {
                        return vec![EngineEffect::ForwardKey(ev)];
                    };
                    if ch == ' ' {
                        return self.handle_space_key(ev);
                    }
                    let semicolon_for_double = ch == ';' && self.schema_kind == SchemaKind::DoublePinyin;
                    if is_punct_char(ch)
                        && ch != '`'
                        && (!semicolon_for_double
                            || is_url_literal_trigger(&self.backend.input(), ch))
                    {
                        self.commit_candidate_then_punct(ch, &mut effects);
                        return effects;
                    }
                    let input_before = self.backend.input();
                    // Frontends (e.g. fcitx5) deliver unshifted punctuation as named keys;
                    // the backend key handler only understands Char codes.
                    let char_event;
                    let reply = if matches!(ev.code, KeyCode::Char(_)) {
                        self.backend.process_key(&ev)
                    } else {
                        char_event = KeyEvent {
                            code: KeyCode::Char(ch),
                            mods: ev.mods,
                            release: ev.release,
                            repeat: ev.repeat,
                        };
                        self.backend.process_key(&char_event)
                    };
                    if reply.consumed {
                        self.handle_backend_reply(reply, input_before, &mut effects);
                    } else {
                        effects.push(EngineEffect::ForwardKey(ev));
                    }
                    return effects;
                }
            }
        }

        if bindings_match(&self.keymap.toggle_sentence_editor, &ev) {
            self.open_sentence_editor(None);
            return effects;
        }

        if cmd_mod {
            return vec![EngineEffect::ForwardKey(ev)];
        }

        if let Some(ch) = char_opt {
            if is_punct_char(ch) {
                let mapped = self.punctuation_for(ch);
                self.emit_commit(mapped.to_string(), CommitSource::Engine, &mut effects);
                return effects;
            }
            if ch != ' ' && ch.is_ascii_lowercase() {
                let input_before = self.backend.input();
                let reply = self.backend.process_key(&ev);
                if reply.consumed {
                    self.handle_backend_reply(reply, input_before, &mut effects);
                    return effects;
                }
            }
        }

        vec![EngineEffect::ForwardKey(ev)]
    }

    fn handle_literal_key(&mut self, ev: KeyEvent) -> Vec<EngineEffect> {
        let mut effects = Vec::new();
        match ev.code {
            KeyCode::Named(NamedKey::Escape) => {
                self.clear_composition_state();
            }
            KeyCode::Named(NamedKey::BackSpace) => {
                let empty = if let Some(literal) = self.literal_input.as_mut() {
                    literal.pop();
                    literal.is_empty()
                } else {
                    true
                };
                if empty {
                    self.clear_composition_state();
                }
            }
            KeyCode::Named(NamedKey::Return)
            | KeyCode::Named(NamedKey::KPEnter)
            | KeyCode::Named(NamedKey::Space) => {
                if !self.commit_raw(&mut effects) {
                    effects.push(EngineEffect::ForwardKey(ev));
                }
            }
            _ => {
                if ev.code == KeyCode::Named(NamedKey::KPPeriod) {
                    if let Some(literal) = self.literal_input.as_mut() {
                        literal.push('.');
                    }
                    return effects;
                }
                let ch = event_char(&ev).or_else(|| crate::keymap::keypad_digit_char(&ev));
                match ch {
                    Some(' ') => {
                        if !self.commit_raw(&mut effects) {
                            effects.push(EngineEffect::ForwardKey(ev));
                        }
                    }
                    Some(c) if !c.is_control() => {
                        if let Some(literal) = self.literal_input.as_mut() {
                            literal.push(c);
                        }
                    }
                    _ => effects.push(EngineEffect::ForwardKey(ev)),
                }
            }
        }
        effects
    }

    fn handle_space_key(&mut self, ev: KeyEvent) -> Vec<EngineEffect> {
        let mut effects = Vec::new();
        if !self.candidates.is_empty() {
            let idx = self.highlight.min(self.candidates.len() - 1);
            self.select_candidate_at(idx, &mut effects);
        } else if !self.commit_raw(&mut effects) {
            effects.push(EngineEffect::ForwardKey(ev));
        }
        effects
    }

    fn commit_candidate_then_punct(&mut self, ch: char, effects: &mut Vec<EngineEffect>) {
        if self.should_start_literal_input(ch) {
            self.start_literal_input(ch);
            return;
        }
        let mapped = self.punctuation_for(ch);
        let idx = self.highlight.min(self.candidates.len() - 1);
        self.select_candidate_at(idx, effects);
        self.emit_commit(mapped.to_string(), CommitSource::Engine, effects);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composing_engine(input: &str) -> Engine {
        let mut engine = Engine::with_builtin_dicts(Config::default());
        for c in input.chars() {
            engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))));
        }
        assert!(engine.is_composing());
        assert!(!engine.snapshot().candidates.is_empty());
        engine
    }

    fn keypad_digits() -> [(NamedKey, char); 10] {
        [
            (NamedKey::KP0, '0'),
            (NamedKey::KP1, '1'),
            (NamedKey::KP2, '2'),
            (NamedKey::KP3, '3'),
            (NamedKey::KP4, '4'),
            (NamedKey::KP5, '5'),
            (NamedKey::KP6, '6'),
            (NamedKey::KP7, '7'),
            (NamedKey::KP8, '8'),
            (NamedKey::KP9, '9'),
        ]
    }

    #[test]
    fn main_row_digit_does_not_commit_raw_input() {
        for digit in '0'..='9' {
            let mut engine = composing_engine("nihao");
            let raw_commit = EngineEffect::Commit {
                text: format!("nihao{digit}"),
                source: CommitSource::RawInput,
            };
            let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(digit))));
            assert!(!reply.effects.contains(&raw_commit));
        }
    }

    #[test]
    fn main_row_digit_four_selects_fourth_candidate() {
        let mut engine = composing_engine("nihao");
        assert!(engine.candidates.len() >= 4);
        let expected = engine.candidates[3].effective_commit().to_string();
        assert!(!expected.is_empty());
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char('4'))));
        assert_eq!(
            reply.effects,
            vec![EngineEffect::Commit {
                text: expected,
                source: engine.candidates[3].source.into(),
            }]
        );
    }

    #[test]
    fn numpad_digit_commits_raw_input_plus_digit() {
        for (key, digit) in keypad_digits() {
            let mut engine = composing_engine("nihao");
            let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(key))));
            assert_eq!(
                reply.effects,
                vec![EngineEffect::Commit {
                    text: format!("nihao{digit}"),
                    source: CommitSource::RawInput,
                }]
            );
            let snapshot = engine.snapshot();
            assert!(!snapshot.composing);
            assert!(snapshot.input_code.is_empty());
            assert!(snapshot.candidates.is_empty());
        }
    }

    #[test]
    fn digits_after_numpad_raw_commit_are_forwarded() {
        let mut engine = composing_engine("nihao");
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::KP1,
        ))));
        assert_eq!(
            reply.effects,
            vec![EngineEffect::Commit {
                text: "nihao1".into(),
                source: CommitSource::RawInput,
            }]
        );
        for code in [
            KeyCode::Char('2'),
            KeyCode::Char('3'),
            KeyCode::Named(NamedKey::KP4),
        ] {
            let ev = KeyEvent::press(code);
            let reply = engine.command(UiCommand::Key(ev.clone()));
            assert_eq!(reply.effects, vec![EngineEffect::ForwardKey(ev)]);
        }
    }

    #[test]
    fn ctrl_digit_still_forwards() {
        for code in [KeyCode::Char('1'), KeyCode::Named(NamedKey::KP1)] {
            let mut engine = composing_engine("nihao");
            let ev = KeyEvent::press(code).with_mods(Modifiers::CTRL);
            let reply = engine.command(UiCommand::Key(ev.clone()));
            assert_eq!(reply.effects, vec![EngineEffect::ForwardKey(ev)]);
            assert!(engine.is_composing());
        }
    }

    fn repeat(code: KeyCode) -> KeyEvent {
        let mut ev = KeyEvent::press(code);
        ev.repeat = true;
        ev
    }

    #[test]
    fn repeated_backspace_deletes_back_to_empty_composition() {
        let backspace = KeyCode::Named(NamedKey::BackSpace);
        let mut engine = composing_engine("nihao");
        let reply = engine.command(UiCommand::Key(KeyEvent::press(backspace.clone())));
        assert_eq!(reply.snapshot.input_code, "niha");

        for expected in ["nih", "ni", "n", ""] {
            let reply = engine.command(UiCommand::Key(repeat(backspace.clone())));
            assert_eq!(reply.snapshot.input_code, expected);
            assert!(reply.effects.is_empty());
        }
        assert!(!engine.is_composing());
    }

    #[test]
    fn repeated_backspace_after_composition_is_empty_stops() {
        let backspace = KeyCode::Named(NamedKey::BackSpace);
        let mut engine = composing_engine("a");
        let reply = engine.command(UiCommand::Key(KeyEvent::press(backspace.clone())));
        assert!(!reply.snapshot.composing);

        let reply = engine.command(UiCommand::Key(repeat(backspace)));
        assert!(reply.effects.is_empty());
        assert!(!reply.snapshot.composing);
    }

    #[test]
    fn repeated_non_backspace_key_is_ignored() {
        let mut engine = composing_engine("ni");
        let reply = engine.command(UiCommand::Key(repeat(KeyCode::Char('h'))));
        assert_eq!(reply.snapshot.input_code, "ni");
        assert!(reply.effects.is_empty());
    }

    fn flypy_config() -> Config {
        let mut config = Config::default();
        config.schema = "double_pinyin_flypy".into();
        config
    }

    fn type_chars(engine: &mut Engine, text: &str) -> Vec<EngineEffect> {
        let mut effects = Vec::new();
        for c in text.chars() {
            let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))));
            effects.extend(reply.effects);
        }
        effects
    }

    fn frontend_symbol_key(ch: char) -> KeyCode {
        match ch {
            '-' => KeyCode::Named(NamedKey::Minus),
            '+' => KeyCode::Named(NamedKey::Plus),
            '=' => KeyCode::Named(NamedKey::Equal),
            '.' => KeyCode::Named(NamedKey::Period),
            '/' => KeyCode::Named(NamedKey::Slash),
            ';' => KeyCode::Named(NamedKey::Semicolon),
            ',' => KeyCode::Named(NamedKey::Comma),
            '\\' => KeyCode::Named(NamedKey::Backslash),
            '[' => KeyCode::Named(NamedKey::BracketLeft),
            ']' => KeyCode::Named(NamedKey::BracketRight),
            '\'' => KeyCode::Named(NamedKey::Apostrophe),
            _ => KeyCode::Char(ch),
        }
    }

    #[test]
    fn url_stays_in_candidate_bar_until_space() {
        let mut engine = Engine::with_builtin_dicts(flypy_config());
        let effects = type_chars(&mut engine, "www.baidu.com");
        assert!(effects.is_empty(), "url committed early: {effects:?}");
        let snapshot = engine.snapshot();
        assert!(snapshot.composing);
        assert_eq!(snapshot.input_code, "www.baidu.com");
        assert_eq!(snapshot.preedit.text, "www.baidu.com");
        assert_eq!(snapshot.preedit.caret, "www.baidu.com".len());
        assert!(snapshot.candidates.is_empty());

        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::Space,
        ))));
        assert_eq!(
            reply.effects,
            vec![EngineEffect::Commit {
                text: "www.baidu.com".into(),
                source: CommitSource::RawInput,
            }]
        );
        assert!(!reply.snapshot.composing);
        assert!(reply.snapshot.input_code.is_empty());
    }

    #[test]
    fn literal_url_behavior_is_identical_across_builtin_schemas() {
        for info in crate::builtin_schemas() {
            let mut config = Config::default();
            config.schema = info.id.clone();
            let mut engine = Engine::with_builtin_dicts(config);

            let effects = type_chars(&mut engine, "www.");
            assert!(
                effects.is_empty(),
                "schema {} committed at first dot: {effects:?}",
                info.id
            );
            assert_eq!(engine.snapshot().input_code, "www.", "schema {}", info.id);
            assert!(engine.snapshot().candidates.is_empty(), "schema {}", info.id);

            let effects = type_chars(&mut engine, "baidu.com");
            assert!(
                effects.is_empty(),
                "schema {} committed before space: {effects:?}",
                info.id
            );
            let snapshot = engine.snapshot();
            assert_eq!(
                snapshot.input_code, "www.baidu.com",
                "schema {}",
                info.id
            );
            assert_eq!(
                snapshot.preedit.text, "www.baidu.com",
                "schema {}",
                info.id
            );
            assert!(snapshot.candidates.is_empty(), "schema {}", info.id);

            let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
                NamedKey::Space,
            ))));
            assert_eq!(
                reply.effects,
                vec![EngineEffect::Commit {
                    text: "www.baidu.com".into(),
                    source: CommitSource::RawInput,
                }],
                "schema {}",
                info.id
            );
        }
    }

    fn assert_url_literal_until_space(engine: &mut Engine, schema: &str, url: &str) {
        let effects = type_chars(engine, url);
        assert!(
            effects.is_empty(),
            "schema {schema} url {url} committed early: {effects:?}"
        );
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.input_code, url, "schema {schema}");
        assert_eq!(snapshot.preedit.text, url, "schema {schema}");
        assert!(snapshot.candidates.is_empty(), "schema {schema}");
        assert!(snapshot.composing, "schema {schema}");

        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::Space,
        ))));
        assert_eq!(
            reply.effects,
            vec![EngineEffect::Commit {
                text: url.into(),
                source: CommitSource::RawInput,
            }],
            "schema {schema}"
        );
        assert!(!reply.snapshot.composing, "schema {schema}");
    }

    #[test]
    fn url_symbols_stay_in_literal_input_across_builtin_schemas() {
        let symbols = [
            '.', '-', '_', '~', ':', '/', '?', '#', '[', ']', '@', '!', '$', '&', '\'', '(', ')',
            '*', '+', ',', ';', '=', '%', '\\',
        ];
        let full_urls = [
            "http://example.com/a_b-c?x=1&y=2#top",
            "https://example.com/~user/file_name.ext?x=1",
            "mailto:user_name@example-site.com",
            "ftp://host/path_file-name",
            "localhost:8080/a_b-c",
            "abc_def-ghi.example/a_b-c?x=1&y=2",
        ];
        for info in crate::builtin_schemas() {
            let mut config = Config::default();
            config.schema = info.id.clone();
            let mut engine = Engine::with_builtin_dicts(config);

            for symbol in symbols {
                let url = format!("www{symbol}baidu{symbol}com");
                assert_url_literal_until_space(&mut engine, &info.id, &url);
            }
            for url in full_urls {
                assert_url_literal_until_space(&mut engine, &info.id, url);
            }
        }
    }

    #[test]
    fn url_non_page_connectors_start_literal_even_when_candidates_exist() {
        let connectors = ['_', '~', '/', '#', '@', '$', '&', '*', '%'];
        for info in crate::builtin_schemas() {
            let mut config = Config::default();
            config.schema = info.id.clone();
            let mut engine = Engine::with_builtin_dicts(config);
            for connector in connectors {
                type_chars(&mut engine, "nihao");
                let reply = engine.command(UiCommand::Key(KeyEvent::press(
                    frontend_symbol_key(connector),
                )));
                let url = format!("nihao{connector}");
                assert!(
                    reply.effects.is_empty(),
                    "schema {} connector {connector} committed early: {reply:?}",
                    info.id
                );
                assert_eq!(reply.snapshot.input_code, url, "schema {}", info.id);
                assert!(reply.snapshot.candidates.is_empty(), "schema {}", info.id);
                let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
                    NamedKey::Space,
                ))));
                assert_eq!(
                    reply.effects,
                    vec![EngineEffect::Commit {
                        text: url,
                        source: CommitSource::RawInput,
                    }],
                    "schema {}",
                    info.id
                );
            }
        }
    }

    #[test]
    fn url_prefix_symbols_use_frontend_named_keys_without_paging_or_early_commit() {
        let symbols = [
            '.', '-', '_', '~', ':', '/', '?', '#', '[', ']', '@', '!', '$', '&', '\'', '(', ')',
            '*', '+', ',', ';', '=', '%', '\\',
        ];
        for info in crate::builtin_schemas() {
            let mut config = Config::default();
            config.schema = info.id.clone();
            let mut engine = Engine::with_builtin_dicts(config);
            for symbol in symbols {
                type_chars(&mut engine, "www");
                let reply = engine.command(UiCommand::Key(KeyEvent::press(
                    frontend_symbol_key(symbol),
                )));
                let url = format!("www{symbol}");
                assert!(
                    reply.effects.is_empty(),
                    "schema {} symbol {symbol:?} committed early: {reply:?}",
                    info.id
                );
                assert_eq!(reply.snapshot.input_code, url, "schema {}", info.id);
                assert!(reply.snapshot.candidates.is_empty(), "schema {}", info.id);
                let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
                    NamedKey::Space,
                ))));
                assert_eq!(
                    reply.effects,
                    vec![EngineEffect::Commit {
                        text: url,
                        source: CommitSource::RawInput,
                    }],
                    "schema {} symbol {symbol:?}",
                    info.id
                );
            }
        }
    }

    #[test]
    fn page_keys_still_navigate_outside_url_prefixes() {
        for info in crate::builtin_schemas() {
            for key in [NamedKey::Minus, NamedKey::Equal, NamedKey::Plus] {
                let mut config = Config::default();
                config.schema = info.id.clone();
                let mut engine = Engine::with_builtin_dicts(config);
                type_chars(&mut engine, "nihao");
                if engine.snapshot().candidates.is_empty() {
                    continue;
                }
                let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(key))));
                assert!(
                    reply.effects.is_empty(),
                    "schema {} key {key:?} caused {reply:?}",
                    info.id
                );
                assert_eq!(reply.snapshot.input_code, "nihao", "schema {}", info.id);
            }
        }
    }

    #[test]
    fn page_keys_start_literal_before_candidate_list_when_none_exist() {
        let mut engine = Engine::with_builtin_dicts(Config::default());
        type_chars(&mut engine, "asdfghjkl");
        assert!(engine.snapshot().candidates.is_empty());
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::Minus,
        ))));
        assert!(reply.effects.is_empty(), "{reply:?}");
        assert_eq!(reply.snapshot.input_code, "asdfghjkl-");
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::Space,
        ))));
        assert_eq!(
            reply.effects,
            vec![EngineEffect::Commit {
                text: "asdfghjkl-".into(),
                source: CommitSource::RawInput,
            }]
        );
    }

    #[test]
    fn sentence_punctuation_keeps_candidate_commit_behavior() {
        for (punct, full) in [
            ('.', '。'),
            (',', '，'),
            ('?', '？'),
            ('!', '！'),
            (':', '：'),
            ('(', '（'),
            (')', '）'),
            ('\\', '、'),
        ] {
            let mut engine = Engine::with_builtin_dicts(flypy_config());
            type_chars(&mut engine, "nihao");
            assert!(!engine.snapshot().candidates.is_empty());
            let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(punct))));
            let text: String = reply
                .effects
                .iter()
                .filter_map(|effect| match effect {
                    EngineEffect::Commit { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(!text.is_empty(), "{punct:?} did not commit a candidate");
            assert!(text.ends_with(full), "{punct:?} committed {text:?}");
        }
    }

    #[test]
    fn named_punctuation_is_appended_to_literal_url() {
        let mut engine = Engine::with_builtin_dicts(flypy_config());
        type_chars(&mut engine, "www.baidu.com");
        for key in [
            NamedKey::Slash,
            NamedKey::Minus,
            NamedKey::Equal,
            NamedKey::Slash,
        ] {
            let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(key))));
            assert!(reply.effects.is_empty(), "key {key:?} caused {reply:?}");
        }
        type_chars(&mut engine, "a=1");
        assert_eq!(engine.snapshot().input_code, "www.baidu.com/-=/a=1");
    }

    #[test]
    fn literal_url_supports_backspace_and_escape() {
        let mut engine = Engine::with_builtin_dicts(flypy_config());
        type_chars(&mut engine, "www.baidu.com");
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::BackSpace,
        ))));
        assert_eq!(reply.snapshot.input_code, "www.baidu.co");
        assert!(reply.effects.is_empty());
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::Escape,
        ))));
        assert!(reply.effects.is_empty());
        assert!(!reply.snapshot.composing);
        assert!(reply.snapshot.input_code.is_empty());
    }

    #[test]
    fn space_commits_no_candidate_raw_input_without_trailing_space() {
        let mut engine = Engine::with_builtin_dicts(Config::default());
        let effects = type_chars(&mut engine, "asdfghjkl");
        assert!(effects.is_empty());
        let snapshot = engine.snapshot();
        assert!(snapshot.composing);
        assert!(snapshot.candidates.is_empty());
        assert_eq!(snapshot.input_code, "asdfghjkl");

        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::Space,
        ))));
        assert_eq!(
            reply.effects,
            vec![EngineEffect::Commit {
                text: "asdfghjkl".into(),
                source: CommitSource::RawInput,
            }]
        );
        assert!(!reply.snapshot.composing);
    }

    #[test]
    fn literal_url_appends_keypad_digits_until_commit() {
        let mut engine = Engine::with_builtin_dicts(flypy_config());
        type_chars(&mut engine, "www.example.com");
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::KP1,
        ))));
        assert!(reply.effects.is_empty());
        assert_eq!(reply.snapshot.input_code, "www.example.com1");
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
            NamedKey::Return,
        ))));
        assert_eq!(
            reply.effects,
            vec![EngineEffect::Commit {
                text: "www.example.com1".into(),
                source: CommitSource::RawInput,
            }]
        );
    }
}
