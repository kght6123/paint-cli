// Command は、ほかのプログラムを動かす型。
use std::process::Command;

// 実行ファイル（paint-check）に引数を渡して動かし、終了コードと標準エラー出力を返す。
// CARGO_BIN_EXE_paint-check は、cargo test が統合テストのために用意する、ビルドした実行ファイルの場所。
fn run(args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_paint-check"))
        // args は、引数を渡す。&[&str] は、文字の借りの並びの借り。
        .args(args)
        // output() は、動かして終わるのを待ち、終了コードと出力を集める。
        .output()
        .unwrap_or_else(|error| panic!("paint-check を動かせません: {error}"));

    // code() は終了コード。シグナルで終わったときは None。from_utf8_lossy は、バイト列を文字にする（読めない所は � にする）。
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

// 余分な引数は、検査を流す前に断る。終了コードは 1。
#[test]
fn namesのあとに余分な引数があれば断る() {
    let (code, stderr) = run(&["names", "extra"]);

    assert_eq!(code, Some(1));
    assert!(stderr.contains("余分な引数: extra"), "{stderr}");
}

#[test]
fn orderのあとに余分な引数があれば断る() {
    let (code, stderr) = run(&["order", "--base", "main"]);

    assert_eq!(code, Some(1));
    assert!(stderr.contains("余分な引数: --base main"), "{stderr}");
}

#[test]
fn guardsのあとに余分な引数があれば断る() {
    let (code, stderr) = run(&["guards", "extra"]);

    assert_eq!(code, Some(1));
    assert!(stderr.contains("余分な引数: extra"), "{stderr}");
}

#[test]
fn 知らない引数は断る() {
    let (code, stderr) = run(&["unknown"]);

    assert_eq!(code, Some(1));
    assert!(stderr.contains("知らない引数: unknown"), "{stderr}");
}
