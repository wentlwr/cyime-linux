use cyime_core::{Backend, BackendOptions, BuiltinBackend};
use cyime_protocol::{KeyCode, KeyEvent};

fn flypy() -> BuiltinBackend {
    let mut backend = BuiltinBackend::with_builtin_dicts();
    backend.set_schema("double_pinyin_flypy").unwrap();
    backend.set_options(&BackendOptions {
        ascii_mode: false,
        full_width: false,
        simplified_chinese: true,
        emoji_enabled: false,
    });
    backend
}

fn type_text(backend: &mut BuiltinBackend, text: &str) {
    for c in text.chars() {
        backend.process_key(&KeyEvent::press(KeyCode::Char(c)));
    }
}

fn text_of(backend: &BuiltinBackend) -> Vec<String> {
    backend.candidates().into_iter().map(|c| c.text).collect()
}

#[test]
fn incomplete_first_syllable_has_no_candidates() {
    let mut backend = flypy();
    type_text(&mut backend, "w");
    assert_eq!(backend.input(), "w");
    assert!(backend.candidates().is_empty());
}

#[test]
fn partial_second_syllable_is_ignored_for_candidates() {
    let mut typed = flypy();
    type_text(&mut typed, "wo");

    let mut partial = flypy();
    type_text(&mut partial, "woi");

    let candidates = text_of(&partial);
    assert_eq!(candidates, text_of(&typed));
    assert_eq!(candidates.first().map(String::as_str), Some("我"));
    assert!(candidates.iter().all(|text| text.chars().count() == 1));
    assert!(!candidates.iter().any(|text| text == "我差点就信了"));
}

#[test]
fn selecting_candidate_keeps_pending_partial_key() {
    let mut backend = flypy();
    type_text(&mut backend, "woi");
    let reply = backend.select_candidate(0);
    assert_eq!(reply.commit.as_deref(), Some("我"));
    assert_eq!(backend.input(), "i");
    assert!(backend.candidates().is_empty());

    type_text(&mut backend, "i");
    assert_eq!(backend.input(), "ii");
    assert_eq!(text_of(&backend).first().map(String::as_str), Some("吃"));
}

#[test]
fn completed_syllables_still_work_with_partial_next_syllable() {
    let mut typed = flypy();
    type_text(&mut typed, "woii");

    let mut partial = flypy();
    type_text(&mut partial, "woiii");

    let candidates = text_of(&partial);
    assert_eq!(candidates, text_of(&typed));
    assert_eq!(candidates.first().map(String::as_str), Some("我吃"));

    let reply = partial.select_candidate(0);
    assert_eq!(reply.commit.as_deref(), Some("我吃"));
    assert_eq!(partial.input(), "i");
    assert!(partial.candidates().is_empty());
}

#[test]
fn candidate_must_match_double_pinyin_syllable_boundaries() {
    let mut one_syllable = flypy();
    type_text(&mut one_syllable, "xm");
    let candidates = text_of(&one_syllable);
    assert!(candidates.iter().all(|text| text.chars().count() == 1));
    assert_eq!(candidates.first().map(String::as_str), Some("先"));
    assert!(!candidates.iter().any(|text| text == "西安"));

    let mut two_syllables = flypy();
    type_text(&mut two_syllables, "xian");
    let candidates = text_of(&two_syllables);
    assert_eq!(candidates.first().map(String::as_str), Some("西安"));
}
