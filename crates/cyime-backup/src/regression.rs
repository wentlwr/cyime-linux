use super::*;
use serde_json::{json, Value};
use std::fs;

fn sandbox() -> (tempfile::TempDir, XdgPaths, BackupManager) {
    let dir = tempfile::tempdir().unwrap();
    let paths = XdgPaths::under(dir.path());
    paths.ensure_dirs().unwrap();
    let manager = BackupManager::new(paths.clone());
    (dir, paths, manager)
}

#[test]
fn repeated_replace_keeps_conflicting_userdb_and_metadata() {
    let (dir, paths, manager) = sandbox();
    let meta = paths.rime_user_dir().join("userdb.json");
    let db = paths.rime_user_dir().join("a.userdb");
    fs::create_dir_all(&db).unwrap();
    let file = db.join("0001.ldb");
    fs::write(&meta, r#"{"schemas":["wubi86"]}"#).unwrap();
    fs::write(&file, "incoming").unwrap();
    let zip = dir.path().join("snapshot.zip");
    manager.create_full(BackupScope::All, &zip).unwrap();
    let local = r#"{"schemas":["rime_ice"]}"#;
    fs::write(&meta, local).unwrap();
    fs::write(&file, "local").unwrap();
    for _ in 0..2 {
        manager.restore(&zip, false, ConflictMode::Replace).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "local");
        assert_eq!(fs::read_to_string(&meta).unwrap(), local);
    }
}

#[test]
fn safety_copy_restores_standalone_dictionary() {
    let (_dir, paths, manager) = sandbox();
    let dict = paths.data_dir().join("user_dict.json");
    fs::write(&dict, r#"{"learned":{"OLD":7}}"#).unwrap();
    let input = json!({"kind":"cyime-portable","user_dict":{"learned":{"NEW":3}}});
    manager
        .import_portable(input.to_string().as_bytes(), ConflictMode::Replace)
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&dict).unwrap()).unwrap()["learned"]["NEW"],
        3
    );
    let zip = fs::read_dir(paths.backups_dir())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    manager.restore(&zip, false, ConflictMode::Replace).unwrap();
    assert_eq!(
        fs::read_to_string(&dict).unwrap(),
        r#"{"learned":{"OLD":7}}"#
    );
}

#[test]
fn unreadable_settings_cannot_replace_a_good_archive() {
    let (dir, paths, manager) = sandbox();
    let zip = dir.path().join("good.zip");
    fs::write(paths.config_file(), "page_size = 4").unwrap();
    manager.create_full(BackupScope::Settings, &zip).unwrap();
    let original = fs::read(&zip).unwrap();
    fs::write(paths.config_file(), [0xff, 0xff]).unwrap();
    assert!(manager.create_full(BackupScope::Settings, &zip).is_err());
    assert_eq!(fs::read(zip).unwrap(), original);
}

#[test]
fn archive_bytes_are_stable_after_the_source_changes() {
    let (dir, paths, manager) = sandbox();
    let phrase = paths.rime_user_dir().join("custom_phrase.txt");
    fs::write(&phrase, "before\n").unwrap();
    let archive = dir.path().join("snapshot.zip");
    manager
        .create_full(BackupScope::RimeUser, &archive)
        .unwrap();
    fs::write(&phrase, "after\n").unwrap();

    let verified = manager.verify(&archive).unwrap();
    assert!(verified.ok, "{:?}", verified.problems);
    manager
        .restore(&archive, false, ConflictMode::Replace)
        .unwrap();
    assert_eq!(fs::read_to_string(phrase).unwrap(), "before\n");
}

#[test]
fn restores_legacy_manifest_without_checksum_list() {
    let (dir, paths, manager) = sandbox();
    let archive = dir.path().join("android-v1.zip");
    let settings = br#"{"format":"cyime-linux-settings-v1","toml":"page_size = 4\n"}"#;
    let manifest = br#"{"app":"CyIME","format":1,"cyime_version":"1.16.13","scope":"all","scopes":["settings","rime_user"]}"#;
    let file = fs::File::create(&archive).unwrap();
    cyime_archive::write_snapshot(
        &file,
        [
            (full::SETTINGS_ENTRY, settings.as_slice()),
            ("custom_phrase.txt", b"legacy\n".as_slice()),
            (full::MANIFEST_ENTRY, manifest.as_slice()),
        ]
        .into_iter(),
    )
    .unwrap();
    drop(file);

    let verify = manager.verify(&archive).unwrap();
    assert!(verify.ok, "{:?}", verify.problems);
    assert_eq!(verify.manifest_version, 1);
    assert_eq!(verify.checked_files, 2);
    manager
        .restore(&archive, false, ConflictMode::Replace)
        .unwrap();
    assert_eq!(
        cyime_config::ConfigStore::load_from_path(&paths.config_file())
            .unwrap()
            .page_size,
        4
    );
    assert_eq!(
        fs::read_to_string(paths.rime_user_dir().join("custom_phrase.txt")).unwrap(),
        "legacy\n"
    );
}

#[test]
fn portable_rejects_broken_config_and_preflights_all_targets() {
    let (_dir, paths, manager) = sandbox();
    let config = paths.config_file();
    fs::write(&config, "page_size = 4").unwrap();
    let mut input = json!({"kind":"cyime-portable","settings":{"format":"cyime-linux-settings-v1","toml":"[broken"}});
    assert!(manager
        .import_portable(input.to_string().as_bytes(), ConflictMode::Replace)
        .is_err());
    assert_eq!(fs::read_to_string(&config).unwrap(), "page_size = 4");
    input["settings"]["toml"] = json!("page_size = 3");
    input["user_dict"] = json!({"learned":{"NEW":3}});
    fs::create_dir(paths.data_dir().join("user_dict.json")).unwrap();
    assert!(manager
        .import_portable(input.to_string().as_bytes(), ConflictMode::Replace)
        .is_err());
    assert_eq!(fs::read_to_string(&config).unwrap(), "page_size = 4");
}

#[test]
fn settings_only_has_no_legacy_side_effects() {
    let (dir, paths, manager) = sandbox();
    fs::write(paths.config_file(), "page_size = 4").unwrap();
    fs::create_dir_all(paths.rime_user_dir()).unwrap();
    fs::write(
        paths.rime_user_dir().join(".cyime-keys.json"),
        r#"{"keys":{}}"#,
    )
    .unwrap();
    let zip = dir.path().join("snapshot.zip");
    manager.create_full(BackupScope::All, &zip).unwrap();
    manager
        .restore(&zip, false, ConflictMode::SettingsOnly)
        .unwrap();
    assert!(!paths.state_dir().join("portable-legacy.json").exists());
}

#[test]
fn selection_privacy_directory_permissions_and_extensionless_import() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, paths, manager) = sandbox();
    let out = dir.path().join("shared");
    fs::create_dir(&out).unwrap();
    fs::set_permissions(&out, fs::Permissions::from_mode(0o775)).unwrap();
    let mut cfg = cyime_protocol::Config::default();
    cfg.backup.dir = out.display().to_string();
    cfg.backup.include_rime_user = false;
    cfg.backup.include_speech_config = false;
    fs::write(
        paths.config_file(),
        cyime_config::ConfigStore::to_toml(&cfg).unwrap(),
    )
    .unwrap();
    fs::write(
        paths.data_dir().join("user_dict.json"),
        r#"{"learned":{"private":7}}"#,
    )
    .unwrap();
    fs::write(paths.rime_user_dir().join("custom_phrase.txt"), "private").unwrap();
    fs::write(
        paths.speech_tuning_dir().join("speech_tuning.json"),
        r#"{"words":["private"]}"#,
    )
    .unwrap();

    let automatic = manager.create(false, None, None).unwrap();
    assert_eq!(
        Path::new(&automatic.archive_path).parent(),
        Some(out.as_path())
    );
    assert_eq!(automatic.files.len(), 1);
    assert_eq!(automatic.files[0].path, SETTINGS_ENTRY);
    for scope in [None, Some(BackupScope::Settings)] {
        let output = out.join("no-extension");
        manager.create(true, scope, Some(output.clone())).unwrap();
        let data = fs::read_to_string(&output).unwrap();
        let parsed: Value = serde_json::from_str(&data).unwrap();
        assert!(parsed.get("settings").is_some());
        for field in ["user_dict", "speech_tuning", "legacy"] {
            assert!(parsed.get(field).is_none());
        }
        assert!(!data.contains("private"));
        assert_eq!(
            fs::metadata(&out).unwrap().permissions().mode() & 0o777,
            0o775
        );
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(manager.verify(&output).unwrap().ok);
        fs::write(paths.config_file(), "page_size = 4").unwrap();
        manager
            .restore(&output, false, ConflictMode::Replace)
            .unwrap();
        assert_eq!(
            cyime_config::ConfigStore::load_from_path(&paths.config_file()).unwrap(),
            cfg
        );
    }
    let explicit = manager.create(true, Some(BackupScope::All), None).unwrap();
    let data: Value = serde_json::from_slice(&fs::read(explicit.archive_path).unwrap()).unwrap();
    assert_eq!(data["user_dict"]["learned"]["private"], 7);
    assert_eq!(data["speech_tuning"]["words"][0], "private");
    for portable in [false, true] {
        assert!(manager
            .create(portable, Some(BackupScope::Models), None)
            .is_err());
    }
}

#[test]
fn concurrent_archives_are_distinct_and_verified() {
    use std::sync::{Arc, Barrier};
    let (_dir, paths, manager) = sandbox();
    fs::write(paths.rime_user_dir().join("custom_phrase.txt"), "local").unwrap();
    let barrier = Arc::new(Barrier::new(8));
    let jobs: Vec<_> = (0..8)
        .map(|i| {
            let barrier = barrier.clone();
            let manager = manager.clone();
            std::thread::spawn(move || {
                let scope = if i % 2 == 0 {
                    BackupScope::All
                } else {
                    BackupScope::Settings
                };
                barrier.wait();
                manager.create(false, Some(scope), None).unwrap()
            })
        })
        .collect();
    let mut names = std::collections::BTreeSet::new();
    for job in jobs {
        let report = job.join().unwrap();
        let path = Path::new(&report.archive_path);
        assert!(names.insert(path.to_owned()));
        let verify = manager.verify(path).unwrap();
        assert!(verify.ok);
        assert_eq!(verify.checked_files, report.files.len());
    }
}

#[test]
fn verify_preview_and_import_reject_the_same_invalid_portable_data() {
    let (dir, paths, manager) = sandbox();
    let original = "page_size = 4";
    fs::write(paths.config_file(), original).unwrap();
    let input = dir.path().join("portable");
    for invalid in [
        json!({"kind":"cyime-portable","schema":"v1"}),
        json!({"kind":"cyime-portable","user_dict":[]}),
        json!({"kind":"cyime-portable","settings":{"format":"cyime-linux-settings-v1","toml":"[broken"}}),
        json!({"kind":"cyime-portable","settings":{"schema":"my_other_schema"}}),
        json!({"kind":"cyime-portable","settings":{"page_size":0}}),
    ] {
        fs::write(&input, invalid.to_string()).unwrap();
        assert!(!manager.verify(&input).unwrap().ok, "{invalid}");
        for dry in [false, true] {
            assert!(manager.restore(&input, dry, ConflictMode::Replace).is_err());
            assert_eq!(fs::read_to_string(paths.config_file()).unwrap(), original);
        }
    }
}

#[test]
fn readable_settings_are_required_even_with_a_valid_manifest() {
    let (dir, paths, manager) = sandbox();
    let archive = dir.path().join("incomplete.zip");
    let file = fs::File::create(&archive).unwrap();
    let manifest = br#"{"app":"CyIME","format":2,"scope":"settings","files":[]}"#;
    cyime_archive::write_snapshot(
        &file,
        std::iter::once((full::MANIFEST_ENTRY, manifest.as_slice())),
    )
    .unwrap();
    drop(file);
    assert!(!manager.verify(&archive).unwrap().ok);
    assert!(manager
        .restore(&archive, false, ConflictMode::Replace)
        .is_err());
    assert!(!paths.config_file().exists());
}
