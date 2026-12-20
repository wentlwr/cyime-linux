use std::fs;

use cyime_replay::{builtin_engine, run_corpus, ReplayReport};

use crate::util::{target_dir, workspace_root};

pub fn run(args: &[String]) -> Result<(), String> {
    let strict = args.iter().any(|a| a == "--strict");
    let corpus_dir = workspace_root().join("tests").join("corpus");
    if !corpus_dir.is_dir() {
        return Err(format!("corpus directory missing: {}", corpus_dir.display()));
    }
    let reports = run_corpus(&corpus_dir, builtin_engine)?;
    let passed = reports.iter().filter(|r| r.passed).count();
    let total = reports.len();
    let failed: Vec<&ReplayReport> = reports.iter().filter(|r| !r.passed).collect();

    let out_dir = target_dir();
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let report_path = out_dir.join("parity-report.json");
    let summary = serde_json::json!({
        "generated_at": crate::util::now_rfc3339(),
        "total": total,
        "passed": passed,
        "failed": total - passed,
        "reports": reports,
    });
    fs::write(&report_path, serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?)
        .map_err(|e| format!("write {}: {e}", report_path.display()))?;

    println!("parity: {passed}/{total} cases passed (report: {})", report_path.display());
    for report in failed.iter().take(20) {
        println!("  FAIL {} [{}]", report.case_id, report.schema);
        for diff in report.diffs.iter().take(5) {
            println!(
                "    step {} {} field {}: expected {} actual {}",
                diff.step, diff.event, diff.field, diff.expected, diff.actual
            );
        }
    }
    if strict && passed != total {
        return Err(format!("{} golden case(s) failed", total - passed));
    }
    Ok(())
}
