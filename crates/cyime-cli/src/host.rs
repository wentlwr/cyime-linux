//! `EngineHost`: in-process owner of the engine, config, models, backups and speech
//! worker. Implements the control-plane `ControlHandler` trait so the same object can be
//! served over the Unix socket by the daemon.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use cyime_backup::{BackupManager, ConflictMode};
use cyime_config::ConfigStore;
use cyime_core::Engine;
use cyime_ipc::ControlHandler;
#[cfg(feature = "sherpa")]
use cyime_media_speech::SherpaBackend;
use cyime_media_speech::{AsrBackend, BackendError, FixtureBackend, SessionConfig, SpeechWorker};
use cyime_models::{
    HttpDownloader, LocalFileDownloader, ModelCatalog, ModelCategory, ModelManager,
};
use cyime_protocol::speech::{encode_pcm, SpeechModelConfig};
use cyime_protocol::*;
use serde_json::Value;

/// Candidate directories that may contain both `catalog.json` and bundled model
/// directories. The directory belonging to the running executable's prefix wins over
/// any system-wide or user-level catalog so a `~/.local` (or `/usr/local`) install is
/// not shadowed by an older `/usr/share/cyime/models`.
pub fn model_resource_roots(paths: &XdgPaths) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if !roots.contains(&p) {
            roots.push(p);
        }
    };
    if let Ok(p) = std::env::var("CYIME_MODEL_CATALOG") {
        if !p.is_empty() {
            if let Some(parent) = Path::new(&p).parent() {
                push(parent.to_path_buf());
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            push(dir.join("../share/cyime/models"));
            if option_env!("CYIME_PACKAGED").is_none() {
                for up in ["../../data/models", "../../../data/models", "../../../../data/models"] {
                    push(dir.join(up));
                }
            }
        }
    }
    if option_env!("CYIME_PACKAGED").is_none() {
        push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/models"));
        push(PathBuf::from("data/models"));
    }
    push(paths.system_models_dir());
    push(paths.models_dir());
    roots
}

fn resolve_model_catalog_path(paths: &XdgPaths) -> Result<(PathBuf, ModelCatalog), String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("CYIME_MODEL_CATALOG") {
        if !p.is_empty() {
            candidates.push(PathBuf::from(p));
        }
    }
    for root in model_resource_roots(paths) {
        candidates.push(root.join("catalog.json"));
    }
    let mut last_err = String::new();
    let mut seen = HashSet::new();
    for c in candidates {
        if !seen.insert(c.clone()) {
            continue;
        }
        if c.is_file() {
            match ModelCatalog::load(&c) {
                Ok(cat) => return Ok((c, cat)),
                Err(e) => last_err = format!("{}: {e}", c.display()),
            }
        }
    }
    if last_err.is_empty() {
        Err("model catalog not found (looked for data/models/catalog.json)".into())
    } else {
        Err(last_err)
    }
}

/// Resolve the model catalog from env, the running installation's data dir, or the repo.
pub fn resolve_model_catalog(paths: &XdgPaths) -> Result<ModelCatalog, String> {
    resolve_model_catalog_path(paths).map(|(_, cat)| cat)
}

/// Build a `ModelManager` for the given paths; `offline` disables downloading.
pub fn build_model_manager(paths: &XdgPaths, offline: bool) -> Result<ModelManager, String> {
    let (catalog_path, catalog) = resolve_model_catalog_path(paths)?;
    let downloader: Box<dyn cyime_models::Downloader> = if offline {
        Box::new(LocalFileDownloader::new())
    } else {
        Box::new(HttpDownloader::new())
    };
    let mut manager = ModelManager::new(paths.clone(), catalog, downloader, offline);
    if let Some(parent) = catalog_path.parent() {
        manager = manager.with_resource_root(parent.to_path_buf());
    }
    Ok(manager)
}

/// Speech backend selected by the host: real sherpa-onnx when available, or the
/// deterministic fixture used by tests and `CYIME_FIXTURE_TEXT`.
pub(crate) enum HostSpeechBackend {
    Fixture(FixtureBackend),
    #[cfg(feature = "sherpa")]
    Sherpa(SherpaBackend),
}

impl AsrBackend for HostSpeechBackend {
    fn name(&self) -> &str {
        match self {
            HostSpeechBackend::Fixture(b) => b.name(),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.name(),
        }
    }

    fn load(&mut self, config: &SpeechModelConfig) -> Result<(), BackendError> {
        match self {
            HostSpeechBackend::Fixture(b) => b.load(config),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.load(config),
        }
    }

    fn unload(&mut self) {
        match self {
            HostSpeechBackend::Fixture(b) => b.unload(),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.unload(),
        }
    }

    fn begin_session(&mut self, config: &SessionConfig) -> Result<(), BackendError> {
        match self {
            HostSpeechBackend::Fixture(b) => b.begin_session(config),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.begin_session(config),
        }
    }

    fn feed(&mut self, session_id: u64, samples: &[i16]) -> Result<(), BackendError> {
        match self {
            HostSpeechBackend::Fixture(b) => b.feed(session_id, samples),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.feed(session_id, samples),
        }
    }

    fn partial(&mut self, session_id: u64) -> Option<String> {
        match self {
            HostSpeechBackend::Fixture(b) => b.partial(session_id),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.partial(session_id),
        }
    }

    fn finish(&mut self, session_id: u64) -> Result<String, BackendError> {
        match self {
            HostSpeechBackend::Fixture(b) => b.finish(session_id),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.finish(session_id),
        }
    }

    fn cancel(&mut self, session_id: u64) {
        match self {
            HostSpeechBackend::Fixture(b) => b.cancel(session_id),
            #[cfg(feature = "sherpa")]
            HostSpeechBackend::Sherpa(b) => b.cancel(session_id),
        }
    }
}

/// Select the speech backend for this process (sherpa by default when compiled in).
pub(crate) fn select_speech_backend(
    force_fixture: bool,
    fixture_text: Option<&str>,
) -> HostSpeechBackend {
    let fixture_selected = force_fixture
        || fixture_text.is_some()
        || std::env::var("CYIME_SPEECH_BACKEND")
            .map(|v| v.eq_ignore_ascii_case("fixture"))
            .unwrap_or(false);
    let fixture = || match fixture_text {
        Some(t) => HostSpeechBackend::Fixture(FixtureBackend::new().with_reply(t.to_string())),
        None => HostSpeechBackend::Fixture(FixtureBackend::new()),
    };
    if fixture_selected {
        return fixture();
    }
    #[cfg(feature = "sherpa")]
    {
        HostSpeechBackend::Sherpa(SherpaBackend::new())
    }
    #[cfg(not(feature = "sherpa"))]
    {
        fixture()
    }
}

/// Directory of the speech model bundled with the CyIME installation, if any.
fn bundled_speech_model_dir(paths: &XdgPaths) -> Option<PathBuf> {
    let catalog = resolve_model_catalog(paths).ok()?;
    let roots = model_resource_roots(paths);
    for entry in &catalog.models {
        if !entry.bundled || entry.category != ModelCategory::Speech {
            continue;
        }
        for root in &roots {
            let dir = root.join(&entry.id).join(&entry.version);
            let complete = entry.files.iter().all(|f| dir.join(f).is_file());
            if dir.is_dir() && complete && speech_dir_has_model(&dir) {
                return Some(dir);
            }
        }
    }
    None
}

/// Resolve the configured speech model directory, falling back to the bundled
/// model and then to installed user models.
pub(crate) fn resolve_speech_model_dir(paths: &XdgPaths, cfg: &SpeechConfig) -> Option<PathBuf> {
    if !cfg.model_dir.trim().is_empty() {
        let configured = cyime_protocol::expand_tilde(&cfg.model_dir);
        if let Some(found) = find_speech_model_in(&configured) {
            return Some(found);
        }
    }
    if let Some(found) = bundled_speech_model_dir(paths) {
        return Some(found);
    }
    let models_dir = paths.models_dir();
    if let Some(found) = find_speech_model_in(&models_dir) {
        return Some(found);
    }
    if let Ok(entries) = std::fs::read_dir(&models_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && speech_dir_has_model(&path.join("speech")) {
                return Some(path.join("speech"));
            }
        }
    }
    None
}

fn has_transducer_files(dir: &Path) -> bool {
    if !dir.join("tokens.txt").is_file() {
        return false;
    }
    let has_prefix = |prefix: &str| {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries.flatten().any(|entry| {
                    let path = entry.path();
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        return false;
                    };
                    path.is_file() && name.starts_with(prefix) && name.ends_with(".onnx")
                })
            })
            .unwrap_or(false)
    };
    has_prefix("encoder") && has_prefix("decoder") && has_prefix("joiner")
}

/// Whether `dir` contains a usable sherpa-onnx model layout.
fn speech_dir_has_model(dir: &Path) -> bool {
    let has_pairs = |base: &Path| -> bool {
        (base.join("model.onnx").is_file() || base.join("model.int8.onnx").is_file())
            && base.join("tokens.txt").is_file()
    };
    has_pairs(dir)
        || has_pairs(&dir.join("sensevoice"))
        || has_pairs(&dir.join("paraformer"))
        || has_transducer_files(dir)
        || has_transducer_files(&dir.join("transducer"))
        || has_transducer_files(&dir.join("zipformer"))
}

fn find_speech_model_in(base: &Path) -> Option<PathBuf> {
    if speech_dir_has_model(base) {
        return Some(base.to_path_buf());
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(base) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if speech_dir_has_model(&path) {
                candidates.push(path);
                continue;
            }
            if let Ok(versions) = std::fs::read_dir(&path) {
                for v in versions.flatten() {
                    let vp = v.path();
                    if vp.is_dir() && speech_dir_has_model(&vp) {
                        candidates.push(vp);
                    }
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

type Worker = SpeechWorker<HostSpeechBackend>;
type LoadJob = (SpeechModelConfig, mpsc::Sender<Worker>);

/// One loader per host. Drop the previous reply channel on cancellation or
/// reconfiguration, so a late model can never become the current recognizer.
#[derive(Default)]
struct ModelLoader {
    jobs: Option<mpsc::Sender<LoadJob>>,
    pending: Option<mpsc::Receiver<Worker>>,
}

impl ModelLoader {
    fn load(&mut self, config: SpeechModelConfig) {
        let jobs = self.jobs.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<LoadJob>();
            std::thread::spawn(move || {
                while let Ok(mut job) = rx.recv() {
                    // Coalesce rapid model changes while a load was in flight.
                    for newer in rx.try_iter() {
                        job = newer;
                    }
                    let (cfg, reply) = job;
                    let mut worker = SpeechWorker::new(select_speech_backend(false, None));
                    worker.handle(SpeechRequest::LoadModel(cfg));
                    let _ = reply.send(worker);
                }
            });
            tx
        });
        let (tx, rx) = mpsc::channel();
        let _ = jobs.send((config, tx));
        self.pending = Some(rx);
    }
}

/// Process-local control handler.
pub struct EngineHost {
    paths: XdgPaths,
    config_store: ConfigStore,
    engine: Engine,
    backup: BackupManager,
    speech: Worker,
    loader: ModelLoader,
    next_session: u64,
    active_sessions: HashSet<u64>,
    session_events: HashMap<u64, Vec<SpeechEvent>>,
    started: Instant,
    shutdown: Arc<AtomicBool>,
    offline: bool,
}

impl EngineHost {
    pub fn new(paths: XdgPaths, offline: bool) -> Self {
        Self::build(paths, offline, false)
    }

    /// Construct a host whose speech worker always uses the deterministic fixture backend.
    pub fn new_fixture_speech(paths: XdgPaths, offline: bool) -> Self {
        Self::build(paths, offline, true)
    }

    fn build(paths: XdgPaths, offline: bool, force_fixture: bool) -> Self {
        let _ = paths.ensure_dirs();
        let config_store = ConfigStore::new(paths.clone());
        let config = config_store.load();
        if config_store.needs_save() {
            if let Err(e) = config_store.save(&config) {
                eprintln!("warning: failed to persist migrated config: {e}");
            }
        }
        let engine = Engine::with_paths(config, &paths);
        let backup = BackupManager::new(paths.clone());
        let fixture_text = std::env::var("CYIME_FIXTURE_TEXT")
            .ok()
            .filter(|t| !t.is_empty());
        let backend = select_speech_backend(force_fixture, fixture_text.as_deref());
        Self {
            paths,
            config_store,
            engine,
            backup,
            speech: SpeechWorker::new(backend),
            loader: ModelLoader::default(),
            next_session: 1,
            active_sessions: HashSet::new(),
            session_events: HashMap::new(),
            started: Instant::now(),
            shutdown: Arc::new(AtomicBool::new(false)),
            offline,
        }
    }

    pub fn paths(&self) -> &XdgPaths {
        &self.paths
    }

    pub fn offline(&self) -> bool {
        self.offline
    }

    pub fn shutdown_flag(&self) -> Arc<AtomicBool> {
        self.shutdown.clone()
    }

    pub fn uptime_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn rime_ready(&self) -> bool {
        self.engine.snapshot().rime_ready
    }

    fn speech_model_present(&self) -> bool {
        resolve_speech_model_dir(&self.paths, &self.engine.config().speech).is_some()
    }

    /// Never perform native model loading while holding the IPC handler lock.
    pub fn prewarm_speech(&mut self) {
        let cfg = &self.engine.config().speech;
        if !cfg.enabled || self.speech.model_loaded() || self.loader.pending.is_some() {
            return;
        }
        let model = SpeechModelConfig {
            model_dir: resolve_speech_model_dir(&self.paths, cfg)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| cfg.model_dir.clone()),
            language: cfg.language.clone(),
            punctuation: cfg.punctuation,
            vad: cfg.vad,
        };
        if matches!(self.speech.backend(), HostSpeechBackend::Fixture(_)) {
            self.speech.handle(SpeechRequest::LoadModel(model));
        } else {
            self.loader.load(model);
        }
    }

    fn ensure_speech_ready(&mut self) -> Result<(), ControlResponse> {
        self.prewarm_speech();
        if let Some(rx) = self.loader.pending.take() {
            match rx.try_recv() {
                Ok(worker) => self.speech = worker,
                Err(mpsc::TryRecvError::Empty) => {
                    self.loader.pending = Some(rx);
                    return Err(Self::err(ControlStatus::Busy, "speech_model_loading"));
                }
                Err(mpsc::TryRecvError::Disconnected) => self.loader.jobs = None,
            }
        }
        if !self.speech.model_loaded() {
            return Err(Self::err(
                ControlStatus::InternalError,
                "speech_model_load_failed",
            ));
        }
        Ok(())
    }

    fn sync_speech(&mut self, previous: &SpeechConfig) {
        let cfg = &self.engine.config().speech;
        if previous == cfg {
            return;
        }
        let reload = !cfg.enabled
            || cfg.model_dir != previous.model_dir
            || cfg.language != previous.language
            || cfg.punctuation != previous.punctuation
            || cfg.vad != previous.vad;
        if let Some(session_id) = self.speech.active_session_id() {
            let events = self.speech.handle(SpeechRequest::Cancel { session_id });
            self.session_events.insert(session_id, events);
            self.active_sessions.remove(&session_id);
        }
        if reload {
            self.loader.pending = None;
            if self.speech.model_loaded() {
                self.speech.handle(SpeechRequest::UnloadModel);
            }
        }
        self.prewarm_speech();
    }

    fn apply_config(&mut self, config: Config, save: bool) -> ControlResponse {
        let previous = self.engine.config().clone();
        if let Err(e) = Self::update_engine(&mut self.engine, &config) {
            return Self::err(ControlStatus::InvalidRequest, e.to_string());
        }
        if save {
            if let Err(e) = self.config_store.save(&config) {
                self.engine.update_config(previous);
                return Self::err(ControlStatus::InternalError, format!("save config: {e}"));
            }
        }
        self.sync_speech(&previous.speech);
        Self::ok(ControlSuccess::Config(config))
    }

    fn update_engine(
        engine: &mut Engine,
        config: &Config,
    ) -> Result<(), cyime_config::ConfigError> {
        config
            .validate()
            .map_err(cyime_config::ConfigError::Validation)?;
        if !engine.update_config(config.clone()).accepted {
            return Err(cyime_config::ConfigError::Validation(
                "engine rejected configuration".into(),
            ));
        }
        Ok(())
    }

    fn capability_report(&self) -> CapabilityReport {
        let mut report = CapabilityReport::default();
        report.input_scope = vec![
            "physical_keyboard".into(),
            "26key_full_pinyin".into(),
            "26key_double_pinyin".into(),
        ];
        report.schemas = self.engine.schemas();
        report.excluded_features = vec![
            "t9".into(),                  // audit-allow: excluded feature report
            "glide".into(),               // audit-allow: excluded feature report
            "ocr".into(),                 // audit-allow: excluded feature report
            "handwriting".into(),         // audit-allow: excluded feature report
            "speaker_diarization".into(), // audit-allow: excluded feature report
            "caption".into(),             // audit-allow: excluded feature report
            "soft_keyboard".into(),       // audit-allow: excluded feature report
            "cloud_sync".into(),          // audit-allow: excluded feature report
            "sms_verification".into(),    // audit-allow: excluded feature report
        ];
        report.rime_ready = self.rime_ready();
        report.speech_ready = self.speech_model_present();
        let assistant = &self.engine.config().assistant;
        report.assistant_ready = assistant.enabled;
        report
    }

    /// Append new events to a session queue and return everything not yet delivered.
    fn queue_speech_events(&mut self, session_id: u64, events: Vec<SpeechEvent>) {
        const MAX_QUEUED_EVENTS: usize = 1024;
        if events.is_empty() {
            return;
        }
        let entry = self.session_events.entry(session_id).or_default();
        entry.extend(events);
        if entry.len() > MAX_QUEUED_EVENTS {
            let excess = entry.len() - MAX_QUEUED_EVENTS;
            entry.drain(..excess);
        }
    }

    fn take_speech_events(
        &mut self,
        session_id: u64,
        events: Vec<SpeechEvent>,
    ) -> Vec<SpeechEvent> {
        let mut out = self.session_events.remove(&session_id).unwrap_or_default();
        out.extend(events);
        let finished = out.iter().any(|e| match e {
            SpeechEvent::SessionState { state, .. } => matches!(
                state,
                SpeechSessionState::Finished
                    | SpeechSessionState::Cancelled
                    | SpeechSessionState::Failed
            ),
            SpeechEvent::Error { .. } => false,
            _ => false,
        });
        if finished {
            self.active_sessions.remove(&session_id);
        }
        out
    }

    fn ok(payload: ControlSuccess) -> ControlResponse {
        ControlResponse::ok(payload)
    }

    fn err(code: ControlStatus, message: impl Into<String>) -> ControlResponse {
        ControlResponse::err(code, message)
    }
}

impl ControlHandler for EngineHost {
    fn handle(&mut self, request: ControlRequest) -> ControlResponse {
        match request {
            ControlRequest::Ping => Self::ok(ControlSuccess::Pong {
                version: env!("CARGO_PKG_VERSION").to_string(),
                protocol_version: PROTOCOL_VERSION,
                rime_ready: self.rime_ready(),
                uptime_ms: self.uptime_ms(),
            }),
            ControlRequest::GetCapabilities => {
                Self::ok(ControlSuccess::Capabilities(self.capability_report()))
            }
            ControlRequest::GetConfig => {
                Self::ok(ControlSuccess::Config(self.engine.config().clone()))
            }
            ControlRequest::SetConfig { config } => self.apply_config(config, true),
            ControlRequest::PatchConfig { patch } => {
                let map: BTreeMap<String, Value> = match serde_json::from_value(patch) {
                    Ok(m) => m,
                    Err(e) => {
                        return Self::err(
                            ControlStatus::InvalidRequest,
                            format!("patch must be an object of path -> value: {e}"),
                        )
                    }
                };
                let previous = self.engine.config().clone();
                match self
                    .config_store
                    .patch_checked(&map, |next| Self::update_engine(&mut self.engine, next))
                {
                    Ok(config) => {
                        self.sync_speech(&previous.speech);
                        Self::ok(ControlSuccess::Config(config))
                    }
                    Err(e) => {
                        if self.engine.config() != &previous {
                            self.engine.update_config(previous);
                        }
                        Self::err(ControlStatus::InvalidRequest, e.to_string())
                    }
                }
            }
            ControlRequest::ListSchemas => {
                let snapshot = self.engine.snapshot();
                Self::ok(ControlSuccess::Schemas {
                    active: snapshot.schema_id,
                    schemas: self.engine.schemas(),
                })
            }
            ControlRequest::SetSchema { schema } => {
                let previous = self.engine.snapshot().schema_id;
                match self.engine.set_schema(&schema) {
                    Ok(reply) => {
                        let active = reply.snapshot.schema_id.clone();
                        let config = self.engine.config().clone();
                        if let Err(e) = self.config_store.save(&config) {
                            if active != previous {
                                let _ = self.engine.set_schema(&previous);
                            }
                            return Self::err(
                                ControlStatus::InternalError,
                                format!("save config: {e}"),
                            );
                        }
                        Self::ok(ControlSuccess::Schemas {
                            active,
                            schemas: self.engine.schemas(),
                        })
                    }
                    Err(e) => Self::err(ControlStatus::NotFound, format!("schema `{schema}`: {e}")),
                }
            }
            ControlRequest::GetStats => {
                let mut stats = self.engine.stats();
                stats.uptime_ms = self.uptime_ms();
                Self::ok(ControlSuccess::Stats(stats))
            }
            ControlRequest::GetSnapshot => {
                Self::ok(ControlSuccess::Snapshot(self.engine.snapshot()))
            }
            ControlRequest::SendCommand { envelope } => {
                let reply = self.engine.apply(envelope);
                Self::ok(ControlSuccess::Reply(reply))
            }
            ControlRequest::Deactivate => {
                let reply = self.engine.command(UiCommand::Deactivate);
                Self::ok(ControlSuccess::Reply(reply))
            }
            ControlRequest::ReloadConfig => {
                let config = self.config_store.load();
                self.apply_config(config, false)
            }
            ControlRequest::BackupCreate { scope, dest } => {
                let path = dest.filter(|d| !d.is_empty()).map(PathBuf::from);
                let scope = if scope == BackupScope::All {
                    None
                } else {
                    Some(scope)
                };
                match self.backup.create(false, scope, path) {
                    Ok(report) => Self::ok(ControlSuccess::Backup(report)),
                    Err(e) => Self::err(ControlStatus::InternalError, e.to_string()),
                }
            }
            ControlRequest::BackupVerify { path } => {
                match self.backup.verify(std::path::Path::new(&path)) {
                    Ok(report) => Self::ok(ControlSuccess::Verify(report)),
                    Err(e) => Self::err(ControlStatus::InvalidRequest, e.to_string()),
                }
            }
            ControlRequest::BackupRestore { path, dry_run } => {
                match self
                    .backup
                    .restore(std::path::Path::new(&path), dry_run, ConflictMode::Merge)
                {
                    Ok(report) => {
                        if !dry_run {
                            let config = self.config_store.load();
                            if let err @ ControlResponse::Err(_) = self.apply_config(config, false)
                            {
                                return err;
                            }
                        }
                        Self::ok(ControlSuccess::Restore(report))
                    }
                    Err(e) => Self::err(ControlStatus::InvalidRequest, e.to_string()),
                }
            }
            ControlRequest::DictationStart { mode, language } => {
                let cfg = self.engine.config().speech.clone();
                if !cfg.enabled {
                    return Self::err(ControlStatus::Unsupported, "speech_disabled");
                }
                if let Err(err) = self.ensure_speech_ready() {
                    return err;
                }
                const MAX_TRACKED_SESSIONS: usize = 64;
                if self.session_events.len() >= MAX_TRACKED_SESSIONS {
                    let active = &self.active_sessions;
                    let mut stale: Vec<u64> = self
                        .session_events
                        .keys()
                        .filter(|id| !active.contains(id))
                        .copied()
                        .collect();
                    stale.sort_unstable();
                    let excess = self.session_events.len() - (MAX_TRACKED_SESSIONS - 1);
                    for id in stale.into_iter().take(excess) {
                        self.session_events.remove(&id);
                    }
                }
                if let Some(previous) = self.speech.active_session_id() {
                    let events = self.speech.handle(SpeechRequest::Cancel {
                        session_id: previous,
                    });
                    self.queue_speech_events(previous, events);
                    self.active_sessions.remove(&previous);
                }
                let session_id = self.next_session;
                self.next_session += 1;
                let sample_rate = cfg.sample_rate;
                let channels = cfg.channels;
                self.speech
                    .set_dictation_options(cfg.max_seconds, cfg.partial_results);
                let events = self.speech.handle(SpeechRequest::StartSession {
                    session_id,
                    mode,
                    sample_rate,
                    channels,
                    language: language.unwrap_or(cfg.language),
                });
                if self.speech.active_session_id() != Some(session_id) {
                    let code = events
                        .iter()
                        .find_map(|event| match event {
                            SpeechEvent::Error { code, .. } => Some(code.as_str()),
                            _ => None,
                        })
                        .unwrap_or("speech_start_failed");
                    return Self::err(ControlStatus::InternalError, code);
                }
                self.active_sessions.insert(session_id);
                // Start events stay queued for the first poll/chunk.
                self.queue_speech_events(session_id, events);
                Self::ok(ControlSuccess::DictationStarted(DictationStartResult {
                    max_seconds: cfg.max_seconds,
                    session_id,
                    sample_rate,
                    channels,
                }))
            }
            ControlRequest::DictationChunk {
                session_id,
                pcm_s16le_b64,
            } => {
                let events = self.speech.handle(SpeechRequest::Audio {
                    session_id,
                    pcm_s16le_b64,
                });
                let all = self.take_speech_events(session_id, events);
                Self::ok(ControlSuccess::DictationEvents { events: all })
            }
            ControlRequest::DictationStop { session_id } => {
                let events = self.speech.handle(SpeechRequest::Stop { session_id });
                let finished = events.iter().any(|e| match e {
                    SpeechEvent::SessionState { state, .. } => matches!(
                        state,
                        SpeechSessionState::Finished
                            | SpeechSessionState::Cancelled
                            | SpeechSessionState::Failed
                    ),
                    _ => false,
                });
                self.queue_speech_events(session_id, events);
                if finished {
                    self.active_sessions.remove(&session_id);
                }
                // Final events stay queued for DictationPoll so a lost stop reply cannot drop the result.
                Self::ok(ControlSuccess::DictationEvents { events: Vec::new() })
            }
            ControlRequest::DictationCancel { session_id } => {
                let events = self.speech.handle(SpeechRequest::Cancel { session_id });
                self.active_sessions.remove(&session_id);
                let all = self.take_speech_events(session_id, events);
                Self::ok(ControlSuccess::DictationEvents { events: all })
            }
            ControlRequest::DictationPoll { session_id } => {
                let events = self.session_events.remove(&session_id).unwrap_or_default();
                Self::ok(ControlSuccess::DictationEvents { events })
            }
            ControlRequest::Shutdown => {
                self.shutdown.store(true, Ordering::SeqCst);
                Self::ok(ControlSuccess::Ack)
            }
        }
    }
}

/// Encode one second of silence as base64 PCM chunks for fixture dictation.
pub fn silence_pcm(seconds: f32, sample_rate: u32) -> String {
    let n = (seconds.max(0.0) * sample_rate as f32) as usize;
    encode_pcm(&vec![0i16; n])
}
