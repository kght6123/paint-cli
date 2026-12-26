// 実際の crates/ を検査して、違反が増えていないことを確かめる。
// 実際の crates/ を検査して、違反が増えていないことを確かめる。
use paint_check::check_dir;
use std::path::Path;

#[test]
fn 本物のcratesは今は違反が0件() {
    // Path::new は、文字からパスを作る。
    // Path::new は、文字からパスを作る。
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates");

    let violations = check_dir(&root).expect("crates を読める");

    let shown: Vec<String> = violations.iter().map(ToString::to_string).collect();
    // assert! の2つ目は、落ちたときに出す説明。{:#?} は、見やすく改行して表示する。
    // assert! の2つ目は、落ちたときに出す説明。{:#?} は、見やすく改行して表示する。
    assert!(violations.is_empty(), "{shown:#?}");
}
