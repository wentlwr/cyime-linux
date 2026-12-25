//! Portable backup (`cyime-portable` JSON) and legacy `.cyime-keys.json` compatibility.
//!
//! Unknown fields at every level are retained through `#[serde(flatten)]` maps so that a
//! backup written by a newer version (or by Android) round-trips through this crate
//! without losing data. Legacy phone keyboard settings are read-only: they are recorded in
//! the `legacy` section (and its `ignored` list) and never applied on the desktop.

use std::collections::BTreeMap;
use std::fs;

use crate::transaction::{self, Change, Content};
use cyime_protocol::{BackupScope, RestoreReport, XdgPaths};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::util::{
    ensure_dir_700, now_rfc3339, optional_file, toml_text_from_json, write_file_600,
    SETTINGS_FORMAT,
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
    #[serde(
        default,
        alias = "cyimeVersion",
        skip_serializing_if = "Option::is_none"
    )]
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
        let obj = value.as_object().ok_or_else(|| {
            BackupError::UnsupportedPortable("top-level JSON value is not an object".into())
        })?;
        let kind = obj.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        if kind != PORTABLE_KIND {
            return Err(BackupError::UnsupportedPortable(format!(
                "unexpected kind '{kind}' (expected '{PORTABLE_KIND}')"
            )));
        }
        let mut parsed: Self = serde_json::from_value(value.clone()).map_err(|e| {
            BackupError::UnsupportedPortable(format!("invalid portable backup: {e}"))
        })?;
        if parsed.schema == 0 {
            parsed.schema = PORTABLE_SCHEMA;
        }
        if let Some(settings) = parsed.settings.as_ref() {
            settings_text(settings)?;
        }
        for name in ["speech_tuning", "user_dict", "settings", "legacy"] {
            if obj.get(name).is_some_and(|v| !v.is_object()) {
                return Err(BackupError::UnsupportedPortable(format!(
                    "{name} must be an object"
                )));
            }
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
        let value: Value = serde_json::from_slice(bytes).map_err(|e| {
            BackupError::UnsupportedPortable(format!("invalid .cyime-keys.json: {e}"))
        })?;
        let obj = value.as_object().ok_or_else(|| {
            BackupError::UnsupportedPortable("invalid .cyime-keys.json: not an object".into())
        })?;
        let mut ignored: Vec<String> = LEGACY_IGNORED.iter().map(|s| s.to_string()).collect();
        for key in obj.keys() {
            ignored.push(format!("field:{key}"));
        }
        Ok(Self {
            cyime_keys: value,
            ignored,
        })
    }

    pub fn into_portable(self, version: &str) -> PortableBackup {
        PortableBackup {
            kind: PORTABLE_KIND.to_string(),
            schema: PORTABLE_SCHEMA,
            source: Some("legacy-keys".into()),
            cyime_version: Some(version.to_string()),
            created_at: Some(now_rfc3339()),
            legacy: Some(PortableLegacy {
                cyime_keys: Some(self.cyime_keys),
                ignored: self.ignored,
                unknown: BTreeMap::new(),
            }),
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

fn settings_text(value: &Value) -> Result<String, BackupError> {
    let text = if value.get("format").is_some() || value.get("toml").is_some() {
        if value.get("format").and_then(Value::as_str) != Some(SETTINGS_FORMAT) {
            return Err(BackupError::UnsupportedPortable(
                "unknown settings wrapper".into(),
            ));
        }
        value
            .get("toml")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BackupError::UnsupportedPortable("settings.toml must be a string".into())
            })?
            .to_owned()
    } else {
        toml_text_from_json(value).map_err(BackupError::UnsupportedPortable)?
    };
    crate::util::validate_settings(text.as_bytes())?;
    Ok(text)
}

/// Detect JSON from the payload, including older extensionless exports.
pub(crate) fn read_json(path: &std::path::Path) -> Result<Option<Vec<u8>>, BackupError> {
    use std::io::{Read, Seek};
    let mut f = std::io::BufReader::new(fs::File::open(path)?);
    let first = f
        .by_ref()
        .bytes()
        .find(|c| !matches!(c, Ok(b) if b.is_ascii_whitespace()))
        .transpose()?;
    if first != Some(b'{') {
        return Ok(None);
    }
    f.rewind()?;
    Ok(Some(crate::util::read_limited(
        &mut f,
        crate::full::MAX_UNCOMPRESSED,
    )?))
}

pub(crate) fn decode(bytes: &[u8], version: &str) -> Result<PortableBackup, BackupError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|e| BackupError::UnsupportedPortable(format!("not valid JSON: {e}")))?;
    match value.get("kind") {
        Some(kind) if kind == PORTABLE_KIND => PortableBackup::from_value(&value),
        Some(kind) if kind == "cyime-keys" => {
            Ok(LegacyKeysImport::parse(bytes)?.into_portable(version))
        }
        None if value.get("keys").is_some()
            || LEGACY_IGNORED.iter().any(|k| value.get(k).is_some()) =>
        {
            Ok(LegacyKeysImport::parse(bytes)?.into_portable(version))
        }
        _ => Err(BackupError::UnsupportedPortable(
            "unrecognized backup kind".into(),
        )),
    }
}

pub fn import_portable_bytes(
    paths: &XdgPaths,
    version: &str,
    bytes: &[u8],
    mode: ConflictMode,
) -> Result<RestoreReport, BackupError> {
    restore_bytes(paths, version, bytes, mode, false)
}

pub(crate) fn restore_bytes(
    paths: &XdgPaths,
    version: &str,
    bytes: &[u8],
    mode: ConflictMode,
    dry_run: bool,
) -> Result<RestoreReport, BackupError> {
    let data = decode(bytes, version)?;
    let mut report = RestoreReport {
        dry_run,
        ..Default::default()
    };
    let mut ops = Vec::new();
    if let Some(settings) = &data.settings {
        let target = paths.config_file();
        if target.try_exists()? {
            report.conflicts.push(format!(
                "settings: target {} already exists",
                target.display()
            ));
        }
        ops.push(Change {
            label: "settings".into(),
            target,
            content: transaction::settings(paths, settings_text(settings)?, mode)?,
        });
    }
    let legacy = data
        .legacy
        .map(serde_json::to_value)
        .transpose()
        .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?;
    for (label, value, target) in [
        (
            "speech_tuning",
            data.speech_tuning,
            paths.speech_tuning_dir().join("speech_tuning.json"),
        ),
        (
            "user_dict",
            data.user_dict,
            paths.data_dir().join("user_dict.json"),
        ),
        ("legacy", legacy, legacy_record_path(paths)),
    ] {
        let Some(value) = value else { continue };
        if mode == ConflictMode::SettingsOnly {
            report.skipped_files.push(label.into());
            continue;
        }
        if target.try_exists()? {
            report.conflicts.push(format!(
                "{label}: target {} already exists",
                target.display()
            ));
            if mode == ConflictMode::Merge {
                report.skipped_files.push(label.into());
                continue;
            }
        }
        let content = Content::Bytes(
            serde_json::to_vec_pretty(&value)
                .map_err(|e| BackupError::UnsupportedPortable(e.to_string()))?,
        );
        ops.push(Change {
            label: label.into(),
            target,
            content,
        });
    }
    for key in data.unknown.keys() {
        report.skipped_files.push(format!("unknown:{key}"));
    }
    transaction::apply(paths, version, "pre-portable", ops, &mut report)?;
    Ok(report)
}

pub fn export_portable_data(
    paths: &XdgPaths,
    version: &str,
) -> Result<PortableBackup, BackupError> {
    export_selected(
        paths,
        version,
        crate::Selection::new(Some(BackupScope::All), &Default::default())?,
    )
}

fn json_file<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
) -> Result<Option<T>, BackupError> {
    optional_file(path)?
        .map(|b| serde_json::from_slice(&b))
        .transpose()
        .map_err(|e| BackupError::UnsupportedPortable(format!("{}: {e}", path.display())))
}

pub(crate) fn export_selected(
    paths: &XdgPaths,
    version: &str,
    selected: crate::Selection,
) -> Result<PortableBackup, BackupError> {
    let mut out = PortableBackup {
        source: Some("cyime-linux".into()),
        cyime_version: Some(version.to_string()),
        created_at: Some(now_rfc3339()),
        ..PortableBackup::default()
    };
    if selected.settings {
        let text = crate::util::settings_snapshot(paths)?;
        out.settings = Some(serde_json::json!({ "format": SETTINGS_FORMAT, "toml": text }));
    }
    if selected.speech {
        out.speech_tuning = json_file(&paths.speech_tuning_dir().join("speech_tuning.json"))?;
    }
    if selected.rime {
        out.user_dict = json_file(&paths.data_dir().join("user_dict.json"))?;
        out.legacy = json_file(&legacy_record_path(paths))?;
    }
    Ok(out)
}
