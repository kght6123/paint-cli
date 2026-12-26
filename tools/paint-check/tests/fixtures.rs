// tests/ の下のファイルは、ライブラリを外から使う統合テスト。テストの中の "..." は、検査される側のソースコード（fixture）。
// tests/ の下のファイルは、ライブラリを外から使う統合テスト。テストの中の "..." は、検査される側のソースコード（fixture）。
use paint_check::check::{Violation, check_source};

// テスト用の小さな関数。
// テスト用の小さな関数。
fn check(source: &str) -> Vec<Violation> {
    check_source("fixture.rs", source).expect("fixture は構文として読める")
}

// 違反の行番号だけを並べる。
// 違反の行番号だけを並べる。
fn lines(source: &str) -> Vec<usize> {
    check(source)
        .iter()
        // iter().map(関数).collect() は、1つずつ取り出して変え、Vec に集める。
        // iter().map(関数).collect() は、1つずつ取り出して変え、Vec に集める。
        .map(|violation| violation.line)
        .collect()
}

#[test]
fn 宣言_実行_返すの順なら違反しない() {
    let source = "
fn run(store: &Store) -> Result<Output, Error> {
    let project = store.load()?;
    let image = fill(&project);
    store.save(&image)?;
    Ok(Output::from(image))
}";

    // assert! は式が true か確かめる。違反が0件か。
    // assert! は式が true か確かめる。違反が0件か。
    assert!(check(source).is_empty());
}

#[test]
fn 実行の後ろに_let_を置くと違反する() {
    let source = "
fn run(store: &Store) {
    let a = 1;
    store.save(a);
    let b = 2;
}";

    let found = check(source);

    // Vec と配列を == で比べる。fixture の先頭の改行があるので、行番号は fn の行が 2。
    // Vec と配列を == で比べる。fixture の文字は先頭が改行なので、1行目は空行。
    assert_eq!(lines(source), [5]);
    assert!(
        found[0]
            .to_string()
            .starts_with("fixture.rs:5: 実行（4 行目）のあとに let があります")
    );
}

#[test]
fn 値を入れない_let_は違反する() {
    let source = "
fn run() -> i32 {
    let x;
    x = 1;
    x
}";

    assert_eq!(lines(source), [3]);
    // [0] は最初の1件。contains は、文字が含まれるか。
    // [0] は最初の1件。contains は、文字が含まれるか。
    assert!(check(source)[0].message.contains("値を入れずに名前だけ"));
}

#[test]
fn ループの中は中だけで判定する() {
    let ok = "
fn run(store: &Store, items: &[i32]) {
    let n = items.len();
    for item in items {
        let doubled = item * 2;
        store.save(doubled);
    }
}";
    let bad = "
fn run(store: &Store, items: &[i32]) {
    for item in items {
        store.save(item);
        let doubled = item * 2;
    }
}";

    assert!(check(ok).is_empty());
    assert_eq!(lines(bad), [5]);
}

#[test]
fn ループが外を変えるなら実行として数える() {
    let source = "
fn run(store: &Store, items: &[i32]) {
    for item in items {
        store.save(item);
    }
    let after = 1;
}";

    assert_eq!(lines(source), [6]);
}

#[test]
fn その関数の中で作った変数だけを変える文は宣言に入れてよい() {
    let source = "
fn run() -> usize {
    let mut v = Vec::new();
    let mut total = 0;
    v.push(1);
    total += 1;
    v[0] = 2;
    let n = v.len() + total;
    n
}";

    assert!(check(source).is_empty());
}

#[test]
fn 引数で受け取った可変の参照への書き込みは実行として数える() {
    let source = "
fn run(out: &mut Vec<i32>) {
    out.push(1);
    let x = 2;
}";

    assert_eq!(lines(source), [4]);
}

#[test]
fn ローカルでも参照を借りた変数への書き込みは実行として数える() {
    let source = "
fn run(out: &mut Vec<i32>) {
    let v = &mut *out;
    let mut w = out;
    w.push(1);
    let x = 2;
}";

    assert_eq!(lines(source), [6]);
}

#[test]
fn 早期_return_と_match_での値の組み立ては宣言に入れてよい() {
    let source = "
fn run(x: Option<i32>) -> Result<i32, Error> {
    if x.is_none() {
        return Err(Error);
    }
    let y = match x { Some(v) => v, None => 0 };
    assert!(y >= 0);
    let z = y + 1;
    Ok(z)
}";

    assert!(check(source).is_empty());
}

#[test]
fn 分岐の中で外を変えるなら実行として数える() {
    let source = "
fn run(store: &Store, flag: bool) {
    if flag {
        store.save(1);
    }
    let x = 2;
}";

    assert_eq!(lines(source), [6]);
}

#[test]
fn 最後の式は実行の後ろに置ける() {
    let source = "
fn run(store: &Store) -> Result<(), Error> {
    let a = 1;
    store.save(a);
    store.flush()
}";

    assert!(check(source).is_empty());
}

#[test]
fn メソッドの中も検査する() {
    let source = "
impl Store {
    fn run(&self) {
        self.save(1);
        let x = 2;
    }
}";

    assert_eq!(lines(source), [5]);
}

#[test]
fn テスト関数とテスト用のモジュールは対象外() {
    let source = "
#[test]
fn a() {
    save();
    let x = 1;
}

#[cfg(test)]
mod tests {
    fn helper() {
        save();
        let x = 1;
    }
}";

    assert!(check(source).is_empty());
}

#[test]
fn テスト以外の条件付きの関数は対象になる() {
    let source = "
#[cfg(not(test))]
fn a() {
    save();
    let x = 1;
}";

    assert_eq!(lines(source), [5]);
}

#[test]
fn 型を付けた_let_mut_と_none_と定数で作った変数も宣言に入れてよい() {
    let source = "
fn run() -> usize {
    let mut v: Vec<u8> = Vec::new();
    let mut found = None;
    let mut max = i32::MAX;
    v.push(1);
    found = Some(1);
    max += 1;
    let n = v.len();
    n
}";

    assert!(check(source).is_empty());
}

#[test]
fn 引数をそのまま受けた変数への書き込みは宣言に入れない() {
    let source = "
fn run(out: &mut Vec<i32>) {
    let mut w = out;
    w.push(1);
    let x = 2;
}";

    assert_eq!(lines(source), [5]);
}

#[test]
fn let_アンダースコアで捨てた呼び出しは実行として数える() {
    let source = "
fn run(store: &Store) {
    let _ = store.save(1);
    let x = 2;
}";

    assert_eq!(lines(source), [4]);
}

#[test]
fn let_アンダースコアで捨てただけの値は実行に数えない() {
    let source = "
fn run(n: i32) -> i32 {
    let _ = n;
    let x = 2;
    x
}";

    assert!(check(source).is_empty());
}
