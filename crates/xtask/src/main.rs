//! Workspace automation: parity replay, scope audit, benchmark, dist staging, settings-map
//! check, SBOM generation. Run as `cargo run -p xtask -- <command>`.

mod audit;
mod bench;
mod dist;
mod parity;
mod settings_map;
mod sbom;
mod util;

use std::process::ExitCode;

fn usage() -> ! {
    eprintln!(
        "usage: xtask <command>\n  \
         parity [--strict]\n  \
         audit-scope [--json]\n  \
         bench\n  \
         dist --edition lite|full|offline\n  \
         settings-map [--check]\n  \
         sbom\n  \
         licenses"
    );
    std::process::exit(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        usage();
    };
    let result = match command.as_str() {
        "parity" => parity::run(rest),
        "audit-scope" => audit::run(rest),
        "bench" => bench::run(rest),
        "dist" => dist::run(rest),
        "settings-map" => settings_map::run(rest),
        "sbom" | "licenses" => sbom::run(rest),
        other => {
            eprintln!("unknown command: {other}");
            usage();
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}
