//! Physical keyboard model. Android `KeyEvent` constants are intentionally not reused; the
//! semantic names match Fcitx5/X11 keysyms so the key router can be checked item by item.

use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(pub u8);

impl Modifiers {
    pub const NONE: Modifiers = Modifiers(0);
    pub const SHIFT: Modifiers = Modifiers(1);
    pub const CTRL: Modifiers = Modifiers(2);
    pub const ALT: Modifiers = Modifiers(4);
    pub const SUPER: Modifiers = Modifiers(8);
    pub const LOCK: Modifiers = Modifiers(16);

    pub fn contains(self, other: Modifiers) -> bool {
        self.0 & other.0 == other.0
    }
    pub fn insert(&mut self, other: Modifiers) {
        self.0 |= other.0;
    }
    pub fn bits(self) -> u8 {
        self.0
    }
    pub fn names(self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.contains(Modifiers::SHIFT) {
            v.push("shift");
        }
        if self.contains(Modifiers::CTRL) {
            v.push("ctrl");
        }
        if self.contains(Modifiers::ALT) {
            v.push("alt");
        }
        if self.contains(Modifiers::SUPER) {
            v.push("super");
        }
        if self.contains(Modifiers::LOCK) {
            v.push("lock");
        }
        v
    }
    pub fn from_names<I, S>(names: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut m = Modifiers::NONE;
        for name in names {
            match name.as_ref().to_ascii_lowercase().as_str() {
                "shift" => m.insert(Modifiers::SHIFT),
                "ctrl" | "control" => m.insert(Modifiers::CTRL),
                "alt" => m.insert(Modifiers::ALT),
                "super" | "meta" => m.insert(Modifiers::SUPER),
                "lock" | "capslock" => m.insert(Modifiers::LOCK),
                "" => {}
                other => return Err(format!("unknown modifier: {other}")),
            }
        }
        Ok(m)
    }
    pub fn shift(self) -> Self {
        let mut m = self;
        m.insert(Modifiers::SHIFT);
        m
    }
}

impl Serialize for Modifiers {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.names().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Modifiers {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let names = Vec::<String>::deserialize(deserializer)?;
        Modifiers::from_names(names).map_err(de::Error::custom)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("unknown key code: {0}")]
pub struct KeyCodeError(pub String);

/// Named physical keys. Strings match X11 keysym names (Fcitx5's key name spelling).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NamedKey {
    BackSpace,
    Tab,
    Return,
    Escape,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
    Space,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    AltL,
    AltR,
    CtrlL,
    CtrlR,
    ShiftL,
    ShiftR,
    SuperL,
    SuperR,
    Pause,
    ScrollLock,
    NumLock,
    CapsLock,
    Menu,
    Print,
    Minus,
    Plus,
    Equal,
    BracketLeft,
    BracketRight,
    Backslash,
    Semicolon,
    Apostrophe,
    Grave,
    Comma,
    Period,
    Slash,
    KPEnter,
    KPPlus,
    KPMinus,
    KPPeriod,
    KP0,
    KP1,
    KP2,
    KP3,
    KP4,
    KP5,
    KP6,
    KP7,
    KP8,
    KP9,
    MultiKey,
    Compose,
    Undo,
    Redo,
    Copy,
    Cut,
    Paste,
    Find,
}

impl NamedKey {
    pub fn as_str(self) -> &'static str {
        use NamedKey::*;
        match self {
            BackSpace => "BackSpace",
            Tab => "Tab",
            Return => "Return",
            Escape => "Escape",
            Delete => "Delete",
            Insert => "Insert",
            Home => "Home",
            End => "End",
            PageUp => "Page_Up",
            PageDown => "Page_Down",
            Left => "Left",
            Right => "Right",
            Up => "Up",
            Down => "Down",
            Space => "space",
            F1 => "F1",
            F2 => "F2",
            F3 => "F3",
            F4 => "F4",
            F5 => "F5",
            F6 => "F6",
            F7 => "F7",
            F8 => "F8",
            F9 => "F9",
            F10 => "F10",
            F11 => "F11",
            F12 => "F12",
            AltL => "Alt_L",
            AltR => "Alt_R",
            CtrlL => "Control_L",
            CtrlR => "Control_R",
            ShiftL => "Shift_L",
            ShiftR => "Shift_R",
            SuperL => "Super_L",
            SuperR => "Super_R",
            Pause => "Pause",
            ScrollLock => "Scroll_Lock",
            NumLock => "Num_Lock",
            CapsLock => "Caps_Lock",
            Menu => "Menu",
            Print => "Print",
            Minus => "minus",
            Plus => "plus",
            Equal => "equal",
            BracketLeft => "bracketleft",
            BracketRight => "bracketright",
            Backslash => "backslash",
            Semicolon => "semicolon",
            Apostrophe => "apostrophe",
            Grave => "grave",
            Comma => "comma",
            Period => "period",
            Slash => "slash",
            KPEnter => "KP_Enter",
            KPPlus => "KP_Add",
            KPMinus => "KP_Subtract",
            KPPeriod => "KP_Decimal",
            KP0 => "KP_0",
            KP1 => "KP_1",
            KP2 => "KP_2",
            KP3 => "KP_3",
            KP4 => "KP_4",
            KP5 => "KP_5",
            KP6 => "KP_6",
            KP7 => "KP_7",
            KP8 => "KP_8",
            KP9 => "KP_9",
            MultiKey => "Multi_key",
            Compose => "Compose",
            Undo => "Undo",
            Redo => "Redo",
            Copy => "Copy",
            Cut => "Cut",
            Paste => "Paste",
            Find => "Find",
        }
    }

    pub fn parse(s: &str) -> Option<NamedKey> {
        use NamedKey::*;
        Some(match s {
            "BackSpace" | "Backspace" | "backspace" => BackSpace,
            "Tab" | "tab" => Tab,
            "Return" | "Enter" | "return" | "enter" | "ISO_Enter" | "ISO_enter" | "Linefeed"
            | "linefeed" => Return,
            "Escape" | "Esc" | "escape" | "esc" => Escape,
            "Delete" | "delete" => Delete,
            "Insert" | "insert" => Insert,
            "Home" | "home" => Home,
            "End" | "end" => End,
            "Page_Up" | "Prior" | "PageUp" | "pageup" => PageUp,
            "Page_Down" | "Next" | "PageDown" | "pagedown" => PageDown,
            "Left" | "left" => Left,
            "Right" | "right" => Right,
            "Up" | "up" => Up,
            "Down" | "down" => Down,
            "space" | "Space" => Space,
            "F1" => F1,
            "F2" => F2,
            "F3" => F3,
            "F4" => F4,
            "F5" => F5,
            "F6" => F6,
            "F7" => F7,
            "F8" => F8,
            "F9" => F9,
            "F10" => F10,
            "F11" => F11,
            "F12" => F12,
            "Alt_L" | "Alt_L_Meta" | "alt_l" => AltL,
            "Alt_R" | "Alt_R_Meta" | "alt_r" => AltR,
            "Control_L" | "Control_L_Meta" | "ctrl_l" => CtrlL,
            "Control_R" | "Control_R_Meta" | "ctrl_r" => CtrlR,
            "Shift_L" | "shift_l" => ShiftL,
            "Shift_R" | "shift_r" => ShiftR,
            "Super_L" | "super_l" => SuperL,
            "Super_R" | "super_r" => SuperR,
            "Pause" | "pause" => Pause,
            "Scroll_Lock" | "ScrollLock" | "scrolllock" => ScrollLock,
            "Num_Lock" | "NumLock" => NumLock,
            "Caps_Lock" | "CapsLock" => CapsLock,
            "Menu" | "menu" => Menu,
            "Print" | "Print_Sys_Req" => Print,
            "minus" | "Minus" => Minus,
            "plus" | "Plus" => Plus,
            "equal" | "Equal" => Equal,
            "bracketleft" => BracketLeft,
            "bracketright" => BracketRight,
            "backslash" => Backslash,
            "semicolon" => Semicolon,
            "apostrophe" => Apostrophe,
            "grave" => Grave,
            "comma" => Comma,
            "period" => Period,
            "slash" => Slash,
            "KP_Enter" | "KP_enter" => KPEnter,
            "KP_Add" | "KP_Plus" => KPPlus,
            "KP_Subtract" | "KP_Minus" => KPMinus,
            "KP_Decimal" | "KP_Period" => KPPeriod,
            "KP_0" => KP0,
            "KP_1" => KP1,
            "KP_2" => KP2,
            "KP_3" => KP3,
            "KP_4" => KP4,
            "KP_5" => KP5,
            "KP_6" => KP6,
            "KP_7" => KP7,
            "KP_8" => KP8,
            "KP_9" => KP9,
            "Multi_key" | "MultiKey" => MultiKey,
            "Compose" | "compose" => Compose,
            "Undo" | "undo" => Undo,
            "Redo" | "redo" => Redo,
            "Copy" | "copy" => Copy,
            "Cut" | "cut" => Cut,
            "Paste" | "paste" => Paste,
            "Find" | "find" => Find,
            _ => return None,
        })
    }
}

/// Logical key code: either a printable character (lower-case ASCII for letters) or a named key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Named(NamedKey),
}

impl KeyCode {
    pub fn named(name: &str) -> Option<KeyCode> {
        NamedKey::parse(name).map(KeyCode::Named)
    }
    pub fn is_letter(self) -> Option<char> {
        match self {
            KeyCode::Char(c) if c.is_ascii_lowercase() => Some(c),
            _ => None,
        }
    }
    pub fn name(self) -> String {
        match self {
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Named(n) => n.as_str().to_string(),
        }
    }
}

impl fmt::Display for KeyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

impl Serialize for KeyCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.name())
    }
}

struct KeyCodeVisitor;
impl<'de> Visitor<'de> for KeyCodeVisitor {
    type Value = KeyCode;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a key name such as \"a\", \"Return\" or \"Alt_R\"")
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<KeyCode, E> {
        if let Some(n) = NamedKey::parse(v) {
            return Ok(KeyCode::Named(n));
        }
        let mut chars = v.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return Ok(KeyCode::Char(c));
        }
        Err(E::custom(format!("unknown key code: {v}")))
    }
}

impl<'de> Deserialize<'de> for KeyCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(KeyCodeVisitor)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEvent {
    pub code: KeyCode,
    #[serde(default)]
    pub mods: Modifiers,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
}

impl KeyEvent {
    pub fn press(code: KeyCode) -> Self {
        KeyEvent {
            code,
            mods: Modifiers::NONE,
            release: false,
            repeat: false,
        }
    }
    pub fn release(code: KeyCode) -> Self {
        KeyEvent {
            code,
            mods: Modifiers::NONE,
            release: true,
            repeat: false,
        }
    }
    pub fn with_mods(mut self, mods: Modifiers) -> Self {
        self.mods = mods;
        self
    }
    pub fn letter(c: char) -> Self {
        KeyEvent::press(KeyCode::Char(c.to_ascii_lowercase()))
    }
    pub fn is_release(&self) -> bool {
        self.release
    }
}

/// Physical keys that can serve as the hold-to-talk trigger. The first block is the documented
/// candidate set (right Ctrl / right Alt / right Shift / Pause / ScrollLock / F9-F12); any other
/// captured physical key is also representable.
pub const VOICE_HOLD_CANDIDATES: &[&str] = &[
    "Control_R",
    "Alt_R",
    "Shift_R",
    "Pause",
    "Scroll_Lock",
    "F9",
    "F10",
    "F11",
    "F12",
];

/// Compatibility alias used by callers that referred to the earlier field spelling.
#[allow(dead_code)]
pub fn key_event_mods_are_empty(m: Modifiers) -> bool {
    m.0 == 0
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_code_roundtrip_strings() {
        for s in [
            "a", "z", "1", "Return", "KP_Enter", "space", "Alt_R", "F9", "Control_R",
            "Page_Up", "period", "minus", "equal", "plus",
        ] {
            let k: KeyCode = serde_json::from_str(&format!("\"{s}\"")).unwrap();
            let back = serde_json::to_string(&k).unwrap();
            assert_eq!(back, format!("\"{}\"", k.name()));
            assert_eq!(k.name(), s);
        }
        for alias in ["ISO_Enter", "ISO_enter", "Linefeed", "linefeed"] {
            let k: KeyCode = serde_json::from_str(&format!("\"{alias}\"")).unwrap();
            assert_eq!(k, KeyCode::Named(NamedKey::Return));
        }
        assert!(serde_json::from_str::<KeyCode>("\"NotAKey\"").is_err());
    }

    #[test]
    fn modifiers_serde_names() {
        let mut m = Modifiers::NONE;
        m.insert(Modifiers::CTRL);
        m.insert(Modifiers::ALT);
        let js = serde_json::to_string(&m).unwrap();
        assert_eq!(js, "[\"ctrl\",\"alt\"]");
        let back: Modifiers = serde_json::from_str(&js).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn key_event_defaults() {
        let ev: KeyEvent = serde_json::from_str(r#"{"code":"n"}"#).unwrap();
        assert_eq!(ev.code, KeyCode::Char('n'));
        assert!(!ev.release);
        assert_eq!(ev.mods, Modifiers::NONE);
    }
}
