// tests/ の下のファイルは、ライブラリを外から使う統合テスト。テストの中の "..." は、検査される側のソースコード（fixture）。
use paint_check::check::{Violation, check_source};

// テスト用の小さな関数。
fn check(source: &str) -> Vec<Violation> {
    check_source("fixture.rs", source)
        .unwrap_or_else(|error| panic!("fixture が構文として読めません: {error}"))
}

// 違反の行番号だけを並べる。
fn lines(source: &str) -> Vec<usize> {
    check(source)
        .iter()
        // iter().map().collect() は、main.rs で説明済み。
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
// fixture の中で、型つきの let mut、None、i32::MAX で作った変数に書いても、実行に数えない。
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
// let mut w = out; の w は、引数 out の可変の参照かもしれない。保守的に実行と数える。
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
// let _ = 式; は、値を捨てて動かすだけの文。呼び出しなら実行。
fn let_アンダースコアで捨てた呼び出しは実行として数える() {
    let source = "
fn run(store: &Store) {
    let _ = store.save(1);
    let x = 2;
}";

    assert_eq!(lines(source), [4]);
}

#[test]
// let _ = n; のように、呼び出しの無い式を捨てるだけなら、外を変えない。
fn let_アンダースコアで捨てただけの値は実行に数えない() {
    let source = "
fn run(n: i32) -> i32 {
    let _ = n;
    let x = 2;
    x
}";

    assert!(check(source).is_empty());
}

#[test]
// let で同じ名前を作り直すと、その行から別の変数。前の out.push は引数への書き込み（実行）。
fn 同じ名前で作り直す前の書き込みは実行で_後の書き込みは中だけ() {
    let source = "
fn run(out: &mut Vec<i32>) {
    out.push(1);
    let mut out = Vec::new();
    out.push(2);
}";

    assert_eq!(lines(source), [4]);
}

#[test]
// 作り直したあとの out は自分で作った Vec なので、push は外を変えない。
fn 引数と同じ名前で作り直した後の書き込みはローカル() {
    let source = "
fn run(out: &mut Vec<i32>) {
    let mut out = Vec::new();
    out.push(2);
    let z = out.len();
    z
}";

    assert!(check(source).is_empty());
}

#[test]
// 作り直した out は引数を指すだけ。以前ローカルだった名前でも、実行として数える。
fn 可変でない_let_で作り直した名前はローカルから外す() {
    let source = "
fn run(other: &mut Vec<i32>) {
    let mut out = Vec::new();
    out.push(1);
    let out = other;
    out.push(2);
    let z = 1;
}";

    assert_eq!(lines(source), [7]);
}

#[test]
// let mut でも、右が引数そのものなら自分の値ではない。
fn 値が自分で作ったものでない再束縛はローカルから外す() {
    let source = "
fn run(other: &mut Vec<i32>) {
    let mut out = Vec::new();
    out.push(1);
    let mut out = other;
    out.push(2);
    let z = 1;
}";

    assert_eq!(lines(source), [7]);
}

#[test]
// ( , ) の左側が作る名前も、前の判定を引き継がない。
fn タプルで束縛し直した名前はローカルから外す() {
    let source = "
fn run(pair: (&mut Vec<i32>, i32)) {
    let mut out = Vec::new();
    out.push(1);
    let (out, n) = pair;
    out.push(n);
    let z = 1;
}";

    assert_eq!(lines(source), [7]);
}

#[test]
// { } の中の let は { } を出たら消える。外の out は引数のまま。
fn 内側のブロックで作り直した名前は外に漏れない() {
    let source = "
fn run(out: &mut Vec<i32>, flag: bool) {
    if flag {
        let mut out = Vec::new();
        out.push(1);
    }
    let z = 1;
    out.push(2);
    let w = 1;
}";

    assert_eq!(lines(source), [9]);
}

#[test]
// ループの1周ごとに作る変数は、外の引数とは別。
fn ループの中で作り直した同名の変数は外の引数を変えない() {
    let source = "
fn run(out: &mut Vec<i32>, items: &[i32]) {
    for item in items {
        let mut out = Vec::new();
        out.push(*item);
        let z = 1;
    }
    let w = 1;
}";

    assert!(check(source).is_empty());
}

#[test]
// クロージャの { } の中でも、同じ。
fn クロージャの中で作り直した同名の変数は外の引数を変えない() {
    let source = "
fn run(out: &mut Vec<i32>) {
    let f = || {
        let mut out = Vec::new();
        out.push(1);
        out
    };
    let z = 1;
}";

    assert!(check(source).is_empty());
}

#[test]
// -1 は新しい値。+= で変えても外は変わらない。
fn 単項のマイナスで作った変数は自分の値() {
    let source = "
fn run() -> i32 {
    let mut min = -1;
    min += 1;
    let y = min;
    y
}";

    assert!(check(source).is_empty());
}

#[test]
// *r はコピーとは限らない（借りた先を指すことがある）ので、保守的に実行扱い。
fn 参照を外した値は借りたものを指すのでローカルに数えない() {
    let source = "
fn run(r: &mut i32) {
    let mut m = *r;
    m += 1;
    let y = 2;
}";

    assert_eq!(lines(source), [5]);
}

#[test]
// (Vec::new()) のように、かっこで包んでも中の式で決める。
fn かっこで包んだ自分の値もローカルに数える() {
    let source = "
fn run() -> Vec<i32> {
    let mut v = (Vec::new());
    v.push(1);
    let y = v;
    y
}";

    assert!(check(source).is_empty());
}

#[test]
// trait の中の、本体を持つメソッドも検査する。
fn トレイトの既定メソッドの中のローカルな操作は違反しない() {
    let source = "
trait T {
    fn run(&self) -> usize {
        let mut v = Vec::new();
        v.push(1);
        let n = v.len();
        n
    }
}";

    assert!(check(source).is_empty());
}

#[test]
// 上と同じ場所で、実際に違反するもの。
fn トレイトの既定メソッドの違反も見つける() {
    let source = "
trait T {
    fn run(&self, store: &Store) {
        store.save(1);
        let x = 2;
    }
}";

    assert_eq!(lines(source), [5]);
}

#[test]
// #[cfg(test)] の impl は、中のメソッドも見ない。
fn テスト用の_impl_は丸ごと対象外() {
    let source = "
#[cfg(test)]
impl S {
    fn run(&self, store: &Store) {
        store.save(1);
        let x = 2;
    }
}";

    assert!(check(source).is_empty());
}

#[test]
// let _: 型 = 呼び出し; も、let _ = 呼び出し; と同じ。
fn 型を付けて捨てた呼び出しも実行として数える() {
    let source = "
fn run(store: &Store) {
    let _: () = store.save(1);
    let x = 2;
}";

    assert_eq!(lines(source), [4]);
}

#[test]
// 中の fn の out は引数。外の fn の let mut out は見えない。
fn 入れ子の関数は外の関数のローカルを引き継がない() {
    let source = "
fn run() {
    let mut out = Vec::new();
    fn inner(out: &mut Vec<i32>) {
        out.push(1);
        let z = 1;
    }
    out.push(2);
}";

    assert_eq!(lines(source), [6]);
}

#[test]
// ! で作った値は新しい値。! で書き換えても外は変わらない。
fn 単項の否定で作った変数は自分の値() {
    let source = "
fn run(a: bool) -> bool {
    let mut flag = !a;
    flag = !flag;
    let y = flag;
    y
}";

    assert!(check(source).is_empty());
}
