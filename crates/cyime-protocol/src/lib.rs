//! Versioned DTOs shared by the CyIME Linux core, Fcitx5 addon, UI, workers and tooling.
//! Scope contract (v3.2): physical keyboard + 26-key full pinyin / double pinyin + sentence
//! rescore restricted to those two schema kinds. No T9, glide, soft keyboard, OCR, handwriting,
//! caption, SMS verification code, cross-device sync.

pub mod command;
pub mod golden;
pub mod ipc;
pub mod key;
pub mod paths;
pub mod settings;
pub mod snapshot;
pub mod speech;

pub use command::*;
pub use golden::*;
pub use ipc::*;
pub use key::*;
pub use paths::*;
pub use settings::*;
pub use snapshot::*;
pub use speech::*;

/// Wire protocol version for IPC/control interfaces. Bump on breaking changes.
pub const PROTOCOL_VERSION: u32 = 4;
/// Mirrors the Android baseline `versionName`.
pub const CYIME_VERSION: &str = "1.16.12";
pub const CYIME_ID: &str = "com.cyletix.cyime";

/// Schemas that are allowed to trigger shared sentence rescoring (`t9_rerank` + `t9_ngram`).
/// Only 26-key full pinyin and 26-key double pinyin are permitted; Bopomofo and every other
/// schema must stay on the plain Rime path.
pub const SENTENCE_RESCORE_SCHEMAS: &[&str] = &[
    "rime_ice",
    "double_pinyin",
    "double_pinyin_flypy",
    "double_pinyin_ms",
    "double_pinyin_ziguang",
    "double_pinyin_abc",
];

pub fn schema_allows_sentence_rescore(schema_id: &str, schema_kind: SchemaKind) -> bool {
    matches!(schema_kind, SchemaKind::FullPinyin | SchemaKind::DoublePinyin)
        && !schema_id.starts_with("t9")
        && !schema_id.contains("bopomofo")
        && !schema_id.contains("zhuyin")
}

