use paint_check::check::Violation;
// 抜け道の検査のテスト。fixture（検査される側のコード）は、文字で渡す。
use paint_check::check_guards;
use paint_check::guards::check_guards as check_source;
use std::fs;
use std::path::{Path, PathBuf};

// 一時フォルダ。Drop で、テストが失敗しても中身ごと消す（names.rs のテストと同じ）。
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!("{label}-{}", std::process::id())))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// 文字のソースを検査して、違反を返す。
fn check(source: &str) -> Vec<Violation> {
    check_source("fixture.rs", source)
        .unwrap_or_else(|error| panic!("fixture が構文として読めません: {error}"))
}

// 違反の行番号だけを並べる。fixture の先頭の改行があるので、1行目は空行。
fn lines(source: &str) -> Vec<usize> {
    check(source)
        .iter()
        .map(|violation| violation.line)
        .collect()
}

#[test]
// #[allow] は、その場で検査を黙らせる抜け道。メッセージの形（ファイル:行: 説明）も見る。
fn allow_は違反する() {
    let source = "
#[allow(dead_code)]
fn a() {}";

    let found = check(source);

    assert_eq!(lines(source), [2]);
    assert!(
        found[0]
            .to_string()
            .starts_with("fixture.rs:2: #[allow] は使えません")
    );
}

#[test]
// #![allow] は、ファイル全体に効くので、同じく違反。
fn クレート全体の_allow_も違反する() {
    let source = "#![allow(dead_code)]\nfn a() {}";

    assert_eq!(lines(source), [1]);
}

#[test]
// reason = "..." が付いた #[expect] だけは、どうしても要るときの書き方として許す。
fn 理由つきの_expect_は通る() {
    let source = "
#[expect(clippy::too_many_lines, reason = \"長いが分けると読みにくい\")]
fn a() {}";

    assert!(check(source).is_empty());
}

#[test]
// reason が無い、(...) が無い、reason が空の文字、の3つとも違反。
fn 理由のない_expect_は違反する() {
    let source = "
#[expect(dead_code)]
fn a() {}

#[expect]
fn b() {}

#[expect(dead_code, reason = \"\")]
fn c() {}";

    assert_eq!(lines(source), [2, 5, 8]);
}

#[test]
// #[ignore] は、テストを飛ばす抜け道。
fn ignore_は違反する() {
    let source = "
#[test]
#[ignore]
fn 飛ばす() {
    assert!(true);
}";

    assert_eq!(lines(source), [3]);
}

#[test]
// cfg_attr で包んでも同じ。derive など、ほかの属性は違反にしない。
fn cfg_attr_の中の_allow_と_ignore_も違反する() {
    let source = "
#[cfg_attr(test, allow(dead_code))]
fn a() {}

#[cfg_attr(test, ignore)]
fn b() {}

#[cfg_attr(test, derive(Debug))]
struct S;";

    assert_eq!(lines(source), [2, 5]);
}

#[test]
// 4つ目は std::todo! のように、パスつきの呼び出し。
fn 書きかけの_todo_dbg_unimplemented_は違反する() {
    let source = "
fn a() {
    todo!();
}

fn b() -> i32 {
    dbg!(1)
}

fn c() {
    unimplemented!();
}

fn d() {
    std::todo!();
}";

    assert_eq!(lines(source), [3, 7, 11, 15]);
}

#[test]
// 行は、ブロック、fn、impl の中の fn、trait、impl の順。
fn unsafe_ブロックと_unsafe_fn_は違反する() {
    let source = "
fn a() {
    unsafe { f() }
}

unsafe fn b() {}

struct S;
impl S {
    unsafe fn c(&self) {}
}

unsafe trait T {}
unsafe impl T for S {}";

    assert_eq!(lines(source), [3, 6, 10, 13, 14]);
}

#[test]
// 本体が空のテストは、何も確かめていない。fn と impl の中と trait の中で見る。
fn 本体が空のテストは違反する() {
    let source = "
#[test]
fn 何もしない() {}

struct S;
impl S {
    #[test]
    fn メソッド() {}
}

trait T {
    #[test]
    fn 既定() {}
}";

    assert_eq!(lines(source), [3, 8, 13]);
}

#[test]
// 空でも、#[test] でない補助関数は対象外。
fn 本体のあるテストと空の補助関数は通る() {
    let source = "
#[test]
fn 確かめる() {
    assert!(true);
}

fn helper() {}";

    assert!(check(source).is_empty());
}

#[test]
// 文字列リテラルの中の #[allow] などは、木には出ないので違反にならない（fixture を文字で書ける理由）。
fn 文字列の中に書いた違反は木に出ない() {
    let source = "
fn a() -> &'static str {
    \"#[allow(dead_code)] todo!()\"
}";

    assert!(check(source).is_empty());
}

#[test]
// tests/ の中は見る。tests/data も、paint-check のもの以外は見る（ここで違反を隠せないように）。
fn testsフォルダの中も見て_ほかのクレートの_tests_data_も見る() {
    let temp = TempDir::new("paint-check-guards");
    let root = temp.path();
    fs::create_dir_all(root.join("crate/tests/data")).expect("作れる");
    fs::write(
        root.join("crate/tests/e2e.rs"),
        "#[allow(dead_code)]\nfn a() {}\n",
    )
    .expect("書ける");
    fs::write(
        root.join("crate/tests/data/mod.rs"),
        "#[allow(dead_code)]\nfn a() {}\n",
    )
    .expect("書ける");

    let found = check_guards(root).expect("読める");

    assert_eq!(found.len(), 2);
    assert!(found[0].file.ends_with("crate/tests/data/mod.rs"));
    assert!(found[1].file.ends_with("crate/tests/e2e.rs"));
}

#[test]
// paint-check 自身の見本（tests/data/guards_bad.rs）は、違反を含むが、tools を検査しても出ない。
fn paint_check_の見本置き場だけは見ない() {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/guards_bad.rs");
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");

    let source = fs::read_to_string(sample).expect("見本を読める");
    let found = check_guards(&tools).expect("tools を読める");

    assert_eq!(check(&source).len(), 1);
    assert!(
        found
            .iter()
            .all(|violation| !violation.file.contains("tests/data"))
    );
}

#[test]
// cfg_attr の中の expect も、理由が無ければ、空の理由でも違反。
fn cfg_attr_の中の_expect_も理由を見る() {
    let source = "
#[cfg_attr(test, expect(dead_code))]
fn a() {}

#[cfg_attr(test, expect(dead_code, reason = \"テストだけで使う\"))]
fn b() {}

#[cfg_attr(test, expect(dead_code, reason = \"\"))]
fn c() {}";

    assert_eq!(lines(source), [2, 8]);
}

#[test]
// syn が木にしない、マクロの引数の中も見る。
fn マクロの引数の中の書きかけも違反する() {
    let source = "
fn a() {
    println!(\"{}\", todo!());
    let v = vec![dbg!(1)];
    assert!(dbg!(1) == 1);
    let w = [unimplemented!()];
}";

    assert_eq!(lines(source), [3, 4, 5, 6]);
}

#[test]
// macro_rules! の本体の unsafe と、マクロの中の #[allow] と #![ignore]。
fn マクロの本体の_unsafe_と_allow_も違反する() {
    let source = "
macro_rules! m {
    () => {
        unsafe { f() }
    };
}

fn a() {
    wrap!(#[allow(dead_code)] fn b() {});
    wrap!(#![ignore] fn c() {});
}";

    assert_eq!(lines(source), [4, 9, 10]);
}

#[test]
// マクロの中の属性も、ふつうの属性と同じに見る。理由の無い expect は違反、理由つきは通る。
fn マクロの中の理由の無い_expect_は違反する() {
    let source = "
fn a() {
    wrap!(#[expect(dead_code)] fn b() {});
    wrap!(#[expect(dead_code, reason = \"\")] fn c() {});
    wrap!(#![expect] fn d() {});
    wrap!(#[expect(dead_code, reason = \"テストだけで使う\")] fn e() {});
}";

    assert_eq!(lines(source), [3, 4, 5]);
}

#[test]
// cfg_attr の中の allow・ignore・理由の無い expect は、マクロの中でも見つける。理由つきの expect と、ほかの属性は通る。
fn マクロの中の_cfg_attr_の中も見る() {
    let source = "
macro_rules! m {
    () => {
        #[cfg_attr(test, allow(dead_code))]
        fn a() {}
    };
}

fn b() {
    wrap!(#[cfg_attr(test, ignore)] fn c() {});
    wrap!(#[cfg_attr(test, expect(dead_code))] fn d() {});
    wrap!(#[cfg_attr(test, expect(dead_code, reason = \"テストだけで使う\"))] fn e() {});
    wrap!(#[cfg_attr(test, derive(Debug))] struct S;);
}";

    assert_eq!(lines(source), [4, 10, 11]);
}

#[test]
// 属性として読めないもの（macro_rules! の $ を含む形）は、判断できないので違反にしない。
fn マクロの中の読めない属性は違反にしない() {
    let source = "
macro_rules! m {
    ($meta:meta) => {
        #[$meta]
        fn a() {}
    };
}";

    assert!(check(source).is_empty());
}

#[test]
// #[allow($l)] は Meta として読めるが、#[ignore = $r] などは読めない。読めなくても、最初の名前で赤にする。#[derive = $r] は対象の名前ではないので通す。
fn マクロの中の読めない属性でも最初の名前が_allow_や_ignore_なら違反する() {
    let source = "
macro_rules! m {
    ($l:ident, $r:expr) => {
        #[allow($l)]
        fn a() {}

        #[ignore = $r]
        fn b() {}

        #[expect = $r]
        fn c() {}

        #[cfg_attr = $r]
        fn d() {}

        #[derive = $r]
        fn e() {}
    };
}";

    assert_eq!(lines(source), [4, 7, 10, 13]);
}

#[test]
// 文字列の中と、todo という名前の変数（todo != 1）は、違反にしない。
fn マクロの中の文字列と_todo_という名前の変数は違反しない() {
    let source = "
fn a(todo: i32) {
    println!(\"todo!() unsafe #[allow]\");
    assert!(todo != 1);
    assert!(todo == 2);
}";

    assert!(check(source).is_empty());
}

#[test]
// use std::todo as t; のような別名も、元の名前で見つける。
fn use_で_todo_などを持ち込むのも違反する() {
    let source = "
use std::todo as t;
use std::{dbg, unimplemented};
use std::fmt;";

    assert_eq!(lines(source), [2, 3, 3]);
}

#[test]
// 本物の crates/ と tools/ に、抜け道が無いことを確かめる。
fn 本物のcratesとtoolsは今は違反が0件() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    let crates = check_guards(&repo.join("crates")).expect("crates を読める");
    let tools = check_guards(&repo.join("tools")).expect("tools を読める");

    let shown: Vec<String> = crates
        .iter()
        .chain(&tools)
        .map(ToString::to_string)
        .collect();
    assert!(shown.is_empty(), "{shown:#?}");
}
