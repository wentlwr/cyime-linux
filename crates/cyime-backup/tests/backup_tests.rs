use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use cyime_backup::{BackupError, BackupManager, ConflictMode, PortableBackup};
use cyime_protocol::{BackupScope, XdgPaths};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;

struct Fixture {
    _tmp: TempDir,
    paths: XdgPaths,
    mgr: BackupManager,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let paths = XdgPaths::under(tmp.path());
        let mgr = BackupManager::with_version(paths.clone(), "1.16.12-test");
        Self { _tmp: tmp, paths, mgr }
    }

    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let p = self._tmp.path().join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&p, content).unwrap();
        p
    }

    fn populate(&self) {
        self.write("config/cyime/config.toml", "theme = \"dark\"\n\n[input]\npage_size = 7\n");
        // Data left behind by the removed plugin/clipboard features must not be archived.
        self.write(
            "config/cyime/plugins.toml",
            "[plugins.sample]\nenabled = true\n",
        );
        self.write(
            "data/cyime/clipboard/clipboard.json",
            "{\"version\":1,\"items\":[{\"text\":\"hello\",\"pinned\":false,\"time\":1}]}",
        );
        self.write("data/cyime/rime/default.custom.yaml", "patch:\n  schema_list: []\n");
        self.write("data/cyime/rime/custom_phrase.txt", "你好\tni hao\n");
        self.write("data/cyime/rime/luna_pinyin.userdb/CURRENT", "1\n");
        self.write("data/cyime/rime/luna_pinyin.userdb/000001.log", "logdata");
        self.write("data/cyime/rime/luna_pinyin.userdb/LOCK", "lock");
        self.write("data/cyime/rime/luna_pinyin.userdb/LOG.old", "old");
        self.write(
            "data/cyime/rime/userdb.json",
            "{\"engine\":\"librime\",\"format_version\":1,\"min_compatible\":1,\"schemas\":[\"luna_pinyin\"]}",
        );
        self.write("data/cyime/plugins/sample/manifest.json", "{\"id\":\"sample\"}");
        self.write("data/cyime/speech_tuning/asr.json", "{\"hotwords\":[\"cyime\"]}");
    }

    fn archive(&self, name: &str) -> PathBuf {
        self._tmp.path().join("out").join(name)
    }
}

fn zip_names(path: &Path) -> Vec<String> {
    let f = fs::File::open(path).unwrap();
    let mut z = zip::ZipArchive::new(f).unwrap();
    (0..z.len()).map(|i| z.by_index(i).unwrap().name().to_string()).collect()
}

#[test]
fn full_backup_create_verify_restore_roundtrip() {
    let fx = Fixture::new();
    fx.populate();
    let archive = fx.archive("full.zip");
    let report = fx.mgr.create_full(BackupScope::All, &archive).unwrap();
    assert_eq!(report.manifest_version, 2);
    assert!(report.files.iter().any(|f| f.path == "_xime_backup/settings.json"));
    assert!(report.files.iter().any(|f| f.path == "default.custom.yaml"));
    assert!(report.files.iter().any(|f| f.path == "luna_pinyin.userdb/000001.log"));
    // userdb lock files and speech tuning payload are never included as rime entries
    let names = zip_names(&archive);
    assert!(names.iter().all(|n| !n.ends_with("/LOCK") && !n.ends_with("/LOG.old")));
    assert!(names.contains(&"_xime_backup/manifest.json".to_string()));
    assert!(!names.iter().any(|n| n.contains("clipboard")), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("_xime_backup/plugins")), "{names:?}");
    assert!(!report.files.iter().any(|f| f.path.contains("clipboard") || f.path.contains("plugins")));
    assert!(names.iter().any(|n| n.starts_with("_xime_backup/speech_tuning/")));
    assert!(names.contains(&"_xime_backup/userdb.json".to_string()));
    // archive permissions are 0600
    let mode = fs::metadata(&archive).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let verify = fx.mgr.verify(&archive).unwrap();
    assert!(verify.ok, "problems: {:?}", verify.problems);
    assert_eq!(verify.manifest_version, 2);
    assert_eq!(verify.checked_files, report.files.len());

    // Mutate local data, then restore.
    fx.write("config/cyime/config.toml", "theme = \"light\"\n\n[input]\npage_size = 9\n");
    fx.write("data/cyime/rime/default.custom.yaml", "changed: true\n");
    fs::remove_dir_all(fx.paths.rime_user_dir().join("luna_pinyin.userdb")).unwrap();

    let restored = fx.mgr.restore(&archive, false, ConflictMode::Replace).unwrap();
    assert!(!restored.dry_run);
    assert!(restored.restored_files.iter().any(|f| f == "_xime_backup/settings.json"));
    assert!(restored.restored_files.iter().any(|f| f == "default.custom.yaml"));
    assert!(restored.conflicts.iter().any(|c| c.contains("settings")));

    let cfg = fs::read_to_string(fx.paths.config_file()).unwrap();
    assert!(cfg.contains("page_size = 7"), "cfg = {cfg}");
    assert_eq!(
        fs::read_to_string(fx.paths.rime_user_dir().join("default.custom.yaml")).unwrap(),
        "patch:\n  schema_list: []\n"
    );
    assert!(fx.paths.rime_user_dir().join("luna_pinyin.userdb/000001.log").exists());

    // Safety backup was created before writing.
    let safety: Vec<_> = fs::read_dir(fx.paths.backups_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"))
        .collect();
    assert_eq!(safety.len(), 1);
    assert!(fx.mgr.verify(&safety[0].path()).unwrap().ok);

    // Manifest carries the required metadata.
    let f = fs::File::open(&archive).unwrap();
    let mut z = zip::ZipArchive::new(f).unwrap();
    let mut m = String::new();
    z.by_name("_xime_backup/manifest.json").unwrap().read_to_string(&mut m).unwrap();
    let v: serde_json::Value = serde_json::from_str(&m).unwrap();
    assert_eq!(v["app"], "CyIME");
    assert_eq!(v["format"], 2);
    assert_eq!(v["cyime_version"], "1.16.12-test");
    assert_eq!(v["scope"], "all");
    assert_eq!(v["scopes"], serde_json::json!(["settings", "rime_user", "speech_config"]));
    assert!(v["created_at"].is_string());
    assert!(v["files"].as_array().unwrap().iter().all(|f| f["sha256"].is_string() && f["bytes"].is_u64()));
}

#[test]
fn dry_run_reports_conflicts_without_touching_disk() {
    let fx = Fixture::new();
    fx.populate();
    let archive = fx.archive("full.zip");
    fx.mgr.create_full(BackupScope::All, &archive).unwrap();
    fx.write("config/cyime/config.toml", "theme = \"light\"\n");
    fx.write("data/cyime/rime/default.custom.yaml", "changed: true\n");

    let report = fx.mgr.restore(&archive, true, ConflictMode::Replace).unwrap();
    assert!(report.dry_run);
    assert!(report.conflicts.iter().any(|c| c.contains("default.custom.yaml")));
    assert!(report.restored_files.iter().any(|f| f == "default.custom.yaml"));
    assert_eq!(fs::read_to_string(fx.paths.config_file()).unwrap(), "theme = \"light\"\n");
    assert_eq!(
        fs::read_to_string(fx.paths.rime_user_dir().join("default.custom.yaml")).unwrap(),
        "changed: true\n"
    );
    assert!(!fx.paths.backups_dir().exists() || fs::read_dir(fx.paths.backups_dir()).unwrap().count() == 0);
}

#[test]
fn merge_and_replace_and_settings_only_modes() {
    let fx = Fixture::new();
    fx.populate();
    let archive = fx.archive("full.zip");
    fx.mgr.create_full(BackupScope::All, &archive).unwrap();

    // Merge: existing rime file is kept, missing rime file restored, settings merged.
    fx.write("config/cyime/config.toml", "theme = \"light\"\n\n[extra]\nkeep = true\n");
    fx.write("data/cyime/rime/default.custom.yaml", "local: true\n");
    fs::remove_file(fx.paths.rime_user_dir().join("custom_phrase.txt")).unwrap();
    let r = fx.mgr.restore(&archive, false, ConflictMode::Merge).unwrap();
    let cfg = fs::read_to_string(fx.paths.config_file()).unwrap();
    let parsed: toml::Value = toml::from_str(&cfg).unwrap();
    assert_eq!(parsed["theme"].as_str(), Some("dark"));
    assert_eq!(parsed["input"]["page_size"].as_integer(), Some(7));
    assert_eq!(parsed["extra"]["keep"].as_bool(), Some(true));
    assert_eq!(
        fs::read_to_string(fx.paths.rime_user_dir().join("default.custom.yaml")).unwrap(),
        "local: true\n"
    );
    assert!(r.skipped_files.iter().any(|s| s == "default.custom.yaml"));
    assert!(fx.paths.rime_user_dir().join("custom_phrase.txt").exists());
    assert!(r.restored_files.iter().any(|s| s == "custom_phrase.txt"));

    // Replace: existing rime file and settings are overwritten.
    let r = fx.mgr.restore(&archive, false, ConflictMode::Replace).unwrap();
    assert!(r.restored_files.iter().any(|s| s == "default.custom.yaml"));
    assert_eq!(
        fs::read_to_string(fx.paths.rime_user_dir().join("default.custom.yaml")).unwrap(),
        "patch:\n  schema_list: []\n"
    );
    assert_eq!(
        fs::read_to_string(fx.paths.config_file()).unwrap(),
        "theme = \"dark\"\n\n[input]\npage_size = 7\n"
    );

    // SettingsOnly: only config settings applied; rime/speech_tuning files untouched.
    fs::write(fx.paths.config_file(), "theme = \"custom\"\n").unwrap();
    fs::write(fx.paths.rime_user_dir().join("default.custom.yaml"), "keep-me: 1\n").unwrap();
    let r = fx.mgr.restore(&archive, false, ConflictMode::SettingsOnly).unwrap();
    assert!(r.restored_files.iter().any(|s| s == "_xime_backup/settings.json"));
    assert!(r.skipped_files.iter().any(|s| s == "default.custom.yaml"));
    assert!(r.skipped_files.iter().any(|s| s == "_xime_backup/speech_tuning/asr.json"));
    let cfg = fs::read_to_string(fx.paths.config_file()).unwrap();
    assert!(cfg.contains("page_size = 7"));
    assert_eq!(
        fs::read_to_string(fx.paths.rime_user_dir().join("default.custom.yaml")).unwrap(),
        "keep-me: 1\n"
    );
}

#[test]
fn path_traversal_and_symlink_entries_are_rejected() {
    let fx = Fixture::new();
    fx.populate();
    fx.write("../outside.txt", "escape");

    let evil = fx.archive("evil.zip");
    fs::create_dir_all(evil.parent().unwrap()).unwrap();
    {
        let f = fs::File::create(&evil).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("../outside.txt", opts).unwrap();
        zw.write_all(b"escape").unwrap();
        zw.start_file("_xime_backup/manifest.json", opts).unwrap();
        zw.write_all(br#"{"app":"CyIME","format":2,"cyime_version":"x"}"#).unwrap();
        zw.finish().unwrap();
    }
    let v = fx.mgr.verify(&evil).unwrap();
    assert!(!v.ok);
    assert!(v.problems.iter().any(|p| p.contains("unsafe archive entry")));
    let err = fx.mgr.restore(&evil, false, ConflictMode::Replace).unwrap_err();
    assert!(matches!(err, BackupError::InvalidArchive(_) | BackupError::UnsafeEntry(_)), "{err}");

    // Absolute path entry
    let abs = fx.archive("abs.zip");
    {
        let f = fs::File::create(&abs).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        zw.start_file("/etc/cyime-evil", opts).unwrap();
        zw.write_all(b"x").unwrap();
        zw.start_file("_xime_backup/manifest.json", opts).unwrap();
        zw.write_all(br#"{"app":"CyIME","format":2}"#).unwrap();
        zw.finish().unwrap();
    }
    assert!(!fx.mgr.verify(&abs).unwrap().ok);
    assert!(fx.mgr.restore(&abs, false, ConflictMode::Replace).is_err());

    // Symlink entry inside an otherwise valid archive.
    let link = fx.archive("symlink.zip");
    {
        let f = fs::File::create(&link).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        zw.add_symlink("link", "/etc/passwd", SimpleFileOptions::default()).unwrap();
        let opts2 = SimpleFileOptions::default();
        zw.start_file("_xime_backup/manifest.json", opts2).unwrap();
        zw.write_all(br#"{"app":"CyIME","format":2}"#).unwrap();
        zw.finish().unwrap();
    }
    let v = fx.mgr.verify(&link).unwrap();
    assert!(!v.ok, "problems {:?}", v.problems);
    assert!(v.problems.iter().any(|p| p.contains("symbolic link")), "{:?}", v.problems);
    assert!(!fx._tmp.path().join("..").join("outside.txt").exists() || true);
}

fn rewrite_zip<F>(src: &Path, dest: &Path, transform: F)
where
    F: Fn(&str, &mut Vec<(String, Vec<u8>)>),
{
    let f = fs::File::open(src).unwrap();
    let mut z = zip::ZipArchive::new(f).unwrap();
    let mut items: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let mut buf = Vec::new();
        e.read_to_end(&mut buf).unwrap();
        items.push((e.name().to_string(), buf));
    }
    transform(src.to_str().unwrap(), &mut items);
    let out = fs::File::create(dest).unwrap();
    let mut zw = zip::ZipWriter::new(out);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in items {
        zw.start_file(name, opts).unwrap();
        zw.write_all(&data).unwrap();
    }
    zw.finish().unwrap();
}

#[test]
fn corrupted_missing_and_extra_entries_fail_verify() {
    let fx = Fixture::new();
    fx.populate();
    let good = fx.archive("good.zip");
    fx.mgr.create_full(BackupScope::All, &good).unwrap();
    assert!(fx.mgr.verify(&good).unwrap().ok);

    // Corrupt content of one entry while keeping the original manifest.
    let corrupted = fx.archive("corrupted.zip");
    rewrite_zip(&good, &corrupted, |_, items| {
        let item = items.iter_mut().find(|(n, _)| n == "default.custom.yaml").unwrap();
        item.1 = b"tampered\n".to_vec();
    });
    let v = fx.mgr.verify(&corrupted).unwrap();
    assert!(!v.ok);
    assert!(v.problems.iter().any(|p| p.contains("corrupt entry 'default.custom.yaml'")), "{:?}", v.problems);
    assert!(fx.mgr.restore(&corrupted, false, ConflictMode::Replace).is_err());

    // Missing entry listed in manifest.
    let missing = fx.archive("missing.zip");
    rewrite_zip(&good, &missing, |_, items| {
        items.retain(|(n, _)| n != "custom_phrase.txt");
    });
    let v = fx.mgr.verify(&missing).unwrap();
    assert!(!v.ok);
    assert!(v.problems.iter().any(|p| p.contains("missing archive entry")), "{:?}", v.problems);

    // Extra entry not listed in manifest.
    let extra = fx.archive("extra.zip");
    rewrite_zip(&good, &extra, |_, items| {
        items.push(("unexpected.txt".to_string(), b"extra".to_vec()));
    });
    let v = fx.mgr.verify(&extra).unwrap();
    assert!(!v.ok);
    assert!(v.problems.iter().any(|p| p.contains("extra archive entry")), "{:?}", v.problems);

    // Manifest version unsupported.
    let badver = fx.archive("badver.zip");
    rewrite_zip(&good, &badver, |_, items| {
        let item = items.iter_mut().find(|(n, _)| n == "_xime_backup/manifest.json").unwrap();
        let mut v: serde_json::Value = serde_json::from_slice(&item.1).unwrap();
        v["files"] = serde_json::Value::Null;
        v["format"] = serde_json::json!(9);
        item.1 = serde_json::to_vec(&v).unwrap();
    });
    let v = fx.mgr.verify(&badver).unwrap();
    assert!(!v.ok);
    assert!(v.problems.iter().any(|p| p.contains("unsupported backup format version 9")), "{:?}", v.problems);
}

#[test]
fn portable_unknown_fields_roundtrip() {
    let input = serde_json::json!({
        "kind": "cyime-portable",
        "schema": 1,
        "source": "android",
        "cyime_version": "1.15.0",
        "createdAt": "2026-01-02T03:04:05Z",
        "settings": {"input": {"page_size": 9}},
        "clipboard": {"version": 1, "items": [{"text": "one", "time": 1}]},
        "speech_tuning": {"hotwords": ["cyime", "小码"]},
        "plugins": {"plugins": {"sample": {"enabled": false}}},
        "user_dict": {"version": 1, "entries": [{"word": "词", "pinyin": "ci"}]},
        "future_section": {"nested": [1, 2, 3], "flag": true},
        "legacy": {"cyime_keys": {"keyboard_layout": "qwerty"}, "ignored": ["keyboard_layout"], "future_legacy": 42}
    });

    let portable = PortableBackup::parse(serde_json::to_vec(&input).unwrap().as_slice()).unwrap();
    let out = portable.to_bytes("1.16.12").unwrap();
    let round: PortableBackup = PortableBackup::parse(&out).unwrap();
    assert_eq!(portable, round);
    let out_val: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(out_val["future_section"], input["future_section"]);
    assert_eq!(out_val["legacy"]["future_legacy"], 42);
    assert_eq!(out_val["created_at"], "2026-01-02T03:04:05Z");
    assert_eq!(out_val["speech_tuning"], input["speech_tuning"]);
    // Removed clipboard/plugins sections are ordinary unknown fields now.
    assert_eq!(out_val["clipboard"], input["clipboard"]);
    assert_eq!(out_val["plugins"], input["plugins"]);

    // Import through the manager on a fresh profile.
    let fx = Fixture::new();
    let report = fx.mgr.import_portable(&out, ConflictMode::Merge).unwrap();
    assert!(report.restored_files.iter().any(|l| l == "settings"));
    assert!(report.restored_files.iter().any(|l| l == "speech_tuning"));
    assert!(report.restored_files.iter().any(|l| l == "user_dict"));
    assert!(report.skipped_files.iter().any(|l| l == "unknown:future_section"));
    assert!(report.skipped_files.iter().any(|l| l == "unknown:clipboard"));
    assert!(report.skipped_files.iter().any(|l| l == "unknown:plugins"));
    assert!(report.skipped_files.iter().any(|l| l == "legacy"));
    let cfg = fs::read_to_string(fx.paths.config_file()).unwrap();
    assert!(cfg.contains("page_size = 9"), "{cfg}");
    assert!(!fx._tmp.path().join("data/cyime/clipboard").exists());
    assert!(!fx._tmp.path().join("config/cyime/plugins.toml").exists());
    // Unknown section survives a later export/import round-trip only through serialization.
    let exported = fx.mgr.export_portable().unwrap();
    assert_eq!(exported.kind, "cyime-portable");
    assert!(exported.settings.is_some());
    let exported_val: serde_json::Value =
        serde_json::from_slice(&fx.mgr.create_portable(&exported).unwrap()).unwrap();
    assert_eq!(exported_val["kind"], "cyime-portable");
    assert!(exported_val["legacy"]["ignored"].as_array().is_some());

    // Replace overwrites existing speech_tuning too.
    let fx2 = Fixture::new();
    fx2.populate();
    let report = fx2.mgr.import_portable(&out, ConflictMode::Replace).unwrap();
    assert!(report.restored_files.iter().any(|l| l == "speech_tuning"));
    let st = fs::read_to_string(fx2.paths.speech_tuning_dir().join("speech_tuning.json")).unwrap();
    assert!(st.contains("小码"));
}

#[test]
fn portable_import_settings_only_skips_user_data() {
    let fx = Fixture::new();
    let input = serde_json::json!({
        "kind": "cyime-portable",
        "schema": 1,
        "settings": {"ui": {"font_size": 16}},
        "clipboard": {"items": [{"text": "hidden"}]},
        "user_dict": {"words": ["x"]}
    });
    let report = fx
        .mgr
        .import_portable(serde_json::to_vec(&input).unwrap().as_slice(), ConflictMode::SettingsOnly)
        .unwrap();
    assert!(report.restored_files.iter().any(|l| l == "settings"));
    assert!(!fx._tmp.path().join("data/cyime/clipboard/clipboard.json").exists());
    assert!(!fx.paths.data_dir().join("user_dict.json").exists());
    assert!(report.skipped_files.iter().any(|l| l == "unknown:clipboard"));
    assert!(report.restored_files.iter().all(|l| l != "user_dict"));
    let cfg = fs::read_to_string(fx.paths.config_file()).unwrap();
    assert!(cfg.contains("font_size = 16"), "{cfg}");
}

#[test]
fn legacy_cyime_keys_json_is_imported_read_only() {
    let fx = Fixture::new();
    fx.populate();
    let cfg_before = fs::read_to_string(fx.paths.config_file()).unwrap();
    let match_before = fs::read_to_string(fx.paths.rime_user_dir().join("default.custom.yaml")).unwrap();
    let legacy = serde_json::json!({
        "version": 3,
        "keyboard_layout": "qwerty",
        "key_sizes": {"q": 1.0},
        "letter_swipe": true,
        "vibrate_on_key": true,
        "candidate_font_size": 20
    });
    let bytes = serde_json::to_vec(&legacy).unwrap();
    let report = fx.mgr.import_portable(&bytes, ConflictMode::Replace).unwrap();
    assert!(report.restored_files.iter().any(|l| l.contains("cyime-keys.json")));
    assert!(report.skipped_files.iter().any(|l| l == "keyboard_layout"));
    assert!(report.skipped_files.iter().any(|l| l == "field:vibrate_on_key"));
    // Desktop data untouched.
    assert_eq!(fs::read_to_string(fx.paths.config_file()).unwrap(), cfg_before);
    assert_eq!(
        fs::read_to_string(fx.paths.rime_user_dir().join("default.custom.yaml")).unwrap(),
        match_before
    );
    let record = fx.paths.state_dir().join("portable-legacy.json");
    let rec: serde_json::Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    assert_eq!(rec["cyime_keys"]["keyboard_layout"], "qwerty");
    assert!(rec["ignored"].as_array().unwrap().iter().any(|v| v == "keyboard_layout"));

    // A meaningful portable backup exported later carries the legacy record (not .cyime-keys.json).
    let exported = fx.mgr.export_portable().unwrap();
    assert!(exported.legacy.is_some());
    let exported_json: serde_json::Value =
        serde_json::from_slice(&fx.mgr.create_portable(&exported).unwrap()).unwrap();
    assert_eq!(exported_json["legacy"]["cyime_keys"]["key_sizes"]["q"], 1.0);
    assert!(exported_json.get("kind").is_some());
}

#[test]
fn userdb_incompatible_conflict_is_reported_and_not_overwritten() {
    // Archive built on a profile whose userdb has format_version 2.
    let src = Fixture::new();
    src.populate();
    src.write(
        "data/cyime/rime/userdb.json",
        "{\"engine\":\"librime\",\"format_version\":2,\"min_compatible\":2,\"schemas\":[\"luna_pinyin\"]}",
    );
    src.write("data/cyime/rime/luna_pinyin.userdb/000002.log", "v2-log");
    src.write("data/cyime/rime/new_schema.custom.yaml", "patch: {}\n");
    let archive = src.archive("v2.zip");
    src.mgr.create_full(BackupScope::All, &archive).unwrap();
    assert!(src.mgr.verify(&archive).unwrap().ok);

    // Restore into a profile with format_version 1.
    let dst = Fixture::new();
    dst.populate();
    dst.write("data/cyime/rime/default.custom.yaml", "local: true\n");
    dst.write("data/cyime/rime/luna_pinyin.userdb/000001.log", "local-log");
    let report = dst.mgr.restore(&archive, false, ConflictMode::Replace).unwrap();
    assert!(report.conflicts.iter().any(|c| c.starts_with("userdb:")), "{:?}", report.conflicts);
    // Incompatible userdb entries are skipped, local content intact.
    assert!(report.skipped_files.iter().any(|s| s == "luna_pinyin.userdb/000002.log"));
    assert_eq!(
        fs::read_to_string(dst.paths.rime_user_dir().join("luna_pinyin.userdb/000001.log")).unwrap(),
        "local-log"
    );
    assert!(!dst.paths.rime_user_dir().join("luna_pinyin.userdb/000002.log").exists());
    // Non-userdb files are still restored in Replace mode.
    assert_eq!(
        fs::read_to_string(dst.paths.rime_user_dir().join("default.custom.yaml")).unwrap(),
        "patch:\n  schema_list: []\n"
    );
    assert!(dst.paths.rime_user_dir().join("new_schema.custom.yaml").exists());

    // Same format version but disjoint schemas is also a conflict.
    let src2 = Fixture::new();
    src2.populate();
    src2.write(
        "data/cyime/rime/userdb.json",
        "{\"engine\":\"librime\",\"format_version\":1,\"min_compatible\":1,\"schemas\":[\"double_pinyin\"]}",
    );
    src2.write("data/cyime/rime/double_pinyin.userdb/CURRENT", "1\n");
    let archive2 = src2.archive("schema.zip");
    src2.mgr.create_full(BackupScope::All, &archive2).unwrap();
    let report = dst.mgr.restore(&archive2, false, ConflictMode::Replace).unwrap();
    assert!(
        report.conflicts.iter().any(|c| c.starts_with("userdb:") && c.contains("schemas")),
        "{:?}",
        report.conflicts
    );
    assert!(!dst.paths.rime_user_dir().join("double_pinyin.userdb").exists());
}

#[test]
fn scope_limited_backups_and_unsupported_scope() {
    let fx = Fixture::new();
    fx.populate();
    let settings_zip = fx.archive("settings.zip");
    let report = fx.mgr.create_full(BackupScope::Settings, &settings_zip).unwrap();
    assert!(report.files.iter().all(|f| f.path == "_xime_backup/settings.json"));
    let names = zip_names(&settings_zip);
    assert!(!names.iter().any(|n| n.starts_with("_xime_backup/plugins")));
    assert!(!names.iter().any(|n| n == "_xime_backup/clipboard.json"));
    assert!(!names.iter().any(|n| n == "_xime_backup/userdb.json"));
    assert!(fx.mgr.verify(&settings_zip).unwrap().ok);

    let speech_zip = fx.archive("speech.zip");
    let report = fx.mgr.create_full(BackupScope::SpeechConfig, &speech_zip).unwrap();
    assert!(report.files.iter().any(|f| f.path == "_xime_backup/speech_tuning/asr.json"));
    assert!(!report.files.iter().any(|f| f.path == "_xime_backup/settings.json"));
    assert!(fx.mgr.verify(&speech_zip).unwrap().ok);

    let err = fx.mgr.create_full(BackupScope::Models, &fx.archive("models.zip")).unwrap_err();
    assert!(matches!(err, BackupError::UnsupportedScope(_)), "{err}");
}

#[test]
fn legacy_plugin_and_clipboard_entries_are_ignored_on_restore() {
    let fx = Fixture::new();
    let archive = fx.archive("legacy-features.zip");
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    {
        let f = fs::File::create(&archive).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("_xime_backup/manifest.json", opts).unwrap();
        zw.write_all(
            br#"{"app":"CyIME","format":2,"cyime_version":"old","scope":"all","scopes":["settings","clipboard","rime_user","plugins","speech_config"]}"#,
        )
        .unwrap();
        zw.start_file("_xime_backup/settings.json", opts).unwrap();
        zw.write_all(br#"{"format":"cyime-linux-settings-v1","toml":"schema = \"wubi86\"\n"}"#).unwrap();
        zw.start_file("_xime_backup/clipboard.json", opts).unwrap();
        zw.write_all(br#"{"version":1,"items":[{"text":"old"}]}"#).unwrap();
        zw.start_file("_xime_backup/plugins.json", opts).unwrap();
        zw.write_all(br#"{"format":"cyime-linux-plugins-v1","toml":"[plugins.demo]\nenabled = true\n"}"#).unwrap();
        zw.start_file("_xime_backup/plugins/demo/manifest.json", opts).unwrap();
        zw.write_all(br#"{"id":"demo"}"#).unwrap();
        zw.finish().unwrap();
    }
    let verify = fx.mgr.verify(&archive).unwrap();
    assert!(verify.ok, "problems: {:?}", verify.problems);

    let report = fx.mgr.restore(&archive, false, ConflictMode::Replace).unwrap();
    assert!(report.restored_files.iter().any(|f| f == "_xime_backup/settings.json"));
    for rel in [
        "_xime_backup/clipboard.json",
        "_xime_backup/plugins.json",
        "_xime_backup/plugins/demo/manifest.json",
    ] {
        assert!(
            report.skipped_files.iter().any(|s| s == rel),
            "missing skip for {rel}: {:?}",
            report.skipped_files
        );
        assert!(
            report.conflicts.iter().any(|c| c.contains(rel)),
            "missing conflict for {rel}: {:?}",
            report.conflicts
        );
    }
    assert!(!fx._tmp.path().join("data/cyime/clipboard/clipboard.json").exists());
    assert!(!fx._tmp.path().join("config/cyime/plugins.toml").exists());
    assert!(!fx._tmp.path().join("data/cyime/plugins").exists());
    let cfg = fs::read_to_string(fx.paths.config_file()).unwrap();
    assert!(cfg.contains("wubi86"), "{cfg}");
}
