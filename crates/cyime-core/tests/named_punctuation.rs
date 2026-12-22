use cyime_core::Engine;
use cyime_protocol::{Config, EngineEffect, KeyCode, KeyEvent, NamedKey, UiCommand};

// Mirrors addon/fcitx5-cyime/cyime_addon.cpp::namedKeyForSym: fcitx5 turns
// unshifted punctuation keysyms into named keys before the engine sees them.
fn named_punct(c: char) -> Option<NamedKey> {
    Some(match c {
        '-' => NamedKey::Minus,
        '+' => NamedKey::Plus,
        '=' => NamedKey::Equal,
        '[' => NamedKey::BracketLeft,
        ']' => NamedKey::BracketRight,
        ';' => NamedKey::Semicolon,
        '\'' => NamedKey::Apostrophe,
        '`' => NamedKey::Grave,
        ',' => NamedKey::Comma,
        '.' => NamedKey::Period,
        '/' => NamedKey::Slash,
        '\\' => NamedKey::Backslash,
        _ => return None,
    })
}

fn feed(config: Config, text: &str, named: bool) -> String {
    feed_with(config, text, |c| {
        if named {
            named_punct(c).map_or(KeyCode::Char(c), KeyCode::Named)
        } else {
            KeyCode::Char(c)
        }
    })
}

fn feed_with<F: Fn(char) -> KeyCode>(config: Config, text: &str, code_for: F) -> String {
    let mut engine = Engine::with_builtin_dicts(config);
    let mut committed = String::new();
    for c in text.chars() {
        let code = code_for(c);
        let reply = engine.command(UiCommand::Key(KeyEvent::press(code)));
        for eff in reply.effects {
            if let EngineEffect::Commit { text, .. } = eff {
                committed.push_str(&text);
            }
        }
    }
    let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(NamedKey::Return))));
    for eff in reply.effects {
        if let EngineEffect::Commit { text, .. } = eff {
            committed.push_str(&text);
        }
    }
    committed
}

fn flypy() -> Config {
    let mut cfg = Config::default();
    cfg.schema = "double_pinyin_flypy".into();
    cfg
}

#[test]
fn named_punctuation_keeps_input_order() {
    let named = feed(flypy(), "www.baidu.com", true);
    let chars = feed(flypy(), "www.baidu.com", false);
    assert_eq!(named, chars);
    assert!(!named.starts_with('.'), "punctuation moved ahead of letters: {named}");
}

#[test]
fn named_comma_and_period_match_char_input() {
    for text in ["nihao,shijie.", "zhongguo,ren.", "a,b.c,"] {
        assert_eq!(feed(flypy(), text, true), feed(flypy(), text, false), "input {text}");
    }
}

#[test]
fn keypad_period_stays_ascii_and_commits_raw_input() {
    let mut engine = Engine::with_builtin_dicts(flypy());
    for c in "www".chars() {
        engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))));
    }
    let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
        NamedKey::KPPeriod,
    ))));
    assert_eq!(
        reply.effects,
        vec![EngineEffect::Commit {
            text: "www.".into(),
            source: cyime_protocol::CommitSource::RawInput,
        }]
    );
    assert!(!reply.snapshot.composing);
}

#[test]
fn keypad_period_is_not_converted_to_chinese_period() {
    assert_eq!(
        feed_with(flypy(), ".", |_| KeyCode::Named(NamedKey::KPPeriod)),
        ""
    );
}

#[test]
fn keypad_minus_stays_in_literal_input_like_main_minus() {
    let mut engine = Engine::with_builtin_dicts(flypy());
    for c in "sw".chars() {
        engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))));
    }
    assert!(engine.snapshot().candidates.is_empty());
    let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
        NamedKey::KPMinus,
    ))));
    assert!(reply.effects.is_empty(), "{reply:?}");
    assert_eq!(reply.snapshot.input_code, "sw-");
    assert_eq!(reply.snapshot.preedit.text, "sw-");
    assert!(reply.snapshot.composing);

    for c in "ord".chars() {
        let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))));
        assert!(reply.effects.is_empty(), "{reply:?}");
    }
    assert_eq!(engine.snapshot().input_code, "sw-ord");
    let reply = engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(
        NamedKey::Space,
    ))));
    assert_eq!(
        reply.effects,
        vec![EngineEffect::Commit {
            text: "sw-ord".into(),
            source: cyime_protocol::CommitSource::RawInput,
        }]
    );
}

#[test]
fn keypad_minus_and_plus_match_main_keys() {
    for (keypad, main) in [
        (NamedKey::KPMinus, NamedKey::Minus),
        (NamedKey::KPPlus, NamedKey::Plus),
    ] {
        let mut keypad_engine = Engine::with_builtin_dicts(flypy());
        let mut main_engine = Engine::with_builtin_dicts(flypy());
        for engine in [&mut keypad_engine, &mut main_engine] {
            for c in "nihao".chars() {
                engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))));
            }
        }
        let keypad_reply =
            keypad_engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(keypad))));
        let main_reply = main_engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Named(main))));
        assert_eq!(keypad_reply.effects, main_reply.effects, "{keypad:?}");
        assert_eq!(keypad_reply.snapshot.input_code, main_reply.snapshot.input_code);
        assert_eq!(keypad_reply.snapshot.page, main_reply.snapshot.page, "{keypad:?}");
        assert_eq!(
            keypad_reply.snapshot.candidates,
            main_reply.snapshot.candidates,
            "{keypad:?}"
        );
    }
}
