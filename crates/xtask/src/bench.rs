//! Micro benchmark: key-to-snapshot throughput of the builtin engine across the P0 schemas.

use std::fs;
use std::time::Instant;

use cyime_core::Engine;
use cyime_protocol::{CommandEnvelope, Config, KeyCode, KeyEvent, Modifiers, UiCommand};

use crate::util::{now_rfc3339, target_dir};

const SCHEMAS: &[(&str, &str)] = &[
    ("rime_ice", "nihaoshijie"),
    ("double_pinyin_flypy", "nihkui"),
    ("wubi86", "wqvbk"),
];

pub fn run(_args: &[String]) -> Result<(), String> {
    let iterations = 300u32;
    let mut results = Vec::new();
    for (schema, keys) in SCHEMAS {
        let mut engine = Engine::with_dicts(Config::default());
        if let Err(err) = engine.set_schema(schema) {
            return Err(format!("schema {schema}: {err}"));
        }
        let key_events: Vec<KeyEvent> = keys
            .chars()
            .map(|c| KeyEvent {
                code: KeyCode::Char(c),
                mods: Modifiers::NONE,
                release: false,
                repeat: false,
            })
            .collect();

        // warmup
        for key in &key_events {
            let _ = engine.command(UiCommand::Key(key.clone()));
        }
        let _ = engine.reset();

        let started = Instant::now();
        let mut commands = 0u64;
        for _ in 0..iterations {
            for key in &key_events {
                let reply = engine.apply(CommandEnvelope {
                    revision: engine.revision(),
                    command: UiCommand::Key(key.clone()),
                });
                let _ = reply.snapshot.candidates.len();
                commands += 1;
            }
            let _ = engine.command(UiCommand::Escape);
        }
        let elapsed = started.elapsed();
        let avg_us = elapsed.as_secs_f64() * 1e6 / commands as f64;
        let keys_per_sec = commands as f64 / elapsed.as_secs_f64();
        results.push(serde_json::json!({
            "schema": schema,
            "commands": commands,
            "elapsed_ms": elapsed.as_secs_f64() * 1000.0,
            "avg_us_per_command": avg_us,
            "commands_per_sec": keys_per_sec,
        }));
    }

    let out = target_dir().join("bench.json");
    fs::create_dir_all(target_dir()).map_err(|e| e.to_string())?;
    let report = serde_json::json!({
        "generated_at": now_rfc3339(),
        "results": results,
    });
    fs::write(&out, serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?)
        .map_err(|e| format!("write {}: {e}", out.display()))?;
    println!("bench: wrote {}", out.display());
    for row in &results {
        println!(
            "  {}: {:.1} us/key ({:.0} keys/s)",
            row["schema"].as_str().unwrap_or("?"),
            row["avg_us_per_command"].as_f64().unwrap_or(0.0),
            row["commands_per_sec"].as_f64().unwrap_or(0.0)
        );
    }
    Ok(())
}
