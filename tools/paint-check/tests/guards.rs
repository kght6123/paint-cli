use paint_check::check::Violation;
use paint_check::check_guards;
use paint_check::guards::check_guards as check_source;
use std::fs;
use std::path::{Path, PathBuf};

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

fn check(source: &str) -> Vec<Violation> {
    check_source("fixture.rs", source)
        .unwrap_or_else(|error| panic!("fixture が構文として読めません: {error}"))
}

fn lines(source: &str) -> Vec<usize> {
    check(source)
        .iter()
        .map(|violation| violation.line)
        .collect()
}

#[test]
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
fn クレート全体の_allow_も違反する() {
    let source = "#![allow(dead_code)]\nfn a() {}";

    assert_eq!(lines(source), [1]);
}

#[test]
fn 理由つきの_expect_は通る() {
    let source = "
#[expect(clippy::too_many_lines, reason = \"長いが分けると読みにくい\")]
fn a() {}";

    assert!(check(source).is_empty());
}

#[test]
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
fn 文字列の中に書いた違反は木に出ない() {
    let source = "
fn a() -> &'static str {
    \"#[allow(dead_code)] todo!()\"
}";

    assert!(check(source).is_empty());
}

#[test]
fn testsフォルダの中も見て_tests_data_は見ない() {
    let temp = TempDir::new("paint-check-guards");
    let root = temp.path();
    fs::create_dir_all(root.join("crate/tests/data")).expect("作れる");
    fs::write(
        root.join("crate/tests/e2e.rs"),
        "#[allow(dead_code)]\nfn a() {}\n",
    )
    .expect("書ける");
    fs::write(
        root.join("crate/tests/data/sample.rs"),
        "#[allow(dead_code)]\nfn a() {}\n",
    )
    .expect("書ける");

    let found = check_guards(root).expect("読める");

    assert_eq!(found.len(), 1);
    assert!(found[0].file.ends_with("crate/tests/e2e.rs"));
}

#[test]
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
