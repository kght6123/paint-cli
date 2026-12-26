use std::process::Command;

fn run(args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_paint-check"))
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("paint-check を動かせません: {error}"));

    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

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
fn 知らない引数は断る() {
    let (code, stderr) = run(&["unknown"]);

    assert_eq!(code, Some(1));
    assert!(stderr.contains("知らない引数: unknown"), "{stderr}");
}
