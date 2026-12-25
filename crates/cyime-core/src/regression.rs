use super::*;
use cyime_protocol::*;

fn engine() -> Engine {
    Engine::new(
        Config::default(),
        Box::new(BuiltinBackend::with_builtin_dicts()),
    )
}

fn type_text(e: &mut Engine, s: &str) -> EngineSnapshot {
    for c in s.chars() {
        e.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))));
    }
    e.snapshot()
}

fn key(e: &mut Engine, k: NamedKey) -> EngineReply {
    e.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(k))))
}

fn edit(e: &mut Engine) -> EngineSnapshot {
    e.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Named(NamedKey::Return)).with_mods(Modifiers::CTRL),
    ))
    .snapshot
}

fn commit(e: &mut Engine, k: NamedKey) -> String {
    key(e, k)
        .effects
        .into_iter()
        .filter_map(|eff| match eff {
            EngineEffect::Commit { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn only_the_latest_commit_is_editable() {
    let mut e = engine();
    for action in [
        UiCommand::Key(KeyEvent::press(KeyCode::Named(NamedKey::Comma))),
        UiCommand::Deactivate,
    ] {
        type_text(&mut e, "nihao");
        assert_eq!(commit(&mut e, NamedKey::Space), "你好");
        assert!(edit(&mut e).sentence_editor.is_some());
        key(&mut e, NamedKey::Escape);
        e.command(action);
        assert!(edit(&mut e).sentence_editor.is_none());
        assert!(commit(&mut e, NamedKey::Return).is_empty());
    }
}

#[test]
fn deactivate_clears_nested_editor() {
    let mut e = engine();
    type_text(&mut e, "ni");
    assert!(edit(&mut e).sentence_editor.is_some());
    e.command(UiCommand::Deactivate);
    assert_eq!(type_text(&mut e, "hao").input_code, "hao");
}

#[test]
fn literal_url_keeps_case_and_code_is_folded() {
    let mut e = engine();
    let url = "www.a.com/AbC?Key=VaL";
    type_text(&mut e, url);
    assert_eq!(commit(&mut e, NamedKey::Return), url);
    assert_eq!(type_text(&mut e, "NiHao").input_code, "nihao");
}

#[test]
fn traditional_candidates_and_commits_match() {
    let mut e = engine();
    let mut config = e.config().clone();
    config.simplified_chinese = false;
    e.update_config(config);
    for (code, word) in [
        ("zhongguo", "中國"),
        ("hanyu", "漢語"),
        ("diannao", "電腦"),
        ("shuru", "輸入"),
        ("fanti", "繁體"),
    ] {
        assert_eq!(type_text(&mut e, code).candidates[0].text, word);
        assert_eq!(commit(&mut e, NamedKey::Space), word);
    }
}

#[test]
fn forget_is_visible_to_existing_and_future_contexts() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("user_dict.json");
    let create = || {
        let mut e = engine();
        e.set_user_dict_path(&path);
        e
    };
    let mut a = create();
    let mut b = create();
    assert_eq!(type_text(&mut a, "ni").candidates[0].text, "你");
    a.command(UiCommand::ForgetCandidate { index: 0 });
    assert_ne!(type_text(&mut b, "ni").candidates[0].text, "你");
    assert_ne!(type_text(&mut create(), "ni").candidates[0].text, "你");
    a.command(UiCommand::UndoForget);
    b.reset();
    assert_eq!(type_text(&mut b, "ni").candidates[0].text, "你");
    std::fs::write(&path, r#"{"forgotten":["你"]}"#).unwrap();
    a.reset();
    assert_ne!(type_text(&mut a, "ni").candidates[0].text, "你");
}

#[test]
fn failed_forget_cannot_report_success() {
    let root = tempfile::tempdir().unwrap();
    let mut e = engine();
    e.set_user_dict_path(root.path());
    type_text(&mut e, "ni");
    let reply = e.command(UiCommand::ForgetCandidate { index: 0 });
    assert_eq!(reply.snapshot.candidates[0].text, "你");
    assert!(reply.effects.iter().any(|eff| matches!(
        eff,
        EngineEffect::Notify {
            level: StatusLevel::Warn,
            ..
        }
    )));
}

#[test]
fn installed_model_switch_and_schema_gate() {
    let root = tempfile::tempdir().unwrap();
    let paths = XdgPaths::under(root.path());
    let mut e = Engine::with_paths(Config::default(), &paths);
    assert!(!e.snapshot().sentence_rescore_allowed);
    let models = paths.models_dir();
    let install = |version: &str, word: &str| {
        let dir = models.join("sentence-rescore-26key").join(version);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t9_rerank.vocab"), format!("{word} 1000")).unwrap();
        let state = serde_json::json!({"models":{"sentence-rescore-26key":{"current":version}}});
        atomic_write(
            &models.join("installed.json"),
            state.to_string().as_bytes(),
            0o600,
        )
        .unwrap();
    };
    install("v1", "尼");
    for schema in ["rime_ice", "double_pinyin_flypy"] {
        e.set_schema(schema).unwrap();
        let snap = type_text(&mut e, "ni");
        assert!(snap.sentence_rescore_allowed);
        assert_eq!(snap.candidates[0].text, "尼");
        e.reset();
    }
    install("v2", "你");
    assert_eq!(type_text(&mut e, "ni").candidates[0].text, "你");
    e.set_schema("wubi86").unwrap();
    assert!(!e.snapshot().sentence_rescore_allowed);
    e.set_schema("rime_ice").unwrap();
    let mut config = e.config().clone();
    config.engine.sentence_rescore = false;
    assert!(!e.update_config(config).snapshot.sentence_rescore_allowed);
}
