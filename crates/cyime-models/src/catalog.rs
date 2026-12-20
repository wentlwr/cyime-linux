//! Desktop model catalog: schema, validation and forbidden-entry filtering.
//!
//! The desktop scope (plan v3.2) only keeps speech recognition, association, sentence
//! rescoring for 26-key full pinyin / double pinyin, candidate gloss and optional offline
//! translation. Any entry that touches T9-only ONNX models, OCR, handwriting, glide,
//! speaker/caption, soft keyboard or mobile-only models is rejected at load time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{sha256_hex_str, ModelError};

pub const CATALOG_SCHEMA_VERSION: u32 = 1;

/// The only files the sentence-rescore capability is allowed to use on the desktop.
pub const SENTENCE_RESCORE_FILES: &[&str] = &["t9_rerank.onnx", "t9_rerank.vocab", "t9_ngram.lm"];

/// Lower-case substrings that must never appear in a desktop catalog entry (id, name,
/// description, runtime, URL, file name or category). Matching is case-insensitive.
///
/// `audit-allow` — this list intentionally names the removed T9 / mobile assets so the
/// catalog validator can reject them.
pub const FORBIDDEN_MARKERS: &[&str] = &[
    "t9_sentence",
    "t9_pinyin",
    "t9_layout",
    "t9_glide",
    "ocr",
    "handwriting",
    "ochwpro",
    "glide",
    "speaker",
    "caption",
    "soft_keyboard",
    "softkeyboard",
    "flick",
    "vibrator",
    "formula",
    "gamepad",
    "elder_preset",
    "windows_sync",
    "device_pairing",
    "remote_typing",
    "sms_verification",
    "sms_receiver",
    "non26_sentence_rerank",
    // Mobile-only models never enter the desktop catalog.
    "android",
    "harmony",
    "iphone",
    "phone",
    "mobile",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelCategory {
    #[serde(alias = "asr", alias = "stt")]
    Speech,
    #[serde(alias = "punct")]
    Punctuation,
    #[serde(alias = "predict", alias = "prediction")]
    Association,
    #[serde(alias = "rescore", alias = "sentence-rescore", alias = "sentence_rescore")]
    SentenceRescore,
    #[serde(alias = "gloss", alias = "candidate-gloss", alias = "candidate_gloss")]
    CandidateGloss,
    #[serde(alias = "translate")]
    Translation,
}

impl ModelCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            ModelCategory::Speech => "speech",
            ModelCategory::Punctuation => "punctuation",
            ModelCategory::Association => "association",
            ModelCategory::SentenceRescore => "sentence_rescore",
            ModelCategory::CandidateGloss => "candidate_gloss",
            ModelCategory::Translation => "translation",
        }
    }
}

/// One file's download descriptor for multi-file models (Android `ModelFile` semantics).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDownload {
    /// Relative path inside the model directory (for example `model.int8.onnx`).
    pub file: String,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub mirrors: Vec<String>,
    pub sha256: String,
    pub size_bytes: u64,
}

impl FileDownload {
    pub fn all_urls(&self) -> Vec<String> {
        dedup_urls(self.urls.iter().chain(self.mirrors.iter()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Whole-artifact size. For multi-file entries this field is optional (0 when omitted);
    /// use [`ModelEntry::total_size`].
    #[serde(default)]
    pub size_bytes: u64,
    /// Whole-artifact SHA-256. Empty when the entry uses per-file `downloads`.
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub mirrors: Vec<String>,
    pub category: ModelCategory,
    pub runtime: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub description: String,
    /// `"zip"` when the download is a ZIP bundle that is unpacked into the model directory.
    #[serde(default)]
    pub archive: Option<String>,
    /// Per-file SHA-256 values (relative path -> hex digest). When absent,
    /// `install_from_dir` requires a `manifest.json` inside the directory.
    #[serde(default)]
    pub file_hashes: BTreeMap<String, String>,
    /// Per-file download descriptors. When non-empty the model is installed by downloading
    /// each file separately; otherwise the entry is a single raw file or a ZIP bundle.
    #[serde(default)]
    pub downloads: Vec<FileDownload>,
    /// Entries flagged disabled are rejected by validation.
    #[serde(default)]
    pub disabled: bool,
    /// Bundled models ship with the CyIME installation (under the system models
    /// directory) and are available without any download.
    #[serde(default)]
    pub bundled: bool,
}

impl ModelEntry {
    /// True when the model is downloaded as a set of individual files.
    pub fn is_per_file(&self) -> bool {
        !self.downloads.is_empty()
    }

    /// True when a single downloaded artifact is a ZIP bundle to unpack.
    pub fn is_zip(&self) -> bool {
        self.archive.as_deref().map(|a| a.eq_ignore_ascii_case("zip")).unwrap_or(false)
    }

    pub fn total_size(&self) -> u64 {
        if self.is_per_file() {
            self.downloads.iter().map(|d| d.size_bytes).sum()
        } else {
            self.size_bytes
        }
    }

    /// All download URLs for a single-artifact entry (primary URLs first, then mirrors).
    pub fn all_urls(&self) -> Vec<String> {
        dedup_urls(self.urls.iter().chain(self.mirrors.iter()))
    }

    /// Expected per-file sha256 map, from either `downloads` or `file_hashes`.
    pub fn expected_file_hashes(&self) -> BTreeMap<String, String> {
        if self.is_per_file() {
            self.downloads.iter().map(|d| (d.file.clone(), d.sha256.to_ascii_lowercase())).collect()
        } else if self.file_hashes.is_empty()
            && !self.is_zip()
            && self.files.len() == 1
            && !self.sha256.is_empty()
        {
            // A single raw artifact's whole-file digest is also its only file's digest.
            BTreeMap::from([(self.files[0].clone(), self.sha256.to_ascii_lowercase())])
        } else {
            self.file_hashes.iter().map(|(k, v)| (k.clone(), v.to_ascii_lowercase())).collect()
        }
    }

    /// All strings that participate in forbidden-marker matching.
    fn searchable_text(&self) -> Vec<String> {
        let mut out = vec![
            self.id.clone(),
            self.name.clone(),
            self.description.clone(),
            self.runtime.clone(),
            self.category.as_str().to_string(),
            self.archive.clone().unwrap_or_default(),
        ];
        out.extend(self.files.iter().cloned());
        out.extend(self.urls.iter().cloned());
        out.extend(self.mirrors.iter().cloned());
        out.extend(self.file_hashes.keys().cloned());
        for d in &self.downloads {
            out.push(d.file.clone());
            out.extend(d.urls.iter().cloned());
            out.extend(d.mirrors.iter().cloned());
        }
        out
    }
}

fn dedup_urls<'a>(iter: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for u in iter {
        if seen.insert(u.clone()) {
            out.push(u.clone());
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalog {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default, alias = "entries")]
    pub models: Vec<ModelEntry>,
    #[serde(default)]
    pub notes: String,
}

fn default_schema() -> u32 {
    CATALOG_SCHEMA_VERSION
}

impl ModelCatalog {
    /// Parse and validate a catalog from JSON text.
    pub fn from_json_str(text: &str) -> Result<Self, ModelError> {
        let catalog: ModelCatalog = serde_json::from_str(text)
            .map_err(|e| ModelError::InvalidCatalog(format!("cannot parse catalog: {e}")))?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// Parse and validate a catalog from a JSON file.
    pub fn load(path: &Path) -> Result<Self, ModelError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            ModelError::InvalidCatalog(format!("cannot read catalog {}: {e}", path.display()))
        })?;
        Self::from_json_str(&text)
    }

    pub fn entries(&self) -> &[ModelEntry] {
        &self.models
    }

    pub fn get(&self, id: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.id == id)
    }

    /// Validate the catalog against the desktop scope rules.
    pub fn validate(&self) -> Result<(), ModelError> {
        if self.schema != 0 && self.schema != CATALOG_SCHEMA_VERSION {
            return Err(ModelError::InvalidCatalog(format!(
                "unsupported catalog schema {} (expected {CATALOG_SCHEMA_VERSION})",
                self.schema
            )));
        }
        if self.models.is_empty() {
            return Err(ModelError::InvalidCatalog("catalog contains no models".into()));
        }
        let mut seen = BTreeSet::new();
        for entry in &self.models {
            validate_entry(entry)?;
            if !seen.insert(entry.id.as_str()) {
                return Err(ModelError::InvalidCatalog(format!("duplicate model id '{}'", entry.id)));
            }
        }
        Ok(())
    }
}

fn invalid_entry(id: &str, reason: impl AsRef<str>) -> ModelError {
    ModelError::InvalidCatalog(format!("model '{}': {}", id, reason.as_ref()))
}

fn validate_id(id: &str) -> Result<(), ModelError> {
    let reason = "id must be 1..=64 chars of lowercase letters, digits, '-' or '_'";
    if id.is_empty() || id.len() > 64 {
        return Err(invalid_entry(id, reason));
    }
    if !id.chars().next().map(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).unwrap_or(false)
        || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(invalid_entry(id, reason));
    }
    Ok(())
}

fn validate_sha256(id: &str, what: &str, value: &str) -> Result<(), ModelError> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid_entry(id, format!("{what} must be a 64-character hex sha256")));
    }
    Ok(())
}

fn validate_relative_path(id: &str, what: &str, path: &str) -> Result<(), ModelError> {
    if path.is_empty() || path.len() > 255 {
        return Err(invalid_entry(id, format!("{what} has an empty or over-long path")));
    }
    if path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(invalid_entry(id, format!("{what} '{path}' must be a relative POSIX path")));
    }
    if path.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..") {
        return Err(invalid_entry(id, format!("{what} '{path}' contains an unsafe path segment")));
    }
    Ok(())
}

fn validate_version(id: &str, version: &str) -> Result<(), ModelError> {
    let ok = !version.is_empty()
        && version.len() <= 64
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'));
    if !ok {
        return Err(invalid_entry(id, "version must be 1..=64 chars of [A-Za-z0-9._+-]"));
    }
    Ok(())
}

fn validate_url(id: &str, what: &str, url: &str) -> Result<(), ModelError> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("file://")) {
        return Err(invalid_entry(id, format!("{what} URL '{url}' must use http(s):// or file://")));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid_entry(id, format!("{what} URL contains whitespace or control characters")));
    }
    Ok(())
}

fn base_name(path_or_url: &str) -> &str {
    let no_query = path_or_url.split(['?', '#']).next().unwrap_or(path_or_url);
    no_query.rsplit('/').next().unwrap_or(no_query)
}

fn check_forbidden(id: &str, text: &str, field: &str) -> Result<(), ModelError> {
    let lower = text.to_ascii_lowercase();
    for marker in FORBIDDEN_MARKERS {
        if lower.contains(marker) {
            return Err(invalid_entry(
                id,
                format!("forbidden desktop-scope marker '{marker}' found in {field} ('{text}')"),
            ));
        }
    }
    Ok(())
}

/// Enforce the T9 policy on file names: only the sentence-rescore category may use files
/// whose name contains `t9`, and it may only use [`SENTENCE_RESCORE_FILES`].
fn check_file_policy(id: &str, category: ModelCategory, file: &str) -> Result<(), ModelError> {
    let name = base_name(file).to_ascii_lowercase();
    let looks_t9 = name.contains("t9");
    match category {
        ModelCategory::SentenceRescore => {
            if !SENTENCE_RESCORE_FILES.contains(&name.as_str()) {
                return Err(invalid_entry(
                    id,
                    format!("sentence_rescore only allows {SENTENCE_RESCORE_FILES:?}, found '{file}'"),
                ));
            }
            if name.ends_with(".onnx") && name != "t9_rerank.onnx" {
                return Err(invalid_entry(id, format!("T9 ONNX model '{file}' is not allowed on desktop")));
            }
        }
        _ => {
            if looks_t9 {
                return Err(invalid_entry(
                    id,
                    format!("T9-specific file '{file}' is not allowed in category {}", category.as_str()),
                ));
            }
            if SENTENCE_RESCORE_FILES.contains(&name.as_str()) {
                return Err(invalid_entry(
                    id,
                    format!("file '{file}' belongs to the sentence_rescore category only"),
                ));
            }
        }
    }
    Ok(())
}

fn validate_entry(entry: &ModelEntry) -> Result<(), ModelError> {
    let id = entry.id.as_str();
    validate_id(id)?;
    if entry.disabled {
        return Err(invalid_entry(id, "entry is disabled"));
    }
    if entry.name.trim().is_empty() {
        return Err(invalid_entry(id, "name must not be empty"));
    }
    validate_version(id, &entry.version)?;
    if entry.runtime.trim().is_empty() {
        return Err(invalid_entry(id, "runtime must not be empty"));
    }
    if entry.files.is_empty() && entry.downloads.is_empty() {
        return Err(invalid_entry(id, "files must not be empty"));
    }
    if entry.files.is_empty() {
        return Err(invalid_entry(id, "files must not be empty"));
    }

    // Forbidden markers across every searchable field.
    for text in entry.searchable_text() {
        check_forbidden(id, &text, "entry")?;
        // Also inspect the basename of URLs (release file names).
        let base = base_name(&text);
        if base != text {
            check_forbidden(id, base, "file name")?;
        }
    }

    // File names must be safe relative paths and obey the T9 category policy.
    let mut file_set = BTreeSet::new();
    for f in &entry.files {
        validate_relative_path(id, "file", f)?;
        if !file_set.insert(f.as_str()) {
            return Err(invalid_entry(id, format!("duplicate file '{f}'")));
        }
        check_file_policy(id, entry.category, f)?;
    }

    if entry.category == ModelCategory::SentenceRescore {
        let wanted: BTreeSet<&str> = SENTENCE_RESCORE_FILES.iter().copied().collect();
        if file_set != wanted {
            return Err(invalid_entry(
                id,
                format!(
                    "sentence_rescore must list exactly {SENTENCE_RESCORE_FILES:?}, found {:?}",
                    entry.files
                ),
            ));
        }
    }

    // Validate file_hashes keys and digests.
    for (path, digest) in &entry.file_hashes {
        validate_relative_path(id, "file_hashes", path)?;
        validate_sha256(id, &format!("file_hashes[{path}]"), digest)?;
        if !file_set.contains(path.as_str()) {
            return Err(invalid_entry(id, format!("file_hashes entry '{path}' is not in files")));
        }
    }

    if entry.bundled {
        if entry.is_per_file() {
            return Err(invalid_entry(id, "bundled entries cannot define downloads"));
        }
        if entry.archive.as_deref().map(|a| !a.is_empty()).unwrap_or(false) {
            return Err(invalid_entry(id, "bundled entries cannot use an archive"));
        }
        for f in &entry.files {
            if !entry.file_hashes.contains_key(f) {
                return Err(invalid_entry(id, format!("bundled file '{f}' has no file_hashes entry")));
            }
        }
        if !entry.sha256.is_empty() {
            validate_sha256(id, "sha256", &entry.sha256)?;
        }
        for u in entry.all_urls() {
            validate_url(id, "url", &u)?;
            check_forbidden(id, base_name(&u), "download file name")?;
        }
        return Ok(());
    }

    if entry.is_per_file() {
        let mut download_files = BTreeSet::new();
        for d in &entry.downloads {
            validate_relative_path(id, "downloads.file", &d.file)?;
            if !download_files.insert(d.file.as_str()) {
                return Err(invalid_entry(id, format!("duplicate download for '{}'", d.file)));
            }
            validate_sha256(id, &format!("downloads[{}]", d.file), &d.sha256)?;
            if d.size_bytes == 0 {
                return Err(invalid_entry(id, format!("downloads[{}] size_bytes must be > 0", d.file)));
            }
            let urls = d.all_urls();
            if urls.is_empty() {
                return Err(invalid_entry(id, format!("downloads[{}] has no URL", d.file)));
            }
            for u in &urls {
                validate_url(id, "download", u)?;
                // Remote file names (for example `t9_rerank-dr5-pro.onnx`) are not the
                // installed names; only forbidden markers are checked here.
                check_forbidden(id, base_name(u), "download file name")?;
            }
            if let Some(h) = entry.file_hashes.get(&d.file) {
                if !h.eq_ignore_ascii_case(&d.sha256) {
                    return Err(invalid_entry(id, format!("file_hashes disagrees with downloads for '{}'", d.file)));
                }
            }
        }
        if download_files != file_set {
            return Err(invalid_entry(
                id,
                format!("downloads files {:?} must match files {:?}", download_files, file_set),
            ));
        }
        if !entry.sha256.is_empty() {
            validate_sha256(id, "sha256", &entry.sha256)?;
        }
        if !entry.archive.as_deref().unwrap_or("").is_empty() {
            return Err(invalid_entry(id, "archive cannot be combined with per-file downloads"));
        }
    } else if !entry.file_hashes.is_empty() && entry.sha256.is_empty() {
        // Hash-list mode: per-file digests describe the tree; there is no whole-artifact
        // download. Such an entry is installed with `install_from_dir`.
        if entry.size_bytes != 0 {
            return Err(invalid_entry(id, "size_bytes must be omitted when sha256 is omitted"));
        }
        if entry.archive.as_deref().map(|a| !a.is_empty()).unwrap_or(false) {
            return Err(invalid_entry(id, "archive requires whole-artifact sha256 and size_bytes"));
        }
        for u in entry.all_urls() {
            validate_url(id, "url", &u)?;
            check_forbidden(id, base_name(&u), "download file name")?;
        }
    } else {
        validate_sha256(id, "sha256", &entry.sha256)?;
        if entry.size_bytes == 0 {
            return Err(invalid_entry(id, "size_bytes must be > 0"));
        }
        let urls = entry.all_urls();
        if urls.is_empty() {
            return Err(invalid_entry(id, "urls must contain at least one URL"));
        }
        for u in &urls {
            validate_url(id, "url", u)?;
            check_forbidden(id, base_name(u), "download file name")?;
        }
        match entry.archive.as_deref() {
            None | Some("") => {}
            Some(a) if a.eq_ignore_ascii_case("zip") => {}
            Some(other) => {
                return Err(invalid_entry(
                    id,
                    format!("unsupported archive '{other}' (only 'zip' is supported)"),
                ));
            }
        }
        if entry.files.len() > 1 && !entry.is_zip() {
            return Err(invalid_entry(
                id,
                "multi-file entries must use 'archive': \"zip\" or per-file downloads",
            ));
        }
    }
    Ok(())
}

/// Convenience: the SHA-256 of a single file or the whole artifact (lower-case hex).
pub fn digest_of(bytes: &[u8]) -> String {
    sha256_hex_str(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_json(overrides: &str) -> String {
        format!(
            r#"{{"schema":1,"models":[{{"id":"speech-sensevoice","name":"SenseVoice","version":"v1","size_bytes":10,"sha256":"0000000000000000000000000000000000000000000000000000000000000000","urls":["https://example.invalid/a.bin"],"mirrors":[],"category":"speech","runtime":"onnx","files":["a.bin"],"description":"asr"{overrides}}}]}}"#
        )
    }

    #[test]
    fn accepts_valid_entry() {
        let c = ModelCatalog::from_json_str(&entry_json("")).unwrap();
        assert_eq!(c.models.len(), 1);
        assert_eq!(c.models[0].category, ModelCategory::Speech);
    }

    #[test]
    fn rejects_forbidden_markers_and_invalid_fields() {
        for (field, value) in [
            ("id", "\"speech-ocr\""),
            ("name", "\"Handwriting model\""),
            ("category", "\"handwriting\""),
        ] {
            let json = match field {
                "id" => entry_json("").replace("speech-sensevoice", "speech-ocr"),
                "name" => entry_json("").replace("SenseVoice", "Handwriting model"),
                _ => entry_json("").replace("\"category\":\"speech\"", "\"category\":\"handwriting\""),
            };
            assert!(ModelCatalog::from_json_str(&json).is_err(), "field {field} value {value} must be rejected");
        }
        let mut bad = serde_json::from_str::<ModelCatalog>(&entry_json("")).unwrap();
        bad.models[0].files = vec!["t9_sentence.onnx".into()];
        assert!(bad.validate().is_err());
        bad.models[0].files = vec!["glide.onnx".into()];
        assert!(bad.validate().is_err());
        bad.models[0].files = vec!["soft_keyboard.json".into()];
        assert!(bad.validate().is_err());
        bad.models[0].files = vec!["android-asr.onnx".into()];
        assert!(bad.validate().is_err());
        bad.models[0].files = vec!["t9_pinyin.bin".into()];
        assert!(bad.validate().is_err());
        // Disabled entries are rejected.
        let disabled = entry_json(",\"disabled\":true");
        assert!(ModelCatalog::from_json_str(&disabled).is_err());
        // Bad sha256.
        let bad_sha = entry_json("").replace(
            "\"0000000000000000000000000000000000000000000000000000000000000000\"",
            "\"xyz\"",
        );
        assert!(ModelCatalog::from_json_str(&bad_sha).is_err());
    }

    #[test]
    fn validates_bundled_entries() {
        let good = r#"{"schema":1,"models":[{"id":"speech-bundled","name":"Bundled speech","version":"v1","category":"speech","runtime":"onnx","files":["a.bin"],"file_hashes":{"a.bin":"0000000000000000000000000000000000000000000000000000000000000000"},"bundled":true}]}"#;
        assert!(ModelCatalog::from_json_str(good).is_ok());
        let missing_hash = r#"{"schema":1,"models":[{"id":"speech-bundled","name":"Bundled speech","version":"v1","category":"speech","runtime":"onnx","files":["a.bin"],"bundled":true}]}"#;
        assert!(ModelCatalog::from_json_str(missing_hash).is_err());
        let with_downloads = r#"{"schema":1,"models":[{"id":"speech-bundled","name":"Bundled speech","version":"v1","category":"speech","runtime":"onnx","files":["a.bin"],"file_hashes":{"a.bin":"0000000000000000000000000000000000000000000000000000000000000000"},"downloads":[{"file":"a.bin","urls":["https://example.invalid/a.bin"],"sha256":"0000000000000000000000000000000000000000000000000000000000000000","size_bytes":1}],"bundled":true}]}"#;
        assert!(ModelCatalog::from_json_str(with_downloads).is_err());
        let with_archive = r#"{"schema":1,"models":[{"id":"speech-bundled","name":"Bundled speech","version":"v1","category":"speech","runtime":"onnx","files":["a.bin"],"file_hashes":{"a.bin":"0000000000000000000000000000000000000000000000000000000000000000"},"archive":"zip","bundled":true}]}"#;
        assert!(ModelCatalog::from_json_str(with_archive).is_err());
    }
}
