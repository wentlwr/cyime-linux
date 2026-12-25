//! Deterministic sentence rescorer (`NativeRescorer`), the Rust-side
//! implementation of `cyime_core::SentenceRescorer`.
//!
//! It works only for 26-key full pinyin and double pinyin schemas (T9 layout
//! rescorers were removed in the Linux port). Two optional model files in the
//! models directory are used:
//!
//! * `t9_ngram.lm` - CyIME trigram model (CYT9NGR2 / CYT9NGR3), scored with
//!   the portable `NgramModel` (`ln P(text)`).
//! * `t9_rerank.vocab` - plain-text `word [weight]` lines (`#` comments),
//!   defaulting weight to `-rank`.
//!
//! Without any loadable model the rescorer is a deterministic no-op that keeps
//! candidate order unchanged.

use std::collections::HashMap;
use std::path::Path;

use crate::SentenceRescorer;
use cyime_protocol::Candidate;

use crate::ngram::NgramModel;

pub const NGRAM_MODEL_FILE: &str = "t9_ngram.lm";
pub const VOCAB_FILE: &str = "t9_rerank.vocab";

#[derive(Clone, Debug, Default)]
pub struct NativeRescorer {
    ngram: Option<NgramModel>,
    vocab: HashMap<String, f64>,
    vocab_loaded: bool,
    vocab_baseline: f64,
    sentence_start: bool,
}

impl NativeRescorer {
    /// Build from `<models_dir>/t9_ngram.lm` and `<models_dir>/t9_rerank.vocab`.
    /// Missing or invalid files are ignored; with neither the rescorer is a no-op.
    pub fn new(models_dir: impl AsRef<Path>) -> Self {
        let dir = models_dir.as_ref();
        let mut rescorer = Self::default();
        let ngram_path = dir.join(NGRAM_MODEL_FILE);
        if ngram_path.is_file() {
            rescorer.ngram = NgramModel::open(&ngram_path);
        }
        let vocab_path = dir.join(VOCAB_FILE);
        if vocab_path.is_file() {
            rescorer.load_vocab_file(&vocab_path);
        }
        rescorer
    }

    pub fn from_files(ngram: Option<&Path>, vocab: Option<&Path>) -> Self {
        let mut rescorer = Self::default();
        if let Some(path) = ngram {
            rescorer.ngram = NgramModel::open(path);
        }
        if let Some(path) = vocab {
            rescorer.load_vocab_file(path);
        }
        rescorer
    }

    pub fn with_ngram_model(ngram: NgramModel) -> Self {
        Self {
            ngram: Some(ngram),
            ..Self::default()
        }
    }

    pub fn with_vocab(mut self, vocab: HashMap<String, f64>) -> Self {
        self.set_vocab(vocab);
        self
    }

    pub fn with_vocab_file(path: &Path) -> Self {
        let mut rescorer = Self::default();
        rescorer.load_vocab_file(path);
        rescorer
    }

    pub fn with_sentence_start(mut self, enabled: bool) -> Self {
        self.sentence_start = enabled;
        self
    }

    pub fn load_vocab_file(&mut self, path: &Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let vocab = parse_vocab(&text);
        self.set_vocab(vocab);
    }

    pub fn set_vocab(&mut self, vocab: HashMap<String, f64>) {
        self.vocab_baseline = if vocab.is_empty() {
            0.0
        } else {
            vocab
                .values()
                .fold(f64::INFINITY, |lowest, &weight| lowest.min(weight))
                - 1.0
        };
        self.vocab = vocab;
        self.vocab_loaded = !self.vocab.is_empty();
    }

    pub fn set_sentence_start(&mut self, enabled: bool) {
        self.sentence_start = enabled;
    }

    pub fn sentence_start(&self) -> bool {
        self.sentence_start
    }

    pub fn is_active(&self) -> bool {
        self.ngram.is_some() || self.vocab_loaded
    }

    pub fn has_ngram_model(&self) -> bool {
        self.ngram.is_some()
    }

    pub fn has_vocab(&self) -> bool {
        self.vocab_loaded
    }

    pub fn vocab_len(&self) -> usize {
        self.vocab.len()
    }

    /// Score one candidate text; `None` when no model is active and
    /// `-inf`/non-finite values propagate for unknown-only n-gram inputs.
    pub fn score_text(&self, text: &str) -> Option<f64> {
        let vocab_score = if self.vocab_loaded {
            Some(self.vocab.get(text).copied().unwrap_or(self.vocab_baseline))
        } else {
            None
        };
        let ngram_score = self
            .ngram
            .as_ref()
            .map(|model| model.text_log_prob(text, self.sentence_start));
        match (ngram_score, vocab_score) {
            (Some(ngram), Some(vocab)) => Some(if ngram.is_finite() {
                ngram + vocab
            } else {
                ngram
            }),
            (Some(ngram), None) => Some(ngram),
            (None, Some(vocab)) => Some(vocab),
            (None, None) => None,
        }
    }

    fn schema_supported(schema: &str) -> bool {
        let lowered = schema.to_ascii_lowercase();
        !lowered.starts_with("t9") && !lowered.contains("bopomofo") && !lowered.contains("zhuyin")
    }

    /// Reorder candidates by descending score with stable ties; preserves every
    /// `Candidate` field (including `engine_index`).
    pub fn rescore_candidates(&self, input: &str, schema: &str, candidates: &mut Vec<Candidate>) {
        if !self.is_active()
            || candidates.len() < 2
            || input.is_empty()
            || !Self::schema_supported(schema)
        {
            return;
        }
        let scored: Vec<(usize, f64)> = candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| {
                (
                    index,
                    self.score_text(&candidate.text)
                        .unwrap_or(f64::NEG_INFINITY),
                )
            })
            .collect();
        if scored.iter().all(|(_, score)| !score.is_finite()) {
            return;
        }
        let mut order = scored.clone();
        order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if order
            .iter()
            .map(|(index, _)| *index)
            .eq(0..candidates.len())
        {
            return;
        }
        let reordered: Vec<Candidate> = order
            .into_iter()
            .map(|(index, _)| candidates[index].clone())
            .collect();
        *candidates = reordered;
    }
}

/// Parse `word [weight]` lines; weight defaults to `-rank`; `#` starts a comment line.
pub fn parse_vocab(text: &str) -> HashMap<String, f64> {
    let mut vocab = HashMap::new();
    let mut rank = 0usize;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(word) = fields.next() else {
            continue;
        };
        let weight = fields
            .next()
            .and_then(|token| token.parse::<f64>().ok())
            .filter(|weight| weight.is_finite())
            .unwrap_or(-(rank as f64));
        vocab.insert(word.to_string(), weight);
        rank += 1;
    }
    vocab
}

impl SentenceRescorer for NativeRescorer {
    fn rescore(&mut self, input: &str, schema: &str, candidates: &mut Vec<Candidate>) {
        self.rescore_candidates(input, schema, candidates);
    }
}

// A single managed model serves all Fcitx input contexts. Re-check its generation
// at a composition boundary, never between candidate display and selection.
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

impl SentenceRescorer for Arc<NativeRescorer> {
    fn rescore(&mut self, input: &str, schema: &str, candidates: &mut Vec<Candidate>) {
        self.rescore_candidates(input, schema, candidates);
    }
}

type Stamp = Option<(u64, i64, i64)>;
fn stamp(path: &Path) -> Stamp {
    let m = path.symlink_metadata().ok()?;
    m.is_file().then(|| (m.ino(), m.ctime(), m.ctime_nsec()))
}

struct CachedModel {
    state: PathBuf,
    generation: Stamp,
    dir: PathBuf,
    files: [Stamp; 2],
    model: Option<Arc<NativeRescorer>>,
}

fn current_dir(root: &Path, state: &Path) -> Option<PathBuf> {
    const ID: &str = "sentence-rescore-26key";
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(state).ok()?).ok()?;
    let version = data["models"][ID]["current"].as_str()?;
    if Path::new(version).file_name()?.to_str()? != version {
        return None;
    }
    Some(root.join(ID).join(version))
}

pub(crate) fn installed(paths: &cyime_protocol::XdgPaths) -> Option<Box<dyn SentenceRescorer>> {
    static CACHE: Mutex<Option<CachedModel>> = Mutex::new(None);
    let root = paths.models_dir();
    let state = root.join("installed.json");
    let generation = stamp(&state);
    let mut cache = CACHE.lock().ok()?;
    let dir = match cache.as_ref() {
        Some(cached) if cached.state == state && cached.generation == generation => {
            cached.dir.clone()
        }
        _ => current_dir(&root, &state).unwrap_or(root),
    };
    let files = [
        stamp(&dir.join(NGRAM_MODEL_FILE)),
        stamp(&dir.join(VOCAB_FILE)),
    ];
    if !cache.as_ref().is_some_and(|cached| {
        cached.state == state
            && cached.generation == generation
            && cached.dir == dir
            && cached.files == files
    }) {
        let model = NativeRescorer::new(&dir);
        let model = model.is_active().then(|| Arc::new(model));
        *cache = Some(CachedModel {
            state,
            generation,
            dir,
            files,
            model,
        });
    }
    Some(Box::new(cache.as_ref()?.model.clone()?))
}
