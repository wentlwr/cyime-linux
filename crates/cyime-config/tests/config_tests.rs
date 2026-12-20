use cyime_config::{
    apply_patch, metadata, to_toml, Config, ConfigError, ConfigPatchMap, ConfigStore, SettingsCatalog, XdgPaths,
};
use cyime_protocol::paths::atomic_write;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use tempfile::tempdir;

fn store_in(dir: &std::path::Path) -> ConfigStore {
    ConfigStore::new(XdgPaths::under(dir))
}

#[test]
fn toml_round_trip_preserves_config() {
    let mut cfg = Config::default();
    cfg.schema = "wubi86".into();
    cfg.page_size = 4;
    cfg.candidate.page_size = 4;
    cfg.ascii_mode = true;
    cfg.appearance.theme = "obsidian".into();
    cfg.appearance.opacity = 0.75;
    cfg.speech.vad = false;
    cfg.punctuation.mode = cyime_protocol::PunctuationMode::FullWidth;
    cfg.keymap.next_page = vec!["Down".into(), "Page_Down".into()];
    cfg.keymap.voice_trigger = Some("Alt_R".into());
    cfg.keymap.voice_trigger_mode = cyime_protocol::VoiceTriggerMode::Toggle;
    cfg.keymap.toggle_symbol_panel = vec!["ctrl+grave".into(), "F9".into()];
    cfg.keymap.forget_candidate = vec!["ctrl+Delete".into()];
    cfg.keys.set.insert("forget_candidate".into(), vec!["ctrl+Delete".into()]);
    cfg.keys.clear.push("passthrough".into());
    cfg.legacy.insert("old_mystery_key".into(), json!("keep-me"));

    let text = to_toml(&cfg).expect("serialize");
    let store = store_in(std::env::temp_dir().as_path());
    let _ = store;
    let dir = tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, &text).unwrap();
    let loaded = ConfigStore::load_from_path(&path).expect("parse");
    assert_eq!(loaded, cfg);
    // version 4 file migrates nothing and needs no rewrite
    let retext = to_toml(&loaded).unwrap();
    assert!(retext.contains("version = 4"));
    assert!(retext.contains("toggle_symbol_panel"));
}

#[test]
fn corrupt_config_is_renamed_and_defaults_loaded() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let cfg_path = store.paths().config_file();
    fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
    fs::write(&cfg_path, "version = 3\nschema = [not valid\n").unwrap();

    let cfg = store.load();
    assert_eq!(cfg, Config::default());
    assert!(!cfg_path.exists());
    let corrupt: Vec<_> = fs::read_dir(cfg_path.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("config.toml.corrupt-"))
        .collect();
    assert_eq!(corrupt.len(), 1, "corrupt config moved aside");
    let warnings = store.load_warnings();
    assert!(warnings.iter().any(|w| w.contains("corrupt")), "{warnings:?}");
    assert!(store.needs_save());
}

#[test]
fn v1_migration_maps_fields_drops_mobile_and_keeps_legacy() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let p = store.paths().config_file();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let v1 = r#"
version = 1
schema = "wubi86"
page_size = 4
punctuation_full_width = true
theme = "obsidian"
speech_enabled = true
speech_punctuation = false
plugins_enabled = ["clipboard"]
plugins_dir = "/tmp/plugins"
clipboard_sync_enabled = true
rounded_keyboard_top = false
mystery_key = 42
"#;
    fs::write(&p, v1).unwrap();

    let cfg = store.load();
    assert_eq!(cfg.version, 4);
    assert_eq!(cfg.schema, "wubi86");
    assert_eq!(cfg.page_size, 4);
    assert_eq!(cfg.candidate.page_size, 4);
    assert_eq!(cfg.punctuation.mode, cyime_protocol::PunctuationMode::FullWidth);
    assert_eq!(cfg.appearance.theme, "obsidian");
    assert!(cfg.speech.enabled);
    assert!(!cfg.speech.punctuation);
    assert_eq!(cfg.legacy.get("mystery_key"), Some(&json!(42)));
    assert!(!cfg.legacy.contains_key("rounded_keyboard_top"));
    assert!(!cfg.legacy.contains_key("plugins_enabled"));
    assert!(!cfg.legacy.contains_key("plugins_dir"));
    assert!(!cfg.legacy.contains_key("clipboard_sync_enabled"));
    assert_eq!(cfg.keymap.toggle_symbol_panel, vec!["ctrl+grave".to_string()]);
    let warnings = store.load_warnings();
    assert!(warnings.iter().any(|w| w.contains("migrated")), "{warnings:?}");
    assert!(store.needs_save());
    // migration backup is written before rewrite
    let bak = p.with_file_name("config.toml.bak");
    assert_eq!(fs::read_to_string(&bak).unwrap(), v1);

    store.save(&cfg).unwrap();
    assert!(!store.needs_save());
    let reloaded = store.load();
    assert_eq!(reloaded, cfg);
}

#[test]
fn v2_migration_moves_and_preserves_unknowns() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let p = store.paths().config_file();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let v2 = r#"
version = 2
plugins_enabled = ["clipboard", "emoji"]
clipboard_max_count = 5

[general]
schema = "luna_pinyin"
emoji = true
mystery_general = "keep"

[appearance]
theme = "obsidian"
corner = 20

[punctuation]
mode = "ascii"

[speech]
enabled = true
voice_trigger = "Alt_R"
trigger_mode = "toggle"
mystery_speech = 9

[plugins]
enabled = ["clipboard", "emoji"]
dir = "/tmp/plugins"
timeout_ms = 1500

[backup]
include_plugins = true
include_models = true
"#;
    fs::write(&p, v2).unwrap();

    let cfg = store.load();
    assert_eq!(cfg.version, 4);
    assert_eq!(cfg.schema, "luna_pinyin");
    assert!(cfg.emoji_enabled);
    assert_eq!(cfg.appearance.corner_radius, 20);
    assert_eq!(cfg.punctuation.mode, cyime_protocol::PunctuationMode::Ascii);
    assert_eq!(cfg.keymap.voice_trigger.as_deref(), Some("Alt_R"));
    assert_eq!(cfg.keymap.voice_trigger_mode, cyime_protocol::VoiceTriggerMode::Toggle);
    assert_eq!(cfg.keymap.toggle_symbol_panel, vec!["ctrl+grave".to_string()]);
    assert!(cfg.backup.include_models);
    assert_eq!(cfg.legacy.get("general.mystery_general"), Some(&json!("keep")));
    assert_eq!(cfg.legacy.get("speech.mystery_speech"), Some(&json!(9)));
    assert!(
        !cfg.legacy.keys().any(|k| k.contains("plugin") || k.contains("clipboard")),
        "removed feature keys must not be preserved: {:?}",
        cfg.legacy.keys().collect::<Vec<_>>()
    );
    let warnings = store.load_warnings();
    assert!(warnings.iter().any(|w| w.contains("v2")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("dropped removed-feature")), "{warnings:?}");
    assert!(p.with_file_name("config.toml.bak").exists());
    assert!(store.needs_save());
    store.save(&cfg).unwrap();
    assert_eq!(store.load(), cfg);
}

#[test]
fn v3_unknown_keys_go_to_legacy_and_mobile_keys_dropped() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let p = store.paths().config_file();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let v3 = r#"
version = 3
mystery = "x"

[appearance]
theme = "aurora"
surprise = 1
rounded_keyboard_top = true
"#;
    fs::write(&p, v3).unwrap();
    let cfg = store.load();
    assert_eq!(cfg.version, 4);
    assert_eq!(cfg.legacy.get("mystery"), Some(&json!("x")));
    assert_eq!(cfg.legacy.get("appearance.surprise"), Some(&json!(1)));
    assert!(!cfg.legacy.contains_key("appearance.rounded_keyboard_top"));
    assert_eq!(cfg.keymap.toggle_symbol_panel, vec!["ctrl+grave".to_string()]);
    assert!(store.load_warnings().iter().any(|w| w.contains("v3")), "{:?}", store.load_warnings());
    assert!(store.needs_save());
}

#[test]
fn v3_to_v4_drops_plugin_and_clipboard_keys() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let p = store.paths().config_file();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let v3 = r#"
version = 3
plugins_enabled = ["clipboard", "emoji"]
plugins_dir = "/tmp/plugins"
clipboard_max_count = 9
clipboard_keep_days = 3
installed_market_ids = ["x"]
transcribe_plugin_active = true
quick_actions_plugin_buttons_placed = "a"

[plugins]
entries = { demo = { threshold = 1 } }
timeout_ms = 1500

[backup]
dir = "~/backups"
include_plugins = true
include_models = true

[keymap]
next_page = ["plus", "Down"]

[legacy]
"plugins.entries" = "old"
"clipboard_max_count" = 7
old_mystery_key = "keep"
"#;
    fs::write(&p, v3).unwrap();
    let cfg = store.load();
    assert_eq!(cfg.version, 4);
    assert!(cfg.backup.include_models);
    assert_eq!(cfg.backup.dir, "~/backups");
    assert_eq!(cfg.keymap.next_page, vec!["plus".to_string(), "Down".to_string()]);
    assert_eq!(cfg.keymap.toggle_symbol_panel, vec!["ctrl+grave".to_string()]);
    assert_eq!(cfg.legacy.get("old_mystery_key"), Some(&json!("keep")));
    let leaked: Vec<_> = cfg
        .legacy
        .keys()
        .filter(|k| k.contains("plugin") || k.contains("clipboard") || k.contains("market"))
        .collect();
    assert!(leaked.is_empty(), "removed feature keys leaked into legacy: {leaked:?}");
    let warnings = store.load_warnings();
    assert!(warnings.iter().any(|w| w.contains("migrated config v3 -> v4")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("dropped removed-feature")), "{warnings:?}");
    assert!(store.needs_save());

    store.save(&cfg).unwrap();
    let saved = fs::read_to_string(&p).unwrap();
    assert!(saved.contains("version = 4"));
    assert!(!saved.contains("plugins"), "{saved}");
    assert!(!saved.contains("clipboard"), "{saved}");
    assert!(!saved.contains("installed_market_ids"), "{saved}");
    let reloaded = store.load();
    assert_eq!(reloaded, cfg);
    assert!(!store.needs_save());
}

#[test]
fn v4_defaults_include_symbol_panel_and_emoji_and_roundtrip() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let p = store.paths().config_file();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, "version = 4\nschema = \"rime_ice\"\n").unwrap();

    let cfg = store.load();
    assert_eq!(cfg.version, 4);
    assert!(cfg.emoji_enabled, "emoji is part of symbol input and enabled by default");
    assert_eq!(cfg.keymap.toggle_symbol_panel, vec!["ctrl+grave".to_string()]);
    assert!(!store.needs_save(), "{:?}", store.load_warnings());

    store.save(&cfg).unwrap();
    assert_eq!(store.load(), cfg);
    assert!(!store.needs_save());

    let mut updated = cfg.clone();
    updated.keymap.toggle_symbol_panel = vec!["ctrl+shift+semicolon".to_string()];
    updated.emoji_enabled = false;
    store.save(&updated).unwrap();
    assert_eq!(store.load(), updated);

    let mut patch = ConfigPatchMap::new();
    patch.insert("keys.set.toggle_symbol_panel".into(), json!(["F9"]));
    let patched = apply_patch(&updated, &patch).unwrap();
    store.save(&patched).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.keymap.toggle_symbol_panel, vec!["F9".to_string()]);
    assert_eq!(loaded.keys.set.get("toggle_symbol_panel"), Some(&vec!["F9".to_string()]));
}

#[test]
fn failed_save_keeps_old_config_intact() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let mut first = Config::default();
    first.schema = "rime_ice".into();
    store.save(&first).unwrap();
    let path = store.paths().config_file();
    let before = fs::read(&path).unwrap();
    // Block the backup step so save fails before touching config.toml.
    let bak = path.with_file_name("config.toml.bak");
    fs::remove_file(&bak).ok();
    fs::create_dir(&bak).unwrap();

    let mut second = Config::default();
    second.schema = "luna_pinyin".into();
    let err = store.save(&second).unwrap_err();
    assert!(matches!(err, ConfigError::Io(_)), "{err}");
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(store.load().schema, "rime_ice");
}

#[test]
fn save_validates_before_writing() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let mut bad = Config::default();
    bad.page_size = 42;
    let err = store.save(&bad).unwrap_err();
    assert!(matches!(err, ConfigError::Validation(_)), "{err}");
    assert!(!store.paths().config_file().exists());
}

#[test]
fn apply_patch_validates_paths_types_and_ranges() {
    let cfg = Config::default();

    let mut patch = ConfigPatchMap::new();
    patch.insert("candidate.page_size".into(), json!(4));
    let next = apply_patch(&cfg, &patch).unwrap();
    assert_eq!(next.candidate.page_size, 4);
    assert_eq!(next.page_size, 4);

    let mut patch = ConfigPatchMap::new();
    patch.insert("page_size".into(), json!(6));
    let next = apply_patch(&cfg, &patch).unwrap();
    assert_eq!(next.candidate.page_size, 6);

    let mut patch = ConfigPatchMap::new();
    patch.insert("keymap.next_page".into(), json!(["Down", "Page_Down"]));
    patch.insert("keymap.voice_trigger".into(), json!("Alt_R"));
    patch.insert("keymap.toggle_symbol_panel".into(), json!(["ctrl+shift+semicolon"]));
    patch.insert("speech.vad".into(), json!(false));
    patch.insert("punctuation.full_width_map".into(), json!({",": "，" }));
    patch.insert("keys.set.next_page".into(), json!(["Tab"]));
    patch.insert("keys.set.toggle_symbol_panel".into(), json!(["F9"]));
    let next = apply_patch(&cfg, &patch).unwrap();
    assert_eq!(next.keymap.next_page, vec!["Down".to_string(), "Page_Down".to_string()]);
    assert_eq!(next.keymap.voice_trigger.as_deref(), Some("Alt_R"));
    assert_eq!(next.keymap.toggle_symbol_panel, vec!["ctrl+shift+semicolon".to_string()]);
    assert!(!next.speech.vad);
    assert_eq!(next.punctuation.full_width_map.get(","), Some(&"，".to_string()));
    assert_eq!(next.keys.set.get("next_page"), Some(&vec!["Tab".to_string()]));
    assert_eq!(next.keys.set.get("toggle_symbol_panel"), Some(&vec!["F9".to_string()]));

    for removed in ["plugins.entries.demo", "plugins_enabled", "plugins_dir", "backup.include_plugins"] {
        let mut gone = ConfigPatchMap::new();
        gone.insert(removed.into(), json!(null));
        let err = apply_patch(&cfg, &gone).unwrap_err();
        assert!(matches!(err, ConfigError::Patch(_)), "{removed}: {err}");
        assert!(err.to_string().contains("removed"), "{removed}: {err}");
    }

    let mut unknown = ConfigPatchMap::new();
    unknown.insert("candidate.note_such_field".into(), json!(1));
    let err = apply_patch(&cfg, &unknown).unwrap_err();
    assert!(matches!(err, ConfigError::Patch(_)), "{err}");

    let mut wrong_type = ConfigPatchMap::new();
    wrong_type.insert("candidate.show_comment".into(), json!("yes"));
    let err = apply_patch(&cfg, &wrong_type).unwrap_err();
    assert!(matches!(err, ConfigError::Patch(_)), "{err}");

    let mut bad_size = ConfigPatchMap::new();
    bad_size.insert("candidate.page_size".into(), json!(2));
    let err = apply_patch(&cfg, &bad_size).unwrap_err();
    assert!(matches!(err, ConfigError::Validation(_)), "{err}");

    let mut extra = ConfigPatchMap::new();
    extra.insert("bogus".into(), json!(1));
    assert!(matches!(apply_patch(&cfg, &extra), Err(ConfigError::Patch(_))));
}

#[test]
fn store_patch_persists_and_rejects_failures_without_writing() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    store.save(&Config::default()).unwrap();

    let mut patch = ConfigPatchMap::new();
    patch.insert("candidate.page_size".into(), json!(5));
    patch.insert("appearance.theme".into(), json!("obsidian"));
    let updated = store.patch(&patch).unwrap();
    assert_eq!(updated.page_size, 5);
    assert_eq!(store.load().appearance.theme, "obsidian");
    let raw = fs::read_to_string(store.paths().config_file()).unwrap();
    assert!(raw.contains("theme = \"obsidian\""));

    let mut bad = ConfigPatchMap::new();
    bad.insert("candidate.page_size".into(), json!(99));
    assert!(store.patch(&bad).is_err());
    assert_eq!(store.load().page_size, 5);
    assert_eq!(fs::read_to_string(store.paths().config_file()).unwrap(), raw);
}

#[test]
fn catalog_search_handles_chinese_and_english() {
    let cat = SettingsCatalog::new();
    for (q, expected) in [
        ("页", "page_size"),
        ("主题", "appearance.theme"),
        ("语音", "speech.enabled"),
        ("theme", "appearance.theme"),
        ("page", "page_size"),
        ("voice", "speech.enabled"),
        ("语音 标点", "speech.punctuation"),
        ("符号", "keymap.toggle_symbol_panel"),
        ("emoji", "emoji_enabled"),
    ] {
        let hits = cat.search(q);
        assert!(!hits.is_empty(), "no hits for {q}");
        assert!(
            hits.iter().any(|h| h.path == expected),
            "query {q} expected {expected}, got {:?}",
            hits.iter().map(|h| h.path.as_str()).collect::<Vec<_>>()
        );
    }
    assert!(cat.search("").is_empty());
    assert!(cat.search("this-matches-nothing-zzz").is_empty());
}

fn collect_leaf_paths(value: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
    if prefix == "legacy" || prefix.starts_with("legacy.") {
        return;
    }
    let is_free_map = prefix == "punctuation.full_width_map" || prefix == "keys.set";
    match value {
        serde_json::Value::Object(map) if !is_free_map && !map.is_empty() => {
            for (k, v) in map {
                let p = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                collect_leaf_paths(v, &p, out);
            }
        }
        _ => {
            if !prefix.is_empty() {
                out.push(prefix.to_string());
            }
        }
    }
}

#[test]
fn catalog_covers_every_config_leaf() {
    let cfg = Config::default();
    let value = serde_json::to_value(&cfg).unwrap();
    let mut leaves = Vec::new();
    collect_leaf_paths(&value, "", &mut leaves);
    let cat_paths: Vec<String> = metadata().iter().map(|m| m.path.clone()).collect();
    for leaf in &leaves {
        assert!(cat_paths.contains(leaf), "catalog missing config leaf {leaf}");
    }
    for path in &cat_paths {
        assert!(leaves.contains(path), "catalog has stale path {path}");
    }
    let cat = SettingsCatalog::from_config(&cfg);
    for m in cat.entries() {
        assert_eq!(m.default_json, m.value_json, "default value for {}", m.path);
        assert!(!m.label_zh.is_empty() && !m.label_en.is_empty());
        assert!(!m.keywords.is_empty(), "keywords for {}", m.path);
    }

    let toggle = cat.get("keymap.toggle_symbol_panel").expect("symbol panel keymap entry");
    assert_eq!(toggle.default_json, json!(["ctrl+grave"]));
    let emoji = cat.get("emoji_enabled").expect("emoji entry stays");
    assert!(emoji.description_zh.contains("符号输入"), "{}", emoji.description_zh);
    for m in cat.entries() {
        assert!(
            !m.path.contains("plugin") && !m.path.contains("clipboard"),
            "removed feature entry still in catalog: {}",
            m.path
        );
    }
}

#[test]
fn android_settings_map_has_169_well_formed_entries() {
    let raw = include_str!("../../../docs/settings-map.json");
    let rows: Vec<serde_json::Value> = serde_json::from_str(raw).unwrap();
    assert_eq!(rows.len(), 169);
    let mirror: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../data/settings/settings-map.json")).unwrap();
    assert_eq!(rows, mirror);

    let valid_status = ["kept", "adapted", "dropped_mobile_only", "legacy_unknown"];
    let cat = SettingsCatalog::new();
    let mut seen = std::collections::BTreeSet::new();
    for row in &rows {
        let obj = row.as_object().unwrap();
        for field in ["old_key", "new_field", "status", "type", "default", "ui", "migration", "note"] {
            assert!(obj.contains_key(field), "missing {field} in {row}");
        }
        let key = row["old_key"].as_str().unwrap();
        assert!(seen.insert(key.to_string()), "duplicate old_key {key}");
        let status = row["status"].as_str().unwrap();
        assert!(valid_status.contains(&status), "bad status {status} for {key}");
        match status {
            "kept" | "adapted" => {
                let nf = row["new_field"].as_str().unwrap_or_else(|| panic!("{key} needs new_field"));
                assert!(
                    cat.get(nf).is_some() || metadata().iter().any(|m| m.path == nf),
                    "{key} maps to unknown catalog field {nf}"
                );
                assert!(row["ui"].as_bool().unwrap(), "{key} mapped fields are shown in UI");
            }
            _ => {
                assert!(row["new_field"].is_null(), "{key} must not map to a field");
                assert!(!row["ui"].as_bool().unwrap(), "{key} should not appear in Linux UI");
            }
        }
        assert!(obj.get("default").is_some());
    }
    let mut counts = BTreeMap::new();
    for row in &rows {
        *counts.entry(row["status"].as_str().unwrap().to_string()).or_insert(0usize) += 1;
    }
    assert_eq!(counts.get("kept").copied().unwrap_or(0) + counts.get("adapted").copied().unwrap_or(0), 20);
}

#[test]
fn load_from_path_errors_on_corrupt_and_missing_is_default() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("nope.toml");
    assert_eq!(ConfigStore::load_from_path(&missing).unwrap(), Config::default());
    let bad = dir.path().join("bad.toml");
    fs::write(&bad, "not = valid = toml").unwrap();
    assert!(matches!(ConfigStore::load_from_path(&bad), Err(ConfigError::Parse(_))));
    let future = dir.path().join("future.toml");
    fs::write(&future, "version = 99\n").unwrap();
    assert!(matches!(ConfigStore::load_from_path(&future), Err(ConfigError::Parse(_))));
}

#[test]
fn legacy_page_default_is_upgraded_to_include_equal() {
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let p = store.paths().config_file();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let legacy = r#"
version = 3
[keymap]
previous_page = ["minus", "Up", "Page_Up"]
next_page = ["plus", "Down", "Page_Down"]
"#;
    fs::write(&p, legacy).unwrap();
    let cfg = store.load();
    assert_eq!(cfg.keymap.next_page, Config::default().keymap.next_page);
    assert!(cfg.keymap.next_page.iter().any(|s| s == "equal"));
    assert!(store.needs_save());
    assert!(store.load_warnings().iter().any(|w| w.contains("next_page")), "{:?}", store.load_warnings());

    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    let p = store.paths().config_file();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let custom = r#"
version = 4
[keymap]
next_page = ["plus", "Down"]
"#;
    fs::write(&p, custom).unwrap();
    let cfg = store.load();
    assert_eq!(cfg.keymap.next_page, vec!["plus".to_string(), "Down".to_string()]);
    assert!(!store.needs_save());
}

#[test]
fn saved_config_uses_0600_permissions_and_writes_backup() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    store.save(&Config::default()).unwrap();
    let p = store.paths().config_file();
    let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let mut cfg = Config::default();
    cfg.schema = "luna_pinyin".into();
    store.save(&cfg).unwrap();
    let bak = p.with_file_name("config.toml.bak");
    assert!(bak.exists());
    let old_backup = fs::read_to_string(&bak).unwrap();
    assert!(old_backup.contains("schema = \"rime_ice\""));
    // direct atomic write helper sanity check (used by store)
    let probe = dir.path().join("probe");
    atomic_write(&probe, b"hi", 0o600).unwrap();
    assert_eq!(fs::read_to_string(&probe).unwrap(), "hi");
}

#[test]
fn dark_mode_defaults_off_and_patch_persists() {
    let cfg = Config::default();
    assert!(!cfg.appearance.dark_mode);

    let dir = tempdir().unwrap();
    let store = store_in(dir.path());
    store.save(&cfg).unwrap();
    let raw = fs::read_to_string(store.paths().config_file()).unwrap();
    assert!(raw.contains("dark_mode = false"));

    let mut patch = BTreeMap::new();
    patch.insert("appearance.dark_mode".to_string(), json!(true));
    let updated = store.patch(&patch).unwrap();
    assert!(updated.appearance.dark_mode);
    assert!(store.load().appearance.dark_mode);
}
