//! Source scan for removed mobile-only features. Test directories, xtask itself and explicitly
//! listed data tables are exempt; a line is exempt only with a `audit-allow: <reason>` comment.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use walkdir::WalkDir;

use crate::util::workspace_root;

pub const FORBIDDEN_TOKENS: &[&str] = &[
    "t9_pinyin",
    "t9_layout_rerank",
    "merged_layout",
    "flick",
    "glide",
    "soft_keyboard",
    "vibrator",
    "sms_receiver",
    "sms_verification",
    "caption",
    "speaker",
    "ocr",
    "handwriting",
    "formula",
    "training_export",
    "elder_preset",
    "volume_key",
    "gamepad",
    "clipboard_sync",
    "clipboard_relay",
    "webdav_sync",
    "device_pairing",
    "remote_typing",
    "windows_sync",
    "non26_sentence_rerank",
];

const SCAN_EXTENSIONS: &[&str] = &[
    "rs", "c", "cc", "cpp", "cxx", "h", "hpp", "lua", "yaml", "yml", "qml", "js", "ts",
    "py", "sh", "toml", "conf", "desktop", "service", "spec", "nix", "json", "xml",
];

const SCAN_ROOTS: &[&str] = &[
    "crates",
    "addon",
    "ui",
    "data",
    "packaging",
    "scripts",
    "tests",
    "native",
];

fn exempt(relative: &str) -> bool {
    let in_test_tree = relative.starts_with("tests/")
        || relative.starts_with("crates/xtask/tests/")
        || relative.contains("/tests/");
    relative.starts_with("crates/xtask/")
        || relative.starts_with("crates/cyime-models/")
        || relative.starts_with("native/")
        || relative.starts_with("data/rime-system-src/")
        || relative == "crates/cyime-protocol/src/lib.rs"
        || relative == "crates/cyime-config/src/migrate.rs"
        || relative == "scripts/gen-symbol-data.py"
        || relative == "data/settings/settings-map.json"
        || relative == "data/models/catalog.json"
        || in_test_tree
        || relative.starts_with("tests/corpus/")
}

fn audit_allow_reason(line: &str) -> Option<&str> {
    let marker = "audit-allow:";
    let start = line.find(marker)?;
    let reason = line[start + marker.len()..].trim();
    if reason.len() >= 4 {
        Some(reason)
    } else {
        None
    }
}

fn is_scanned(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if matches!(name, "Cargo.toml" | "Cargo.lock") {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| SCAN_EXTENSIONS.contains(&ext))
        .unwrap_or(false)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let json_out = args.iter().any(|a| a == "--json");
    let root = workspace_root();
    let mut hits: BTreeMap<String, Vec<(String, usize, String)>> = BTreeMap::new();
    let mut files_scanned = 0usize;

    for scan_root in SCAN_ROOTS {
        let base = root.join(scan_root);
        if !base.exists() {
            continue;
        }
        for entry in WalkDir::new(&base)
            .into_iter()
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                name != "target"
                    && name != "target-work"
                    && name != ".git"
                    && name != "node_modules"
                    && name != "build"
                    && name != "CMakeFiles"
                    && name != ".rcc"
            })
            .flatten()
        {
            if !entry.file_type().is_file() || !is_scanned(entry.path()) {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(&root)
                .unwrap_or(entry.path())
                .to_string_lossy()
                .replace('\\', "/");
            if exempt(&relative) {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else {
                continue;
            };
            files_scanned += 1;
            for (lineno, line) in text.lines().enumerate() {
                if audit_allow_reason(line).is_some() {
                    continue;
                }
                let lower = line.to_ascii_lowercase();
                for token in FORBIDDEN_TOKENS {
                    // word-ish boundary for very short tokens so plain substrings stay meaningful
                    if contains_token(&lower, token) {
                        hits.entry((*token).to_string())
                            .or_default()
                            .push((relative.clone(), lineno + 1, line.trim().chars().take(160).collect()));
                    }
                }
            }
        }
    }

    let total: usize = hits.values().map(|v| v.len()).sum();
    if json_out {
        let value = serde_json::json!({
            "files_scanned": files_scanned,
            "tokens": FORBIDDEN_TOKENS,
            "total_hits": total,
            "hits": hits,
        });
        println!("{}", serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?);
    } else {
        println!("audit-scope: scanned {files_scanned} files, {total} hit(s)");
        for (token, items) in &hits {
            println!("  {token}: {} hit(s)", items.len());
            for (file, line, text) in items.iter().take(8) {
                println!("    {file}:{line}: {text}");
            }
        }
    }
    if total == 0 {
        Ok(())
    } else {
        Err(format!("{total} forbidden-feature reference(s) found"))
    }
}

fn contains_token(haystack: &str, token: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut rest = haystack;
    while let Some(pos) = rest.find(token) {
        let start = haystack.len() - rest.len() + pos;
        let end = start + token.len();
        let before_ok = start == 0 || !is_word_byte(bytes[start - 1]);
        let after_ok = end == bytes.len() || !is_word_byte(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        rest = &haystack[end..];
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
