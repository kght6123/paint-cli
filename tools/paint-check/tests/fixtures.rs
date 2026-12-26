use paint_check::check::{Violation, check_source};

fn check(source: &str) -> Vec<Violation> {
    check_source("fixture.rs", source).expect("fixture は構文として読める")
}

fn lines(source: &str) -> Vec<usize> {
    check(source)
        .iter()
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
