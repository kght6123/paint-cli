use serde_json::Value;
use std::process::{Command, Output};

fn paint(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_paint"))
        .args(args)
        .output()
        .expect("paint を起動できる")
}

#[test]
fn 知らない引数は終了コード2でエラーを標準エラーに出す() {
    let output = paint(&["--bogus"]);

    let stderr = String::from_utf8(output.stderr).expect("標準エラーは UTF-8");
    let value: Value = serde_json::from_str(stderr.trim_end()).expect("標準エラーは JSON");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(value["error"]["code"], 2);
    assert_eq!(value["error"]["kind"], "usage");
    assert!(
        value["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("--bogus"))
    );
}

#[test]
fn バージョン表示は終了コード0で標準出力に出る() {
    let output = paint(&["--version"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "paint 0.1.0\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn ヘルプ表示は終了コード0になる() {
    let output = paint(&["--help"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
}
