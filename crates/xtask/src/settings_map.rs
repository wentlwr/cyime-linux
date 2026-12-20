use std::fs;

use crate::util::workspace_root;

pub const EXPECTED_ENTRIES: usize = 169;

pub fn run(args: &[String]) -> Result<(), String> {
    let check_only = args.iter().any(|a| a == "--check");
    let path = workspace_root().join("docs").join("settings-map.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let entries = value
        .get("entries")
        .and_then(|v| v.as_array())
        .or_else(|| value.as_array())
        .ok_or_else(|| "settings-map.json must contain an `entries` array".to_string())?;
    if entries.len() != EXPECTED_ENTRIES {
        return Err(format!(
            "settings-map.json has {} entries, expected {EXPECTED_ENTRIES}",
            entries.len()
        ));
    }
    for (i, entry) in entries.iter().enumerate() {
        let status = entry.get("status").and_then(|v| v.as_str()).unwrap_or("");
        if !matches!(status, "kept" | "adapted" | "dropped_mobile_only" | "legacy_unknown") {
            return Err(format!("entry #{i} has invalid status {status:?}"));
        }
        if entry.get("old_key").and_then(|v| v.as_str()).map(|s| s.is_empty()).unwrap_or(true) {
            return Err(format!("entry #{i} is missing old_key"));
        }
        let new_field = entry.get("new_field").and_then(|v| v.as_str());
        if matches!(status, "kept" | "adapted") && new_field.is_none() {
            return Err(format!("entry #{i} status {status} requires new_field"));
        }
    }
    println!("settings-map: {} entries valid", entries.len());
    if check_only {
        return Ok(());
    }
    Ok(())
}
