# CyIME Linux — Architecture & Inter-Crate Contract

This document is the binding contract between workspace crates. Implementers must keep the
signatures below (additive changes are fine, breaking changes require updating every dependent).

Scope contract (v3.2): physical-keyboard desktop IME on
Fcitx5 + Qt6/QML UI + Rust core. 26-key full pinyin and double pinyin (incl. Xiaohe/flypy) are
P0; sentence rescore (`t9_rerank.onnx` + `t9_rerank.vocab` + `t9_ngram.lm`, legacy prefix) applies
ONLY to those two schema families via `cyime_protocol::schema_allows_sentence_rescore`.
Everything mobile-only (T9 layouts, glide, soft keyboard, OCR, handwriting, caption/speaker, SMS
codes, cross-device sync, elder preset, volume/gamepad) is deleted, not feature-flagged.

## Crate dependency DAG

```
cyime-protocol            (DTOs, already implemented)
cyime-config      -> cyime-protocol
cyime-core        -> cyime-protocol
cyime-rime-sys    -> cyime-protocol, cyime-core (optional Backend/SentenceRescorer impl)
cyime-models      -> cyime-protocol
cyime-backup      -> cyime-protocol
cyime-media-speech-> cyime-protocol
cyime-ipc         -> cyime-protocol
cyime-cli         -> cyime-protocol, cyime-core, cyime-config, cyime-ipc, cyime-models, cyime-backup, cyime-media-speech
xtask             -> cyime-protocol, cyime-core, serde, serde_json, sha2, walkdir, chrono
```

No dependency cycles. Do not add a dependency on `cyime-core` from crates above it in this DAG.

## XDG paths

Use `cyime_protocol::paths::XdgPaths` (already implemented). `XdgPaths::from_env()`,
`XdgPaths::under(root)`, `ensure_dirs()`, `config_file()`, `control_socket()`, `models_dir()`,
`backup_dir()`, etc. Permissions: dirs 0700, private files 0600 via
`cyime_protocol::paths::atomic_write(path, bytes, mode)`.

## cyime-config

```rust
pub use cyime_protocol::Config;

pub struct ConfigStore { /* paths: XdgPaths */ }
impl ConfigStore {
    pub fn new(paths: XdgPaths) -> Self;
    pub fn paths(&self) -> &XdgPaths;
    /// Read config.toml (missing -> default). Steps: parse leniently -> migrate legacy versions
    /// -> apply `keys` patch -> sanitize. Invalid file -> rename to config.toml.corrupt-<ts> and
    /// return default with a warning collected via `last_load_warnings()`.
    pub fn load(&self) -> Config;
    pub fn load_warnings(&self) -> Vec<String>;
    /// validate() -> backup previous to config.toml.bak -> atomic_write(temp+fsync+rename, 0600)
    /// -> fsync parent dir. Never writes when validation fails.
    pub fn save(&self, config: &Config) -> Result<(), ConfigError>;
    /// Apply a dotted-path JSON patch map (`PatchConfig` semantics) and save.
    pub fn patch(&self, patch: &ConfigPatchMap) -> Result<Config, ConfigError>;
    /// Snapshot of available keys/metadata (see SettingsCatalog).
    pub fn catalog(&self) -> &SettingsCatalog;
}
pub fn load_from_path(path: &Path) -> Result<Config, ConfigError>;
pub fn to_toml(config: &Config) -> Result<String, ConfigError>;
```

* `SettingsCatalog::search(&self, query: &str) -> Vec<SearchHit>`: metadata-driven search over
  every setting field, Chinese + English aliases, keyboard shortcut display. `SearchHit { path,
  label_zh, label_en, group, value_json, keywords }`.
* `docs/settings-map.json`: exactly **169** entries from Android `SettingsPreferences.kt`; each
  `{ "old_key", "new_field", "status": "kept"|"adapted"|"dropped_mobile_only"|"legacy_unknown",
  "type", "default", "ui", "migration", "note" }`. Dropped mobile-only keys have
  `new_field: null` and no Linux UI.
* Legacy unknown keys are preserved in `Config::legacy` (`BTreeMap<String, serde_json::Value>`,
  serde default/skip-if-empty) — agent `cyime-config` may add this field to
  `crates/cyime-protocol/src/settings.rs` (additive, update `Default` impl).
* Config schema version chain: v1 → v2 → v3, each step is forward-only and backs up first.

## cyime-core

```rust
pub trait Backend: Send {
    fn set_schema(&mut self, schema_id: &str) -> Result<(), String>;
    fn schema_id(&self) -> &str;
    fn schema_name(&self) -> String;
    fn schema_kind(&self) -> SchemaKind;
    fn set_options(&mut self, opts: &BackendOptions);
    fn options(&self) -> BackendOptions;
    fn process_key(&mut self, key: &KeyEvent) -> BackendReply;
    fn select_candidate(&mut self, global_index: usize) -> BackendReply;
    fn forget_candidate(&mut self, global_index: usize) -> Result<(), String>;
    fn undo_forget(&mut self) -> bool;
    fn clear(&mut self);
    fn input(&self) -> String;
    fn preedit(&self) -> String;
    fn candidates(&self) -> Vec<Candidate>;
    fn is_composing(&self) -> bool;
    fn commit_raw(&mut self) -> Option<String>;
    fn candidate_count(&self) -> usize { self.candidates().len() }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendOptions {
    pub ascii_mode: bool, pub full_width: bool,
    pub simplified_chinese: bool, pub emoji_enabled: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendReply {
    pub consumed: bool, pub commit: Option<String>, pub notify: Option<String>, pub changed: bool,
}

/// Optional sentence-rescore hook, consulted ONLY when schema_allows_sentence_rescore() is true.
pub trait SentenceRescorer: Send {
    fn rescore(&mut self, input: &str, schema: &str, candidates: &mut Vec<Candidate>);
}

pub struct Engine { /* ... */ }
impl Engine {
    pub fn new(config: Config, backend: Box<dyn Backend>) -> Self;
    pub fn with_dicts(config: Config) -> Self;         // BuiltinBackend::with_builtin_dicts()
    pub fn set_sentence_rescorer(&mut self, r: Option<Box<dyn SentenceRescorer>>);
    pub fn set_sentence_model_available(&mut self, available: bool);
    pub fn snapshot(&self) -> EngineSnapshot;
    pub fn config(&self) -> &Config;
    pub fn apply(&mut self, envelope: CommandEnvelope) -> EngineReply; // revision check
    pub fn command(&mut self, command: UiCommand) -> EngineReply;       // uses current revision
    pub fn update_config(&mut self, config: Config) -> EngineReply;
    pub fn set_schema(&mut self, schema_id: &str) -> Result<EngineReply, String>;
    pub fn schemas(&self) -> Vec<SchemaInfo>;
    pub fn stats(&self) -> Stats;
    pub fn is_composing(&self) -> bool;
    pub fn revision(&self) -> u64;
    pub fn set_context_id(&mut self, context_id: u64);
    pub fn set_client_supports_inline_preedit(&mut self, yes: bool);
    pub fn reset(&mut self) -> EngineReply;             // focus loss, clear composition only
}
```

`Engine::apply`:
1. If `envelope.revision != snapshot.revision` → return `EngineReply { accepted: false,
   snapshot: self.snapshot(), effects: vec![] }` (stats.stale_commands_rejected += 1), no mutate.
2. Apply command, increment revision once, return `accepted: true` with effects.

Key semantics (plan §3.5/§4.3/§5.2):
* `KeyEvent.release == true` → accepted, no state change, no effects.
* `KeyEvent.repeat == true` → accepted, no state change, no effects, except unmodified
  `BackSpace` while composing or sentence editor is active: it follows normal
  backward-deletion routing (removing input code / aux code / editor span one
  step per repeat). Once the composition is empty, subsequent repeat `BackSpace` events are
  ignored rather than forwarded. Hold-to-talk lives in the front end/daemon, not the key state
  machine.
* While `ascii_mode` and not composing → forward the key untouched (except configured mode
  toggles? no: `ascii_mode` passes letters through; Shift ascii toggles are handled by Fcitx5).
* Keymap shortcuts from `config.keymap` (+ `config.keys` patch already merged by config layer):
  previous/next page, `select_candidate` digits when candidates visible (`candidate.digits_select`),
  forget candidate, toggle sentence editor, passthrough list. Voice trigger key is excluded from
  core routing (front-end intercepts).
* Composing: BackSpace → backend; Escape → clear, notify nothing; Return → commit raw input;
  Space → select highlighted/first candidate (or backend space if none); digit/numeric selection;
  arrows/page keys → paging; punctuation while composing → commit first candidate then punctuation
  (Rime-style); otherwise forward to backend.
* Candidate selection emits `EngineEffect::Commit { text, source }` where text is
  `candidate.effective_commit()`.
* Punctuation (full/half width) from `config.punctuation` when not composing and not ascii.
* Sentence editor (`OpenSentenceEditor`, `SentenceEdit`): edit the just-committed/typed sentence,
  moving the selection span, cycling per-span candidates, `<commit>` emits `DeleteSurrounding`
  (before = chars to erase) + `Commit`.
* Aux code panel (`AuxState.open` + `AuxKind::Pinyin`): double-pinyin 辅助码 filtering; opened via
  `AuxCode` trigger when schema is double pinyin, candidates filtered by tail code.
* `ForgetCandidate` → backend forget + `UndoForget` restores.
* `EngineSnapshot.sentence_rescore_allowed` mirrors
  `schema_allows_sentence_rescore(schema_id, schema_kind)` && model available.
* Symbol/emoji panel: opened/closed only from the candidate bar's 「符」 button
  (`CandidateBar.symbolRequested`, wired to `CyimeUI::onSymbolRequested()`), which shows the
  Qt/QML `ui/qml/SymbolPanel.qml` panel; there is no engine keymap shortcut for it. The addon embeds
  `crates/cyime-core/resources/symbols.tsv` (5234 rows, 56 categories) as a Qt resource
  (`addon/fcitx5-cyime-ui/symbol_data.cpp`) and groups it into 12 categories (common, punctuation,
  numbers, math/units, Greek/Latin, pinyin/zhuyin, enclosed characters, Japanese, Korean,
  graphics/arrows, Emoji, kaomoji) with sections/chips and a grid. Choosing a symbol resets any
  pending composition and calls `InputContext::commitString` on the tracked input context, so it
  works without going through the Rust engine state machine.
* `BuiltinBackend` ships a deterministic, compact dictionary (TSV resources in
  `crates/cyime-core/resources/`): pinyin full (rime_ice), Xiaohe/flypy double pinyin, natural
  code, wubi86 basic; user dictionary (pinned/forgotten/frequency) in memory + optional JSON file.

`crates/cyime-core/Cargo.toml`: `[lib] crate-type = ["rlib", "staticlib"]`, feature `ffi` (default
off) gating `src/ffi.rs` (JSON-in/JSON-out C ABI: `cyime_engine_new`, `cyime_engine_free`,
`cyime_engine_command_json`, `cyime_engine_key_json`, `cyime_engine_snapshot_json`,
`cyime_engine_set_schema`, `cyime_engine_reload_config`, `cyime_engine_stats_json`,
`cyime_string_free`).

## cyime-rime-sys

* `native/cyime-native/`: portable C++ (C++20, CMake) extracted from CyIME `jni/cyime_rime`
  (algebra_by_part, full_pinyin_aux, full_pinyin_tail, sentence rescoring scoring core). Rename
  public symbols to `cyime_*`; NO `t9_` public names, NO T9-layout rerank / nine-key rescorer.
  `cyime_native.h` C ABI.
* `cyime-rime-sys`: `portable` module (pure Rust equivalent, same outputs) + `ffi` bindings
  compiled via `cc` (always built) + `rime` module behind feature `librime` (env
  `CYIME_LIBRIME_DIR`) exposing `RimeBackend: cyime_core::Backend`; `rescore` module exposing
  `NativeRescorer: cyime_core::SentenceRescorer`.

## cyime-models

```rust
pub struct ModelCatalog { /* entries: Vec<ModelEntry> */ }
pub struct ModelEntry { pub id, pub name, pub version, pub size_bytes, pub sha256,
    pub urls: Vec<String>, pub mirrors: Vec<String>, pub category: ModelCategory,
    pub runtime: String, pub files: Vec<String>, pub description: String }
pub enum ModelCategory { Speech, Punctuation, Association, SentenceRescore, CandidateGloss, Translation }
pub struct ModelManager { /* paths, catalog, downloader */ }
impl ModelManager {
    pub fn new(paths: XdgPaths, catalog: ModelCatalog, downloader: Box<dyn Downloader>, offline: bool) -> Self;
    pub fn list(&self) -> Vec<ModelStatus>;           // installed/available/update/verifying
    pub fn install(&mut self, id: &str) -> Result<InstallReport, ModelError>;
    pub fn install_from_dir(&mut self, id: &str, dir: &Path) -> Result<InstallReport, ModelError>;
    pub fn verify(&self, id: &str) -> Result<VerifyReport, ModelError>;
    pub fn uninstall(&mut self, id: &str) -> Result<(), ModelError>;
    pub fn rollback(&mut self, id: &str) -> Result<(), ModelError>;
}
```

Catalog `data/models/catalog.json`, schema `protocol/model-catalog.schema.json`. Categories only
for desktop models: speech (SenseVoice, Paraformer, Zipformer transducer, Qwen3-ASR), association (predict),
sentence-rescore (`t9_rerank.onnx`, `t9_rerank.vocab`, `t9_ngram.lm`), candidate-gloss
(`cyime_gloss-v12.tsv`), translation (optional offline translation). Validation must reject any
T9-onnx/OCR/handwriting/glide/speaker/caption/old `t9_sentence.onnx` entry.

## cyime-backup

```rust
pub struct BackupManager { /* paths: XdgPaths */ }
impl BackupManager {
    pub fn new(paths: XdgPaths) -> Self;
    pub fn create_portable(&self, data: &PortableData) -> Result<Vec<u8>, BackupError>;
    pub fn import_portable(&self, bytes: &[u8], mode: ConflictMode) -> Result<RestoreReport, BackupError>;
    pub fn create_full(&self, scope: &BackupScope, dest: &Path) -> Result<BackupReport, BackupError>;
    pub fn verify(&self, archive: &Path) -> VerifyReport;
    pub fn restore(&self, archive: &Path, dry_run: bool, mode: ConflictMode) -> Result<RestoreReport, BackupError>;
}
pub enum ConflictMode { Merge, Replace, SettingsOnly }
```

* Full ZIP layout compatible with Android `BackupManager.kt` (read that file for entry names:
  e.g. `manifest.json`, `prefs`, `rime/...`). Entry validation: no `..`, no
  absolute paths, entry count & uncompressed size caps, manifest sha256 check.
* Portable JSON schema in `protocol/portable-backup.schema.json`; unknown fields preserved.
* Legacy `.cyime-keys.json` accepted on import (kept as opaque legacy in portable data / ignored
  for calling), never exported.
* Rime userdb version/schema compatibility check → conflicts reported, never blind overwrite.

## cyime-media-speech

* `SpeechWorker` implementing the `SpeechRequest`/`SpeechEvent` protocol (protocol::speech).
* `AsrBackend` trait, `FixtureBackend` (deterministic), `SherpaBackend` (feature `sherpa`,
  links `libsherpa-onnx-c-api` when `CYIME_SHERPA_LIB_DIR` set, otherwise compile-time error).
* `HoldToTalk` pure state machine: `HoldConfig { threshold_ms: 850, final_timeout_ms: 3000 }`,
  events in (key down/up with code+timestamp, cancel, focus changed, final received, timeout) →
  actions out (StartSession { context_id, revision }, Stop, Cancel, PassthroughKey, Commit, ...).
  Key events pass through immediately while pending so the trigger key keeps its normal
  function during the first 850ms (e.g. Ctrl in Ctrl+C); at the threshold, a hold is abandoned
  without starting a session if any key other than the trigger (and the trigger's configured
  modifier keys) is still pressed, so another application's shortcut is not mistaken for
  dictation; after rejection the held trigger's repeats pass through and its release is still
  forwarded; key repeat is ignored once the session starts; short press leaves the
  already-forwarded key untouched; focus loss cancels
  (never commit to new focus); stale revision/context final dropped.
* Audio: WAV decode via `hound` (`audio.rs`), microphone via external recorder command (pipewire
  `pw-record`/pulse `parec`, configurable) streaming PCM; `transcribe` module: split segments,
  produce `Transcript { segments, text }` + SRT export.
* `speech_tuning` store (hotwords) under `$XDG_DATA_HOME/cyime/speech_tuning/`, 0600.

## cyime-ipc

```rust
pub trait ControlHandler: Send {
    fn handle(&mut self, request: ControlRequest) -> ControlResponse;
}
pub struct ControlServer { /* ... */ }
impl ControlServer {
    pub fn bind(path: &Path, handler: Arc<Mutex<dyn ControlHandler>>) -> Result<Self, IpcError>;
    pub fn run(self) -> Result<(), IpcError>;           // accept loop, one thread per conn
    pub fn local_addr(&self) -> &Path;
    pub fn shutdown(&self);
}
pub struct ControlClient { /* ... */ }
impl ControlClient {
    pub fn connect(path: &Path) -> Result<Self, IpcError>;  // performs Hello/Welcome handshake
    pub fn request(&mut self, req: ControlRequest) -> Result<ControlResponse, IpcError>;
    pub fn request_timeout(&mut self, req: ControlRequest, timeout: Duration) -> Result<ControlResponse, IpcError>;
    pub fn ping(&mut self) -> Result<ControlSuccess, IpcError>;
}
```

* `cyme-protocol::ipc::{write_frame, read_frame, server_handshake, client_handshake}` framing.
* Socket dir 0700, socket 0600; `SO_PEERCRED` uid check on Linux; per-connection rate limit
  (token bucket, e.g. 200 req/s burst 400, excess → `ControlResponse::err(ControlStatus::...,
  "rate limited")`); request body length bounded by `MAX_FRAME_BYTES`; socket timeout; stale
  socket cleanup; clean shutdown removes socket file.

## cyime-cli (daemon host + CLI)

* `cyime-cli` binary (also `cyimed` alias? name: `cyime`): subcommands `daemon`, `ping`,
  `status`, `config get/set`, `schema list/set`, `backup create/verify/restore
  --portable/--full`, `models list/install/verify/uninstall/rollback`, `dictate`,
  `speech transcribe`, `diagnose`, `deploy check`, `stats`, `audit` (optional).
* `EngineHost` implements `cyime_ipc::ControlHandler`: owns `Engine` (BuiltinBackend by default,
  or `RimeBackend` when librime available), `ConfigStore`, `ModelManager`,
  `BackupManager`, speech worker handles, stats; handles every `ControlRequest`
  variant; `Shutdown` stops the daemon; `SendCommand` wraps `Engine::apply`; `Dictation*`
  delegates to speech worker, with hold-to-talk config.
* Offline build feature `offline` (default off) disables downloader and network access.

## xtask

`xtask <cmd>`: `audit-scope` (source scan for removed mobile-only feature references; fails on
hits), `bench` (micro benchmark of Engine key processing, writes `target/bench.json`),
`dist --edition lite|full|offline` (stages `target/dist/cyime-<edition>/`),
`settings-map [--check]`, `licenses`/`sbom`.
`audit-scope` forbidden tokens: `t9_pinyin`, `t9_layout_rerank`, `merged_layout`, `flick`,
`glide`, `soft_keyboard`, `vibrator`, `sms_receiver`, `sms_verification`, `caption`, `speaker`,
`ocr`, `handwriting`, `formula`, `training_export`, `elder_preset`, `volume_key`, `gamepad`,
`webdav_sync`, `device_pairing`, `remote_typing`,
`windows_sync`, `non26_sentence_rerank`. It uses an explicit allow-file path list and
`audit-allow` comments for legitimate exceptions inside `audit-scope` itself.

## Front ends

* `addon/fcitx5-cyime/`: thin C++20 Fcitx5 `InputMethodEngineV2` addon; links the Rust staticlib
  (`cyime-core` feature `ffi`) via `addon/fcitx5-cyime/cyime_engine_ffi.h` C ABI; maps Fcitx5
  `KeyEvent` <-> protocol `KeyEvent` JSON, applies `EngineEffect`s (Commit/DeleteSurrounding/
  ForwardKey/Notify), implements hold-to-talk state machine locally (press/release +
  timer) calling daemon speech via control socket; CMake with `find_package(Fcitx5Core)`.
* `addon/fcitx5-cyime-ui/` + `ui/qml/`: Qt6/QML candidate window (basic/extended/preedit) —
  Fcitx5 `UserInterface` addon receives `InputPanel` updates, renders QML candidate bar;
  QML modules in `ui/qml/`: `CandidateBar.qml`, `CandidateList.qml`, `ExtendedPanel.qml`,
  `DictationOverlay.qml`, `Theme.qml`, `qmldir`, design-token JSONs in
  `data/themes/`.
* `ui/control-center/`: Qt6/QML app (CMake) with pages: General, Appearance/Theme, Keymap
  (incl. hold-to-talk key capture), Speech/Transcribe, Models, Backup,
  Diagnostics/About; talks to daemon via `cyime-ipc`-compatible Unix socket (implement minimal
  client in C++ or use a small Rust bridge binary `cyimectl`? Control center may shell out to
  `cyime` CLI JSON output or speak the length-prefixed JSON protocol directly in Qt).
