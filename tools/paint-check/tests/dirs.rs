// tests/data/sample は、src/ と tests/ の両方に違反のあるファイルを置いた見本。
use paint_check::check_dir;
use std::path::Path;

#[test]
fn testsフォルダの中は検査しない() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sample");

    let violations = check_dir(&root).expect("サンプルを読める");

    // as_str は、String を &str として借りる。
    let files: Vec<&str> = violations.iter().map(|v| v.file.as_str()).collect();
    // tests/ の側は検査されず、src/ の側の1件だけが出る。
    assert_eq!(files, ["sample/src/bad.rs"]);
}
