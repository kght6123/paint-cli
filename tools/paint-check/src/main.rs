use paint_check::check_dir;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let default = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates");
    let root = env::args_os().nth(1).map_or(default, PathBuf::from);
    let result = root.canonicalize().and_then(|root| check_dir(&root));
    let report: Vec<String> = match result {
        Ok(violations) => violations.iter().map(ToString::to_string).collect(),
        Err(error) => vec![format!("読み込みに失敗しました: {error}")],
    };

    for line in &report {
        eprintln!("{line}");
    }

    if report.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
