//! Portable backup (`cyime-portable` JSON) and legacy `.cyime-keys.json` compatibility.
//!
//! Unknown fields at every level are retained through `#[serde(flatten)]` maps so that a
//! backup written by a newer version (or by Android) round-trips through this crate
//! without losing data. Legacy phone keyboard settings are read-only: they are recorded in
//! the `legacy` section (and its `ignored` list) and never applied on the desktop.

use std::collections::BTreeMap;
use std::fs;

use cyime_protocol::{BackupScope, RestoreReport, XdgPaths};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::full::create_full_backup;
use crate::util::{
    ensure_dir_700, is_symlink, merge_toml_texts, now_rfc3339, toml_text_from_json, unwrap_toml,
    write_file_600, SETTINGS_FORMAT,
};
use crate::{BackupError, ConflictMode};

pub const PORTABLE_KIND: &str = "cyime-portable";
pub const PORTABLE_SCHEMA: u32 = 1;

/// Phone-only keyboard configuration that the desktop port never applies.
pub const LEGACY_IGNORED: &[&str] = &[
    "keyboard_layout",
    "key_geometry",
    "key_sizes",
    "gesture_typing",
    "glide_typing", // audit-allow: legacy Android key ignored on import
    "letter_swipe",
    "long_press_hints",
    "vibrate_on_key",
    "key_sound",
    "t9_layout",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PortableLegacy {
    /// Opaque `.cyime-keys.json` content kept for reference only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cyime_keys: Option<Value>,
    /// Field names that were ignored (never applied).
    #[serde(default)]
    pub ignored: Vec<String>,
    #[serde(flatten)]
    pub unknown: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortableBackup {
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default = "default_schema", alias = "schemaVersion")]
    pub schema: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, alias = "cyimeVersion", skip_serializing_if = "Option::is_none")]
    pub cyime_version: Option<String>,
    #[serde(default, alias = "createdAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech_tuning: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_dict: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy: Option<PortableLegacy>,
    /// Unknown top-level sections (for example Android's `typing`, `shared`, `phrases`,
    /// `personal`), preserved verbatim on round-trip.
    #[serde(flatten)]
    pub unknown: BTreeMap<String, Value>,
}

pub type PortableData = PortableBackup;

fn default_kind() -> String {
    PORTABLE_KIND.to_string()
}
fn default_schema() -> u32 {
    PORTABLE_SCHEMA
}

impl Default for PortableBackup {
    fn default() -> Self {
        Self {
            kind: default_kind(),
            schema: default_schema(),
            source: None,
            cyime_version: None,
            created_at: None,
            settings: None,
            speech_tuning: None,
            user_dict: None,
            legacy: None,
            unknown: BTreeMap::new(),
        }
    }
}

impl PortableBackup {
    /// Parse (and validate the `kind`) from JSON bytes. Unknown fields are preserved.
    pub fn parse(bytes: &[u8]) -> Result<Self, BackupError> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|e| BackupError::UnsupportedPortable(format!("not valid JSON: {e}")))?;
        Self::from_value(&value)
    }

    pub fn from_value(value: &Value) -> Result<Self, BackupError> {
        let obj = value
            .as_object()
            .ok_or_else(|| BackupError::UnsupportedPortable("top-level JSON value is not an object".into()))?;
        let kind = obj.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        if kind != PORTABLE_KIND {
            return Err(BackupError::UnsupportedPortable(format!(
                "unexpected kind '{kind}' (expected '{PORTABLE_KIND}')"
            )));
        }
        let mut parsed: Self = serde_json::from_value(value.clone())
            .map_err(|e| BackupError::UnsupportedPortable(format!("invalid portable backup: {e}")))?;
        if parsed.schema == 0 {
            parsed.schema = PORTABLE_SCHEMA;
        }
        Ok(parsed)
    }

    /// Serialize to JSON, filling `kind`/`schema`/`cyime_version`/`created_at` defaults.
    /// Unknown sections and the legacy section are kept verbatim.
    pub fn to_bytes(&self, version: &str) -> Result<Vec<u8>, BackupError> {
        let mut out = self.clone();
        if out.kind.is_empty() {
            out.kind = PORTABLE_KIND.to_string();
        }
        if out.schema == 0 {
            out.schema = PORTABLE_SCHEMA;
        }
        if out.cyime_version.is_none() {
            out.cyime_version = Some(version.to_string());
        }
        if out.created_at.is_none() {
            out.created_at = Some(now_rfc3339());
        }
        if out.source.is_none() {
            out.source = Some("cyime-linux".into());
        }
        serde_json::to_vec_pretty(&out)
            .map_err(|e| BackupError::UnsupportedPortable(format!("cannot serialize: {e}")))
    }
}

/// Read-only parse of a legacy `.cyime-keys.json` file. Phone keyboard layout, geometry and
/// gesture fields are listed as ignored and never applied on the desktop.
pub struct LegacyKeysImport {
    pub cyime_keys: Value,
    pub ignored: Vec<String>,
}

impl LegacyKeysImport {
    pub fn parse(bytes: &[u8]) -> Result<Self, BackupError> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|e| BackupError::UnsupportedPortable(format!("invalid .cyime-keys.json: {e}")))?;
        let obj = value
            .as_object()
            .ok_or_else(|| BackupError::UnsupportedPortable("invalid .cyime-keys.json: not an object".into()))?;
        let mut ignored: Vec<String> = LEGACY_IGNORED.iter().map(|s| s.to_string()).collect();
        for key in obj.keys() {
            ignored.push(format!("field:{key}"));
        }
        Ok(Self { cyime_keys: value, ignored })
    }

    pub fn into_portable(self, version: &str) -> PortableBackup {
        PortableBackup {
            kind: PORTABLE_KIND.to_string(),
            schema: PORTABLE_SCHEMA,
            source: Some("legacy-keys".into()),
            cyime_version: Some(version.to_string()),
            created_at: Some(now_rfc3339()),
            legacy: Some(PortableLegacy { cyime_keys: Some(self.cyime_keys), ignored: self.ignored, unknown: BTreeMap::new() }),
            ..PortableBackup::default()
        }
    }
}

pub(crate) fn legacy_record_path(paths: &XdgPaths) -> std::path::PathBuf {
    paths.state_dir().join("portable-legacy.json")
}

/// Persist the legacy record (`legacy.cyime_keys` + `legacy.ignored`) under the state dir.
pub fn record_legacy_keys(paths: &XdgPaths, bytes: &[u8]) -> Result<PortableLegacy, BackupError> {
    let import = LegacyKeysImport::parse(bytes)?;
    let legacy = PortableLegacy {
        cyime_keys: Some(import.cyime_keys),
        ignored: import.ignored,
        unknown: BTreeMap::new(),
    };
    ensure_dir_700(&paths.state_dir())?;
    let data = serde_json::to_vec_pretty(&legacy)
        .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?;
    write_file_600(&legacy_record_path(paths), &data)?;
    Ok(legacy)
}

fn looks_like_legacy_keys(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    if obj.get("kind").and_then(|k| k.as_str()) == Some(PORTABLE_KIND) {
        return false;
    }
    !obj.is_empty()
}

struct PortableOp {
    label: String,
    target: std::path::PathBuf,
    bytes: Vec<u8>,
}

/// Import portable backup bytes, or a legacy `.cyime-keys.json`.
pub fn import_portable_bytes(
    paths: &XdgPaths,
    version: &str,
    bytes: &[u8],
    mode: ConflictMode,
) -> Result<RestoreReport, BackupError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|e| BackupError::UnsupportedPortable(format!("not valid JSON: {e}")))?;
    if value.get("kind").and_then(|k| k.as_str()) == Some(PORTABLE_KIND) {
        let portable = PortableBackup::from_value(&value)?;
        return import_portable_data(paths, version, &portable, mode);
    }
    if looks_like_legacy_keys(&value) {
        let import = LegacyKeysImport::parse(bytes)?;
        let mut report = RestoreReport::default();
        ensure_dir_700(&paths.state_dir())?;
        let legacy = import.into_portable(version).legacy.expect("legacy section is set");
        let data = serde_json::to_vec_pretty(&legacy)
            .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?;
        ensure_dir_700(&paths.backups_dir())?;
        let safety = paths
            .backups_dir()
            .join(format!("pre-portable-{}.zip", crate::util::now_millis()));
        create_full_backup(paths, version, BackupScope::All, &safety)?;
        write_file_600(&legacy_record_path(paths), &data)?;
        report.restored_files.push("legacy/cyime-keys.json (recorded as ignored legacy data)".into());
        for item in &legacy.ignored {
            report.skipped_files.push(item.clone());
        }
        return Ok(report);
    }
    Err(BackupError::UnsupportedPortable(
        "JSON object is neither a cyime-portable backup nor a .cyime-keys.json".into(),
    ))
}

fn import_portable_data(
    paths: &XdgPaths,
    version: &str,
    portable: &PortableBackup,
    mode: ConflictMode,
) -> Result<RestoreReport, BackupError> {
    let settings_only = matches!(mode, ConflictMode::SettingsOnly);
    let merge = matches!(mode, ConflictMode::Merge);
    let mut report = RestoreReport::default();
    let mut ops: Vec<PortableOp> = Vec::new();

    // settings -> config.toml
    if let Some(settings) = &portable.settings {
        let incoming = if let Some(toml_text) = unwrap_toml(&serde_json::to_vec(settings).unwrap_or_default()) {
            Some(toml_text)
        } else {
            toml_text_from_json(settings).ok()
        };
        match incoming {
            Some(text) => {
                let target = paths.config_file();
                if is_symlink(&target) {
                    report.conflicts.push(format!(
                        "settings: target {} is a symbolic link; skipped",
                        target.display()
                    ));
                    report.skipped_files.push("settings".into());
                } else {
                    if target.exists() {
                        report.conflicts.push(format!("settings: target {} already exists", target.display()));
                    }
                    let bytes = if merge {
                        let existing = match fs::read_to_string(&target) {
                            Ok(text) => text,
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                            Err(e) => return Err(BackupError::Io(e)),
                        };
                        merge_toml_texts(&existing, &text)
                            .map_err(|e| BackupError::UnsupportedPortable(format!("settings: {e}")))?
                            .into_bytes()
                    } else {
                        text.into_bytes()
                    };
                    ops.push(PortableOp { label: "settings".into(), target, bytes });
                }
            }
            None => {
                report.conflicts.push("settings: section is not a JSON object compatible with TOML".into());
                report.skipped_files.push("settings".into());
            }
        }
    } else if let Some(legacy_settings) = portable.unknown.get("settings_legacy") {
        let _ = legacy_settings;
    }

    if !settings_only {
        // speech_tuning -> speech_tuning/speech_tuning.json
        if let Some(speech) = &portable.speech_tuning {
            let target = paths.speech_tuning_dir().join("speech_tuning.json");
            let exists = target.exists();
            if exists {
                report.conflicts.push(format!("speech_tuning: target {} already exists", target.display()));
                if merge {
                    report.skipped_files.push("speech_tuning".into());
                } else {
                    ops.push(PortableOp {
                        label: "speech_tuning".into(),
                        target,
                        bytes: serde_json::to_vec_pretty(speech)
                            .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?,
                    });
                }
            } else {
                ops.push(PortableOp {
                    label: "speech_tuning".into(),
                    target,
                    bytes: serde_json::to_vec_pretty(speech)
                        .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?,
                });
            }
        }

        // user_dict -> user_dict.json
        if let Some(dict) = &portable.user_dict {
            let target = paths.data_dir().join("user_dict.json");
            let exists = target.exists();
            if exists {
                report.conflicts.push(format!("user_dict: target {} already exists", target.display()));
                if merge {
                    report.skipped_files.push("user_dict".into());
                } else {
                    ops.push(PortableOp {
                        label: "user_dict".into(),
                        target,
                        bytes: serde_json::to_vec_pretty(dict)
                            .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?,
                    });
                }
            } else {
                ops.push(PortableOp {
                    label: "user_dict".into(),
                    target,
                    bytes: serde_json::to_vec_pretty(dict)
                        .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?,
                });
            }
        }
    }

    // legacy section is recorded but never applied; write it after the safety backup.
    let legacy_record_bytes = if let Some(legacy) = &portable.legacy {
        let data = serde_json::to_vec_pretty(legacy)
            .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?;
        report.skipped_files.push("legacy".into());
        Some(data)
    } else {
        None
    };
    for key in portable.unknown.keys() {
        report.skipped_files.push(format!("unknown:{key}"));
    }

    if !ops.is_empty() || legacy_record_bytes.is_some() {
        ensure_dir_700(&paths.backups_dir())?;
        let safety = paths
            .backups_dir()
            .join(format!("pre-portable-{}.zip", crate::util::now_millis()));
        create_full_backup(paths, version, BackupScope::All, &safety)?;
    }
    for op in ops {
        if is_symlink(&op.target) {
            report.conflicts.push(format!("{}: target is a symbolic link; skipped", op.label));
            continue;
        }
        if let Some(parent) = op.target.parent() {
            ensure_dir_700(parent)?;
        }
        write_file_600(&op.target, &op.bytes)?;
        report.restored_files.push(op.label);
    }
    if let Some(data) = &legacy_record_bytes {
        ensure_dir_700(&paths.state_dir())?;
        write_file_600(&legacy_record_path(paths), data)?;
    }
    Ok(report)
}

/// Snapshot the current desktop data into a `PortableBackup` structure.
pub fn export_portable_data(paths: &XdgPaths, version: &str) -> Result<PortableBackup, BackupError> {
    let mut out = PortableBackup {
        kind: PORTABLE_KIND.to_string(),
        schema: PORTABLE_SCHEMA,
        source: Some("cyime-linux".into()),
        cyime_version: Some(version.to_string()),
        created_at: Some(now_rfc3339()),
        ..PortableBackup::default()
    };

    if let Ok(text) = fs::read_to_string(paths.config_file()) {
        out.settings = Some(serde_json::json!({ "format": SETTINGS_FORMAT, "toml": text }));
    }
    if let Ok(bytes) = fs::read(paths.speech_tuning_dir().join("speech_tuning.json")) {
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            out.speech_tuning = Some(value);
        }
    }
    if let Ok(bytes) = fs::read(paths.data_dir().join("user_dict.json")) {
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            out.user_dict = Some(value);
        }
    }
    if let Ok(bytes) = fs::read(legacy_record_path(paths)) {
        if let Ok(legacy) = serde_json::from_slice::<PortableLegacy>(&bytes) {
            out.legacy = Some(legacy);
        }
    }
    Ok(out)
}
