use paint_check::check_dir;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let default = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates");
    let root = env::args_os().nth(1).map_or(default, PathBuf::from);
    let result = root.canonicalize().and_then(|root| check_dir(&root));

    match result {
        Ok(violations) if violations.is_empty() => ExitCode::SUCCESS,
        Ok(violations) => {
            for violation in &violations {
                eprintln!("{violation}");
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("読み込みに失敗しました: {error}");
            ExitCode::FAILURE
        }
    }
}
