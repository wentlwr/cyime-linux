//! Golden-corpus recorder/checker for CyIME Linux.
//!
//! Commands:
//!   cargo run -- generate [--out DIR]   record expectations from the real engine and write JSON files
//!   cargo run -- check [--corpus DIR]   replay the corpus through cyime-replay and fail on any diff
//!   cargo run -- probe <schema> <config-json> <key-spec>...  dump engine state for exploration

use std::path::PathBuf;
use std::process::ExitCode;

use cyime_protocol::golden::{step_from_reply, GoldenEvent, GoldenStep};
use cyime_protocol::{KeyCode, Modifiers, UiCommand};

mod cases;

fn parse_key_spec(spec: &str) -> (Modifiers, String) {
    let mut mods = Modifiers::NONE;
    let mut parts: Vec<&str> = spec.split('+').collect();
    let key = parts.pop().expect("empty key spec").to_string();
    for part in parts {
        match part {
            "shift" => mods = mods.shift(),
            "ctrl" => mods.insert(Modifiers::CTRL),
            "alt" => mods.insert(Modifiers::ALT),
            "super" => mods.insert(Modifiers::SUPER),
            other => panic!("unknown modifier in key spec `{spec}`: {other}"),
        }
    }
    (mods, key)
}

pub fn key_code(name: &str) -> KeyCode {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return KeyCode::Char(c);
    }
    KeyCode::named(name).unwrap_or_else(|| panic!("unknown key name: {name}"))
}

pub fn key(spec: &str) -> GoldenEvent {
    let (mods, name) = parse_key_spec(spec);
    GoldenEvent::Key {
        code: key_code(&name),
        mods,
        release: false,
        repeat: false,
    }
}

pub fn shift_key(spec: &str) -> GoldenEvent {
    key(spec)
}

pub fn command(value: serde_json::Value) -> GoldenEvent {
    let command: UiCommand = serde_json::from_value(value).expect("invalid UiCommand JSON");
    GoldenEvent::Command { command }
}

fn record_case(
    case_id: &str,
    description: &str,
    schema: &str,
    config: serde_json::Value,
    events: Vec<GoldenEvent>,
) -> cyime_protocol::golden::GoldenCase {
    let mut case = cyime_protocol::golden::GoldenCase {
        case_id: case_id.to_string(),
        description: description.to_string(),
        schema: schema.to_string(),
        config,
        events,
        expect: Default::default(),
    };
    let mut engine = cyime_replay::builtin_engine(&case.schema, &case.config)
        .expect("build engine for case");
    let _ = engine.reset();
    let mut steps = Vec::with_capacity(case.events.len());
    for (index, event) in case.events.iter().enumerate() {
        let reply = engine.command(event.to_command());
        assert!(
            reply.accepted,
            "case {case_id} step {index} was rejected by the engine"
        );
        steps.push(step_from_reply(&reply.snapshot, &reply.effects));
    }
    case.expect.steps = steps;
    case
}

fn cmd_generate(out_dir: &PathBuf) -> ExitCode {
    std::fs::create_dir_all(out_dir).expect("create corpus dir");
    let groups = cases::groups(record_case);
    let mut total = 0usize;
    for group in &groups {
        total += group.cases.len();
        let value = serde_json::to_value(&group.cases).expect("serialize cases");
        let mut text = serde_json::to_string_pretty(&value).expect("pretty json");
        text.push('\n');
        let path = out_dir.join(format!("{}.json", group.file));
        std::fs::write(&path, text).expect("write corpus file");
        println!("wrote {} ({} cases)", path.display(), group.cases.len());
    }
    println!("generated {total} golden cases in {} files", groups.len());
    ExitCode::SUCCESS
}

fn cmd_check(corpus_dir: &PathBuf) -> ExitCode {
    let reports = match cyime_replay::run_corpus(corpus_dir, cyime_replay::builtin_engine) {
        Ok(reports) => reports,
        Err(err) => {
            eprintln!("corpus error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let total = reports.len();
    let failed: Vec<_> = reports.iter().filter(|r| !r.passed).collect();
    for report in &reports {
        if report.passed {
            println!("ok   {} ({} steps)", report.case_id, report.steps_run);
        } else {
            println!("FAIL {} ({} steps)", report.case_id, report.steps_run);
            for diff in &report.diffs {
                println!(
                    "     step {} field {}: expected {}, actual {}",
                    diff.step, diff.field, diff.expected, diff.actual
                );
            }
        }
    }
    println!("corpus: {}/{} cases passed", total - failed.len(), total);
    if failed.is_empty() && total > 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn cmd_probe(args: &[String]) -> ExitCode {
    let schema = args.first().map(|s| s.as_str()).unwrap_or("rime_ice");
    let config_json = args.get(1).map(|s| s.as_str()).unwrap_or("{}");
    let config: serde_json::Value =
        serde_json::from_str(config_json).expect("config must be JSON object");
    let mut engine = cyime_replay::builtin_engine(schema, &config).expect("build engine");
    let _ = engine.reset();
    for spec in args.iter().skip(2) {
        let event = if let Some(rest) = spec.strip_prefix("cmd:") {
            command(serde_json::from_str(rest).expect("command JSON"))
        } else if let Some(rest) = spec.strip_prefix("select:") {
            GoldenEvent::Select {
                index: rest.parse().expect("select index"),
            }
        } else if let Some(rest) = spec.strip_prefix("page:") {
            GoldenEvent::Page {
                delta: rest.parse().expect("page delta"),
            }
        } else {
            key(spec)
        };
        let reply = engine.command(event.to_command());
        let step: GoldenStep = step_from_reply(&reply.snapshot, &reply.effects);
        println!(
            "[{spec}] accepted={} schema={} preedit={:?} candidates={:?} comments={:?} commit={:?} aux={:?} sentence={:?}",
            reply.accepted,
            reply.snapshot.schema_id,
            step.preedit,
            step.candidates,
            step.comments,
            step.commit,
            step.aux,
            step.sentence
        );
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(|s| s.as_str()).unwrap_or("generate");
    let rest = if args.len() > 1 { &args[1..] } else { &[] };
    let flag_value = |name: &str, default: PathBuf| -> PathBuf {
        rest.iter()
            .position(|a| a == name)
            .and_then(|i| rest.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or(default)
    };
    match mode {
        "generate" => {
            let default_out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../corpus");
            cmd_generate(&flag_value("--out", default_out))
        }
        "check" | "check-corpus" => {
            let default_corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../corpus");
            cmd_check(&flag_value("--corpus", default_corpus))
        }
        "probe" => cmd_probe(rest),
        other => {
            eprintln!("unknown command: {other}");
            eprintln!("usage: golden-gen <generate|check|probe> [args]");
            ExitCode::FAILURE
        }
    }
}
