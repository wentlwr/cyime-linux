use cyime_protocol::{PunctuationConfig, PunctuationMode};

pub(crate) fn is_punct_char(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// Returns the mapped (full-width) character when `full` is true and the map has a single-char
/// replacement; otherwise the original character.
pub(crate) fn map_char(c: char, full: bool, cfg: &PunctuationConfig) -> char {
    if !full {
        return c;
    }
    cfg.full_width_map
        .get(&c.to_string())
        .and_then(|s| {
            let mut chars = s.chars();
            let first = chars.next()?;
            if chars.next().is_none() {
                Some(first)
            } else {
                None
            }
        })
        .unwrap_or(c)
}

/// Decide whether punctuation should be full-width for the current mode/schema. Explicit
/// full-width mode overrides the schema opt-out; FollowMode honours `disabled_schemas`.
pub(crate) fn should_full_width(
    cfg: &PunctuationConfig,
    schema_id: &str,
    ascii_mode: bool,
    full_width_toggle: bool,
) -> bool {
    if ascii_mode {
        return false;
    }
    match cfg.mode {
        PunctuationMode::Ascii => full_width_toggle,
        PunctuationMode::FullWidth => true,
        PunctuationMode::FollowMode => {
            let disabled = cfg
                .disabled_schemas
                .iter()
                .any(|s| s == schema_id);
            if disabled {
                full_width_toggle
            } else {
                true
            }
        }
    }
}
