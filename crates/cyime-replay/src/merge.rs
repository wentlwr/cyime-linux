//! Sparse JSON merge used to layer golden-case config overrides onto a serialized `Config`.

use serde_json::Value;

/// Merge `patch` into `base`. Objects merge recursively; nested objects may also be expressed as
/// dotted keys ("candidate.page_size") and are expanded before merging. Arrays and scalars replace.
pub fn merge_sparse(base: &mut Value, patch: &Value) {
    let expanded = expand_dotted(patch);
    merge_value(base, &expanded);
}

fn expand_dotted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, val) in map {
                let val = expand_dotted(val);
                if key.contains('.') {
                    insert_dotted(&mut out, key, val);
                } else if let (Some(existing), Value::Object(_)) = (out.get(key), &val) {
                    let mut merged = existing.clone();
                    merge_value(&mut merged, &val);
                    out.insert(key.clone(), merged);
                } else {
                    out.insert(key.clone(), val);
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn insert_dotted(map: &mut serde_json::Map<String, Value>, path: &str, value: Value) {
    let mut parts = path.splitn(2, '.');
    let head = parts.next().unwrap_or_default();
    match parts.next() {
        None => {
            if let (Some(existing), Value::Object(_)) = (map.get(head), &value) {
                let mut merged = existing.clone();
                merge_value(&mut merged, &value);
                map.insert(head.to_string(), merged);
            } else {
                map.insert(head.to_string(), value);
            }
        }
        Some(tail) => {
            let entry = map
                .entry(head.to_string())
                .or_insert_with(|| Value::Object(serde_json::Map::new()));
            if !entry.is_object() {
                *entry = Value::Object(serde_json::Map::new());
            }
            if let Value::Object(inner) = entry {
                insert_dotted(inner, tail, value);
            }
        }
    }
}

fn merge_value(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base_map), Value::Object(patch_map)) => {
            for (key, val) in patch_map {
                match base_map.get_mut(key) {
                    Some(existing) if existing.is_object() && val.is_object() => merge_value(existing, val),
                    _ => {
                        base_map.insert(key.clone(), val.clone());
                    }
                }
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nested_merge_keeps_siblings() {
        let mut base = json!({"candidate": {"page_size": 5, "digits_select": true}, "schema": "rime_ice"});
        merge_sparse(&mut base, &json!({"candidate": {"page_size": 9}}));
        assert_eq!(base["candidate"]["page_size"], 9);
        assert_eq!(base["candidate"]["digits_select"], true);
        assert_eq!(base["schema"], "rime_ice");
    }

    #[test]
    fn dotted_keys_expand() {
        let mut base = json!({"candidate": {"page_size": 5}});
        merge_sparse(&mut base, &json!({"candidate.page_size": 8, "candidate.show_comment": false}));
        assert_eq!(base["candidate"]["page_size"], 8);
        assert_eq!(base["candidate"]["show_comment"], false);
    }

    #[test]
    fn arrays_replace() {
        let mut base = json!({"keymap": {"next_page": ["Down", "Page_Down"]}});
        merge_sparse(&mut base, &json!({"keymap": {"next_page": ["Page_Down"]}}));
        assert_eq!(base["keymap"]["next_page"], json!(["Page_Down"]));
    }
}
