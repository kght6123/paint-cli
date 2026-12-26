// mod 名前; は、同じフォルダの 名前.rs を、この下のモジュールとして読み込む。
mod commands;
mod failure;

// Parser は、引数を読む処理を作る clap の trait。
use clap::{Parser, Subcommand};
use failure::Failure;
// ExitCode は、プログラムの終了コードを表す型。
use std::path::PathBuf;
use std::process::ExitCode;

// derive(Parser) は、この構造体から引数を読む処理を自動で作る。
#[derive(Parser)]
// command(...) は clap への設定。name は表示するコマンド名、version は Cargo.toml の version を --version に出す。
#[command(name = "paint", version)]
// struct は、いくつかの値をまとめる型。{} の中身が空なので、今は受け取る引数が無い。
// （--dry-run などの引数は、使うコマンドができるときに足す。今足すと「使われていない」警告になる）
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Init {
        #[arg(long)]
        from: PathBuf,
    },
}

// main は実行の入口。-> ExitCode で終了コードを返す。
fn main() -> ExitCode {
    // 処理は run に分けて、main は結果を見て終了コードにするだけにする。
    let result = run();

    match result {
        // Result は Ok(値)（成功）か Err(エラー)（失敗）。() は「値なし」。成功は終了コード 0。
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            // { } の中の最後の式が、その { } の値になる。ここでは code を返す。
            let json = failure.to_json();
            let code = ExitCode::from(failure.exit_code());
            // eprintln! は標準エラー出力に1行出す。{json} は変数 json をそのまま埋める。標準出力には出さない。
            eprintln!("{json}");
            code
        }
    }
}

// Result<成功の型, 失敗の型>。成功しても返す値は無いので ()。
fn run() -> Result<(), Failure> {
    // try_parse() は、引数を読んで Result を返す（parse() だと、失敗したときに clap が直接終わらせてしまう）。
    let parsed = Cli::try_parse();

    match parsed {
        // _cli の先頭の _ は「使わない変数」の印。
        Ok(cli) => match cli.command {
            Command::Init { from } => commands::run_init(&from),
        },
        // if のついた腕（ガード）は、形が合って、さらに条件も true のときだけ選ばれる。
        // use_stderr() は、エラーなら true、--help や --version のような正常な表示なら false。
        // 引数のまちがいは Failure::Usage にして、終了コード 2 の JSON にする。
        Err(error) if error.use_stderr() => Err(Failure::Usage(
            error.render().to_string().trim_end().to_string(),
        )),
        // exit() は clap が表示して終了コード 0 で終わらせる。戻らない関数（型は !）なので、どの型にも合う。
        Err(error) => error.exit(),
    }
}
