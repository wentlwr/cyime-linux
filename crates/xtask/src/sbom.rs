use std::fs;
use std::process::Command;

use crate::util::{now_rfc3339, target_dir, workspace_root};

pub fn run(args: &[String]) -> Result<(), String> {
    let check_only = args.iter().any(|a| a == "--check");
    let root = workspace_root();
    // --no-deps avoids resolving target-specific crates (a full resolve can need
    // crates unavailable offline or manifests newer than the pinned toolchain);
    // third-party rows come from Cargo.lock below instead.
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps", "--offline"])
        .current_dir(&root)
        .output()
        .map_err(|e| format!("run cargo metadata: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("cargo metadata failed: {stderr}"));
    }
    let meta: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let packages = meta
        .get("packages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut rows: Vec<serde_json::Value> = packages
        .iter()
        .map(|p| {
            serde_json::json!({
                "name": p.get("name"),
                "version": p.get("version"),
                "license": p.get("license"),
                "repository": p.get("repository"),
                "source": p.get("source"),
            })
        })
        .collect();
    let workspace: std::collections::HashSet<(String, String)> = rows
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap_or("").to_string(),
                r["version"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let lock = fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|e| format!("read Cargo.lock: {e}"))?;
    #[derive(Default)]
    struct LockPackage {
        name: String,
        version: String,
        source: Option<String>,
        checksum: Option<String>,
    }
    let mut lock_rows: Vec<serde_json::Value> = Vec::new();
    let mut current: Option<LockPackage> = None;
    let flush = |current: &mut Option<LockPackage>, out: &mut Vec<serde_json::Value>| {
        if let Some(pkg) = current.take() {
            if !pkg.name.is_empty()
                && !workspace.contains(&(pkg.name.clone(), pkg.version.clone()))
            {
                out.push(serde_json::json!({
                    "name": pkg.name,
                    "version": pkg.version,
                    "license": serde_json::Value::Null,
                    "repository": serde_json::Value::Null,
                    "source": pkg.source,
                    "checksum": pkg.checksum,
                }));
            }
        }
    };
    for line in lock.lines() {
        let t = line.trim();
        if t == "[[package]]" {
            flush(&mut current, &mut lock_rows);
            current = Some(LockPackage::default());
            continue;
        }
        if t.starts_with('[') {
            flush(&mut current, &mut lock_rows);
            continue;
        }
        if let (Some(pkg), Some((key, value))) = (current.as_mut(), t.split_once(" = ")) {
            let value = value.trim().trim_matches('"').to_string();
            match key {
                "name" => pkg.name = value,
                "version" => pkg.version = value,
                "source" => pkg.source = Some(value),
                "checksum" => pkg.checksum = Some(value),
                _ => {}
            }
        }
    }
    flush(&mut current, &mut lock_rows);
    rows.extend(lock_rows);
    rows.sort_by_key(|r| {
        (
            r["name"].as_str().unwrap_or("").to_string(),
            r["version"].as_str().unwrap_or("").to_string(),
        )
    });
    fs::create_dir_all(target_dir()).map_err(|e| e.to_string())?;
    let out = target_dir().join("sbom.json");
    if check_only {
        let existing = fs::read_to_string(&out)
            .map_err(|e| format!("read existing {} (run `xtask sbom` first): {e}", out.display()))?;
        let existing: serde_json::Value = serde_json::from_str(&existing).map_err(|e| e.to_string())?;
        let expected = serde_json::json!({
            "format": "cyime-sbom-v1",
            "packages": rows,
        });
        let actual = serde_json::json!({
            "format": existing.get("format"),
            "packages": existing.get("packages"),
        });
        if actual != expected {
            return Err(format!(
                "{} is out of date; rerun `cargo run -p xtask -- sbom`",
                out.display()
            ));
        }
        println!("sbom: up to date ({} packages)", rows.len());
        return Ok(());
    }
    let sbom = serde_json::json!({
        "generated_at": now_rfc3339(),
        "format": "cyime-sbom-v1",
        "packages": rows,
    });
    fs::write(&out, serde_json::to_string_pretty(&sbom).map_err(|e| e.to_string())?)
        .map_err(|e| format!("write {}: {e}", out.display()))?;
    println!("sbom: {} packages -> {}", rows.len(), out.display());
    Ok(())
}
