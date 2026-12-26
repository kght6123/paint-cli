// paint_check は、同じパッケージの lib.rs（ライブラリ側）。パッケージ名の - は _ になる。
use paint_check::check_dir;
// env は、実行時の引数や環境変数を扱うモジュール。
use std::env;
// PathBuf は、持ち主のあるパス（ファイルの場所）の型。借りて読むだけのパスは Path。
use std::path::PathBuf;
use std::process::ExitCode;

// cargo run -p paint-check で動く。引数にフォルダを渡すとそこを検査し、無ければ crates/ を検査する。違反があれば終了コード 1。
fn main() -> ExitCode {
    // env!("...") はビルドのときに環境変数を読むマクロ。CARGO_MANIFEST_DIR はこのクレートのフォルダ（tools/paint-check）。
    // join は、パスの後ろにつなぐ。
    let default = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates");
    // args_os() は引数を順に出す。nth(1) は1番目（0番目は自分の名前）で、Option（無いかもしれない値）。
    // map_or(既定, 関数) は、値があれば関数を当て、無ければ既定を使う。PathBuf::from は関数をそのまま渡している。
    let root = env::args_os().nth(1).map_or(default, PathBuf::from);
    // canonicalize() は、.. などを解いた絶対パスにする（失敗するかもしれないので Result）。
    // and_then(クロージャ) は、成功なら次の処理へ進み、失敗ならそのまま失敗を返す。|root| 式 はクロージャ（その場で書く無名関数）。
    let result = root.canonicalize().and_then(|root| check_dir(&root));

    match result {
        // 違反が無ければ終了コード 0。
        Ok(violations) if violations.is_empty() => ExitCode::SUCCESS,
        Ok(violations) => {
            // &violations は借りて回す（あとでまた使える）。
            for violation in &violations {
                eprintln!("{violation}");
            }
            // FAILURE は終了コード 1。
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("読み込みに失敗しました: {error}");
            ExitCode::FAILURE
        }
    }
}
