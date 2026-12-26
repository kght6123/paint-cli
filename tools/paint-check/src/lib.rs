// mod は、同じフォルダの effect.rs を読み込む。pub が無いので、このクレートの中だけで使える。
mod effect;

// pub mod は、外（tests/ や main.rs）からも使えるモジュール。
pub mod check;
// guards は、抜け道（allow・ignore・todo! など）の検査。
pub mod guards;
pub mod names;
// pr は、PR の差分（git diff）を見る検査。
pub mod pr;

// { } で、同じ場所から2つの名前をまとめて読む。
use check::{Violation, check_source};
// fs はファイルを読み書きするモジュール。
use std::fs;
// io は入出力のモジュール。io::Result<T> は、失敗が io のエラーの Result。
use std::io;
use std::path::{Path, PathBuf};

// type は、型に別の名前を付ける。fn(&str, &str) -> ... は「関数の型」。
// 順番の検査（check_source）とテスト名の検査（check_names）を、同じ scan に渡すために使う。
type SourceCheck = fn(&str, &str) -> Result<Vec<Violation>, syn::Error>;

// /// は次の項目の説明（ドキュメントコメント）。# Errors は「どんなとき Err を返すか」を書く見出し（clippy が求める）。
/// # Errors
/// ディレクトリやファイルを読めなかったときに返す。
// &Path は借りたパス。Vec<Violation> は、違反を並べた伸びる配列。
pub fn check_dir(root: &Path) -> io::Result<Vec<Violation>> {
    // false は、tests/ の中を見ない（テストは宣言の順番の対象外）。
    scan(root, false, check_source)
}

/// # Errors
/// ディレクトリやファイルを読めなかったときに返す。
// 抜け道の検査。tests/ の中も見る（テストの中の抜け道も止める）。tools/paint-check/tests/data（検査自身の見本）だけは、scan の中で飛ばす。
pub fn check_guards(root: &Path) -> io::Result<Vec<Violation>> {
    scan(root, true, guards::check_guards)
}

/// # Errors
/// ディレクトリやファイルを読めなかったときに返す。
pub fn check_test_names(root: &Path) -> io::Result<Vec<Violation>> {
    // true は、tests/ の中も見る。テスト名の検査は、tests/ のテストも対象。
    scan(root, true, names::check_names)
}

// どちらの検査も、フォルダをたどって .rs を読むところは同じ。何を検査するかだけを check で受け取る。
fn scan(root: &Path, with_tests: bool, check: SourceCheck) -> io::Result<Vec<Violation>> {
    // parent() は1つ上のフォルダで、Option。unwrap_or(既定) は、値があればそれ、無ければ既定。（unwrap と違い、止まらない）
    // 表示するパスを crates/... の形にするために使う。
    let base = root.parent().unwrap_or(root);
    // let mut は、あとで中身を変えられる変数。
    let mut violations = Vec::new();

    // ? は、Err ならその場で関数を抜けて、そのエラーを返す。Ok なら中の値を取り出す。
    // 見本置き場の場所（絶対パス）。canonicalize() は、.. や記号リンクを解いた絶対パスにする。ok() は Err を None にして捨てる。
    let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .canonicalize()
        .ok();

    for path in rust_files(root, with_tests, sample.as_deref())? {
        let source = fs::read_to_string(&path)?;
        // strip_prefix は、先頭の部分を取り除く。crates/... の形で表示するため。取り除けなければ、そのままのパス。
        let relative = path.strip_prefix(base).unwrap_or(&path);
        let shown = relative.display().to_string();
        // check は、読めれば Ok(違反の並び)、構文として読めなければ Err を返す。
        match check(&shown, &source) {
            // extend は、別の並びの中身を全部足す。
            Ok(found) => violations.extend(found),
            // 読めないファイルも、違反の1つとして出す。Violation { 名前: 値, ... } は、構造体を作る書き方。
            Err(error) => violations.push(Violation {
                file: shown,
                line: error.span().start().line,
                message: format!("読めませんでした: {error}"),
            }),
        }
    }

    Ok(violations)
}

// フォルダの下の .rs ファイルを全部集める。自分自身を呼ぶ（再帰）ので、深い場所まで届く。
fn rust_files(dir: &Path, with_tests: bool, sample: Option<&Path>) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();

    // read_dir は、フォルダの中身を1つずつ出す。
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        // && は「かつ」。is_none_or(条件) は、値が無いか、あれば条件を満たすか。target（ビルドの置き場）は飛ばす。
        // target は飛ばす。tests/ は、with_tests が false のときだけ飛ばす。
        if path.is_dir()
            && !is_sample(&path, sample)
            && path
                .file_name()
                .is_none_or(|name| name != "target" && (with_tests || name != "tests"))
        {
            files.extend(rust_files(&path, with_tests, sample)?);
        // is_some_and(条件) は、値があって、かつ条件を満たすか。
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    // sort は並べ替え。出力の順番を毎回同じにする。
    files.sort();

    Ok(files)
}

// このフォルダが、見本置き場そのものか。同じ名前の tests/data が別のクレートにあっても、場所が違えば false。
// is_ok_and(条件) は、Ok で、かつ中身が条件を満たすか。
fn is_sample(path: &Path, sample: Option<&Path>) -> bool {
    sample.is_some_and(|sample| path.canonicalize().is_ok_and(|real| real == sample))
}
