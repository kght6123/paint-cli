use paint_check::check_dir;
use std::path::Path;

#[test]
fn testsフォルダの中は検査しない() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sample");

    let violations = check_dir(&root).expect("サンプルを読める");

    let files: Vec<&str> = violations.iter().map(|v| v.file.as_str()).collect();
    assert_eq!(files, ["sample/src/bad.rs"]);
}
