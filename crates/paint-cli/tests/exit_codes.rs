use serde_json::Value;
// { } で、同じ場所から2つの名前をまとめて読む。Command は別のプログラムを動かす。
use std::process::{Command, Output};

// &[&str] は、文字列の借り物の並び（スライス）を借りたもの。tests/ の下のファイルは、本物の paint を動かす統合テスト。
fn paint(args: &[&str]) -> Output {
    // env!("...") は、ビルドのときに環境変数を読むマクロ。cargo が、作った paint の場所を入れてくれる。
    // .args(...).output() は、引数を付けて動かし、終わるまで待って結果を集める。
    Command::new(env!("CARGO_BIN_EXE_paint"))
        .args(args)
        .output()
        // unwrap_or_else(|error| ...) は、失敗したときだけクロージャを動かして値を作る。ここでは panic! で、説明つきでテストを落とす。
        // expect は、テストの中の #[test] 関数でしか許していない。この補助関数は #[test] ではないので、panic! にしている。
        .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
}

#[test]
fn 知らない引数は終了コード2でエラーを標準エラーに出す() {
    let output = paint(&["--bogus"]);

    // 出力は bytes（数字の並び）で来るので、from_utf8 で文字に直す。
    let stderr = String::from_utf8(output.stderr).expect("標準エラーは UTF-8");
    let value: Value = serde_json::from_str(stderr.trim_end()).expect("標準エラーは JSON");

    // code() は Option<i32>。Some(値) は値がある、None はない（シグナルで終わったときなど）。
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    // lines() は行ごとに分ける。count() は個数。JSON は1行だけ（途中に改行が無い）。
    assert_eq!(stderr.lines().count(), 1);
    assert_eq!(value["error"]["code"], 2);
    assert_eq!(value["error"]["kind"], "usage");
    assert!(
        // value["error"] で JSON の項目を取り出す。|m| 式 はクロージャ（その場で書く無名関数）。
        // is_some_and は、値があって、かつ条件を満たすか。
        value["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("--bogus"))
    );
}

#[test]
fn バージョン表示は終了コード0で標準出力に出る() {
    let output = paint(&["--version"]);

    assert_eq!(output.status.code(), Some(0));
    // CARGO_PKG_VERSION は、cargo が Cargo.toml の version を入れる環境変数。数字を直接書かないので、版を上げてもテストは変わらない。
    let expected = format!("paint {}\n", env!("CARGO_PKG_VERSION"));
    // from_utf8_lossy は、読めない bytes があっても止まらず文字にする。
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    assert!(output.stderr.is_empty());
}

#[test]
fn ヘルプ表示は終了コード0で標準出力に出る() {
    let output = paint(&["--help"]);

    assert_eq!(output.status.code(), Some(0));
    // ! は「でない」。ヘルプの文が標準出力に出ている。
    assert!(!output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}
