use crate::engine::Engine;
use cyime_protocol::{CommandEnvelope, Config, EngineReply, KeyEvent, UiCommand};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

pub struct EngineHandle {
    inner: Mutex<Engine>,
}

fn cstr_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: callers of the C ABI pass a valid NUL-terminated string for the duration of the call.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().ok()
}

fn string_to_c(s: String) -> *mut c_char {
    let clean = s.replace('\0', "");
    match CString::new(clean) {
        Ok(c) => c.into_raw(),
        Err(_) => CString::new("{\"error\":\"invalid string\"}")
            .map(|c| c.into_raw())
            .unwrap_or(std::ptr::null_mut()),
    }
}

fn error_json(message: impl Into<String>) -> *mut c_char {
    let msg = message.into();
    string_to_c(json!({ "ok": false, "error": msg }).to_string())
}

fn reply_json(reply: &EngineReply) -> String {
    serde_json::to_string(reply).unwrap_or_else(|e| json!({ "error": e.to_string() }).to_string())
}

fn with_engine<F>(engine: *mut EngineHandle, f: F) -> Option<String>
where
    F: FnOnce(&mut Engine) -> String,
{
    if engine.is_null() {
        return None;
    }
    // SAFETY: the pointer must come from cyime_engine_new and remain alive; callers own it.
    let handle = unsafe { &*engine };
    let mut guard = handle.inner.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(&mut guard))
}

#[no_mangle]
pub extern "C" fn cyime_engine_new(
    config_json: *const c_char,
    schema: *const c_char,
) -> *mut EngineHandle {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut config = match cstr_to_str(config_json) {
            Some(text) if !text.trim().is_empty() => match serde_json::from_str::<Config>(text) {
                Ok(cfg) => cfg,
                Err(_) => return std::ptr::null_mut(),
            },
            _ => Config::default(),
        };
        let requested_schema = cstr_to_str(schema).map(str::trim).filter(|s| !s.is_empty());
        if let Some(id) = requested_schema {
            config.schema = id.to_string();
        }
        let engine = Engine::with_paths(config, &cyime_protocol::XdgPaths::from_env());
        if requested_schema.is_some() && !engine.snapshot().rime_ready {
            return std::ptr::null_mut();
        }
        Box::into_raw(Box::new(EngineHandle {
            inner: Mutex::new(engine),
        }))
    }));
    result.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn cyime_engine_preload() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        crate::builtin::preload_builtin_dicts();
    }));
}

/// # Safety
/// A non-null pointer must be a live handle returned by `cyime_engine_new`.
/// No other call may use it during or after this call. Free it exactly once.
#[no_mangle]
pub unsafe extern "C" fn cyime_engine_free(engine: *mut EngineHandle) {
    if engine.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: pointer ownership is returned to Rust exactly once by the caller.
        unsafe {
            drop(Box::from_raw(engine));
        }
    }));
}

#[no_mangle]
pub extern "C" fn cyime_engine_command_json(
    engine: *mut EngineHandle,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(text) = cstr_to_str(cmd_json) else {
            return error_json("command_json is null or not utf-8");
        };
        let Some(out) = with_engine(engine, |engine| {
            if let Ok(cmd) = serde_json::from_str::<UiCommand>(text) {
                let reply = engine.apply(CommandEnvelope::new(engine.revision(), cmd));
                return reply_json(&reply);
            }
            if let Ok(env) = serde_json::from_str::<CommandEnvelope>(text) {
                let reply = engine.apply(env);
                return reply_json(&reply);
            }
            json!({ "ok": false, "error": "invalid command json" }).to_string()
        }) else {
            return error_json("engine is null");
        };
        string_to_c(out)
    }));
    result.unwrap_or_else(|_| error_json("panic in cyime_engine_command_json"))
}

#[no_mangle]
pub extern "C" fn cyime_engine_key_json(
    engine: *mut EngineHandle,
    key_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(text) = cstr_to_str(key_json) else {
            return error_json("key_json is null or not utf-8");
        };
        let key = match serde_json::from_str::<KeyEvent>(text) {
            Ok(k) => k,
            Err(e) => return error_json(format!("invalid key json: {e}")),
        };
        let Some(out) = with_engine(engine, |engine| {
            let reply = engine.apply(CommandEnvelope::new(engine.revision(), UiCommand::Key(key)));
            reply_json(&reply)
        }) else {
            return error_json("engine is null");
        };
        string_to_c(out)
    }));
    result.unwrap_or_else(|_| error_json("panic in cyime_engine_key_json"))
}

#[no_mangle]
pub extern "C" fn cyime_engine_snapshot_json(engine: *mut EngineHandle) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(out) = with_engine(engine, |engine| {
            serde_json::to_string(&engine.snapshot())
                .unwrap_or_else(|e| json!({ "error": e.to_string() }).to_string())
        }) else {
            return error_json("engine is null");
        };
        string_to_c(out)
    }));
    result.unwrap_or_else(|_| error_json("panic in cyime_engine_snapshot_json"))
}

fn reply_with_ok(reply: &EngineReply, ok: bool) -> String {
    let mut value = serde_json::to_value(reply).unwrap_or_else(|_| json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.insert("ok".to_string(), Value::Bool(ok));
    }
    value.to_string()
}

#[no_mangle]
pub extern "C" fn cyime_engine_set_schema(
    engine: *mut EngineHandle,
    schema: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(id) = cstr_to_str(schema) else {
            return error_json("schema is null or not utf-8");
        };
        let Some(res) = with_engine(engine, |engine| match engine.set_schema(id) {
            Ok(reply) => reply_with_ok(&reply, true),
            Err(e) => json!({ "ok": false, "error": e }).to_string(),
        }) else {
            return error_json("engine is null");
        };
        string_to_c(res)
    }));
    result.unwrap_or_else(|_| error_json("panic in cyime_engine_set_schema"))
}

#[no_mangle]
pub extern "C" fn cyime_engine_reload_config(
    engine: *mut EngineHandle,
    config_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(text) = cstr_to_str(config_json) else {
            return error_json("config_json is null or not utf-8");
        };
        let config = match serde_json::from_str::<Config>(text) {
            Ok(cfg) => cfg,
            Err(e) => return error_json(format!("invalid config json: {e}")),
        };
        let Some(res) = with_engine(engine, |engine| {
            let reply = engine.update_config(config);
            if reply.accepted {
                reply_with_ok(&reply, true)
            } else {
                json!({ "ok": false, "error": "invalid config" }).to_string()
            }
        }) else {
            return error_json("engine is null");
        };
        string_to_c(res)
    }));
    result.unwrap_or_else(|_| error_json("panic in cyime_engine_reload_config"))
}

#[no_mangle]
pub extern "C" fn cyime_engine_stats_json(engine: *mut EngineHandle) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(out) = with_engine(engine, |engine| {
            serde_json::to_string(&engine.stats())
                .unwrap_or_else(|e| json!({ "error": e.to_string() }).to_string())
        }) else {
            return error_json("engine is null");
        };
        string_to_c(out)
    }));
    result.unwrap_or_else(|_| error_json("panic in cyime_engine_stats_json"))
}

/// # Safety
/// A non-null pointer must be an unmodified, owned string returned by this
/// library. No other references may remain. Free it exactly once.
#[no_mangle]
pub unsafe extern "C" fn cyime_string_free(s: *mut c_char) {
    if s.is_null() {
        return;
    }
    // SAFETY: strings returned by this module are allocated by CString::into_raw.
    unsafe {
        drop(CString::from_raw(s));
    }
}
