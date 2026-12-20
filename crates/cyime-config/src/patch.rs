//! Dotted-path JSON patch application for `Config`.

use crate::catalog::{is_container, is_leaf};
use crate::migrate::is_removed_feature_key;
use crate::{ConfigError, ConfigPatchMap};
use cyime_protocol::{Config, MAX_PAGE_SIZE, MIN_PAGE_SIZE};
use serde_json::Value;

const KEYMAP_PATCH_NAMES: &[&str] = &[
    "voice_trigger",
    "voice_trigger_mode",
    "previous_page",
    "next_page",
    "select_candidate",
    "forget_candidate",
    "toggle_sentence_editor",
    "toggle_symbol_panel",
    "passthrough",
];

pub fn apply_patch(config: &Config, patch: &ConfigPatchMap) -> Result<Config, ConfigError> {
    let mut root = serde_json::to_value(config).map_err(|e| ConfigError::Serialize(e.to_string()))?;
    let mut touched: Vec<String> = Vec::new();
    for (path, value) in patch {
        if path.is_empty() {
            return Err(ConfigError::Patch("empty patch path".into()));
        }
        set_path(&mut root, path, value, &mut touched)?;
    }
    let mut next: Config =
        serde_json::from_value(root).map_err(|e| ConfigError::Patch(format!("invalid patch value: {e}")))?;

    let top = touched.iter().any(|p| p == "page_size");
    let cand = touched.iter().any(|p| p == "candidate.page_size");
    if top && !cand {
        next.candidate.page_size = next.page_size;
    } else if cand && !top {
        next.page_size = next.candidate.page_size;
    } else if top && cand && next.page_size != next.candidate.page_size {
        return Err(ConfigError::Patch(
            "page_size and candidate.page_size must stay in sync".into(),
        ));
    }

    validate_ranges(&next)?;
    next.validate().map_err(ConfigError::Validation)?;
    Ok(next)
}

pub(crate) fn validate_ranges(config: &Config) -> Result<(), ConfigError> {
    if config.page_size < MIN_PAGE_SIZE || config.page_size > MAX_PAGE_SIZE {
        return Err(ConfigError::Validation(format!(
            "page_size must be within {MIN_PAGE_SIZE}..={MAX_PAGE_SIZE}, got {}",
            config.page_size
        )));
    }
    if config.candidate.page_size < MIN_PAGE_SIZE || config.candidate.page_size > MAX_PAGE_SIZE {
        return Err(ConfigError::Validation(format!(
            "candidate.page_size must be within {MIN_PAGE_SIZE}..={MAX_PAGE_SIZE}, got {}",
            config.candidate.page_size
        )));
    }
    Ok(())
}

fn set_path(root: &mut Value, path: &str, value: &Value, touched: &mut Vec<String>) -> Result<(), ConfigError> {
    let segs: Vec<&str> = path.split('.').collect();
    if segs.iter().any(|s| s.is_empty()) {
        return Err(ConfigError::Patch(format!("invalid patch path: {path}")));
    }
    if path == "version" {
        return Err(ConfigError::Patch("version is not patchable".into()));
    }
    if path == "legacy" || path.starts_with("legacy.") {
        return Err(ConfigError::Patch("legacy keys are read-only".into()));
    }
    if is_removed_feature_key(path) {
        return Err(ConfigError::Patch(format!(
            "config field was removed together with the plugin/clipboard features: {path}"
        )));
    }

    if segs[0] == "keys" && segs.get(1) == Some(&"set") && segs.len() == 3 {
        let name = segs[2];
        if !KEYMAP_PATCH_NAMES.contains(&name) {
            return Err(ConfigError::Patch(format!("unknown keymap patch name: {name}")));
        }
        if !value.is_array() {
            return Err(ConfigError::Patch(format!("keys.set.{name} must be an array of strings")));
        }
        let set = root
            .pointer_mut("/keys/set")
            .and_then(|v| v.as_object_mut())
            .ok_or_else(|| ConfigError::Patch("keys.set is not an object".into()))?;
        set.insert(name.to_string(), value.clone());
        touched.push(path.to_string());
        return Ok(());
    }

    if segs[0] == "punctuation" && segs.get(1) == Some(&"full_width_map") && segs.len() == 3 {
        if !value.is_string() {
            return Err(ConfigError::Patch(format!(
                "punctuation.full_width_map.{} must be a string",
                segs[2]
            )));
        }
        let map = root
            .pointer_mut("/punctuation/full_width_map")
            .and_then(|v| v.as_object_mut())
            .ok_or_else(|| ConfigError::Patch("punctuation.full_width_map is not an object".into()))?;
        map.insert(segs[2].to_string(), value.clone());
        touched.push(path.to_string());
        return Ok(());
    }

    if is_container(path) {
        let obj = value
            .as_object()
            .ok_or_else(|| ConfigError::Patch(format!("{path} must be patched with a JSON object")))?;
        for (k, v) in obj {
            if k.is_empty() || k.contains('.') {
                return Err(ConfigError::Patch(format!("invalid patch key: {k}")));
            }
            set_path(root, &format!("{path}.{k}"), v, touched)?;
        }
        return Ok(());
    }

    if !is_leaf(path) {
        return Err(ConfigError::Patch(format!("unknown config field: {path}")));
    }

    let mut cur = root;
    for seg in &segs[..segs.len() - 1] {
        cur = cur
            .get_mut(*seg)
            .ok_or_else(|| ConfigError::Patch(format!("unknown config field: {path}")))?;
    }
    let last = segs[segs.len() - 1];
    let slot = cur
        .get_mut(last)
        .ok_or_else(|| ConfigError::Patch(format!("unknown config field: {path}")))?;
    *slot = value.clone();
    touched.push(path.to_string());
    Ok(())
}
