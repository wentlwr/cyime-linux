use cyime_protocol::*;
use cyime_core::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn engine_with(mut config: Config) -> Engine {
    config.schema = config.schema.clone();
    Engine::with_dicts(config)
}

fn engine_for(schema: &str) -> Engine {
    let mut config = Config::default();
    config.schema = schema.to_string();
    Engine::with_dicts(config)
}

fn press(engine: &mut Engine, code: KeyCode) -> EngineReply {
    engine.command(UiCommand::Key(KeyEvent::press(code)))
}

fn press_named(engine: &mut Engine, key: NamedKey) -> EngineReply {
    press(engine, KeyCode::Named(key))
}

fn press_char(engine: &mut Engine, c: char) -> EngineReply {
    press(engine, KeyCode::Char(c))
}

fn type_str(engine: &mut Engine, s: &str) -> EngineReply {
    let mut reply = engine.command(UiCommand::Escape);
    for ch in s.chars() {
        reply = press_char(engine, ch);
    }
    reply
}

fn commits(reply: &EngineReply) -> Vec<(String, CommitSource)> {
    reply
        .effects
        .iter()
        .filter_map(|e| match e {
            EngineEffect::Commit { text, source } => Some((text.clone(), *source)),
            _ => None,
        })
        .collect()
}

fn forward_keys(reply: &EngineReply) -> Vec<KeyEvent> {
    reply
        .effects
        .iter()
        .filter_map(|e| match e {
            EngineEffect::ForwardKey(k) => Some(k.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn full_pinyin_nihao_and_commit() {
    let mut engine = engine_for("rime_ice");
    let reply = type_str(&mut engine, "nihao");
    assert!(reply.accepted);
    let snap = &reply.snapshot;
    assert!(snap.composing);
    assert_eq!(snap.input_code, "nihao");
    assert_eq!(snap.schema_id, "rime_ice");
    assert_eq!(snap.schema_kind, SchemaKind::FullPinyin);
    assert_eq!(snap.candidates[0].text, "你好");
    assert_eq!(snap.preedit.text, "ni hao");
    assert!(snap.preedit.style == PreeditStyle::Composition);

    let reply = press_named(&mut engine, NamedKey::Space);
    assert_eq!(commits(&reply), vec![("你好".to_string(), CommitSource::Engine)]);
    assert!(!reply.snapshot.composing);
    assert!(reply.snapshot.candidates.is_empty());
    let stats = engine.stats();
    assert_eq!(stats.commits, 1);
    assert_eq!(stats.candidates_committed, 1);
    assert_eq!(stats.keys_routed, 6);
    assert_eq!(stats.asr_sessions, 0);
}

#[test]
fn expanded_dictionary_keeps_common_phrase_candidates() {
    let mut full = engine_for("rime_ice");
    let reply = type_str(&mut full, "wenhao");
    let texts: Vec<&str> = reply.snapshot.candidates.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts[0], "问号");
    assert!(texts.contains(&"文豪"));
    assert!(texts.contains(&"文号"));
    let reply = type_str(&mut full, "wenfa");
    assert_eq!(reply.snapshot.candidates[0].text, "文法");
    assert!(reply.snapshot.candidates.iter().any(|c| c.text == "问法"));

    let mut flypy = engine_for("double_pinyin_flypy");
    let reply = type_str(&mut flypy, "wfhc");
    let texts: Vec<&str> = reply.snapshot.candidates.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts[0], "问号");
    assert!(texts.contains(&"文豪"));
}

#[test]
fn double_pinyin_flypy_and_ziranma() {
    let mut flypy = engine_for("double_pinyin_flypy");
    let reply = type_str(&mut flypy, "nihc");
    assert_eq!(reply.snapshot.schema_kind, SchemaKind::DoublePinyin);
    assert_eq!(reply.snapshot.input_code, "nihc");
    assert_eq!(reply.snapshot.candidates[0].text, "你好");
    assert_eq!(reply.snapshot.preedit.text, "ni hao");
    let reply = press_named(&mut flypy, NamedKey::Space);
    assert_eq!(commits(&reply), vec![("你好".to_string(), CommitSource::Engine)]);

    let mut ziranma = engine_for("double_pinyin");
    let reply = type_str(&mut ziranma, "nihk");
    assert_eq!(reply.snapshot.schema_id, "double_pinyin");
    assert_eq!(reply.snapshot.candidates[0].text, "你好");
    assert_eq!(reply.snapshot.preedit.text, "ni hao");

    // The same raw code decodes differently per scheme; flypy "nij" is "nian", not "nihao".
    let mut flypy2 = engine_for("double_pinyin_flypy");
    let reply2 = type_str(&mut flypy2, "nij");
    assert!(!reply2.snapshot.candidates.is_empty());
    assert_ne!(reply2.snapshot.candidates[0].text, "你好");
}

#[test]
fn wubi86_basic() {
    let mut engine = engine_for("wubi86");
    let reply = type_str(&mut engine, "wq");
    assert_eq!(reply.snapshot.schema_kind, SchemaKind::Wubi);
    assert!(reply.snapshot.candidates.iter().any(|c| c.text == "你"));
    assert_eq!(reply.snapshot.candidates[0].text, "你");
    let reply = press_named(&mut engine, NamedKey::Space);
    assert_eq!(commits(&reply), vec![("你".to_string(), CommitSource::Engine)]);

    let mut engine = engine_for("wubi86");
    let reply = type_str(&mut engine, "wqvb");
    assert!(reply.snapshot.candidates.iter().any(|c| c.text == "你好"));
    assert_eq!(reply.snapshot.preedit.text, "wqvb");
}

#[test]
fn builtin_schemas_metadata() {
    let engine = engine_for("rime_ice");
    let schemas = engine.schemas();
    let ids: Vec<&str> = schemas.iter().map(|s| s.id.as_str()).collect();
    for expected in [
        "rime_ice",
        "double_pinyin_flypy",
        "double_pinyin",
        "double_pinyin_ms",
        "double_pinyin_ziguang",
        "double_pinyin_abc",
        "wubi86",
    ] {
        assert!(ids.contains(&expected), "missing schema {expected}");
    }
    for s in &schemas {
        assert!(s.builtin);
        assert!(s.enabled);
        assert_eq!(
            s.sentence_rescore,
            schema_allows_sentence_rescore(&s.id, s.kind)
        );
    }
    let wubi = schemas.iter().find(|s| s.id == "wubi86").unwrap();
    assert!(!wubi.sentence_rescore);
    let flypy = schemas.iter().find(|s| s.id == "double_pinyin_flypy").unwrap();
    assert!(flypy.sentence_rescore);
    assert!(flypy.double_pinyin.is_some());
}

#[test]
fn paging_and_digit_selection() {
    let mut config = Config::default();
    config.page_size = 3;
    config.candidate.page_size = 3;
    let mut engine = engine_with(config);
    let reply = type_str(&mut engine, "ni");
    let snap = &reply.snapshot;
    assert!(snap.page.total > 3, "expected more than one page, got {}", snap.page.total);
    assert_eq!(snap.page.page, 0);
    assert_eq!(snap.page.page_size, 3);
    assert!(!snap.page.has_prev);
    assert!(snap.page.has_next);
    let page1_first = snap.candidates[3].text.clone();

    let reply = press_named(&mut engine, NamedKey::Down);
    assert_eq!(reply.snapshot.page.page, 1);
    assert!(reply.snapshot.page.has_prev);
    let reply = press_char(&mut engine, '1');
    assert_eq!(commits(&reply), vec![(page1_first, CommitSource::Engine)]);

    // Clamping at both ends of the page range.
    let mut engine = engine_with({
        let mut c = Config::default();
        c.page_size = 3;
        c.candidate.page_size = 3;
        c
    });
    type_str(&mut engine, "ni");
    let reply = engine.command(UiCommand::Page { delta: 100 });
    assert!(!reply.snapshot.page.has_next);
    let last_page = reply.snapshot.page.page;
    assert!(last_page >= 1);
    let reply = engine.command(UiCommand::Page { delta: -100 });
    assert_eq!(reply.snapshot.page.page, 0);

    // Digit selecting on page 0 chooses the visible local index.
    let mut engine = engine_with({
        let mut c = Config::default();
        c.page_size = 3;
        c.candidate.page_size = 3;
        c
    });
    let reply = type_str(&mut engine, "ni");
    let page0: Vec<String> = reply.snapshot.page_candidates().iter().map(|c| c.text.clone()).collect();
    let reply = press_char(&mut engine, '2');
    assert_eq!(commits(&reply), vec![(page0[1].clone(), CommitSource::Engine)]);
}

#[test]
fn digits_select_can_be_disabled() {
    let mut config = Config::default();
    config.candidate.digits_select = false;
    let mut engine = engine_with(config);
    type_str(&mut engine, "ni");
    let reply = press_char(&mut engine, '2');
    assert!(commits(&reply).is_empty());
    assert!(reply.snapshot.composing);
    assert_eq!(forward_keys(&reply).len(), 1);
}

#[test]
fn escape_return_backspace_and_shift() {
    let mut engine = engine_for("rime_ice");
    let reply = type_str(&mut engine, "nihao");
    assert_eq!(reply.snapshot.input_code, "nihao");
    let reply = press_named(&mut engine, NamedKey::BackSpace);
    assert_eq!(reply.snapshot.input_code, "niha");
    assert!(reply.snapshot.candidates.iter().any(|c| c.text.starts_with("你")));

    let reply = press_named(&mut engine, NamedKey::Escape);
    assert!(reply.effects.is_empty());
    assert!(!reply.snapshot.composing);
    assert_eq!(reply.snapshot.input_code, "");

    type_str(&mut engine, "nihao");
    let reply = press_named(&mut engine, NamedKey::Return);
    assert_eq!(commits(&reply), vec![("nihao".to_string(), CommitSource::RawInput)]);
    assert!(!reply.snapshot.composing);

    // Shift toggles ASCII; letters are forwarded untouched while ASCII mode is active.
    let reply = press_named(&mut engine, NamedKey::ShiftL);
    assert!(reply.snapshot.ascii_mode);
    let reply = press_char(&mut engine, 'a');
    assert_eq!(forward_keys(&reply), vec![KeyEvent::press(KeyCode::Char('a'))]);
    assert!(!reply.snapshot.composing);
    let reply = press_named(&mut engine, NamedKey::ShiftR);
    assert!(!reply.snapshot.ascii_mode);

    // ASCII mode also forwards punctuation.
    let reply = press_named(&mut engine, NamedKey::ShiftL);
    assert!(reply.snapshot.ascii_mode);
    let reply = press_char(&mut engine, ',');
    assert_eq!(forward_keys(&reply), vec![KeyEvent::press(KeyCode::Char(','))]);
}

#[test]
fn shift_while_composing_commits_raw_input_and_toggles_ascii() {
    let mut engine = engine_for("rime_ice");
    let reply = type_str(&mut engine, "jixu");
    assert!(reply.snapshot.composing);
    assert!(!reply.snapshot.candidates.is_empty());
    assert!(!reply.snapshot.ascii_mode);

    let reply = press_named(&mut engine, NamedKey::ShiftL);
    assert_eq!(commits(&reply), vec![("jixu".to_string(), CommitSource::RawInput)]);
    assert!(reply.snapshot.ascii_mode);
    assert!(!reply.snapshot.composing);
    assert!(reply.snapshot.input_code.is_empty());
    assert!(reply.snapshot.candidates.is_empty());
    assert!(forward_keys(&reply).is_empty());

    let reply = press_char(&mut engine, 'a');
    assert!(commits(&reply).is_empty());
    assert_eq!(forward_keys(&reply), vec![KeyEvent::press(KeyCode::Char('a'))]);

    let reply = press_named(&mut engine, NamedKey::ShiftR);
    assert!(!reply.snapshot.ascii_mode);
    assert!(commits(&reply).is_empty());
}

#[test]
fn keypad_enter_commits_raw_input_and_sentence_editor() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "jixu");
    let reply = press_named(&mut engine, NamedKey::KPEnter);
    assert_eq!(commits(&reply), vec![("jixu".to_string(), CommitSource::RawInput)]);
    assert!(!reply.snapshot.composing);
    assert!(forward_keys(&reply).is_empty());

    type_str(&mut engine, "nihao");
    let reply = press_named(&mut engine, NamedKey::Space);
    assert_eq!(commits(&reply).first().map(|c| c.1), Some(CommitSource::Engine));
    let reply = engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Named(NamedKey::Return)).with_mods(Modifiers::CTRL),
    ));
    assert!(reply.snapshot.sentence_editor.is_some());
    let reply = press_named(&mut engine, NamedKey::KPEnter);
    assert!(reply.snapshot.sentence_editor.is_none());
    assert_eq!(commits(&reply).first().map(|c| c.1), Some(CommitSource::SentenceEdit));
}


#[test]
fn caps_lock_letters_are_uppercase_in_chinese_and_ascii_modes() {
    let mut lock = Modifiers::NONE;
    lock.insert(Modifiers::LOCK);
    for schema in ["rime_ice", "double_pinyin_flypy"] {
        let mut engine = engine_for(schema);
        let reply = engine.command(UiCommand::Key(
            KeyEvent::press(KeyCode::Char('a')).with_mods(lock),
        ));
        assert_eq!(commits(&reply), vec![("A".to_string(), CommitSource::Engine)]);
        assert!(!reply.snapshot.composing);
        assert!(reply.snapshot.candidates.is_empty());
    }

    let mut config = Config::default();
    config.ascii_mode = true;
    let mut ascii_engine = engine_with(config);
    let reply = ascii_engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Char('b')).with_mods(lock),
    ));
    assert_eq!(commits(&reply), vec![("B".to_string(), CommitSource::Engine)]);

    // Shift with CapsLock restores lower case, matching normal keyboard semantics.
    let mut lock_shift = lock;
    lock_shift.insert(Modifiers::SHIFT);
    let mut engine = engine_for("rime_ice");
    let reply = engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Char('a')).with_mods(lock_shift),
    ));
    assert_eq!(commits(&reply), vec![("a".to_string(), CommitSource::Engine)]);

    // Control shortcuts stay forwarded so application shortcuts keep working.
    let mut lock_ctrl = lock;
    lock_ctrl.insert(Modifiers::CTRL);
    let reply = engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Char('a')).with_mods(lock_ctrl),
    ));
    assert!(commits(&reply).is_empty());
    assert_eq!(forward_keys(&reply).len(), 1);
}

#[test]
fn caps_lock_flushes_composition_before_uppercase_letter() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "ni");
    let mut lock = Modifiers::NONE;
    lock.insert(Modifiers::LOCK);
    let reply = engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Char('a')).with_mods(lock),
    ));
    assert_eq!(
        commits(&reply),
        vec![
            ("你".to_string(), CommitSource::Engine),
            ("A".to_string(), CommitSource::Engine),
        ]
    );
    assert!(!reply.snapshot.composing);
}

#[test]
fn default_page_keys_include_minus_equal_and_plus() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "shi");
    assert!(engine.snapshot().candidates.len() > 5);
    assert_eq!(engine.snapshot().page.page, 0);
    let reply = press_named(&mut engine, NamedKey::Equal);
    assert_eq!(reply.snapshot.page.page, 1);
    assert!(commits(&reply).is_empty());
    let reply = press_named(&mut engine, NamedKey::Minus);
    assert_eq!(reply.snapshot.page.page, 0);
    let reply = press_named(&mut engine, NamedKey::Plus);
    assert_eq!(reply.snapshot.page.page, 1);
    let reply = press_named(&mut engine, NamedKey::Minus);
    assert_eq!(reply.snapshot.page.page, 0);
    let reply = press_named(&mut engine, NamedKey::Down);
    assert_eq!(reply.snapshot.page.page, 1);
    let reply = press_named(&mut engine, NamedKey::Up);
    assert_eq!(reply.snapshot.page.page, 0);
    let reply = press_named(&mut engine, NamedKey::PageDown);
    assert_eq!(reply.snapshot.page.page, 1);
    let reply = press_named(&mut engine, NamedKey::PageUp);
    assert_eq!(reply.snapshot.page.page, 0);
}

#[test]
fn release_and_repeat_are_ignored() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "ni");
    let rev = engine.revision();
    let stats_before = engine.stats();

    let mut release = KeyEvent::press(KeyCode::Char('h'));
    release.release = true;
    let reply = engine.apply(CommandEnvelope::new(rev, UiCommand::Key(release)));
    assert!(reply.accepted);
    assert!(reply.effects.is_empty());
    assert_eq!(reply.snapshot.input_code, "ni");
    assert_eq!(reply.snapshot.revision, rev + 1);

    let mut repeat = KeyEvent::press(KeyCode::Char('a'));
    repeat.repeat = true;
    let reply = engine.apply(CommandEnvelope::new(rev + 1, UiCommand::Key(repeat)));
    assert!(reply.accepted);
    assert!(reply.effects.is_empty());
    assert_eq!(reply.snapshot.input_code, "ni");
    let stats = engine.stats();
    assert_eq!(stats.keys_routed, stats_before.keys_routed);
}

#[test]
fn ascii_mode_passthrough_and_toggle() {
    let mut config = Config::default();
    config.ascii_mode = true;
    let mut engine = engine_with(config);
    let reply = press_char(&mut engine, 'n');
    assert_eq!(forward_keys(&reply), vec![KeyEvent::press(KeyCode::Char('n'))]);
    assert!(!reply.snapshot.composing);
    let reply = press_char(&mut engine, ',');
    assert_eq!(forward_keys(&reply), vec![KeyEvent::press(KeyCode::Char(','))]);

    let reply = engine.command(UiCommand::SetMode {
        ascii: Some(false),
        full_width: None,
        simplified_chinese: None,
        emoji_enabled: None,
    });
    assert!(!reply.snapshot.ascii_mode);
    let reply = press_char(&mut engine, ',');
    assert_eq!(commits(&reply), vec![("，".to_string(), CommitSource::Engine)]);

    // Follow-mode full-width mapping; disabled schemas fall back to ASCII punctuation.
    let mut engine = engine_for("wubi86");
    let reply = press_char(&mut engine, ',');
    assert_eq!(commits(&reply), vec![(",".to_string(), CommitSource::Engine)]);
    let mut engine = engine_for("rime_ice");
    let reply = press_char(&mut engine, '.');
    assert_eq!(commits(&reply), vec![("。".to_string(), CommitSource::Engine)]);
}

#[test]
fn composing_punctuation_commits_selection_then_punct() {
    let mut engine = engine_for("rime_ice");
    set_page_size(&mut engine, 5);
    type_str(&mut engine, "nihao");
    let rev = engine.revision();
    let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(','))));
    assert_eq!(reply.snapshot.revision, rev + 1);
    assert_eq!(
        commits(&reply),
        vec![
            ("你好".to_string(), CommitSource::Engine),
            ("，".to_string(), CommitSource::Engine),
        ]
    );
    assert!(!reply.snapshot.composing);
}

fn set_page_size(engine: &mut Engine, size: usize) {
    let mut config = engine.config().clone();
    config.page_size = size;
    config.candidate.page_size = size;
    let reply = engine.update_config(config);
    assert!(reply.accepted);
}

#[test]
fn stale_revision_rejected_without_state_change() {
    let mut engine = engine_for("rime_ice");
    let reply = press_char(&mut engine, 'n');
    let rev = reply.snapshot.revision;
    assert_eq!(rev, 1);

    let stale = engine.apply(CommandEnvelope::new(
        rev - 1,
        UiCommand::Key(KeyEvent::press(KeyCode::Char('i'))),
    ));
    assert!(!stale.accepted);
    assert!(stale.effects.is_empty());
    assert_eq!(stale.snapshot.revision, rev);
    assert_eq!(stale.snapshot.input_code, "n");
    let stats = engine.stats();
    assert_eq!(stats.stale_commands_rejected, 1);

    let fresh = engine.apply(CommandEnvelope::new(
        rev,
        UiCommand::Key(KeyEvent::press(KeyCode::Char('i'))),
    ));
    assert!(fresh.accepted);
    assert_eq!(fresh.snapshot.revision, rev + 1);
    assert_eq!(fresh.snapshot.input_code, "ni");
}

#[test]
fn sentence_editor_from_composition() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "nihao");
    let reply = engine.command(UiCommand::OpenSentenceEditor { index: None });
    let ed = reply.snapshot.sentence_editor.clone().expect("editor active");
    assert!(ed.active);
    assert_eq!(ed.sentence, "你好");
    assert_eq!(ed.input, "nihao");
    assert_eq!(ed.readings, vec!["ni".to_string(), "hao".to_string()]);
    assert_eq!(ed.boundaries, vec![0, 1, 2]);
    assert_eq!((ed.selection_start, ed.selection_end), (0, 2));
    assert_eq!(ed.candidates[0].text, "你好");

    // Shrink the selection to the first syllable to get single-character alternatives.
    let reply = engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ShrinkRight));
    let ed = reply.snapshot.sentence_editor.clone().unwrap();
    assert_eq!((ed.selection_start, ed.selection_end), (0, 1));
    assert!(ed.candidates.len() >= 2, "expected alternatives, got {:?}", ed.candidates);
    assert_eq!(ed.candidates[0].text, "你");
    let alt = ed.candidates[1].text.clone();
    let reply = engine.command(UiCommand::SentenceEdit(SentenceEditCommand::Select { index: 1 }));
    assert_eq!(reply.snapshot.sentence_editor.as_ref().unwrap().sentence, format!("{alt}好"));
    let reply = engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ExtendRight));
    assert_eq!(
        (reply.snapshot.sentence_editor.as_ref().unwrap().selection_start, reply.snapshot.sentence_editor.as_ref().unwrap().selection_end),
        (0, 2)
    );

    let reply = engine.command(UiCommand::SentenceEdit(SentenceEditCommand::Commit));
    assert_eq!(
        reply.effects,
        vec![
            EngineEffect::DeleteSurrounding { before: 0, after: 0 },
            EngineEffect::Commit {
                text: format!("{alt}好"),
                source: CommitSource::SentenceEdit
            }
        ]
    );
    assert!(reply.snapshot.sentence_editor.is_none());
    assert!(!reply.snapshot.composing);
    assert_eq!(engine.stats().sentence_edits, 1);
}

#[test]
fn sentence_editor_from_committed_has_delete_surrounding() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "nihao");
    press_named(&mut engine, NamedKey::Space);

    // ctrl+Return opens the sentence editor for the last committed word (not raw commit).
    let reply = engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Named(NamedKey::Return)).with_mods(Modifiers::CTRL),
    ));
    assert!(!commits(&reply).iter().any(|(_, s)| *s == CommitSource::RawInput));
    let ed = reply
        .snapshot
        .sentence_editor
        .clone()
        .expect("editor opens from last commit");
    assert_eq!(ed.sentence, "你好");
    assert_eq!(ed.readings, vec!["ni".to_string(), "hao".to_string()]);
    let reply = engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ShrinkRight));
    let ed = reply.snapshot.sentence_editor.clone().unwrap();
    assert_eq!(ed.candidates[0].text, "你");
    let alt = ed.candidates[1].text.clone();
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::Select { index: 1 }));
    let reply = engine.command(UiCommand::SentenceEdit(SentenceEditCommand::Commit));
    assert_eq!(
        reply.effects,
        vec![
            EngineEffect::DeleteSurrounding { before: 2, after: 0 },
            EngineEffect::Commit {
                text: format!("{alt}好"),
                source: CommitSource::SentenceEdit
            }
        ]
    );
}

#[test]
fn sentence_editor_selection_movement_and_cancel() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "nihao");
    engine.command(UiCommand::OpenSentenceEditor { index: None });

    let span = |e: &Engine| {
        let ed = e.snapshot().sentence_editor.unwrap();
        (ed.selection_start, ed.selection_end)
    };
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ShrinkLeft));
    assert_eq!(span(&engine), (1, 2));
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ExtendLeft));
    assert_eq!(span(&engine), (0, 2));
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ShrinkRight));
    assert_eq!(span(&engine), (0, 1));
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::MoveRight));
    assert_eq!(span(&engine), (1, 2));
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::MoveLeft));
    assert_eq!(span(&engine), (0, 1));
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ExtendRight));
    assert_eq!(span(&engine), (0, 2));

    // Single-character alternatives for the first character contain 你/尼/泥-like options.
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::ShrinkRight));
    let ed = engine.snapshot().sentence_editor.unwrap();
    assert_eq!((ed.selection_start, ed.selection_end), (0, 1));
    assert!(ed.candidates.len() >= 3);
    let first_text = ed.sentence.clone();
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::NextCandidate));
    let ed = engine.snapshot().sentence_editor.unwrap();
    assert_ne!(ed.sentence, first_text);
    assert_eq!(ed.sentence.chars().count(), 2);
    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::PrevCandidate));
    assert_eq!(engine.snapshot().sentence_editor.unwrap().sentence, first_text);

    engine.command(UiCommand::SentenceEdit(SentenceEditCommand::Cancel));
    let snap = engine.snapshot();
    assert!(snap.sentence_editor.is_none());
    assert!(snap.composing, "cancel keeps the composition");
}

#[test]
fn forget_and_undo_and_pinned() {
    let mut engine = engine_for("rime_ice");
    let reply = type_str(&mut engine, "ni");
    let first = reply.snapshot.candidates[0].text.clone();
    let global_idx = reply.snapshot.candidates[0].engine_index.unwrap() as usize;

    let reply = engine.command(UiCommand::ForgetCandidate { index: 0 });
    assert!(reply.snapshot.candidates.iter().all(|c| c.text != first));
    assert_eq!(engine.stats().forgets, 1);
    assert_eq!(reply.snapshot.candidates[0].engine_index.map(|i| i as usize), Some(0));

    let reply = engine.command(UiCommand::UndoForget);
    assert!(reply.snapshot.candidates.iter().any(|c| c.text == first));
    assert_eq!(reply.snapshot.candidates[0].text, first);
    assert_eq!(reply.snapshot.candidates[0].engine_index.map(|i| i as usize), Some(global_idx));

}

#[test]
fn keymap_shift_delete_forgets() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "ni");
    let highlighted = engine.snapshot().candidates[0].text.clone();
    let reply = engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Named(NamedKey::Delete)).with_mods(Modifiers::SHIFT),
    ));
    assert!(reply.snapshot.candidates.iter().all(|c| c.text != highlighted));
    assert_eq!(engine.stats().forgets, 1);
}

fn tmp_user_dict() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("user_dict.json");
    (dir, path)
}

#[test]
fn user_dict_learning_persists() {
    let (_dir, path) = tmp_user_dict();
    let mut engine = engine_for("rime_ice");
    engine.set_user_dict_path(&path);
    let reply = type_str(&mut engine, "ni");
    let target = reply.snapshot.candidates[5].text.clone();
    assert!(target != reply.snapshot.candidates[0].text);
    let reply = engine.command(UiCommand::SelectCandidateGlobal { index: 5 });
    assert_eq!(commits(&reply), vec![(target.clone(), CommitSource::Engine)]);
    let saved = std::fs::read_to_string(&path).unwrap();
    let saved_json: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert!(saved_json["learned"].get(&target).is_some(), "saved: {saved}");

    let mut engine2 = engine_for("rime_ice");
    engine2.set_user_dict_path(&path);
    let reply = type_str(&mut engine2, "ni");
    assert_eq!(reply.snapshot.candidates[0].text, target);
    assert!(reply.snapshot.candidates[0].learned);
}

#[test]
fn pinned_candidate_ranks_first() {
    let mut backend = BuiltinBackend::with_builtin_dicts();
    backend.pin_word("泥");
    let mut config = Config::default();
    config.schema = "rime_ice".to_string();
    let mut engine = Engine::new(config, Box::new(backend));
    let reply = type_str(&mut engine, "ni");
    assert_eq!(reply.snapshot.candidates[0].text, "泥");
    assert!(reply.snapshot.candidates[0].learned);
}

#[test]
fn max_candidates_and_sentence_length() {
    let mut config = Config::default();
    config.engine.max_candidates = 5;
    let mut engine = engine_with(config);
    let reply = type_str(&mut engine, "ni");
    assert_eq!(reply.snapshot.candidates.len(), 5);
    assert_eq!(reply.snapshot.page.total, 5);

    let mut config = Config::default();
    config.engine.max_candidates = 100;
    config.engine.max_sentence_length = 2;
    let mut engine = engine_with(config);
    let reply = type_str(&mut engine, "woaibeijing");
    // Sentence candidate would exceed the 2-char cap and is filtered out.
    assert!(reply.snapshot.candidates.iter().all(|c| c.text.chars().count() <= 2));
    assert!(reply.snapshot.candidates.iter().all(|c| c.text != "我爱北京"));
}

#[test]
fn sentence_concatenation_generates_sentence_candidate() {
    let mut config = Config::default();
    config.engine.max_sentence_length = 32;
    let mut engine = engine_with(config);
    let reply = type_str(&mut engine, "woaibeijing");
    assert!(
        reply.snapshot.candidates.iter().any(|c| c.text == "我爱北京"),
        "candidates: {:?}",
        reply.snapshot.candidates.iter().map(|c| &c.text).collect::<Vec<_>>()
    );
}

#[test]
fn aux_filter_panel_double_pinyin() {
    let mut engine = engine_for("double_pinyin_flypy");
    let reply = type_str(&mut engine, "nihc");
    let before = reply.snapshot.candidates.clone();
    assert!(before.iter().any(|c| c.text == "你好"));

    let reply = press_char(&mut engine, '`');
    assert!(reply.snapshot.aux.open);
    assert_eq!(reply.snapshot.aux.kind, AuxKind::Pinyin);
    assert_eq!(reply.snapshot.aux.active_filter, None);
    assert!(!reply.snapshot.aux.label.is_empty());

    let reply = press_char(&mut engine, 'r');
    assert_eq!(reply.snapshot.aux.active_filter, Some("r".to_string()));
    assert!(reply.snapshot.candidates.iter().any(|c| c.text == "你好"));
    let filtered_count = reply.snapshot.candidates.len();
    assert!(filtered_count <= before.len());
    assert!(!reply.snapshot.candidates.is_empty());
    assert!(reply.snapshot.page.page == 0);

    let reply = press_char(&mut engine, 'x');
    assert_eq!(reply.snapshot.aux.active_filter, Some("rx".to_string()));
    assert_eq!(reply.snapshot.candidates[0].text, "你好");

    // AuxSnapshot mirrors the engine snapshot.
    let aux_snap = engine.aux_snapshot();
    let snap = engine.snapshot();
    assert_eq!(aux_snap.aux, snap.aux);
    assert_eq!(aux_snap.preedit, snap.preedit);
    assert_eq!(aux_snap.candidates, snap.candidates);
    assert_eq!(aux_snap.input_code, "nihc");
    assert!(aux_snap.aux.open);

    // Backspace narrows and finally closes the filter.
    let reply = press_named(&mut engine, NamedKey::BackSpace);
    assert_eq!(reply.snapshot.aux.active_filter, Some("r".to_string()));
    let reply = press_named(&mut engine, NamedKey::BackSpace);
    assert_eq!(reply.snapshot.aux.active_filter, None);
    assert!(reply.snapshot.aux.open);
    let reply = press_named(&mut engine, NamedKey::BackSpace);
    assert!(!reply.snapshot.aux.open);
    assert_eq!(reply.snapshot.candidates, before);
    assert_eq!(reply.snapshot.input_code, "nihc");

    let reply = press_char(&mut engine, '`');
    assert!(reply.snapshot.aux.open);
    let reply = press_char(&mut engine, '`');
    assert!(!reply.snapshot.aux.open);

    // Non-double-pinyin schemas do not open the aux panel.
    let mut full = engine_for("rime_ice");
    type_str(&mut full, "nihao");
    let reply = press_char(&mut full, '`');
    assert!(!reply.snapshot.aux.open);
}

#[test]
fn sentence_rescorer_only_for_allowed_schema_and_model() {
    struct MarkerRescorer {
        calls: Arc<AtomicUsize>,
    }
    impl SentenceRescorer for MarkerRescorer {
        fn rescore(&mut self, _input: &str, _schema: &str, candidates: &mut Vec<Candidate>) {
            self.calls.fetch_add(1, Ordering::SeqCst);
            candidates.insert(0, Candidate::new("RESCORED"));
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let mut engine = engine_for("rime_ice");
    engine.set_sentence_rescorer(Some(Box::new(MarkerRescorer {
        calls: calls.clone(),
    })));
    engine.set_sentence_model_available(false);
    let reply = type_str(&mut engine, "nihao");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!reply.snapshot.sentence_rescore_allowed);
    assert!(reply.snapshot.candidates.iter().all(|c| c.text != "RESCORED"));

    engine.set_sentence_model_available(true);
    assert!(engine.snapshot().sentence_rescore_allowed);
    let reply = press_named(&mut engine, NamedKey::BackSpace);
    assert!(calls.load(Ordering::SeqCst) >= 1);
    assert_eq!(reply.snapshot.candidates[0].text, "RESCORED");

    // Save candidate count sanity: rescorer ran only once for this refresh.
    let calls_before = calls.load(Ordering::SeqCst);
    let reply = press_named(&mut engine, NamedKey::BackSpace);
    assert_eq!(calls.load(Ordering::SeqCst), calls_before + 1);
    assert_eq!(reply.snapshot.candidates[0].text, "RESCORED");

    // Wubi is never allowed, even with a model and rescorer configured.
    let calls = Arc::new(AtomicUsize::new(0));
    let mut wubi = engine_for("wubi86");
    wubi.set_sentence_rescorer(Some(Box::new(MarkerRescorer {
        calls: calls.clone(),
    })));
    wubi.set_sentence_model_available(true);
    assert!(!wubi.snapshot().sentence_rescore_allowed);
    let reply = type_str(&mut wubi, "wq");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(reply.snapshot.candidates.iter().all(|c| c.text != "RESCORED"));

    // Double pinyin (allowed schema) invokes the rescorer when the model is available.
    let calls = Arc::new(AtomicUsize::new(0));
    let mut flypy = engine_for("double_pinyin_flypy");
    flypy.set_sentence_rescorer(Some(Box::new(MarkerRescorer {
        calls: calls.clone(),
    })));
    flypy.set_sentence_model_available(true);
    assert!(flypy.snapshot().sentence_rescore_allowed);
    type_str(&mut flypy, "nihc");
    assert!(calls.load(Ordering::SeqCst) >= 1);

    // Config-level opt-out disables rescoring.
    let mut config = Config::default();
    config.engine.sentence_rescore = false;
    let mut off = engine_with(config);
    let calls = Arc::new(AtomicUsize::new(0));
    off.set_sentence_rescorer(Some(Box::new(MarkerRescorer {
        calls: calls.clone(),
    })));
    off.set_sentence_model_available(true);
    assert!(!off.snapshot().sentence_rescore_allowed);
    type_str(&mut off, "nihao");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn keymap_overrides_and_passthrough() {
    let mut config = Config::default();
    config.keymap.next_page = vec!["Tab".to_string()];
    config.keymap.previous_page = vec!["shift+Tab".to_string()];
    config.keymap.passthrough = vec!["F5".to_string()];
    config.page_size = 3;
    config.candidate.page_size = 3;
    let mut engine = engine_with(config);
    type_str(&mut engine, "ni");
    let reply = press_named(&mut engine, NamedKey::Tab);
    assert_eq!(reply.snapshot.page.page, 1);
    let reply = engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Named(NamedKey::Tab)).with_mods(Modifiers::SHIFT),
    ));
    assert_eq!(reply.snapshot.page.page, 0);

    let reply = press_named(&mut engine, NamedKey::F5);
    assert_eq!(forward_keys(&reply), vec![KeyEvent::press(KeyCode::Named(NamedKey::F5))]);
    assert!(reply.snapshot.composing);
}

#[test]
fn config_reload_and_schema_switch_and_snapshot_consistency() {
    let mut engine = engine_for("rime_ice");
    engine.set_context_id(42);
    engine.set_client_supports_inline_preedit(true);
    type_str(&mut engine, "nihao");
    let snap = engine.snapshot();
    assert_eq!(snap.context_id, 42);
    assert_eq!(snap.preedit.style, PreeditStyle::Inline);
    assert!(snap.rime_ready);
    assert_eq!(snap.page.total, snap.candidates.len());
    assert_eq!(decorate_candidates(&snap.candidates, 0).len(), snap.candidates.len());

    let mut config = engine.config().clone();
    config.page_size = 4;
    config.candidate.page_size = 4;
    config.inline_preedit = false;
    let reply = engine.update_config(config);
    assert!(reply.accepted);
    assert_eq!(reply.snapshot.page.page_size, 4);
    assert_eq!(engine.config().page_size, 4);
    assert!(reply.snapshot.composing, "update_config keeps composition");
    assert_eq!(reply.snapshot.input_code, "nihao");
    let _ = snap;

    let reply = engine.set_schema("double_pinyin_flypy").unwrap();
    assert_eq!(reply.snapshot.schema_id, "double_pinyin_flypy");
    assert_eq!(reply.snapshot.schema_kind, SchemaKind::DoublePinyin);
    assert!(!reply.snapshot.composing);
    assert!(reply.snapshot.sentence_rescore_allowed == false); // model not available yet

    let reply = engine.command(UiCommand::ReloadConfig);
    assert!(reply.accepted);

    // Invalid config is rejected without changing state.
    let mut bad = engine.config().clone();
    bad.page_size = 1;
    let rev_before = engine.revision();
    let reply = engine.update_config(bad);
    assert!(!reply.accepted);
    assert_eq!(reply.snapshot.revision, rev_before);
    assert_eq!(engine.revision(), rev_before);
}

#[test]
fn reset_and_deactivate_clear_composition_only() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "nihao");
    let reply = engine.reset();
    assert!(reply.accepted);
    assert!(!reply.snapshot.composing);
    assert!(reply.snapshot.candidates.is_empty());
    assert_eq!(reply.snapshot.input_code, "");

    type_str(&mut engine, "nihao");
    press_named(&mut engine, NamedKey::Space);
    let reply = engine.command(UiCommand::Deactivate);
    assert!(!reply.snapshot.composing);
    assert!(reply.snapshot.sentence_editor.is_none());
}

#[test]
fn stats_and_snapshot_fields_after_sequence() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "nihao");
    press_named(&mut engine, NamedKey::Space);
    type_str(&mut engine, "ni");
    engine.command(UiCommand::SelectCandidateGlobal { index: 1 });
    let stats = engine.stats();
    assert!(stats.uptime_ms <= 60_000);
    assert_eq!(stats.keys_routed, 6 + 2);
    assert_eq!(stats.commits, 2);
    assert_eq!(stats.candidates_committed, 2);
    assert_eq!(stats.sentence_edits, 0);
    assert_eq!(stats.forgets, 0);
    assert_eq!(stats.stale_commands_rejected, 0);
    assert_eq!(stats.asr_sessions, 0);
    let snap = engine.snapshot();
    assert_eq!(snap.revision, engine.revision());
    assert_eq!(snap.schema_id, engine.config().schema);
    assert_eq!(snap.ascii_mode, engine.config().ascii_mode);
    assert_eq!(snap.full_width, engine.config().full_width);
    assert_eq!(snap.simplified_chinese, engine.config().simplified_chinese);
    assert_eq!(snap.emoji_enabled, engine.config().emoji_enabled);
    assert_eq!(snap.page.page_size, engine.config().page_size);
}

#[test]
fn ui_command_variants_and_invalid_updates() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "abc");
    let rev = engine.revision();
    let reply = engine.command(UiCommand::CommitRawInput);
    assert_eq!(commits(&reply), vec![("abc".to_string(), CommitSource::RawInput)]);
    assert!(!reply.snapshot.composing);
    assert_eq!(engine.revision(), rev + 1);

    let mut config = Config::default();
    config.page_size = 3;
    let mut engine = Engine::with_dicts(config);
    let reply = type_str(&mut engine, "shi");
    assert!(reply.snapshot.candidates.len() > 3);
    let reply = engine.command(UiCommand::Page { delta: 1 });
    assert_eq!(reply.snapshot.page.page, 1);
    let expected = reply.snapshot.candidates[3].text.clone();
    let reply = engine.command(UiCommand::SelectCandidate { index: 0 });
    assert_eq!(commits(&reply), vec![(expected, CommitSource::Engine)]);

    // MoveCaret on the candidate bar moves the highlight used by Space.
    let reply = type_str(&mut engine, "shi");
    let expected = reply.snapshot.candidates[1].text.clone();
    engine.command(UiCommand::MoveCaret { delta: 1 });
    let reply = press_named(&mut engine, NamedKey::Space);
    assert_eq!(commits(&reply), vec![(expected, CommitSource::Engine)]);

    // Mode toggles update snapshot flags and ascii clears composition.
    type_str(&mut engine, "ni");
    let reply = engine.command(UiCommand::ToggleMode { mode: ModeToggle::FullWidth });
    assert!(reply.snapshot.full_width);
    assert!(reply.snapshot.composing);
    let reply = engine.command(UiCommand::ToggleMode { mode: ModeToggle::Ascii });
    assert!(reply.snapshot.ascii_mode);
    assert!(!reply.snapshot.composing);
    let reply = engine.command(UiCommand::ToggleMode { mode: ModeToggle::Ascii });
    assert!(!reply.snapshot.ascii_mode);
    let reply = engine.command(UiCommand::SetMode {
        ascii: None,
        full_width: Some(false),
        simplified_chinese: Some(false),
        emoji_enabled: Some(true),
    });
    assert!(!reply.snapshot.full_width);
    assert!(!reply.snapshot.simplified_chinese);
    assert!(reply.snapshot.emoji_enabled);

    // Invalid schema/config updates leave revision and state unchanged.
    let rev = engine.revision();
    let schema_before = engine.snapshot().schema_id;
    assert!(engine.set_schema("no_such_schema").is_err());
    assert_eq!(engine.revision(), rev);
    assert_eq!(engine.snapshot().schema_id, schema_before);

    let mut bad = engine.config().clone();
    bad.page_size = 2;
    let reply = engine.update_config(bad);
    assert!(!reply.accepted);
    assert_eq!(engine.revision(), rev);
    assert_eq!(engine.snapshot().page.page_size, 3);
}

fn assert_candidate_lengths_descending(reply: &EngineReply) {
    let lengths: Vec<usize> = reply
        .snapshot
        .candidates
        .iter()
        .map(|c| c.text.chars().count())
        .collect();
    assert!(
        lengths.windows(2).all(|w| w[0] >= w[1]),
        "candidate lengths should decrease, got {lengths:?} for {:?}",
        reply.snapshot.input_code
    );
}

#[test]
fn long_sentence_uses_only_best_kbest_candidate() {
    let mut config = Config::default();
    config.schema = "double_pinyin_flypy".to_string();
    config.page_size = 6;
    let mut engine = engine_with(config);
    let reply = type_str(&mut engine, "wojtdejbtmtmqihfbuco");
    let snap = &reply.snapshot;
    assert_eq!(snap.preedit.text, "wo jue de jin tian tian qi hen bu cuo");
    assert_eq!(snap.candidates[0].text, "我觉得今天天气很不错");
    assert!(snap.candidates.len() > 6, "expected alternatives across pages, got {}", snap.candidates.len());
    assert!(snap.candidates.iter().all(|c| c.text != "我觉得今天天气狠不错"));
    assert!(snap.candidates.iter().all(|c| c.text != "我觉的今天天气很不错"));
    assert_candidate_lengths_descending(&reply);
    assert_eq!(snap.page.total, snap.candidates.len());
    assert!(snap.page.has_next);

    let reply = engine.command(UiCommand::Page { delta: 1 });
    assert_eq!(reply.snapshot.page.page, 1);
    assert_eq!(reply.snapshot.page.page_size, 6);
    assert_ne!(reply.snapshot.candidates[6].text, "我觉得今天天气很不错");
}

#[test]
fn long_input_falls_back_to_shorter_prefix_candidates() {
    let mut config = Config::default();
    config.page_size = 6;
    let mut full = engine_with(config.clone());
    let reply = type_str(&mut full, "woshizhongguoren");
    let texts: Vec<&str> = reply.snapshot.candidates.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts[0], "我是中国人");
    assert!(texts.contains(&"我是"));
    assert!(texts.contains(&"我"));
    assert!(!texts.contains(&"我始终国人"));
    let single = texts.iter().position(|t| *t == "我").unwrap();
    assert!(single < 12);
    assert_candidate_lengths_descending(&reply);

    let mut flypy = engine_with(config);
    flypy.set_schema("double_pinyin_flypy").unwrap();
    let reply = type_str(&mut flypy, "wouivsgorf");
    let texts: Vec<&str> = reply.snapshot.candidates.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts[0], "我是中国人");
    assert!(texts.contains(&"我是"));
    assert!(texts.contains(&"我始终"));
    assert!(texts.iter().position(|t| *t == "我").unwrap() < 12);
    assert_candidate_lengths_descending(&reply);
}

#[test]
fn selecting_a_single_character_continues_with_remaining_syllables() {
    let scenarios = [
        ("rime_ice", "xianzaijiuchufa", ["zaijiuchufa", "jiuchufa", "chufa", "fa"]),
        ("double_pinyin_flypy", "xmzdjqiufa", ["zdjqiufa", "jqiufa", "iufa", "fa"]),
    ];
    for (schema, code, remainders) in scenarios {
        let mut engine = engine_for(schema);
        let mut reply = type_str(&mut engine, code);
        assert_eq!(reply.snapshot.candidates[0].text, "现在就出发");
        assert!(reply.snapshot.candidates.iter().any(|c| c.text == "先在"));
        assert!(!reply
            .snapshot
            .candidates
            .iter()
            .any(|c| c.text == "现在就触发"));
        assert_candidate_lengths_descending(&reply);

        let stages = [
            ("现", remainders[0], "在就出发"),
            ("在", remainders[1], "就出发"),
            ("就", remainders[2], "出发"),
            ("出", remainders[3], "发"),
        ];
        for (pick, remaining, expected_top) in stages {
            let idx = reply
                .snapshot
                .candidates
                .iter()
                .position(|c| c.text == pick)
                .unwrap_or_else(|| panic!("{pick} should be offered for {}", reply.snapshot.input_code));
            let reply_next = engine.command(UiCommand::SelectCandidate { index: idx });
            assert_eq!(commits(&reply_next), vec![(pick.to_string(), CommitSource::Engine)]);
            assert!(reply_next.snapshot.composing);
            assert_eq!(reply_next.snapshot.input_code, remaining);
            assert_eq!(reply_next.snapshot.candidates[0].text, expected_top);
            assert_candidate_lengths_descending(&reply_next);
            reply = reply_next;
        }
        assert!(
            reply.snapshot.candidates.iter().all(|c| c.text.chars().count() == 1),
            "final syllable should only offer single characters: {:?}",
            reply.snapshot.candidates.iter().map(|c| &c.text).collect::<Vec<_>>()
        );
        assert!(reply.snapshot.candidates.len() >= 10);

        let idx = reply.snapshot.candidates.iter().position(|c| c.text == "发").unwrap();
        let done = engine.command(UiCommand::SelectCandidate { index: idx });
        assert_eq!(commits(&done), vec![("发".to_string(), CommitSource::Engine)]);
        assert!(!done.snapshot.composing);
        assert_eq!(done.snapshot.input_code, "");
    }
}

#[test]
fn tone_typed_cascade_consumes_tone_digits_and_continues() {
    let mut engine = engine_for("rime_ice");
    let mut reply = type_str(&mut engine, "xian0zai0jiu0chu7fa7");
    assert_eq!(reply.snapshot.candidates[0].text, "现在就出发");
    let stages = [
        ("现", "zai0jiu0chu7fa7", "在就出发"),
        ("在", "jiu0chu7fa7", "就出发"),
        ("就", "chu7fa7", "出发"),
        ("出", "fa7", "发"),
    ];
    for (pick, remaining, expected_top) in stages {
        let idx = reply.snapshot.candidates.iter().position(|c| c.text == pick).unwrap();
        reply = engine.command(UiCommand::SelectCandidate { index: idx });
        assert_eq!(commits(&reply), vec![(pick.to_string(), CommitSource::Engine)]);
        assert!(reply.snapshot.composing);
        assert_eq!(reply.snapshot.input_code, remaining);
        assert_eq!(reply.snapshot.candidates[0].text, expected_top);
    }
    assert_eq!(reply.snapshot.candidates.len(), 1);
    let done = engine.command(UiCommand::SelectCandidate { index: 0 });
    assert_eq!(commits(&done), vec![("发".to_string(), CommitSource::Engine)]);
    assert!(!done.snapshot.composing);
}

#[test]
fn selecting_prefix_phrase_continues_with_remaining_syllables() {
    let scenarios = [
        (
            "rime_ice",
            "xianzaijiuchufa",
            [("现在就", "chufa", "出发"), ("现在", "jiuchufa", "就出发")],
        ),
        (
            "double_pinyin_flypy",
            "xmzdjqiufa",
            [("现在就", "iufa", "出发"), ("现在", "jqiufa", "就出发")],
        ),
    ];
    for (schema, code, stages) in scenarios {
        for (pick, remaining, expected_top) in stages {
            let mut engine = engine_for(schema);
            let reply = type_str(&mut engine, code);
            let idx = reply
                .snapshot
                .candidates
                .iter()
                .position(|c| c.text == pick)
                .unwrap_or_else(|| panic!("{pick} should be offered for {code}"));
            let reply = engine.command(UiCommand::SelectCandidate { index: idx });
            assert_eq!(commits(&reply), vec![(pick.to_string(), CommitSource::Engine)]);
            assert!(reply.snapshot.composing);
            assert_eq!(reply.snapshot.input_code, remaining);
            assert_eq!(reply.snapshot.candidates[0].text, expected_top);
            assert_candidate_lengths_descending(&reply);
            let done = engine.command(UiCommand::SelectCandidate { index: 0 });
            assert_eq!(commits(&done), vec![(expected_top.to_string(), CommitSource::Engine)]);
            assert!(!done.snapshot.composing);
        }
    }
}

#[test]
fn tone_keys_filter_candidates_in_full_and_flypy() {
    let mut engine = engine_for("double_pinyin_flypy");
    let reply = type_str(&mut engine, "to7xp8");
    let snap = &reply.snapshot;
    assert_eq!(snap.input_code, "to7xp8");
    assert_eq!(snap.preedit.text, "tuō xié");
    assert_eq!(snap.candidates[0].text, "拖鞋");
    assert!(snap.candidates.iter().all(|c| c.text != "妥协"));

    let reply = type_str(&mut engine, "to9xp8");
    assert_eq!(reply.snapshot.preedit.text, "tuǒ xié");
    assert_eq!(reply.snapshot.candidates[0].text, "妥协");
    assert!(reply.snapshot.candidates.iter().all(|c| c.text != "拖鞋"));

    let mut engine = engine_for("rime_ice");
    let reply = type_str(&mut engine, "tuo7xie8");
    assert_eq!(reply.snapshot.preedit.text, "tuō xié");
    assert_eq!(reply.snapshot.candidates[0].text, "拖鞋");
    let reply = type_str(&mut engine, "tuo9xie8");
    assert_eq!(reply.snapshot.preedit.text, "tuǒ xié");
    assert_eq!(reply.snapshot.candidates[0].text, "妥协");
}

#[test]
fn tone_preedit_marks_every_syllable_without_leaving_digit_keys() {
    let mut engine = engine_for("rime_ice");
    let reply = type_str(&mut engine, "lv0xie0");
    assert_eq!(reply.snapshot.preedit.text, "lǜ xiè");
    let reply = type_str(&mut engine, "liu8gui0xiao7zhuang0");
    assert_eq!(reply.snapshot.preedit.text, "liú guì xiāo zhuàng");
    let reply = type_str(&mut engine, "nv9");
    assert_eq!(reply.snapshot.preedit.text, "nǚ");
    for code in ["to7", "to8", "to9", "to0", "to7xp8"] {
        let mut engine = engine_for("double_pinyin_flypy");
        let reply = type_str(&mut engine, code);
        assert!(
            !reply.snapshot.preedit.text.chars().any(|c| c.is_ascii_digit()),
            "tone digits must not appear in preedit for {code}: {}",
            reply.snapshot.preedit.text
        );
    }
}

#[test]
fn tone_key_replaces_previous_tone_in_place() {
    let mut engine = engine_for("double_pinyin_flypy");
    type_str(&mut engine, "to");
    let reply = press_char(&mut engine, '7');
    assert_eq!(reply.snapshot.preedit.text, "tuō");
    let reply = press_char(&mut engine, '9');
    assert_eq!(reply.snapshot.input_code, "to9");
    assert_eq!(reply.snapshot.preedit.text, "tuǒ");
    assert_eq!(reply.snapshot.candidates[0].text, "妥");
}

#[test]
fn tone_keys_are_not_forwarded_when_invalid() {
    let mut engine = engine_for("rime_ice");
    type_str(&mut engine, "n");
    let reply = press_char(&mut engine, '7');
    assert!(forward_keys(&reply).is_empty());
    assert_eq!(reply.snapshot.input_code, "n");
    assert_eq!(reply.snapshot.preedit.text, "n");
}

#[test]
fn default_page_size_is_six_and_only_first_six_digits_select() {
    let mut engine = engine_for("rime_ice");
    let reply = type_str(&mut engine, "shi");
    assert_eq!(reply.snapshot.page.page_size, 6);
    assert!(reply.snapshot.page.total >= 6);
    let selected = press_char(&mut engine, '6');
    assert_eq!(commits(&selected).len(), 1);
    let first = reply.snapshot.candidates[5].text.clone();
    assert_eq!(commits(&selected)[0].0, first);
}

fn open_symbol_panel(engine: &mut Engine) -> EngineReply {
    engine.command(UiCommand::Key(
        KeyEvent::press(KeyCode::Named(NamedKey::Grave)).with_mods(Modifiers::CTRL),
    ))
}

#[test]
fn symbol_panel_opens_searches_and_commits_symbol() {
    let mut engine = engine_for("rime_ice");
    let reply = open_symbol_panel(&mut engine);
    let snap = &reply.snapshot;
    assert!(snap.composing);
    assert_eq!(snap.input_code, "符号");
    assert!(snap.page.total > 10);
    assert_eq!(snap.candidates[0].text, "常用符号");
    assert_eq!(snap.candidates[0].comment.as_deref(), Some("分类"));
    assert_eq!(snap.candidates[0].source, CandidateSource::Symbol);

    for ch in "alpha".chars() {
        press_char(&mut engine, ch);
    }
    let snap = engine.snapshot();
    assert_eq!(snap.input_code, "符号 · alpha");
    let idx = snap
        .candidates
        .iter()
        .position(|c| c.text == "α")
        .expect("alpha symbol candidate");
    let reply = engine.command(UiCommand::SelectCandidateGlobal { index: idx });
    assert_eq!(
        commits(&reply),
        vec![("α".to_string(), CommitSource::Symbol)]
    );
    assert!(reply.snapshot.candidates.is_empty());
    assert!(!reply.snapshot.composing);
    assert_eq!(reply.snapshot.input_code, "");
}

#[test]
fn symbol_panel_category_navigation_and_backspace() {
    let mut engine = engine_for("rime_ice");
    open_symbol_panel(&mut engine);
    let reply = engine.command(UiCommand::SelectCandidateGlobal { index: 0 });
    assert_eq!(reply.snapshot.input_code, "符号 · 常用符号");
    assert!(reply.snapshot.page.total >= 6);
    let reply = press_named(&mut engine, NamedKey::BackSpace);
    assert_eq!(reply.snapshot.input_code, "符号");
    press_char(&mut engine, 'g');
    press_char(&mut engine, 'r');
    press_char(&mut engine, 'e');
    press_char(&mut engine, 'e');
    press_char(&mut engine, 'k');
    let snap = engine.snapshot();
    assert!(
        snap.candidates
            .iter()
            .any(|c| c.text.contains("希腊")),
        "greek search should list Greek category: {:?}",
        snap.candidates.iter().map(|c| &c.text).collect::<Vec<_>>()
    );
    let reply = press_named(&mut engine, NamedKey::Escape);
    assert!(!reply.snapshot.composing);
    assert_eq!(reply.snapshot.input_code, "");
}

#[test]
fn symbol_panel_toggle_shortcut_and_keyboard_selection() {
    let mut engine = engine_for("rime_ice");
    open_symbol_panel(&mut engine);
    for ch in "heart".chars() {
        press_char(&mut engine, ch);
    }
    let snap = engine.snapshot();
    assert!(snap.page.total >= 1);
    let first = snap.candidates[0].text.clone();
    let reply = press_char(&mut engine, '1');
    assert_eq!(commits(&reply), vec![(first, CommitSource::Symbol)]);
    assert!(!reply.snapshot.composing);
    open_symbol_panel(&mut engine);
    let reply = open_symbol_panel(&mut engine);
    assert!(!reply.snapshot.composing);
}

#[test]
fn symbol_panel_respects_emoji_mode_toggle() {
    let mut engine = engine_for("rime_ice");
    open_symbol_panel(&mut engine);
    for ch in "smile".chars() {
        press_char(&mut engine, ch);
    }
    let with_emoji = engine.snapshot();
    assert!(with_emoji
        .candidates
        .iter()
        .any(|c| c.text.contains("Emoji") || c.text.chars().any(|ch| ch as u32 >= 0x1F000)));
    let reply = engine.command(UiCommand::ToggleMode {
        mode: ModeToggle::Emoji,
    });
    assert!(reply.snapshot.candidates.iter().all(|c| {
        !c.text.contains("Emoji") && !c.text.chars().any(|ch| ch as u32 >= 0x1F000)
    }));
}
