#![cfg(feature = "ffi")]

use cyime_core::ffi::*;
use serde_json::Value;
use std::ffi::{c_char, CStr, CString};
use std::ptr;

fn take(ptr: *mut c_char) -> Value {
    assert!(!ptr.is_null(), "FFI returned NULL");
    // SAFETY: pointer comes from the FFI and is freed exactly once here.
    let text = unsafe { CStr::from_ptr(ptr) }.to_str().expect("utf-8").to_owned();
    cyime_string_free(ptr);
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid json: {e}: {text}"))
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn key(engine: *mut cyime_core::Engine, json: &str) -> Value {
    let input = c(json);
    take(cyime_engine_key_json(engine, input.as_ptr()))
}

fn command(engine: *mut cyime_core::Engine, json: &str) -> Value {
    let input = c(json);
    take(cyime_engine_command_json(engine, input.as_ptr()))
}

fn snapshot(engine: *mut cyime_core::Engine) -> Value {
    take(cyime_engine_snapshot_json(engine))
}

fn stats(engine: *mut cyime_core::Engine) -> Value {
    take(cyime_engine_stats_json(engine))
}

#[test]
fn ffi_full_flow() {
    let config = c("{}");
    let schema = c("rime_ice");
    // SAFETY: valid C strings for the duration of the call.
    let engine = cyime_engine_new(config.as_ptr(), schema.as_ptr());
    assert!(!engine.is_null());

    let snap = snapshot(engine);
    assert_eq!(snap["schema_id"], "rime_ice");
    assert_eq!(snap["revision"], 0);
    assert_eq!(snap["rime_ready"], true);
    assert_eq!(snap["composing"], false);

    let mut reply = Value::Null;
    for ch in ["n", "i", "h", "a", "o"] {
        reply = key(engine, &format!("{{\"code\":\"{ch}\"}}"));
        assert_eq!(reply["accepted"], true);
    }
    assert_eq!(reply["snapshot"]["composing"], true);
    assert_eq!(reply["snapshot"]["input_code"], "nihao");
    assert_eq!(reply["snapshot"]["candidates"][0]["text"], "你好");

    reply = command(engine, r#"{"type":"select_candidate","index":0}"#);
    assert_eq!(reply["accepted"], true);
    let effects = reply["effects"].as_array().unwrap();
    assert!(effects
        .iter()
        .any(|e| e["type"] == "commit" && e["text"] == "你好" && e["source"] == "engine"));
    assert_eq!(reply["snapshot"]["composing"], false);

    let snap = snapshot(engine);
    assert_eq!(snap["composing"], false);
    assert_eq!(snap["schema_id"], "rime_ice");

    let st = stats(engine);
    assert_eq!(st["keys_routed"], 5);
    assert_eq!(st["commits"], 1);
    assert_eq!(st["candidates_committed"], 1);
    assert_eq!(st["stale_commands_rejected"], 0);

    let schema = c("double_pinyin_flypy");
    let switched = take(cyime_engine_set_schema(engine, schema.as_ptr()));
    assert_eq!(switched["ok"], true);
    assert_eq!(switched["snapshot"]["schema_id"], "double_pinyin_flypy");

    let mut reply = Value::Null;
    for ch in ["n", "i", "h", "c"] {
        reply = key(engine, &format!("{{\"code\":\"{ch}\"}}"));
    }
    assert_eq!(reply["snapshot"]["candidates"][0]["text"], "你好");

    let cfg = c(r#"{"schema":"double_pinyin_flypy","page_size":4,"candidate":{"page_size":4}}"#);
    let reloaded = take(cyime_engine_reload_config(engine, cfg.as_ptr()));
    assert_eq!(reloaded["ok"], true);
    assert_eq!(reloaded["snapshot"]["page"]["page_size"], 4);
    assert_eq!(snapshot(engine)["schema_id"], "double_pinyin_flypy");

    let bad_schema = c("no_such_schema");
    let bad = take(cyime_engine_set_schema(engine, bad_schema.as_ptr()));
    assert_eq!(bad["ok"], false);
    assert_eq!(snapshot(engine)["schema_id"], "double_pinyin_flypy");

    cyime_engine_free(engine);
}

#[test]
fn ffi_stale_envelope_and_command_variants() {
    let config = c("{}");
    let schema = c("rime_ice");
    let engine = cyime_engine_new(config.as_ptr(), schema.as_ptr());
    assert!(!engine.is_null());

    // Envelope form with matching revision is applied.
    let reply = command(engine, r#"{"revision":0,"command":{"type":"key","code":"n"}}"#);
    assert_eq!(reply["accepted"], true);
    assert_eq!(reply["snapshot"]["revision"], 1);
    assert_eq!(reply["snapshot"]["input_code"], "n");

    // Stale envelope is rejected without mutating state.
    let stale = command(engine, r#"{"revision":0,"command":{"type":"key","code":"i"}}"#);
    assert_eq!(stale["accepted"], false);
    assert_eq!(stale["snapshot"]["revision"], 1);
    assert_eq!(stale["snapshot"]["input_code"], "n");
    assert_eq!(stats(engine)["stale_commands_rejected"], 1);

    // Command form without envelope uses the current revision.
    let reply = command(engine, r#"{"type":"key","code":"i"}"#);
    assert_eq!(reply["accepted"], true);
    assert_eq!(reply["snapshot"]["input_code"], "ni");

    // Invalid JSON yields an error object and leaves the engine usable.
    let err = command(engine, "not json");
    assert_eq!(err["ok"], false);
    assert!(err["error"].is_string());
    let err = key(engine, r#"{"code":123}"#);
    assert_eq!(err["ok"], false);

    // Sentence editor commands round-trip through JSON.
    let reply = command(engine, r#"{"type":"escape"}"#);
    assert_eq!(reply["accepted"], true);
    let reply = command(engine, r#"{"type":"key","code":"n"}"#);
    assert_eq!(reply["snapshot"]["input_code"], "n");
    let reply = command(engine, r#"{"type":"open_sentence_editor"}"#);
    assert_eq!(reply["accepted"], true);
    assert!(reply["snapshot"]["sentence_editor"].is_object());

    cyime_engine_free(engine);
}

#[test]
fn ffi_null_and_invalid_arguments_are_safe() {
    // NULL config and schema fall back to defaults.
    let engine = cyime_engine_new(ptr::null(), ptr::null());
    assert!(!engine.is_null());
    let snap = snapshot(engine);
    assert_eq!(snap["schema_id"], "rime_ice");
    assert_eq!(snap["page"]["page_size"], 6);
    cyime_engine_free(engine);

    // Config-only creation, schema argument overrides config schema.
    let cfg = c(r#"{"schema":"wubi86","page_size":4,"candidate":{"page_size":4}}"#);
    let engine = cyime_engine_new(cfg.as_ptr(), ptr::null());
    assert!(!engine.is_null());
    let snap = snapshot(engine);
    assert_eq!(snap["schema_id"], "wubi86");
    assert_eq!(snap["page"]["page_size"], 4);
    cyime_engine_free(engine);

    let cfg = c("not json");
    let engine = cyime_engine_new(cfg.as_ptr(), ptr::null());
    assert!(engine.is_null());

    let cfg = c("{}");
    let bad_schema = c("nope");
    let engine = cyime_engine_new(cfg.as_ptr(), bad_schema.as_ptr());
    assert!(engine.is_null());

    // NULL engine pointers return error JSON rather than crashing.
    for value in [
        take(cyime_engine_snapshot_json(ptr::null_mut())),
        take(cyime_engine_stats_json(ptr::null_mut())),
        take(cyime_engine_command_json(ptr::null_mut(), cfg.as_ptr())),
        take(cyime_engine_key_json(ptr::null_mut(), cfg.as_ptr())),
        take(cyime_engine_set_schema(ptr::null_mut(), cfg.as_ptr())),
        take(cyime_engine_reload_config(ptr::null_mut(), cfg.as_ptr())),
    ] {
        assert_eq!(value["ok"], false);
        assert!(value["error"].is_string());
    }
    cyime_engine_free(ptr::null_mut());
    cyime_string_free(ptr::null_mut());

    let engine = cyime_engine_new(cfg.as_ptr(), ptr::null());
    assert!(!engine.is_null());
    // NULL input pointers on a live engine yield error JSON and keep the engine intact.
    for value in [
        take(cyime_engine_command_json(engine, ptr::null())),
        take(cyime_engine_key_json(engine, ptr::null())),
        take(cyime_engine_set_schema(engine, ptr::null())),
        take(cyime_engine_reload_config(engine, ptr::null())),
    ] {
        assert_eq!(value["ok"], false);
    }
    assert_eq!(snapshot(engine)["schema_id"], "rime_ice");

    // Invalid config values are rejected without changing engine state.
    let bad_cfg = c(r#"{"page_size":2}"#);
    let reply = take(cyime_engine_reload_config(engine, bad_cfg.as_ptr()));
    assert_eq!(reply["ok"], false);
    assert_eq!(snapshot(engine)["page"]["page_size"], 6);

    // Manual envelope with a non-numeric revision is invalid JSON for CommandEnvelope.
    let bad_cmd = c(r#"{"revision":"x","command":{"type":"escape"}}"#);
    let reply = take(cyime_engine_command_json(engine, bad_cmd.as_ptr()));
    assert_eq!(reply["ok"], false);

    cyime_engine_free(engine);
}
