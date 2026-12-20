use cyime_protocol::{
    parse_key_spec, KeyCode, KeyEvent, KeymapConfig, KeymapConfigPatch, Modifiers, NamedKey,
};

pub(crate) type Binding = (Modifiers, KeyCode);

#[derive(Clone, Debug, Default)]
pub(crate) struct CompiledKeymap {
    pub previous_page: Vec<Binding>,
    pub next_page: Vec<Binding>,
    pub select_candidate: Vec<Binding>,
    pub forget_candidate: Vec<Binding>,
    pub toggle_sentence_editor: Vec<Binding>,
    pub toggle_symbol_panel: Vec<Binding>,
    pub passthrough: Vec<Binding>,
}

fn compile_list(specs: &[String]) -> Vec<Binding> {
    specs
        .iter()
        .filter_map(|s| parse_key_spec(s).ok())
        .collect()
}

impl CompiledKeymap {
    pub fn compile(config: &KeymapConfig, patch: &KeymapConfigPatch) -> Self {
        let mut merged = config.clone();
        let _ = patch.apply(&mut merged);
        CompiledKeymap {
            previous_page: compile_list(&merged.previous_page),
            next_page: compile_list(&merged.next_page),
            select_candidate: compile_list(&merged.select_candidate),
            forget_candidate: compile_list(&merged.forget_candidate),
            toggle_sentence_editor: compile_list(&merged.toggle_sentence_editor),
            toggle_symbol_panel: compile_list(&merged.toggle_symbol_panel),
            passthrough: compile_list(&merged.passthrough),
        }
    }
}

fn strip_lock(m: Modifiers) -> Modifiers {
    Modifiers(m.0 & !Modifiers::LOCK.0)
}

pub(crate) fn bindings_match(bindings: &[Binding], ev: &KeyEvent) -> bool {
    let mods = strip_lock(ev.mods);
    bindings.iter().any(|(m, c)| *c == ev.code && strip_lock(*m) == mods)
}

pub(crate) fn binding_index(bindings: &[Binding], ev: &KeyEvent) -> Option<usize> {
    let mods = strip_lock(ev.mods);
    bindings
        .iter()
        .position(|(m, c)| *c == ev.code && strip_lock(*m) == mods)
}

pub(crate) fn is_shift_only(ev: &KeyEvent) -> bool {
    matches!(
        ev.code,
        KeyCode::Named(NamedKey::ShiftL) | KeyCode::Named(NamedKey::ShiftR)
    ) && strip_lock(ev.mods) == Modifiers::SHIFT
}

/// Shift key press events may arrive with or without the SHIFT modifier bit depending on the
/// front end; both forms mean the bare Shift key here because no other modifier is present.
pub(crate) fn is_bare_shift(ev: &KeyEvent) -> bool {
    matches!(
        ev.code,
        KeyCode::Named(NamedKey::ShiftL) | KeyCode::Named(NamedKey::ShiftR)
    ) && strip_lock(ev.mods) == Modifiers::NONE
}

pub(crate) fn has_command_modifier(mods: Modifiers) -> bool {
    let m = strip_lock(mods);
    m.contains(Modifiers::CTRL) || m.contains(Modifiers::ALT) || m.contains(Modifiers::SUPER)
}

/// CapsLock-locked ASCII letters bypass IME composition and follow normal keyboard case
/// semantics: CapsLock toggles case, and Shift toggles it back (XKB behaviour).
pub(crate) fn caps_lock_letter(ev: &KeyEvent) -> Option<char> {
    if !ev.mods.contains(Modifiers::LOCK) || has_command_modifier(ev.mods) {
        return None;
    }
    let KeyCode::Char(c) = ev.code else {
        return None;
    };
    if !c.is_ascii_alphabetic() {
        return None;
    }
    if ev.mods.contains(Modifiers::SHIFT) {
        Some(c.to_ascii_lowercase())
    } else {
        Some(c.to_ascii_uppercase())
    }
}

pub(crate) fn event_char(ev: &KeyEvent) -> Option<char> {
    match ev.code {
        KeyCode::Char(c) => Some(c),
        KeyCode::Named(n) => match n {
            NamedKey::Comma => Some(','),
            NamedKey::Period => Some('.'),
            NamedKey::Slash => Some('/'),
            NamedKey::Semicolon => Some(';'),
            NamedKey::Apostrophe => Some('\''),
            NamedKey::Grave => Some('`'),
            NamedKey::Minus => Some('-'),
            NamedKey::Plus => Some('+'),
            NamedKey::Equal => Some('='),
            NamedKey::BracketLeft => Some('['),
            NamedKey::BracketRight => Some(']'),
            NamedKey::Backslash => Some('\\'),
            _ => None,
        },
    }
}
