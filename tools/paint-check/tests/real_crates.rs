use paint_check::check_dir;
use std::path::Path;

#[test]
fn 本物のcratesは今は違反が0件() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates");

    let violations = check_dir(&root).expect("crates を読める");

    let shown: Vec<String> = violations.iter().map(ToString::to_string).collect();
    assert!(violations.is_empty(), "{shown:#?}");
}
