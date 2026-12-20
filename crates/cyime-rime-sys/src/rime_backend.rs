//! Rime backend over librime's C API (`librime_ffi.cc`).
//!
//! Built only with `--features librime` and `CYIME_LIBRIME_DIR` pointing at an
//! installed librime prefix (`scripts/build-librime.sh`). Without that, a stub
//! with [`UNAVAILABLE_ERROR`] is compiled so callers can degrade gracefully.

use cyime_core::{Backend, BackendOptions, BackendReply};
use cyime_protocol::{Candidate, KeyCode, KeyEvent, Modifiers, NamedKey, SchemaKind};

pub const UNAVAILABLE_ERROR: &str = "librime_unavailable";

/// Rime modifier bits (librime `key_table.h`, X11-compatible).
pub const RIME_SHIFT_MASK: i32 = 1 << 0;
pub const RIME_LOCK_MASK: i32 = 1 << 1;
pub const RIME_CONTROL_MASK: i32 = 1 << 2;
pub const RIME_ALT_MASK: i32 = 1 << 3;
pub const RIME_SUPER_MASK: i32 = 1 << 26;
pub const RIME_RELEASE_MASK: i32 = 1 << 30;

/// Infer the protocol schema kind from a Rime schema id.
pub fn schema_kind_for(schema_id: &str) -> SchemaKind {
    let lowered = schema_id.to_ascii_lowercase();
    if lowered.starts_with("double_pinyin") {
        SchemaKind::DoublePinyin
    } else if lowered.starts_with("t9") {
        SchemaKind::Other
    } else if lowered.contains("bopomofo") || lowered.contains("zhuyin") {
        SchemaKind::Bopomofo
    } else if lowered.starts_with("wubi") {
        SchemaKind::Wubi
    } else if lowered.starts_with("stroke") {
        SchemaKind::Stroke
    } else if lowered.starts_with("cangjie") || lowered.contains("quick") {
        SchemaKind::Other
    } else if lowered.contains("pinyin")
        || lowered == "rime_ice"
        || lowered == "luna_pinyin"
        || lowered == "luna_pinyin_simp"
        || lowered == "luna_pinyin_fluency"
    {
        SchemaKind::FullPinyin
    } else {
        SchemaKind::Other
    }
}

/// X11 keysym for a protocol key code (RimeProcessKey expects X11 keycodes).
pub fn rime_keyval(code: KeyCode) -> u32 {
    match code {
        KeyCode::Char(c) => {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase() as u32
            } else if c.is_ascii() {
                c as u32
            } else {
                0x0100_0000 + (c as u32)
            }
        }
        KeyCode::Named(named) => named_keyval(named),
    }
}

fn named_keyval(named: NamedKey) -> u32 {
    use NamedKey::*;
    match named {
        BackSpace => 0xff08,
        Tab => 0xff09,
        Return => 0xff0d,
        Escape => 0xff1b,
        Delete => 0xffff,
        Insert => 0xff63,
        Home => 0xff50,
        End => 0xff57,
        PageUp => 0xff55,
        PageDown => 0xff56,
        Left => 0xff51,
        Right => 0xff53,
        Up => 0xff52,
        Down => 0xff54,
        Space => 0x0020,
        F1 => 0xffbe,
        F2 => 0xffbf,
        F3 => 0xffc0,
        F4 => 0xffc1,
        F5 => 0xffc2,
        F6 => 0xffc3,
        F7 => 0xffc4,
        F8 => 0xffc5,
        F9 => 0xffc6,
        F10 => 0xffc7,
        F11 => 0xffc8,
        F12 => 0xffc9,
        AltL => 0xffe9,
        AltR => 0xffea,
        CtrlL => 0xffe3,
        CtrlR => 0xffe4,
        ShiftL => 0xffe1,
        ShiftR => 0xffe2,
        SuperL => 0xffeb,
        SuperR => 0xffec,
        Pause => 0xff13,
        ScrollLock => 0xff14,
        NumLock => 0xff7f,
        CapsLock => 0xffe5,
        Menu => 0xff67,
        Print => 0xff61,
        Minus => 0x002d,
        Plus => 0x002b,
        Equal => 0x003d,
        BracketLeft => 0x005b,
        BracketRight => 0x005d,
        Backslash => 0x005c,
        Semicolon => 0x003b,
        Apostrophe => 0x0027,
        Grave => 0x0060,
        Comma => 0x002c,
        Period => 0x002e,
        Slash => 0x002f,
        KPEnter => 0xff8d,
        KPPlus => 0xffab,
        KPMinus => 0xffad,
        KPPeriod => 0xffae,
        KP0 => 0xffb0,
        KP1 => 0xffb1,
        KP2 => 0xffb2,
        KP3 => 0xffb3,
        KP4 => 0xffb4,
        KP5 => 0xffb5,
        KP6 => 0xffb6,
        KP7 => 0xffb7,
        KP8 => 0xffb8,
        KP9 => 0xffb9,
        MultiKey => 0xff20,
        Compose => 0xff20,
        Undo => 0xff65,
        Redo => 0xff66,
        Copy => 0xffff,
        Cut => 0xffff,
        Paste => 0xffff,
        Find => 0xff68,
    }
}

/// Rime modifier mask for protocol modifiers.
pub fn rime_modifier_mask(mods: Modifiers) -> i32 {
    let mut mask = 0;
    if mods.contains(Modifiers::SHIFT) {
        mask |= RIME_SHIFT_MASK;
    }
    if mods.contains(Modifiers::LOCK) {
        mask |= RIME_LOCK_MASK;
    }
    if mods.contains(Modifiers::CTRL) {
        mask |= RIME_CONTROL_MASK;
    }
    if mods.contains(Modifiers::ALT) {
        mask |= RIME_ALT_MASK;
    }
    if mods.contains(Modifiers::SUPER) {
        mask |= RIME_SUPER_MASK;
    }
    mask
}

/// Convert a protocol key event to `(X11 keysym, rime modifier mask)`.
pub fn key_to_rime(key: &KeyEvent) -> (i32, i32) {
    let mut keyval = rime_keyval(key.code);
    let mut mask = rime_modifier_mask(key.mods);
    if let KeyCode::Char(c) = key.code {
        if c.is_ascii_uppercase() {
            mask |= RIME_SHIFT_MASK;
        }
    }
    if key.release {
        mask |= RIME_RELEASE_MASK;
    }
    if keyval > i32::MAX as u32 {
        keyval = 0xffff;
    }
    (keyval as i32, mask)
}

#[cfg(cyime_librime)]
mod imp {
    use super::*;
    use cyime_protocol::{CandidateSource, XdgPaths};
    use serde::Deserialize;
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_int};
    use std::path::{Path, PathBuf};
    use std::ptr;

    #[repr(C)]
    struct RimeSession {
        _private: [u8; 0],
    }

    extern "C" {
        fn cyime_rime_session_create(
            user_data_dir: *const c_char,
            shared_data_dir: *const c_char,
            log_dir: *const c_char,
            schema_id: *const c_char,
        ) -> *mut RimeSession;
        fn cyime_rime_session_destroy(session: *mut RimeSession);
        fn cyime_rime_session_process_key(
            session: *mut RimeSession,
            keyval: c_int,
            modifiers: c_int,
            snapshot_json: *mut *mut c_char,
        ) -> c_int;
        fn cyime_rime_session_select_candidate(
            session: *mut RimeSession,
            index: u32,
            commit_on_select: c_int,
            snapshot_json: *mut *mut c_char,
        ) -> c_int;
        fn cyime_rime_session_delete_candidate(
            session: *mut RimeSession,
            index: u32,
            snapshot_json: *mut *mut c_char,
        ) -> c_int;
        fn cyime_rime_session_commit(
            session: *mut RimeSession,
            snapshot_json: *mut *mut c_char,
        ) -> c_int;
        fn cyime_rime_session_clear(
            session: *mut RimeSession,
            snapshot_json: *mut *mut c_char,
        ) -> c_int;
        fn cyime_rime_session_select_schema(
            session: *mut RimeSession,
            schema_id: *const c_char,
        ) -> c_int;
        fn cyime_rime_session_set_option(
            session: *mut RimeSession,
            name: *const c_char,
            value: c_int,
        ) -> c_int;
        fn cyime_rime_session_snapshot(session: *mut RimeSession) -> *mut c_char;
        fn cyime_rime_string_free(text: *mut c_char);
        fn cyime_rime_last_error() -> *const c_char;
        fn cyime_rime_version() -> *const c_char;
    }

    #[derive(Debug, Default, Deserialize)]
    struct RimeCandidate {
        #[serde(default)]
        text: String,
        #[serde(default)]
        comment: String,
    }

    #[derive(Debug, Default, Deserialize)]
    struct RimeSnapshot {
        #[serde(default)]
        ok: bool,
        #[serde(default)]
        error: String,
        #[serde(default)]
        schema_id: String,
        #[serde(default)]
        schema_name: String,
        #[serde(default)]
        input: String,
        #[serde(default)]
        preedit: String,
        #[serde(default)]
        composing: bool,
        #[serde(default)]
        commit: String,
        #[serde(default)]
        candidates: Vec<RimeCandidate>,
    }

    fn last_error_message() -> String {
        unsafe {
            let ptr = cyime_rime_last_error();
            if ptr.is_null() {
                return "librime: unknown error".to_string();
            }
            let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            if text.is_empty() {
                "librime: unknown error".to_string()
            } else {
                text
            }
        }
    }

    fn take_c_string(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { cyime_rime_string_free(ptr) };
        Some(text)
    }

    fn parse_snapshot(ptr: *mut c_char) -> Result<RimeSnapshot, String> {
        let text = take_c_string(ptr)
            .ok_or_else(|| format!("librime: missing snapshot ({})", last_error_message()))?;
        let snapshot: RimeSnapshot = serde_json::from_str(&text)
            .map_err(|err| format!("librime: invalid snapshot: {err}"))?;
        if !snapshot.ok {
            return Err(if snapshot.error.is_empty() {
                last_error_message()
            } else {
                snapshot.error
            });
        }
        Ok(snapshot)
    }

    fn path_to_cstring(path: &Path) -> Result<CString, String> {
        CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| format!("librime: path contains NUL: {}", path.display()))
    }

    fn default_shared_data_dir(paths: &XdgPaths) -> PathBuf {
        if let Some(dir) = std::env::var_os("CYIME_RIME_SHARED_DIR") {
            if !dir.is_empty() {
                return PathBuf::from(dir);
            }
        }
        let cyime_dir = paths.system_rime_dir();
        if cyime_dir.is_dir() {
            return cyime_dir;
        }
        for candidate in ["/usr/share/rime-data", "/usr/local/share/rime-data"] {
            let path = Path::new(candidate);
            if path.is_dir() {
                return path.to_path_buf();
            }
        }
        cyime_dir
    }

    pub struct RimeBackend {
        session: *mut RimeSession,
        schema_id: String,
        schema_name: String,
        schema_kind: SchemaKind,
        options: BackendOptions,
        input: String,
        preedit: String,
        composing: bool,
        candidates: Vec<Candidate>,
        last_error: Option<String>,
    }

    // SAFETY: RimeBackend uniquely owns its session and exposes only `&mut self` operations;
    // moving that exclusive ownership to another thread never creates concurrent FFI access.
    unsafe impl Send for RimeBackend {}

    impl Drop for RimeBackend {
        fn drop(&mut self) {
            unsafe { cyime_rime_session_destroy(self.session) };
        }
    }

    impl RimeBackend {
        pub fn is_available() -> bool {
            true
        }

        pub fn version() -> String {
            unsafe {
                let ptr = cyime_rime_version();
                if ptr.is_null() {
                    "unknown".to_string()
                } else {
                    CStr::from_ptr(ptr).to_string_lossy().into_owned()
                }
            }
        }

        /// Create a session using XDG paths (`XdgPaths::rime_user_dir()` /
        /// `rime_log_dir()`); shared data comes from `CYIME_RIME_SHARED_DIR`,
        /// the CyIME system rime dir or `/usr/share/rime-data`.
        pub fn new(schema_id: &str) -> Result<Self, String> {
            let paths = XdgPaths::from_env();
            let user_dir = paths.rime_user_dir();
            let log_dir = paths.rime_log_dir();
            let shared_dir = default_shared_data_dir(&paths);
            Self::with_dirs(user_dir, shared_dir, log_dir, schema_id)
        }

        pub fn with_dirs(
            user_data_dir: impl AsRef<Path>,
            shared_data_dir: impl AsRef<Path>,
            log_dir: impl AsRef<Path>,
            schema_id: &str,
        ) -> Result<Self, String> {
            let user = user_data_dir.as_ref();
            let shared = shared_data_dir.as_ref();
            let log = log_dir.as_ref();
            std::fs::create_dir_all(user).map_err(|err| {
                format!("librime: create user data dir {}: {err}", user.display())
            })?;
            let _ = std::fs::create_dir_all(log);
            let user_c = path_to_cstring(user)?;
            let shared_c = path_to_cstring(shared)?;
            let log_c = path_to_cstring(log)?;
            let schema_c = CString::new(schema_id)
                .map_err(|_| "librime: schema id contains NUL".to_string())?;
            let session = unsafe {
                cyime_rime_session_create(
                    user_c.as_ptr(),
                    shared_c.as_ptr(),
                    log_c.as_ptr(),
                    schema_c.as_ptr(),
                )
            };
            if session.is_null() {
                return Err(last_error_message());
            }
            let mut backend = RimeBackend {
                session,
                schema_id: schema_id.to_string(),
                schema_name: String::new(),
                schema_kind: schema_kind_for(schema_id),
                options: BackendOptions::default(),
                input: String::new(),
                preedit: String::new(),
                composing: false,
                candidates: Vec::new(),
                last_error: None,
            };
            backend.set_options(&BackendOptions::default());
            backend.refresh()?;
            Ok(backend)
        }

        pub fn last_error(&self) -> Option<&str> {
            self.last_error.as_deref()
        }

        fn apply_option(&mut self, name: &str, value: bool) {
            if let Ok(name) = CString::new(name) {
                let status = unsafe {
                    cyime_rime_session_set_option(self.session, name.as_ptr(), value as c_int)
                };
                if status != 0 {
                    self.last_error = Some(last_error_message());
                }
            }
        }

        fn apply_state(&mut self, snapshot: &RimeSnapshot) {
            if !snapshot.schema_id.is_empty() {
                self.schema_id = snapshot.schema_id.clone();
                self.schema_kind = schema_kind_for(&self.schema_id);
            }
            if !snapshot.schema_name.is_empty() {
                self.schema_name = snapshot.schema_name.clone();
            }
            self.input = snapshot.input.clone();
            self.preedit = snapshot.preedit.clone();
            self.composing = snapshot.composing;
            self.candidates = snapshot
                .candidates
                .iter()
                .enumerate()
                .map(|(index, candidate)| Candidate {
                    text: candidate.text.clone(),
                    comment: if candidate.comment.is_empty() {
                        None
                    } else {
                        Some(candidate.comment.clone())
                    },
                    label: None,
                    learned: false,
                    correction: None,
                    source: CandidateSource::Engine,
                    engine_index: Some(index as i32),
                    action: None,
                })
                .collect();
        }

        fn refresh(&mut self) -> Result<(), String> {
            let ptr = unsafe { cyime_rime_session_snapshot(self.session) };
            let snapshot = parse_snapshot(ptr)?;
            self.apply_state(&snapshot);
            Ok(())
        }

        fn take_snapshot(&mut self, ptr: *mut c_char) -> Result<Option<String>, String> {
            let snapshot = parse_snapshot(ptr)?;
            self.apply_state(&snapshot);
            Ok(if snapshot.commit.is_empty() {
                None
            } else {
                Some(snapshot.commit)
            })
        }
    }

    impl Backend for RimeBackend {
        fn set_schema(&mut self, schema_id: &str) -> Result<(), String> {
            let c = CString::new(schema_id)
                .map_err(|_| "librime: schema id contains NUL".to_string())?;
            let status = unsafe { cyime_rime_session_select_schema(self.session, c.as_ptr()) };
            if status != 0 {
                let err = last_error_message();
                self.last_error = Some(err.clone());
                return Err(err);
            }
            self.schema_id = schema_id.to_string();
            self.schema_kind = schema_kind_for(schema_id);
            if let Err(err) = self.refresh() {
                self.last_error = Some(err.clone());
                return Err(err);
            }
            Ok(())
        }

        fn schema_id(&self) -> &str {
            &self.schema_id
        }

        fn schema_name(&self) -> String {
            if self.schema_name.is_empty() {
                self.schema_id.clone()
            } else {
                self.schema_name.clone()
            }
        }

        fn schema_kind(&self) -> SchemaKind {
            self.schema_kind
        }

        fn set_options(&mut self, opts: &BackendOptions) {
            self.options = opts.clone();
            self.apply_option("ascii_mode", opts.ascii_mode);
            self.apply_option("full_shape", opts.full_width);
            self.apply_option("simplification", opts.simplified_chinese);
        }

        fn options(&self) -> BackendOptions {
            self.options.clone()
        }

        fn process_key(&mut self, key: &KeyEvent) -> BackendReply {
            if key.release {
                return BackendReply::default();
            }
            let (keyval, mask) = key_to_rime(key);
            let before_input = self.input.clone();
            let before_preedit = self.preedit.clone();
            let before_len = self.candidates.len();
            let mut ptr: *mut c_char = ptr::null_mut();
            let status = unsafe {
                cyime_rime_session_process_key(self.session, keyval, mask, &mut ptr)
            };
            match self.take_snapshot(ptr) {
                Ok(commit) => {
                    let changed = self.input != before_input
                        || self.preedit != before_preedit
                        || self.candidates.len() != before_len
                        || commit.is_some();
                    BackendReply {
                        consumed: status == 1,
                        commit,
                        notify: None,
                        changed,
                    }
                }
                Err(err) => {
                    self.last_error = Some(err.clone());
                    BackendReply {
                        consumed: false,
                        commit: None,
                        notify: Some(err),
                        changed: false,
                    }
                }
            }
        }

        fn select_candidate(&mut self, global_index: usize) -> BackendReply {
            if global_index > u32::MAX as usize {
                return BackendReply::default();
            }
            let mut ptr: *mut c_char = ptr::null_mut();
            let status = unsafe {
                cyime_rime_session_select_candidate(self.session, global_index as u32, 1, &mut ptr)
            };
            match self.take_snapshot(ptr) {
                Ok(commit) if status == 0 => BackendReply {
                    consumed: true,
                    commit,
                    notify: None,
                    changed: true,
                },
                Ok(_) => {
                    let err = last_error_message();
                    self.last_error = Some(err.clone());
                    BackendReply {
                        consumed: false,
                        commit: None,
                        notify: Some(err),
                        changed: false,
                    }
                }
                Err(err) => {
                    self.last_error = Some(err.clone());
                    BackendReply {
                        consumed: false,
                        commit: None,
                        notify: Some(err),
                        changed: false,
                    }
                }
            }
        }

        fn forget_candidate(&mut self, global_index: usize) -> Result<(), String> {
            if global_index > u32::MAX as usize {
                return Err("librime: candidate index out of range".to_string());
            }
            let mut ptr: *mut c_char = ptr::null_mut();
            let status = unsafe {
                cyime_rime_session_delete_candidate(self.session, global_index as u32, &mut ptr)
            };
            let result = self.take_snapshot(ptr);
            match result {
                Ok(_) if status == 0 => Ok(()),
                Ok(_) => {
                    let err = last_error_message();
                    self.last_error = Some(err.clone());
                    Err(err)
                }
                Err(err) => {
                    self.last_error = Some(err.clone());
                    Err(err)
                }
            }
        }

        fn undo_forget(&mut self) -> bool {
            false
        }

        fn clear(&mut self) {
            let mut ptr: *mut c_char = ptr::null_mut();
            let status = unsafe { cyime_rime_session_clear(self.session, &mut ptr) };
            match self.take_snapshot(ptr) {
                Ok(_) if status == 0 => {}
                Ok(_) => self.last_error = Some(last_error_message()),
                Err(err) => self.last_error = Some(err),
            }
        }

        fn input(&self) -> String {
            self.input.clone()
        }

        fn preedit(&self) -> String {
            self.preedit.clone()
        }

        fn candidates(&self) -> Vec<Candidate> {
            self.candidates.clone()
        }

        fn is_composing(&self) -> bool {
            self.composing
        }

        fn commit_raw(&mut self) -> Option<String> {
            let mut ptr: *mut c_char = ptr::null_mut();
            let status = unsafe { cyime_rime_session_commit(self.session, &mut ptr) };
            match self.take_snapshot(ptr) {
                Ok(commit) if status == 0 => commit,
                Ok(_) => {
                    self.last_error = Some(last_error_message());
                    None
                }
                Err(err) => {
                    self.last_error = Some(err);
                    None
                }
            }
        }
    }
}

#[cfg(not(cyime_librime))]
mod imp {
    use super::*;
    use std::path::Path;

    pub struct RimeBackend {
        schema_id: String,
        schema_kind: SchemaKind,
        options: BackendOptions,
        error: String,
    }

    impl RimeBackend {
        pub fn is_available() -> bool {
            false
        }

        pub fn version() -> String {
            "unavailable".to_string()
        }

        pub fn new(_schema_id: &str) -> Result<Self, String> {
            Err(UNAVAILABLE_ERROR.to_string())
        }

        pub fn with_dirs(
            _user_data_dir: impl AsRef<Path>,
            _shared_data_dir: impl AsRef<Path>,
            _log_dir: impl AsRef<Path>,
            _schema_id: &str,
        ) -> Result<Self, String> {
            Err(UNAVAILABLE_ERROR.to_string())
        }

        pub fn unavailable(schema_id: &str) -> Self {
            RimeBackend {
                schema_id: schema_id.to_string(),
                schema_kind: schema_kind_for(schema_id),
                options: BackendOptions::default(),
                error: UNAVAILABLE_ERROR.to_string(),
            }
        }

        pub fn last_error(&self) -> Option<&str> {
            Some(&self.error)
        }
    }

    impl Backend for RimeBackend {
        fn set_schema(&mut self, schema_id: &str) -> Result<(), String> {
            self.schema_id = schema_id.to_string();
            self.schema_kind = schema_kind_for(schema_id);
            Err(UNAVAILABLE_ERROR.to_string())
        }

        fn schema_id(&self) -> &str {
            &self.schema_id
        }

        fn schema_name(&self) -> String {
            self.schema_id.clone()
        }

        fn schema_kind(&self) -> SchemaKind {
            self.schema_kind
        }

        fn set_options(&mut self, opts: &BackendOptions) {
            self.options = opts.clone();
        }

        fn options(&self) -> BackendOptions {
            self.options.clone()
        }

        fn process_key(&mut self, _key: &KeyEvent) -> BackendReply {
            BackendReply::default()
        }

        fn select_candidate(&mut self, _global_index: usize) -> BackendReply {
            BackendReply::default()
        }

        fn forget_candidate(&mut self, _global_index: usize) -> Result<(), String> {
            Err(UNAVAILABLE_ERROR.to_string())
        }

        fn undo_forget(&mut self) -> bool {
            false
        }

        fn clear(&mut self) {}

        fn input(&self) -> String {
            String::new()
        }

        fn preedit(&self) -> String {
            String::new()
        }

        fn candidates(&self) -> Vec<Candidate> {
            Vec::new()
        }

        fn is_composing(&self) -> bool {
            false
        }

        fn commit_raw(&mut self) -> Option<String> {
            None
        }
    }
}

pub use imp::RimeBackend;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_kind_mapping() {
        assert_eq!(schema_kind_for("rime_ice"), SchemaKind::FullPinyin);
        assert_eq!(schema_kind_for("luna_pinyin_simp"), SchemaKind::FullPinyin);
        assert_eq!(
            schema_kind_for("double_pinyin_flypy"),
            SchemaKind::DoublePinyin
        );
        assert_eq!(schema_kind_for("t9_pinyin"), SchemaKind::Other); // audit-allow: unknown-schema fixture
        assert_eq!(schema_kind_for("bopomofo_tw"), SchemaKind::Bopomofo);
        assert_eq!(schema_kind_for("wubi86"), SchemaKind::Wubi);
        assert_eq!(schema_kind_for("stroke"), SchemaKind::Stroke);
    }

    #[test]
    fn keyval_and_mask_mapping() {
        let (keyval, mask) = key_to_rime(&KeyEvent::press(KeyCode::Char('a')));
        assert_eq!((keyval, mask), (0x61, 0));
        let (keyval, mask) = key_to_rime(&KeyEvent::press(KeyCode::Char('A')));
        assert_eq!((keyval, mask), (0x61, RIME_SHIFT_MASK));
        let (keyval, mask) = key_to_rime(
            &KeyEvent::press(KeyCode::Named(NamedKey::BackSpace)).with_mods(Modifiers::CTRL),
        );
        assert_eq!((keyval, mask), (0xff08, RIME_CONTROL_MASK));
        let (keyval, mask) = key_to_rime(
            &KeyEvent::press(KeyCode::Named(NamedKey::Return)).with_mods(Modifiers::ALT),
        );
        assert_eq!((keyval, mask), (0xff0d, RIME_ALT_MASK));
        let (keyval, _) = key_to_rime(&KeyEvent::press(KeyCode::Named(NamedKey::Space)));
        assert_eq!(keyval, 0x20);
    }
}
