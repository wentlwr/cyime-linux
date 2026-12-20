//! Golden-session replay: drives an `Engine` through a case's events and diffs the observable
//! snapshot against the recorded expectation after every step.

use std::fs;
use std::path::{Path, PathBuf};

use cyime_core::Engine;
use cyime_protocol::golden::{step_from_reply, GoldenCase, GoldenStep};
use cyime_protocol::Config;
use serde::{Deserialize, Serialize};

pub mod merge;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StepDiff {
    pub step: usize,
    pub event: String,
    pub field: String,
    pub expected: serde_json::Value,
    pub actual: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayReport {
    pub case_id: String,
    pub description: String,
    pub schema: String,
    pub passed: bool,
    pub steps_run: usize,
    pub diffs: Vec<StepDiff>,
}

impl ReplayReport {
    fn fail(case: &GoldenCase, event: String, field: &str, expected: serde_json::Value, actual: serde_json::Value) -> Self {
        Self {
            case_id: case.case_id.clone(),
            description: case.description.clone(),
            schema: case.schema.clone(),
            passed: false,
            steps_run: 0,
            diffs: vec![StepDiff {
                step: 0,
                event,
                field: field.to_string(),
                expected,
                actual,
            }],
        }
    }
}

/// Run one golden case on an engine. The engine is reset and switched to the case schema first.
pub fn run_case(case: &GoldenCase, engine: &mut Engine) -> ReplayReport {
    let _ = engine.reset();
    if engine.snapshot().schema_id != case.schema {
        if let Err(err) = engine.set_schema(&case.schema) {
            return ReplayReport::fail(
                case,
                "<setup>".into(),
                "schema",
                serde_json::json!(case.schema),
                serde_json::json!(err),
            );
        }
    }

    let mut diffs = Vec::new();
    let expected_steps = &case.expect.steps;
    if expected_steps.len() != case.events.len() {
        diffs.push(StepDiff {
            step: 0,
            event: "<setup>".into(),
            field: "step_count".into(),
            expected: serde_json::json!(case.events.len()),
            actual: serde_json::json!(expected_steps.len()),
        });
    }

    let mut steps_run = 0usize;
    for (index, event) in case.events.iter().enumerate() {
        let command = event.to_command();
        let reply = engine.command(command);
        steps_run = index + 1;
        let event_label = format!("{index}:{:?}", event);
        if !reply.accepted {
            diffs.push(StepDiff {
                step: index,
                event: event_label.clone(),
                field: "accepted".into(),
                expected: serde_json::json!(true),
                actual: serde_json::json!(false),
            });
        }
        let Some(expected) = expected_steps.get(index) else {
            continue;
        };
        if expected.skip {
            continue;
        }
        let actual = step_from_reply(&reply.snapshot, &reply.effects);
        diff_step(&event_label, index, expected, &actual, &mut diffs);
    }

    ReplayReport {
        case_id: case.case_id.clone(),
        description: case.description.clone(),
        schema: case.schema.clone(),
        passed: diffs.is_empty(),
        steps_run,
        diffs,
    }
}

fn diff_step(event: &str, step: usize, expected: &GoldenStep, actual: &GoldenStep, diffs: &mut Vec<StepDiff>) {
    let mut push = |field: &str, expected: serde_json::Value, actual: serde_json::Value| {
        if expected != actual {
            diffs.push(StepDiff {
                step,
                event: event.to_string(),
                field: field.to_string(),
                expected,
                actual,
            });
        }
    };
    push("preedit", serde_json::json!(expected.preedit), serde_json::json!(actual.preedit));
    push("candidates", serde_json::json!(expected.candidates), serde_json::json!(actual.candidates));
    push("comments", serde_json::json!(expected.comments), serde_json::json!(actual.comments));
    push("commit", serde_json::json!(expected.commit), serde_json::json!(actual.commit));
    push("aux", serde_json::json!(expected.aux), serde_json::json!(actual.aux));
    push("sentence", serde_json::json!(expected.sentence), serde_json::json!(actual.sentence));
}

/// Load all golden cases from a directory (sorted by filename). Each `*.json` file holds either
/// one case object or an array of case objects.
pub fn load_corpus(dir: &Path) -> Result<Vec<GoldenCase>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("read corpus dir {}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|ext| ext == "json").unwrap_or(false))
        .collect();
    files.sort();
    let mut cases = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).map_err(|e| format!("read {}: {e}", file.display()))?;
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("parse {}: {e}", file.display()))?;
        match value {
            serde_json::Value::Array(items) => {
                for (i, item) in items.into_iter().enumerate() {
                    cases.push(
                        serde_json::from_value(item)
                            .map_err(|e| format!("parse case #{i} in {}: {e}", file.display()))?,
                    );
                }
            }
            single => cases.push(
                serde_json::from_value(single).map_err(|e| format!("parse {}: {e}", file.display()))?,
            ),
        }
    }
    if cases.is_empty() {
        return Err(format!("corpus {} contains no cases", dir.display()));
    }
    Ok(cases)
}

/// Run every case in a directory. The factory builds an engine for a case's schema and sparse
/// config overrides; the overrides are not applied by the runner itself.
pub fn run_corpus<F>(dir: &Path, engine_factory: F) -> Result<Vec<ReplayReport>, String>
where
    F: Fn(&str, &serde_json::Value) -> Result<Engine, String>,
{
    let cases = load_corpus(dir)?;
    let mut reports = Vec::with_capacity(cases.len());
    for case in &cases {
        let mut engine = engine_factory(&case.schema, &case.config)?;
        reports.push(run_case(case, &mut engine));
    }
    Ok(reports)
}

/// Build the engine configuration for a case: defaults merged with the case's sparse overrides.
pub fn config_from_case(case_config: &serde_json::Value) -> Result<Config, String> {
    let mut value = serde_json::to_value(Config::default()).map_err(|e| e.to_string())?;
    merge::merge_sparse(&mut value, case_config);
    let mut config: Config = serde_json::from_value(value).map_err(|e| format!("case config: {e}"))?;
    config.sanitize();
    Ok(config)
}

/// Standard engine factory: builtin dictionaries + case config + case schema.
pub fn builtin_engine(schema: &str, case_config: &serde_json::Value) -> Result<Engine, String> {
    let config = config_from_case(case_config)?;
    let mut engine = Engine::with_dicts(config);
    if engine.snapshot().schema_id != schema {
        engine.set_schema(schema)?;
    }
    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cyime_protocol::golden::{GoldenEvent, GoldenExpectation, GoldenStep};
    use cyime_protocol::KeyCode;

    fn ascii_key_case(expect_preedit: &str) -> GoldenCase {
        GoldenCase {
            case_id: "ascii".into(),
            description: "ascii mode passes keys straight through".into(),
            schema: "rime_ice".into(),
            config: serde_json::json!({ "ascii_mode": true }),
            events: vec![GoldenEvent::Key {
                code: KeyCode::Char('a'),
                mods: Default::default(),
                release: false,
                repeat: false,
            }],
            expect: GoldenExpectation {
                steps: vec![GoldenStep {
                    preedit: expect_preedit.into(),
                    ..Default::default()
                }],
            },
        }
    }

    #[test]
    fn matching_case_passes() {
        let mut engine = builtin_engine("rime_ice", &serde_json::json!({"ascii_mode": true})).unwrap();
        let report = run_case(&ascii_key_case(""), &mut engine);
        assert!(report.passed, "{:?}", report.diffs);
        assert_eq!(report.steps_run, 1);
    }

    #[test]
    fn mismatch_reports_field() {
        let mut engine = builtin_engine("rime_ice", &serde_json::json!({"ascii_mode": true})).unwrap();
        let report = run_case(&ascii_key_case("x"), &mut engine);
        assert!(!report.passed);
        assert_eq!(report.diffs.len(), 1);
        assert_eq!(report.diffs[0].field, "preedit");
        assert_eq!(report.diffs[0].expected, serde_json::json!("x"));
        assert_eq!(report.diffs[0].actual, serde_json::json!(""));
    }

    #[test]
    fn skip_steps_are_not_compared() {
        let mut case = ascii_key_case("ignored");
        case.expect.steps[0].skip = true;
        let mut engine = builtin_engine("rime_ice", &serde_json::json!({"ascii_mode": true})).unwrap();
        assert!(run_case(&case, &mut engine).passed);
    }

    #[test]
    fn load_corpus_reads_single_and_array_files() {
        let dir = tempfile::tempdir().unwrap();
        let single = serde_json::to_string(&ascii_key_case("")).unwrap();
        fs::write(dir.path().join("a.json"), single).unwrap();
        let arr = serde_json::to_value(vec![ascii_key_case(""), ascii_key_case("")]).unwrap();
        fs::write(dir.path().join("b.json"), arr.to_string()).unwrap();
        let cases = load_corpus(dir.path()).unwrap();
        assert_eq!(cases.len(), 3);
        let reports = run_corpus(dir.path(), builtin_engine).unwrap();
        assert_eq!(reports.len(), 3);
        assert!(reports.iter().all(|r| r.passed));
    }

    #[test]
    fn config_from_case_merges_nested_and_dotted() {
        let cfg = config_from_case(&serde_json::json!({
            "candidate": {"page_size": 4},
            "candidate.digits_select": false
        }))
        .unwrap();
        assert_eq!(cfg.candidate.page_size, 4);
        assert!(!cfg.candidate.digits_select);
    }
}
