mod effect;

pub mod check;

use check::{Violation, check_source};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// # Errors
/// ディレクトリやファイルを読めなかったときに返す。
pub fn check_dir(root: &Path) -> io::Result<Vec<Violation>> {
    let base = root.parent().unwrap_or(root);
    let mut violations = Vec::new();

    for path in rust_files(root)? {
        let source = fs::read_to_string(&path)?;
        let shown = path
            .strip_prefix(base)
            .unwrap_or(&path)
            .display()
            .to_string();
        match check_source(&shown, &source) {
            Ok(found) => violations.extend(found),
            Err(error) => violations.push(Violation {
                file: shown,
                line: error.span().start().line,
                message: format!("読めませんでした: {error}"),
            }),
        }
    }

    Ok(violations)
}

fn rust_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();

    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() && path.file_name().is_none_or(|name| name != "target") {
            files.extend(rust_files(&path)?);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files.sort();

    Ok(files)
}
