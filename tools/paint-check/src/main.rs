use paint_check::check::Violation;
use paint_check::{check_dir, check_test_names};
use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mode = env::args().nth(1);
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = match mode.as_deref() {
        None | Some("order" | "names") => run(mode.as_deref(), &repo),
        Some(other) => Err(io::Error::other(format!(
            "使い方: paint-check [order|names]（知らない引数: {other}）"
        ))),
    };
    let report: Vec<String> = match result {
        Ok(violations) => violations.iter().map(ToString::to_string).collect(),
        Err(error) => vec![format!("実行に失敗しました: {error}")],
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

fn run(mode: Option<&str>, repo: &Path) -> io::Result<Vec<Violation>> {
    let crates = repo.join("crates").canonicalize()?;
    let tools = repo.join("tools").canonicalize()?;
    let mut found = Vec::new();

    if mode != Some("names") {
        found.extend(check_dir(&crates)?);
    }
    if mode != Some("order") {
        found.extend(check_test_names(&crates)?);
        found.extend(check_test_names(&tools)?);
    }

    Ok(found)
}
