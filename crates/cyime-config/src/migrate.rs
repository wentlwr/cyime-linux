//! Forward-only config migrations (v1 -> v2 -> v3 -> v4) and unknown-key preservation.

use crate::catalog::{is_container, is_leaf};
use cyime_protocol::{Config, KeymapConfig, CONFIG_VERSION};
use serde_json::Value as JsonValue;
use std::collections::BTreeMap;
use toml::Table;
use toml::Value as TomlValue;

pub struct ParsedDoc {
    pub config: Config,
    pub warnings: Vec<String>,
    pub migrated_from: Option<u32>,
    pub needs_save: bool,
}

const V1_MAP: &[(&str, &str)] = &[
    ("schema", "general.schema"),
    ("ascii_mode", "general.ascii_mode"),
    ("full_width", "general.full_width"),
    ("simplified_chinese", "general.simplified_chinese"),
    ("emoji_enabled", "general.emoji"),
    ("page_size", "candidate.page_size"),
    ("inline_preedit", "general.inline_preedit"),
    ("show_code_in_bar", "general.show_code_in_bar"),
    ("punctuation_full_width_map", "punctuation.full_width_map"),
    (
        "punctuation_disabled_schemas",
        "punctuation.disabled_schemas",
    ),
    ("theme", "appearance.theme"),
    ("font_family", "appearance.font_family"),
    ("font_size", "appearance.font_size"),
    ("candidate_font_size", "appearance.candidate_font_size"),
    ("layout", "appearance.layout"),
    ("opacity", "appearance.opacity"),
    ("corner_radius", "appearance.corner"),
    (
        "show_vertical_candidates",
        "appearance.show_vertical_candidates",
    ),
    ("rime_user_dir", "engine.rime_user_dir"),
    ("rime_shared_dir", "engine.rime_shared_dir"),
    ("rime_log_dir", "engine.rime_log_dir"),
    ("max_throughput_cps", "engine.max_throughput_cps"),
    ("max_candidates", "engine.max_candidates"),
    ("max_sentence_length", "engine.max_sentence_length"),
    ("sentence_rescore", "engine.sentence_rescore"),
    ("user_dict_predict", "engine.user_dict_predict"),
    ("learn_punctuation", "engine.learn_punctuation"),
    ("locale", "engine.locale"),
    ("speech_enabled", "speech.enabled"),
    ("speech_model_dir", "speech.model_dir"),
    ("speech_language", "speech.language"),
    ("speech_sample_rate", "speech.sample_rate"),
    ("speech_channels", "speech.channels"),
    ("speech_max_seconds", "speech.max_seconds"),
    ("speech_vad", "speech.vad"),
    ("speech_punctuation", "speech.punctuation"),
    ("speech_partial_results", "speech.partial_results"),
    ("speech_trigger", "speech.trigger"),
    ("speech_engine", "speech.engine"),
    ("speech_voice_trigger", "speech.voice_trigger"),
    ("speech_trigger_mode", "speech.trigger_mode"),
    ("assistant_enabled", "assistant.enabled"),
    ("assistant_provider", "assistant.provider"),
    ("assistant_base_url", "assistant.base_url"),
    ("assistant_model", "assistant.model"),
    ("assistant_api_key_env", "assistant.api_key_env"),
    ("assistant_timeout_ms", "assistant.timeout_ms"),
    ("assistant_max_tokens", "assistant.max_tokens"),
    ("assistant_temperature_milli", "assistant.temperature_milli"),
    ("assistant_reply_language", "assistant.reply_language"),
    ("assistant_rewrite_styles", "assistant.rewrite_styles"),
    ("assistant_translate_targets", "assistant.translate_targets"),
    ("assistant_stream", "assistant.stream"),
    ("backup_dir", "backup.dir"),
    ("backup_include_models", "backup.include_models"),
    ("backup_include_rime_user", "backup.include_rime_user"),
    ("backup_include_settings", "backup.include_settings"),
    (
        "backup_include_speech_config",
        "backup.include_speech_config",
    ),
    ("show_comment", "candidate.show_comment"),
    ("show_source_badge", "candidate.show_source_badge"),
    ("digits_select", "candidate.digits_select"),
    ("max_visible_rows", "candidate.max_visible_rows"),
];

const V2_GENERAL_TOP: &[&str] = &[
    "schema",
    "ascii_mode",
    "full_width",
    "simplified_chinese",
    "emoji_enabled",
    "inline_preedit",
    "show_code_in_bar",
];
const APPEARANCE_KEYS: &[&str] = &[
    "theme",
    "dark_mode",
    "font_family",
    "font_size",
    "candidate_font_size",
    "layout",
    "opacity",
    "corner_radius",
    "show_vertical_candidates",
];
const CANDIDATE_KEYS: &[&str] = &[
    "page_size",
    "show_comment",
    "show_source_badge",
    "digits_select",
    "max_visible_rows",
];
const ENGINE_KEYS: &[&str] = &[
    "rime_user_dir",
    "rime_shared_dir",
    "rime_log_dir",
    "max_throughput_cps",
    "max_candidates",
    "max_sentence_length",
    "sentence_rescore",
    "user_dict_predict",
    "learn_punctuation",
    "locale",
];
const PUNCT_KEYS: &[&str] = &["mode", "full_width_map", "disabled_schemas"];
const KEYMAP_KEYS: &[&str] = &[
    "voice_trigger",
    "voice_trigger_mode",
    "previous_page",
    "next_page",
    "select_candidate",
    "forget_candidate",
    "toggle_sentence_editor",
    "passthrough",
];
const SPEECH_KEYS: &[&str] = &[
    "enabled",
    "model_dir",
    "language",
    "sample_rate",
    "channels",
    "max_seconds",
    "vad",
    "punctuation",
    "partial_results",
    "trigger",
    "engine",
];
const ASSISTANT_KEYS: &[&str] = &[
    "enabled",
    "provider",
    "base_url",
    "model",
    "api_key_env",
    "timeout_ms",
    "max_tokens",
    "temperature_milli",
    "reply_language",
    "rewrite_styles",
    "translate_targets",
    "stream",
];
const BACKUP_KEYS: &[&str] = &[
    "dir",
    "include_models",
    "include_rime_user",
    "include_settings",
    "include_speech_config",
];

/// Android/mobile-only preferences dropped during migration instead of moved to `legacy`.
pub const MOBILE_ONLY_KEYS: &[&str] = &[
    "rounded_keyboard_bottom",
    "rounded_keyboard_top",
    "glass_soft_top_edge",
    "glass_liquid",
    "glass_liquid_strength",
    "symbol_return_after_pick",
    "emoji_return_after_pick",
    "clear_swipe_skips_association",
    "stt_pill_resume",
    "stt_remote_typing",
    "stt_other_audio",
    "stt_music_muted_by_voice",
    "stt_music_volume_before_voice",
    "stt_bluetooth_mic",
    "swipe_up_hints_enabled",
    "swipe_down_hints_enabled",
    "show_press_bubble_v2",
    "auto_number_keyboard_for_number_fields",
    "keyboard_page_memory",
    "split_keyboard_enabled",
    "split_keyboard_right_g",
    "t9_split_numbers_right",
    "fill_keyboard_blank",
    "wide_keys",
    "even_merged_keys",
    "number_row",
    "number_row_full_height",
    "number_pad_top_789",
    "split_gap_fraction_portrait",
    "split_gap_fraction_landscape",
    "split_outer_dp_portrait",
    "split_outer_dp_landscape",
    "keyboard_height_dp",
    "keyboard_height_dp_landscape",
    "toolbar_buttons",
    "menu_buttons",
    "keyboard_bottom_row",
    "keyboard_bottom_row_buttons",
    "candidate_press_highlight",
    "candidate_swipe_expand",
    "candidate_pull_threshold_dp",
    "sentence_drag_edit",
    "candidate_close_on_right",
    "candidate_swipe_expand_before_close",
    "candidate_right_hides",
    "preedit_bubble_opacity",
    "wide_candidate_spacing",
    "haptic_mode",
    "haptic_on_keyup",
    "haptic_mode_before_mute",
    "sound_before_mute",
    "sound_enabled",
    "sound_volume",
    "vibration_press_duration",
    "vibration_long_press_duration",
    "vibration_press_amplitude",
    "vibration_long_press_amplitude",
    "handwriting_wubi_hints",
    "keyboard_bottom_padding_dp",
    "keyboard_bottom_lowering_dp",
    "edge_to_edge_keyboard",
    "keyboard_bottom_position",
    "keyboard_bottom_edge_lowering_dp",
    "keyboard_bottom_lowering_limit_dp",
    "keyboard_bottom_diagnostic",
    "floating_mode",
    "floating_mode_landscape",
    "floating_offset_x",
    "floating_offset_x_landscape",
    "floating_offset_y",
    "floating_offset_y_landscape",
    "floating_rotation",
    "floating_rotation_landscape",
    "floating_width_dp",
    "floating_width_dp_landscape",
    "floating_keyboard_opacity",
    "one_handed_side",
    "inline_quick_action_editing",
    "floating_geometry_locked",
    "sms_code_enabled",
    "sms_code_sync_enabled",
    "last_one_handed_width_dp",
    "frosted_glass_enabled",
    "frosted_glass_blur_radius_dp",
    "frosted_glass_background_opacity",
    "frosted_glass_key_opacity",
    "frosted_glass_light_panel_custom",
    "frosted_glass_opacity_split",
];

pub fn is_mobile_only_key(key: &str) -> bool {
    MOBILE_ONLY_KEYS.contains(&key)
}

/// Keys of removed features (plugin, clipboard, symbol-panel shortcut). Old configs and legacy
/// maps carrying these keys are dropped during migration instead of being preserved.
pub fn is_removed_feature_key(key: &str) -> bool {
    if matches!(
        key,
        "backup.include_models"
            | "backup_include_models"
            | "backup.include_plugins"
            | "backup_include_plugins"
            | "keymap.toggle_symbol_panel"
            | "plugins"
            | "plugin"
            | "clipboard"
    ) {
        return true;
    }
    if key.starts_with("plugins.") || key.starts_with("clipboard.") {
        return true;
    }
    // Legacy flat mobile keys have no namespace prefix; nested keys are matched above by path.
    if !key.contains('.') {
        return matches!(
            key,
            "installed_market_ids"
                | "transcribe_plugin_active"
                | "quick_actions_plugin_buttons_placed"
        ) || key.starts_with("plugins_")
            || key.starts_with("clipboard_");
    }
    false
}

fn purge_removed_legacy(
    legacy: &mut BTreeMap<String, JsonValue>,
    warnings: &mut Vec<String>,
) -> bool {
    let removed: Vec<String> = legacy
        .keys()
        .filter(|k| is_removed_feature_key(k))
        .cloned()
        .collect();
    for key in &removed {
        legacy.remove(key);
        warnings.push(format!("dropped removed-feature legacy key: {key}"));
    }
    !removed.is_empty()
}

fn toml_to_json(v: &TomlValue) -> JsonValue {
    serde_json::to_value(v).unwrap_or(JsonValue::Null)
}

fn insert_path(root: &mut Table, path: &str, value: TomlValue) {
    let mut cur = root;
    let segs: Vec<&str> = path.split('.').collect();
    for (i, seg) in segs.iter().enumerate() {
        if i + 1 == segs.len() {
            cur.insert((*seg).to_string(), value);
            return;
        }
        let entry = cur
            .entry((*seg).to_string())
            .or_insert_with(|| TomlValue::Table(Table::new()));
        if !entry.is_table() {
            *entry = TomlValue::Table(Table::new());
        }
        cur = entry.as_table_mut().unwrap();
    }
}

fn record_unknown(
    legacy: &mut BTreeMap<String, JsonValue>,
    warnings: &mut Vec<String>,
    key: String,
    value: &TomlValue,
) {
    if is_removed_feature_key(&key) {
        warnings.push(format!("dropped removed-feature key: {key}"));
        return;
    }
    if is_mobile_only_key(key.rsplit('.').next().unwrap_or(&key)) {
        warnings.push(format!("dropped mobile-only key: {key}"));
        return;
    }
    warnings.push(format!("preserved unknown key in legacy: {key}"));
    legacy.entry(key).or_insert_with(|| toml_to_json(value));
}

pub fn migrate_v1_to_v2(
    root: &mut Table,
    legacy: &mut BTreeMap<String, JsonValue>,
    warnings: &mut Vec<String>,
) {
    let old = std::mem::take(root);
    let mut punctuation_mode: Option<TomlValue> = None;
    for (key, value) in old {
        if key == "version" {
            continue;
        }
        if key == "punctuation_full_width" {
            if let Some(b) = value.as_bool() {
                punctuation_mode = Some(TomlValue::String(if b {
                    "full_width".into()
                } else {
                    "follow_scheme".into()
                }));
                continue;
            }
        }
        if key == "page_size" {
            // v1 had a single page_size; carry it into both v3 mirrors.
            if let Some(n) = value.as_integer() {
                root.insert("page_size".into(), TomlValue::Integer(n));
            }
            insert_path(root, "candidate.page_size", value);
            continue;
        }
        if let Some((_, new_path)) = V1_MAP.iter().find(|(old_key, _)| *old_key == key) {
            insert_path(root, new_path, value);
            continue;
        }
        record_unknown(legacy, warnings, key, &value);
    }
    if let Some(mode) = punctuation_mode {
        let has_mode = root
            .get("punctuation")
            .and_then(|v| v.as_table())
            .map(|t| t.contains_key("mode"))
            .unwrap_or(false);
        if !has_mode {
            insert_path(root, "punctuation.mode", mode);
        }
    }
    root.insert("version".into(), TomlValue::Integer(2));
}

pub fn migrate_v2_to_v3(
    root: &mut Table,
    legacy: &mut BTreeMap<String, JsonValue>,
    warnings: &mut Vec<String>,
) {
    let old = std::mem::take(root);
    let mut new_root = Table::new();
    let mut keymap_patch: Table = Table::new();

    for (key, value) in old {
        match key.as_str() {
            "version" | "legacy" => {}
            "general" => {
                if let Some(t) = value.as_table() {
                    for (k, v) in t {
                        let mapped = if k == "emoji" {
                            "emoji_enabled"
                        } else {
                            k.as_str()
                        };
                        if V2_GENERAL_TOP.contains(&mapped) {
                            new_root.insert(mapped.to_string(), v.clone());
                        } else {
                            record_unknown(legacy, warnings, format!("general.{k}"), v);
                        }
                    }
                }
            }
            "appearance" => {
                if let Some(t) = value.as_table() {
                    if !new_root.contains_key("appearance") {
                        new_root.insert("appearance".into(), TomlValue::Table(Table::new()));
                    }
                    let out = new_root
                        .get_mut("appearance")
                        .unwrap()
                        .as_table_mut()
                        .unwrap();
                    for (k, v) in t {
                        let mapped = if k == "corner" {
                            "corner_radius"
                        } else {
                            k.as_str()
                        };
                        if APPEARANCE_KEYS.contains(&mapped) {
                            out.insert(mapped.to_string(), v.clone());
                        } else {
                            record_unknown(legacy, warnings, format!("appearance.{k}"), v);
                        }
                    }
                }
            }
            "candidate" | "engine" | "assistant" | "backup" => {
                let allowed: &[&str] = match key.as_str() {
                    "candidate" => CANDIDATE_KEYS,
                    "engine" => ENGINE_KEYS,
                    "assistant" => ASSISTANT_KEYS,
                    _ => BACKUP_KEYS,
                };
                if let Some(t) = value.as_table() {
                    let mut out = Table::new();
                    for (k, v) in t {
                        if allowed.contains(&k.as_str()) {
                            out.insert(k.clone(), v.clone());
                        } else {
                            record_unknown(legacy, warnings, format!("{key}.{k}"), v);
                        }
                    }
                    new_root.insert(key.clone(), TomlValue::Table(out));
                }
            }
            "punctuation" => {
                if let Some(t) = value.as_table() {
                    let mut out = Table::new();
                    for (k, v) in t {
                        if PUNCT_KEYS.contains(&k.as_str()) {
                            out.insert(k.clone(), v.clone());
                        } else {
                            record_unknown(legacy, warnings, format!("punctuation.{k}"), v);
                        }
                    }
                    new_root.insert("punctuation".into(), TomlValue::Table(out));
                }
            }
            "keymap" => {
                if let Some(t) = value.as_table() {
                    let mut out = Table::new();
                    for (k, v) in t {
                        if KEYMAP_KEYS.contains(&k.as_str()) {
                            out.insert(k.clone(), v.clone());
                        } else {
                            record_unknown(legacy, warnings, format!("keymap.{k}"), v);
                        }
                    }
                    new_root.insert("keymap".into(), TomlValue::Table(out));
                }
            }
            "speech" => {
                if let Some(t) = value.as_table() {
                    let mut out = Table::new();
                    for (k, v) in t {
                        match k.as_str() {
                            "voice_trigger" => {
                                keymap_patch.insert("voice_trigger".into(), v.clone());
                            }
                            "trigger_mode" => {
                                keymap_patch.insert("voice_trigger_mode".into(), v.clone());
                            }
                            _ if SPEECH_KEYS.contains(&k.as_str()) => {
                                out.insert(k.clone(), v.clone());
                            }
                            _ => record_unknown(legacy, warnings, format!("speech.{k}"), v),
                        }
                    }
                    new_root.insert("speech".into(), TomlValue::Table(out));
                }
            }
            _ => {
                if is_leaf(&key) {
                    new_root.insert(key.clone(), value);
                } else if let Some(t) = value.as_table() {
                    if is_container(&key) {
                        new_root.insert(key.clone(), TomlValue::Table(t.clone()));
                    } else {
                        record_unknown(legacy, warnings, key, &value);
                    }
                } else {
                    record_unknown(legacy, warnings, key, &value);
                }
            }
        }
    }
    if !keymap_patch.is_empty() {
        let existing = new_root
            .entry("keymap".to_string())
            .or_insert_with(|| TomlValue::Table(Table::new()));
        if let Some(t) = existing.as_table_mut() {
            for (k, v) in keymap_patch {
                t.entry(k).or_insert(v);
            }
        }
    }
    new_root.insert("version".into(), TomlValue::Integer(3));
    *root = new_root;
}

/// v3 -> v4: the plugin and clipboard features were removed. Drop their old config keys
/// (`[plugins]`, `plugins_enabled`, `plugins_dir`, `backup.include_plugins`, `clipboard_*`,
/// ...) instead of carrying them into `legacy`; every other key is left untouched.
pub fn migrate_v3_to_v4(
    root: &mut Table,
    legacy: &mut BTreeMap<String, JsonValue>,
    warnings: &mut Vec<String>,
) {
    let old = std::mem::take(root);
    let mut new_root = Table::new();
    for (key, value) in old {
        if key == "version" {
            continue;
        }
        if key == "backup" {
            if let Some(t) = value.as_table() {
                let mut out = Table::new();
                for (k, v) in t {
                    let path = format!("backup.{k}");
                    if is_removed_feature_key(&path) {
                        warnings.push(format!("dropped removed-feature key: {path}"));
                    } else {
                        out.insert(k.clone(), v.clone());
                    }
                }
                new_root.insert("backup".into(), TomlValue::Table(out));
                continue;
            }
        }
        if is_removed_feature_key(&key) {
            warnings.push(format!("dropped removed-feature key: {key}"));
            continue;
        }
        new_root.insert(key, value);
    }
    purge_removed_legacy(legacy, warnings);
    new_root.insert("version".into(), TomlValue::Integer(CONFIG_VERSION as i64));
    *root = new_root;
}

/// Move unknown keys anywhere below a schema container into `legacy`, drop mobile-only keys.
fn sweep_unknown(
    table: &mut Table,
    prefix: &str,
    legacy: &mut BTreeMap<String, JsonValue>,
    warnings: &mut Vec<String>,
) -> bool {
    let mut changed = false;
    let keys: Vec<String> = table.keys().cloned().collect();
    for key in keys {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        if path == "legacy" || is_leaf(&path) {
            continue;
        }
        let value = table.get(&key).cloned().unwrap();
        if is_container(&path) {
            if let Some(t) = value.as_table() {
                let mut t = t.clone();
                if sweep_unknown(&mut t, &path, legacy, warnings) {
                    table.insert(key.clone(), TomlValue::Table(t));
                    changed = true;
                }
            }
            continue;
        }
        table.remove(&key);
        changed = true;
        record_unknown(legacy, warnings, path, &value);
    }
    changed
}

pub fn parse_config_value(root: Table) -> Result<ParsedDoc, String> {
    parse_config(root, false)
}

pub(crate) fn parse_config(mut root: Table, strict: bool) -> Result<ParsedDoc, String> {
    let mut warnings = Vec::new();

    let version = match root.get("version") {
        None => 1u32,
        Some(v) => match v.as_integer() {
            Some(n) if n >= 1 && n <= CONFIG_VERSION as i64 => n as u32,
            Some(n) => return Err(format!("unsupported config version: {n}")),
            None => return Err("version must be an integer".into()),
        },
    };

    let mut legacy: BTreeMap<String, JsonValue> = BTreeMap::new();
    if let Some(legacy_val) = root.remove("legacy") {
        match legacy_val {
            TomlValue::Table(t) => {
                for (k, v) in t {
                    legacy.insert(k, toml_to_json(&v));
                }
            }
            _ => return Err("legacy must be a table".into()),
        }
    }

    let migrated_from = if version < CONFIG_VERSION {
        let mut v = version;
        if v == 1 {
            migrate_v1_to_v2(&mut root, &mut legacy, &mut warnings);
            v = 2;
        }
        if v == 2 {
            migrate_v2_to_v3(&mut root, &mut legacy, &mut warnings);
            v = 3;
        }
        if v == 3 {
            migrate_v3_to_v4(&mut root, &mut legacy, &mut warnings);
            v = 4;
        }
        let _ = v;
        warnings.push(format!("migrated config v{version} -> v{CONFIG_VERSION}"));
        Some(version)
    } else {
        None
    };

    let purged_legacy = purge_removed_legacy(&mut legacy, &mut warnings);
    let swept = sweep_unknown(&mut root, "", &mut legacy, &mut warnings);
    let mut needs_save = migrated_from.is_some() || swept || purged_legacy;

    let has_candidate_size = root
        .get("candidate")
        .is_some_and(|v| v.get("page_size").is_some());
    let config_json = toml_to_json(&TomlValue::Table(root));
    let mut config: Config =
        serde_json::from_value(config_json).map_err(|e| format!("invalid config: {e}"))?;
    config.version = CONFIG_VERSION;

    if !config.keys.set.is_empty() || !config.keys.clear.is_empty() {
        let patch = config.keys.clone();
        if let Err(e) = patch.apply(&mut config.keymap) {
            if strict {
                return Err(format!("invalid keys patch: {e}"));
            }
            warnings.push(format!("ignored keys patch: {e}"));
        }
    }

    let legacy_next_page_default =
        config
            .keymap
            .next_page
            .iter()
            .map(String::as_str)
            .eq(["plus", "Down", "Page_Down"]);
    let next_page_overridden = config.keys.set.contains_key("next_page")
        || config.keys.clear.iter().any(|k| k == "next_page");
    if legacy_next_page_default && !next_page_overridden {
        config.keymap.next_page = KeymapConfig::default().next_page;
        needs_save = true;
        warnings.push("next_page default now includes equal".into());
    }

    if strict {
        if !has_candidate_size {
            config.candidate.page_size = config.page_size;
        }
        config.validate()?;
    }
    let before = serde_json::to_value(&config).ok();
    config.sanitize();
    if before != serde_json::to_value(&config).ok() {
        needs_save = true;
        warnings.push("config values were sanitized".into());
    }

    if !legacy.is_empty() {
        config.legacy = legacy;
    }

    Ok(ParsedDoc {
        config,
        warnings,
        migrated_from,
        needs_save,
    })
}
