// paint_check は、同じパッケージの lib.rs（ライブラリ側）。パッケージ名の - は _ になる。
use paint_check::check::Violation;
use paint_check::pr::check_pr;
use paint_check::{check_dir, check_guards, check_test_names};
// env は、実行時の引数や環境変数を扱うモジュール。
use std::env;
// io は入出力のモジュール。io::Error は入出力の失敗を表す型。
use std::io;
// PathBuf は、持ち主のあるパス（ファイルの場所）の型。借りて読むだけのパスは Path。
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// cargo run -p paint-check で動く。引数なしなら、宣言の順番・テスト名・抜け道の3つの検査をすべて流す。
// 引数 order なら順番だけ、names ならテスト名だけ、guards なら抜け道だけ。違反があれば終了コード 1。
// 引数 pr --base <ref> は、PR の差分の検査（引数なしの全体実行には入れない）。
fn main() -> ExitCode {
    // args() は引数を順に出す。nth(1) は1番目（0番目は自分の名前）で、Option（無いかもしれない値）。
    let mode = env::args().nth(1);
    // skip(2) は、先頭の2つ（自分の名前と mode）を飛ばす。残りがあれば、余分な引数。
    let extra: Vec<String> = env::args().skip(2).collect();
    // env!("...") はビルドのときに環境変数を読むマクロ。CARGO_MANIFEST_DIR はこのクレートのフォルダ（tools/paint-check）。
    // join は、パスの後ろにつなぐ。ここは、リポジトリの一番上になる。
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    if mode.as_deref() == Some("pr") {
        return run_pr();
    }
    // as_deref() は、Option<String> を Option<&str>（借りた文字）にする。
    // パターンの中の | は「どちらか」。None（引数なし）か、order か names か guards なら検査を流す。
    // 条件つきの枝（ガード）。order か names か guards のあとに余分な引数があれば、検査を流さず失敗にする。
    let result = match mode.as_deref() {
        // extra.join(" ") は、余分な引数を空白でつないで1つの文にする。
        None | Some("order" | "names" | "guards") if !extra.is_empty() => {
            Err(io::Error::other(format!(
                "使い方: paint-check [order|names|guards]（余分な引数: {}）",
                extra.join(" ")
            )))
        }
        None | Some("order" | "names" | "guards") => run(mode.as_deref(), &repo),
        // io::Error::other(文) は、自分で決めた文を持つ io のエラーを作る。知らない引数は、ここで失敗にする。
        Some(other) => Err(io::Error::other(format!(
            "使い方: paint-check [order|names|guards|pr]（知らない引数: {other}）"
        ))),
    };
    // 結果を、画面に出す文の並びにそろえる。Ok なら違反を1件1行、Err なら失敗を1行。
    // violations.iter().map(ToString::to_string).collect() は、1つずつ取り出して（iter）、文に変えて（map）、Vec に集める（collect）。
    // vec![...] は、Vec を作るマクロ。
    let report: Vec<String> = match result {
        Ok(violations) => violations.iter().map(ToString::to_string).collect(),
        Err(error) => vec![format!("実行に失敗しました: {error}")],
    };

    // &report は借りて回す（あとでまた使える）。eprintln! は標準エラー出力に1行出す。{line} は変数 line をそのまま埋める。
    for line in &report {
        eprintln!("{line}");
    }

    // 出す行が無ければ違反なし（終了コード 0）、あれば終了コード 1。if は式で、値を返せる。
    if report.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

// mode に合わせて検査を流す。順番の検査は crates/ だけ（tools/ は対象外）。
// テスト名と抜け道の検査は crates/ と tools/ の両方で、tests/ の中も見る。
fn run(mode: Option<&str>, repo: &Path) -> io::Result<Vec<Violation>> {
    // canonicalize() は、.. などを解いた絶対パスにする（失敗するかもしれないので Result）。? は、Err ならその場で関数を抜けて、そのエラーを返す。
    let crates = repo.join("crates").canonicalize()?;
    let tools = repo.join("tools").canonicalize()?;
    let mut found = Vec::new();

    // mode が None なら、3つとも流す。Some(名前) なら、その検査だけ。
    // is_none_or(条件) は、値が無いか、あれば条件を満たすか。|m| m == "order" は closure（その場で書く名前の無い関数）。
    // extend は、別の並びの中身を全部足す。
    if mode.is_none_or(|m| m == "order") {
        found.extend(check_dir(&crates)?);
    }
    if mode.is_none_or(|m| m == "names") {
        found.extend(check_test_names(&crates)?);
        found.extend(check_test_names(&tools)?);
    }
    if mode.is_none_or(|m| m == "guards") {
        found.extend(check_guards(&crates)?);
        found.extend(check_guards(&tools)?);
    }

    Ok(found)
}

// pr の検査を流す。cargo run -p paint-check -- pr --base <ref>。引数なしの全体実行には入れない（CI の PR でだけ流す）。
// 人が付けたラベルは、環境変数 PAINT_PR_LABELS にカンマ区切りで渡す。
// 赤になるものは説明と付けるラベル名を標準エラーに、ラベルで通したものは標準出力に出す。
fn run_pr() -> ExitCode {
    // skip(2) は、先頭の2つ（自分の名前と pr）を飛ばす。
    let args: Vec<String> = env::args().skip(2).collect();
    // split(',') はカンマで区切る。filter は条件に合うものだけ残す。ここでは、空のラベルを除く。
    let labels: Vec<String> = env::var("PAINT_PR_LABELS")
        .unwrap_or_default()
        .split(',')
        .map(|label| label.trim().to_string())
        .filter(|label| !label.is_empty())
        .collect();
    // as_slice() は Vec を [T]（並びの借り）として見る。[flag, base] は、ちょうど2つの並びのパターン。if flag == ... は、条件が合うときだけその枝に入る（ガード）。
    let base = match args.as_slice() {
        [flag, base] if flag == "--base" && !base.starts_with('-') => base,
        _ => {
            eprintln!("使い方: paint-check pr --base <git の ref>");
            return ExitCode::FAILURE;
        }
    };

    // Ok なら、ラベルで通したものと、赤のものを出す。Err（git を動かせないなど）は、失敗として出す。
    let Ok(repo) = env::current_dir() else {
        eprintln!("実行に失敗しました: いまのフォルダを取れません");
        return ExitCode::FAILURE;
    };

    match check_pr(&repo, base, &labels) {
        Ok(report) => {
            for finding in &report.labeled {
                // println! は標準出力に1行出す。
                println!("ラベル {} で通しました: {}", finding.label, finding.message);
            }
            for finding in &report.failed {
                eprintln!("{}（付けるラベル: {}）", finding.message, finding.label);
            }
            if report.failed.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("実行に失敗しました: {error}");
            ExitCode::FAILURE
        }
    }
}
