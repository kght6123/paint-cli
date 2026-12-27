// mod 名前; は、同じフォルダの 名前.rs を、この下のモジュールとして読み込む。
// commands は、コマンドごとの組み立て（本物のファイルや PNG の部品を usecase に渡す）。
mod commands;
mod failure;

// Parser は、引数を読む処理を作る clap の trait。
// Subcommand は、paint init のような「サブコマンド」を enum から作る clap の trait。
use clap::{Parser, Subcommand};
use failure::Failure;
// Bbox・Sampling・ViewRequest は view の引数の型。DEFAULT_MAX_SIDE は --max-side の既定値。
use paint_usecase::region::RegionAdd;
use paint_usecase::view::ViewRequest;
use paint_usecase::{Bbox, DEFAULT_MAX_SIDE, Sampling};
// PathBuf は、ファイルの場所（パス）を持つ型。String と同じで、中身の持ち主になる。借りるだけのときは &Path を使う。
use std::path::PathBuf;
// ExitCode は、プログラムの終了コードを表す型。
use std::process::ExitCode;

// derive(Parser) は、この構造体から引数を読む処理を自動で作る。
#[derive(Parser)]
// command(...) は clap への設定。name は表示するコマンド名、version は Cargo.toml の version を --version に出す。
#[command(name = "paint", version)]
// struct は、いくつかの値をまとめる型。
// （下の Cli は、引数の全体。サブコマンドを1つ必ず受け取る。付けなければ clap が引数エラー（終了コード2）にする。）
struct Cli {
    // 属性 command(subcommand) は、このフィールドがサブコマンドだという指示。
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
// サブコマンドの一覧。enum の形1つが、1つのコマンドに当たる。今は init と export と pick と view。
enum Command {
    // Export { out } の out が、書き出す PNG のパス。#[arg(long)] が無い引数は、名前なしの位置で受け取る（paint export out.png）。
    Export {
        out: PathBuf,
    },
    // Init { from: ... } のように名前つきの値を持つ。from が、--from に渡すファイルのパス。
    Init {
        // arg(long) は、--from のように「--名前」で受け取る引数にする。
        #[arg(long)]
        from: PathBuf,
    },
    // Pick は、画像の 1 画素の色を sRGB・線形・OKLab で返す。位置で受け取る引数 x,y（paint pick 3,4）。
    Pick {
        #[arg(value_parser = commands::parse_point)]
        point: (u32, u32),
    },
    Region {
        #[command(subcommand)]
        action: RegionAction,
    },
    // View は、画像の一部を切り出して拡大・縮小し、.paint/views/ に記録する。--bbox x,y,w,h と --scale は必須。
    // value_parser = 関数 は、文字を自分の関数で値にする（失敗は引数エラーになる）。default_value_t は、値で決める既定値。default_value は、文字で決める既定値（value_parser を通る）。
    View {
        #[arg(long, value_parser = commands::parse_bbox)]
        bbox: Bbox,
        #[arg(long, default_value_t = 0)]
        context_pad: u32,
        #[arg(long, default_value_t = DEFAULT_MAX_SIDE)]
        max_side: u32,
        #[arg(long, default_value = "lanczos", value_parser = commands::parse_sampling)]
        sampling: Sampling,
        #[arg(long)]
        scale: f64,
    },
}

#[derive(Subcommand)]
enum RegionAction {
    Add {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        expected_revision: Option<u64>,
        #[arg(long, allow_hyphen_values = true)]
        feather: f64,
        #[arg(long, allow_hyphen_values = true, value_parser = commands::parse_polygon)]
        polygon: commands::Polygon,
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
        // match の中に match を入れて、サブコマンドごとの処理を呼ぶ。コマンドを足すときは、ここに腕を足す。
        Ok(cli) => match cli.command {
            Command::Export { out } => commands::run_export(&out),
            Command::Init { from } => commands::run_init(&from),
            Command::Pick { point } => commands::run_pick(point.0, point.1),
            Command::Region {
                action:
                    RegionAction::Add {
                        dry_run,
                        expected_revision,
                        feather,
                        polygon,
                    },
            } => commands::run_region_add(
                &RegionAdd {
                    expected_revision,
                    feather,
                    polygon: polygon.0,
                },
                dry_run,
            ),
            Command::View {
                bbox,
                context_pad,
                max_side,
                sampling,
                scale,
            } => commands::run_view(&ViewRequest {
                bbox,
                context_pad,
                max_side,
                sampling,
                scale,
            }),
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
