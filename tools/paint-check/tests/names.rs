use paint_check::check::Violation;
// テスト名の検査のテスト。fixture（検査される側のコード）は、文字で渡す。
use paint_check::check_test_names;
use paint_check::names::check_names;
use std::fs;
use std::path::{Path, PathBuf};

// 一時フォルダ。drop（変数が消えるとき）に、テストが途中で失敗しても中身ごと消す。
// 一時フォルダ。Drop を実装すると、変数が消えるとき（テストが途中で失敗したときも）drop が呼ばれ、中身ごと消せる。
struct TempDir(PathBuf);

impl TempDir {
    // Self は、いま実装している型（TempDir）。Self(...) で、タプル構造体を作る。
    fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!("{label}-{}", std::process::id())))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

// Drop は、値が使われなくなるとき自動で呼ばれる処理を決めるトレイト。
impl Drop for TempDir {
    fn drop(&mut self) {
        // let _ = で結果を捨てる。消せなくても、テストの結果は変えない。
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn check(source: &str) -> Vec<Violation> {
    check_names("fixture.rs", source)
        .unwrap_or_else(|error| panic!("fixture が構文として読めません: {error}"))
}

fn lines(source: &str) -> Vec<usize> {
    check(source)
        .iter()
        .map(|violation| violation.line)
        .collect()
}

#[test]
fn 日本語の名前のテストは通る() {
    let source = "
#[test]
fn 範囲の外の画素は変わらない() {}

#[test]
fn ひらがなだけ() {}

#[test]
fn カタカナ() {}

#[test]
fn 漢字() {}";

    assert!(check(source).is_empty());
}

#[test]
fn 英語の名前のテストは落ちる() {
    let source = "
#[test]
fn pixels_outside_stay_the_same() {}";

    let found = check(source);

    assert_eq!(lines(source), [3]);
    assert!(
        found[0]
            .to_string()
            .starts_with("fixture.rs:3: テストの名前に日本語がありません")
    );
    assert!(found[0].message.contains("pixels_outside_stay_the_same"));
}

#[test]
fn 日本語と英数字が混ざった名前は通る() {
    let source = "
#[test]
fn json_を読める() {}

#[test]
fn テスト2_ok() {}";

    assert!(check(source).is_empty());
}

#[test]
fn test_以外の補助関数は見ない() {
    let source = "
fn helper() {}

#[cfg(test)]
fn only_for_test() {}

#[inline]
fn english_name() {}";

    assert!(check(source).is_empty());
}

#[test]
fn パスつきの属性でも_test_で終わるなら見る() {
    let source = "
#[tokio::test]
async fn english_async() {}

#[tokio::test(flavor = \"multi_thread\")]
async fn 日本語の非同期() {}

#[cfg(test)]
fn not_a_test() {}";

    assert_eq!(lines(source), [3]);
}

#[test]
fn cfg_test_のモジュールの中のテストも見る() {
    let source = "
#[cfg(test)]
mod tests {
    #[test]
    fn english() {}

    #[test]
    fn 日本語() {}

    fn helper() {}
}";

    assert_eq!(lines(source), [5]);
}

#[test]
// temp_dir は OS の一時フォルダ。プロセス番号を付けて、ほかのテストと重ならないようにする。
// 作って、書いて、検査する。消すのは TempDir の drop が受け持つ。
fn testsフォルダの中のテストも見る() {
    let temp = TempDir::new("paint-check-names");
    let root = temp.path();
    fs::create_dir_all(root.join("crate/tests")).expect("作れる");
    fs::write(
        root.join("crate/tests/e2e.rs"),
        "#[test]\nfn english() {}\n",
    )
    .expect("書ける");

    let found = check_test_names(root).expect("読める");

    assert_eq!(found.len(), 1);
    assert!(found[0].file.ends_with("crate/tests/e2e.rs"));
}

#[test]
// impl の中のメソッドも、#[test] が付いていれば名前を見る。
fn impl_の中のテストも見る() {
    let source = "
impl S {
    #[test]
    fn english() {}

    #[test]
    fn 日本語() {}

    fn helper() {}
}";

    assert_eq!(lines(source), [4]);
}

#[test]
// trait の中の関数も同じ。
fn トレイトの中のテストも見る() {
    let source = "
trait T {
    #[test]
    fn english() {}

    #[test]
    fn 日本語() {}
}";

    assert_eq!(lines(source), [4]);
}

#[test]
// 属性の最後の名前が test で終わるもの（rstest、tokio_test）と、test_case も対象。
fn rstest_と_test_case_と_tokio_test_も見る() {
    let source = "
#[rstest]
fn english_a() {}

#[test_case(1)]
fn english_b() {}

#[tokio_test]
fn english_c() {}

#[rstest]
fn 日本語() {}

#[inline]
fn helper() {}";

    assert_eq!(lines(source), [3, 6, 9]);
}

#[test]
// ー（長音符）は、カタカナの前後に付けば日本語の名前の一部だが、それだけでは日本語に数えない。
fn 長音符だけの名前は日本語に数えない() {
    let source = "
#[test]
fn ー() {}

#[test]
fn ーー() {}

#[test]
fn アー() {}";

    assert_eq!(lines(source), [3, 6]);
}

#[test]
// 々 と ゝ ゞ は、日本語の繰り返し記号。
fn 繰り返し記号の名前は日本語に数える() {
    let source = "
#[test]
fn 々() {}

#[test]
fn ゝ() {}

#[test]
fn ゞ() {}";

    assert!(check(source).is_empty());
}

// 条件つきで付くテスト属性（cfg_attr）の中も見る。条件（最初の引数）は見ない。
#[test]
fn cfg_attrの中のtestも見る() {
    let source = "
#[cfg_attr(feature = \"x\", test)]
fn english() {}

#[cfg_attr(feature = \"x\", tokio::test)]
async fn english_async() {}

#[cfg_attr(all(), rstest)]
fn english_rstest() {}";

    assert_eq!(lines(source), [3, 6, 9]);
}

#[test]
fn 入れ子のcfg_attrの中のtestも見る() {
    let source = "
#[cfg_attr(a, cfg_attr(b, test))]
fn english() {}";

    assert_eq!(lines(source), [3]);
}

#[test]
fn cfg_attrの条件の名前がtestでもテストとは見ない() {
    let source = "
#[cfg_attr(test, derive(Debug))]
fn helper() {}

#[cfg_attr(not(test), inline)]
fn other() {}";

    assert!(check(source).is_empty());
}

#[test]
fn cfg_attrの中のtestでも日本語の名前なら通る() {
    let source = "
#[cfg_attr(feature = \"x\", test)]
fn 範囲の外の画素は変わらない() {}";

    assert!(check(source).is_empty());
}

#[test]
fn 本物のcratesとtoolsは今は違反が0件() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    let crates = check_test_names(&repo.join("crates")).expect("crates を読める");
    let tools = check_test_names(&repo.join("tools")).expect("tools を読める");

    let shown: Vec<String> = crates
        .iter()
        // chain は、2つの並びを続けて1つにする。
        .chain(&tools)
        .map(ToString::to_string)
        .collect();
    assert!(shown.is_empty(), "{shown:#?}");
}
