// use は他のクレート（ライブラリ）の名前を使えるようにする。clap::Parser は「引数を読む」機能の trait。
// :: は「中にある」の意味。clap の中の Parser を指す。
use clap::Parser;

/// Paint CLI。今は `--version` と `--help` だけ動く。
// #[...] は属性。すぐ下の項目に付ける指示。derive(Parser) は、この構造体から引数を読む処理を自動で作る。
#[derive(Parser)]
// command(...) は clap への設定。name は表示するコマンド名、version は Cargo.toml の version を --version に出す。
#[command(name = "paint", version)]
// struct は、いくつかの値をまとめる型。{} の中身が空なので、今は受け取る引数が無い。
struct Cli {}

// fn は関数の定義。戻り値の型が無いときは「何も返さない」。main は実行の入口。
fn main() {
    // let は変数を作る。先頭の _ は「使わない変数」の印。Cli::parse() は引数を読む。
    // --version のときは、parse() が版を出してプログラムを終わらせる。
    let _cli = Cli::parse();
}
