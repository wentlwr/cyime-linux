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

fn full_pinyin() -> BuiltinBackend {
    let mut backend = BuiltinBackend::with_builtin_dicts();
    backend.set_schema("rime_ice").unwrap();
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
fn single_key_starts_prediction() {
    let mut backend = flypy();
    type_text(&mut backend, "w");
    assert_eq!(backend.input(), "w");
    let candidates = text_of(&backend);
    assert!(!candidates.is_empty());
    assert!(candidates.iter().all(|text| text.chars().count() == 1));
    assert_eq!(candidates.first().map(String::as_str), Some("我"));

    let reply = backend.select_candidate(0);
    assert_eq!(reply.commit.as_deref(), Some("我"));
    assert_eq!(backend.input(), "");
}

#[test]
fn partial_second_syllable_predicts_with_previous_syllable() {
    let mut typed = flypy();
    type_text(&mut typed, "ni");
    assert_eq!(text_of(&typed).first().map(String::as_str), Some("你"));

    let mut partial = flypy();
    type_text(&mut partial, "nih");
    let candidates = text_of(&partial);
    assert_eq!(candidates.first().map(String::as_str), Some("你好"));
    assert!(candidates.iter().any(|text| text == "你还"));
    assert!(!candidates.iter().any(|text| text == "你"));

    let reply = partial.select_candidate(0);
    assert_eq!(reply.commit.as_deref(), Some("你好"));
    assert_eq!(partial.input(), "");
}

#[test]
fn partial_second_syllable_uses_syllable_boundaries() {
    let mut backend = flypy();
    type_text(&mut backend, "xia");
    let candidates = text_of(&backend);
    assert_eq!(candidates.first().map(String::as_str), Some("西安"));
    assert!(candidates.iter().any(|text| text == "喜爱"));
    assert!(!candidates.iter().any(|text| text == "下"));
    assert!(!candidates.iter().any(|text| text == "想"));
}

#[test]
fn partial_initial_predicts_phrase_from_previous_syllable() {
    let mut backend = flypy();
    type_text(&mut backend, "woi");
    let candidates = text_of(&backend);
    assert_eq!(candidates.first().map(String::as_str), Some("我吃"));

    let reply = backend.select_candidate(0);
    assert_eq!(reply.commit.as_deref(), Some("我吃"));
    assert_eq!(backend.input(), "");
}

#[test]
fn completed_syllables_still_work_with_partial_next_syllable() {
    let mut typed = flypy();
    type_text(&mut typed, "woii");
    assert_eq!(text_of(&typed).first().map(String::as_str), Some("我吃"));

    let mut partial = flypy();
    type_text(&mut partial, "woi");
    assert_eq!(text_of(&partial).first().map(String::as_str), Some("我吃"));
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

#[test]
fn full_pinyin_partial_stops_at_current_character() {
    let mut backend = full_pinyin();
    type_text(&mut backend, "nih");
    let candidates = text_of(&backend);
    assert_eq!(candidates.first().map(String::as_str), Some("你好"));
    assert!(candidates.iter().all(|text| text.chars().count() <= 2));
}

#[test]
fn full_pinyin_single_partial_key_only_predicts_one_character() {
    let mut backend = full_pinyin();
    type_text(&mut backend, "ni");
    let reply = backend.select_candidate(0);
    assert_eq!(reply.commit.as_deref(), Some("你"));

    type_text(&mut backend, "h");
    let candidates = text_of(&backend);
    assert!(!candidates.is_empty());
    assert!(candidates.iter().all(|text| text.chars().count() == 1));
}

#[test]
fn double_pinyin_partial_does_not_predict_past_current_syllable() {
    let mut backend = flypy();
    type_text(&mut backend, "nih");
    let candidates = text_of(&backend);
    assert!(!candidates.is_empty());
    assert!(candidates.iter().all(|text| text.chars().count() <= 2));
}
