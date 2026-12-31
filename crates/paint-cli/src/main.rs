// mod 名前; は、同じフォルダの 名前.rs を、この下のモジュールとして読み込む。
// commands は、コマンドごとの組み立て（本物のファイルや PNG の部品を usecase に渡す）。
// apply_command は、apply の組み立て（commands.rs が大きいので別にした）。
mod apply_command;
// bbox_warning は、view の --bbox を切り詰めたときの警告の出し方（bbox_warning.rs）。
mod bbox_warning;
// color_warning は、sRGB と確認できない入力画像への警告の出し方（color_warning.rs）。
mod color_warning;
mod commands;
mod failure;
// serve_command は、paint serve の組み立て（serve_command.rs）。
mod serve_command;

// Parser は、引数を読む処理を作る clap の trait。
// Subcommand は、paint init のような「サブコマンド」を enum から作る clap の trait。
use apply_command::ApplyCommand;
use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};
use failure::Failure;
// RegionAdd は、region add のユースケースへ渡す頼み方の型。
// Rgba は、色（赤・緑・青・透明度の 4 バイト）。--color を読んだ結果の型。
use paint_usecase::Rgba;
// CheckpointRequest は、checkpoint のユースケースへ渡す頼み方の型。
use paint_usecase::checkpoint::CheckpointRequest;
// CloneRequest は、clone のユースケースへ渡す頼み方の型。
// use は、他のファイルの名前を使えるようにする（説明済み）。
use paint_usecase::clone::CloneRequest;
// Fill は、fill のユースケースへ渡す頼み方の型。
use paint_usecase::fill::Fill;
use paint_usecase::filter::{Filter, FilterName, Scope};
// Gradient は、gradient のユースケースへ渡す頼み方の型。Shape は、色の位置の決め方。
// （Shape は、下の paint_usecase::{...} の行で取り込んでいる。）
use paint_usecase::gradient::Gradient;
// PatchSelf は、patch --from self のユースケースへ渡す頼み方の型。
use paint_usecase::patch::PatchSelf;
use paint_usecase::region::RegionAdd;
// Stroke は、stroke のユースケースへ渡す頼み方の型。
use paint_usecase::stroke::Stroke;
// RollbackRequest は、rollback のユースケースへ渡す頼み方の型。
use paint_usecase::rollback::RollbackRequest;
// Smudge は、smudge のユースケースへ渡す頼み方の型。
use paint_usecase::smudge::Smudge;
// Bbox・Sampling・ViewRequest は view の引数の型。DEFAULT_MAX_SIDE は --max-side の既定値。
use paint_usecase::diff::DiffRequest;
use paint_usecase::view::ViewRequest;
// Config は、paint serve の起動の設定（許可する Host とポート）。parse_allow_host は、--allow-host の値の確かめ。
// paint-cli は paint-web に依存してよい（依存の向き: cli → web）。parse_allow_host は、--allow-host の値を確かめる関数で、clap の value_parser に渡す。
use paint_web::guard::parse_allow_host;
use paint_web::server::Config;
// Place は、貼る長方形（--place を読んだ結果の型）。
// { } の中に Shape を足した。paint-cli は paint-domain に直接つながらないので、usecase が再公開した名前を使う。
// Flip は、裏返しの向きの enum（paint-usecase から）。clap 用の FlipArg から、これに直す。
use paint_usecase::{Bbox, DEFAULT_MAX_SIDE, Flip, Place, Sampling, Shape};
// PathBuf は、ファイルの場所（パス）を持つ型。String と同じで、中身の持ち主になる。借りるだけのときは &Path を使う。
use std::path::PathBuf;
// ExitCode は、プログラムの終了コードを表す型。
use std::process::ExitCode;

// derive(Parser) は、この構造体から引数を読む処理を自動で作る。
#[derive(Parser)]
// command(...) は clap への設定。name は表示するコマンド名、version は Cargo.toml の version を --version に出す。
#[command(name = "paint", version)]
/// エージェント向けのレタッチ CLI。絵の一部を見て（view）、範囲を作り（region）、塗る・写す・線を引くなどの直しを重ねる
///
/// コマンドごとの使い方は paint <コマンド> --help で見られる。
// struct は、いくつかの値をまとめる型。
// （下の Cli は、引数の全体。サブコマンドを1つ必ず受け取る。付けなければ clap が引数エラー（終了コード2）にする。）
struct Cli {
    // 属性 command(subcommand) は、このフィールドがサブコマンドだという指示。
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
// サブコマンドの一覧。enum の形1つが、1つのコマンドに当たる。init・export・pick・view・region・fill・patch・checkpoint・rollback・apply がある。
enum Command {
    // Apply は、NDJSON に書いた操作をまとめて実行する。
    /// NDJSON に書いた操作をまとめて実行する（全部成功か、全部なし）
    ///
    /// ファイルの 1 行が 1 つの操作。ログ（log.ndjson）を --blobs 付きで渡すと、空のフォルダで絵を再生できる。
    Apply(ApplyArgs),
    // Checkpoint は、いまの状態を新しい id（cp-0001 の形）で残す。引数は CheckpointArgs にまとめる。
    /// いまの絵に、チェックポイント（戻れる印）を付ける
    ///
    /// 新しい id（cp-0001 の形）を返す。rollback で、その時点の絵へ戻せる。
    Checkpoint(CheckpointArgs),
    // Clone は、範囲に、絵の別の場所を回したり裏返したりして写す。--region r1 --source x,y --dest x,y [--rotate 度] [--flip horizontal|vertical]。
    // Clone(CloneArgs) は、値を 1 つ持つ形（Gradient と同じ）。形の名前の Clone は、derive(Clone) の機能の Clone とは別のもの。
    /// 範囲に、絵の別の場所を回したり裏返したりして写す（コピースタンプ）
    ///
    /// --source の点が --dest の点に重なるように写す。先に裏返し、次に回す。写す元は、この操作の前の絵。
    Clone(CloneArgs),
    // Export { out } の out が、書き出す PNG のパス。#[arg(long)] が無い引数は、名前なしの位置で受け取る（paint export out.png）。
    /// いまの絵を sRGB 8bit の PNG に書き出す
    ///
    /// 出力先のフォルダは先に作っておく。.paint の中には書けない。
    Export {
        /// 書き出す PNG のパス。例 out.png
        #[arg(value_name = "出力の PNG")]
        out: PathBuf,
    },
    // Fill は、範囲を単色で塗って、新しい画像にする。--region r1 --color '#rrggbb' か '#rrggbbaa'。
    /// 範囲を単色で塗る
    ///
    /// 範囲のふちのぼかしに合わせて、色が混ざる。
    Fill {
        /// 塗る色。#rrggbb（不透明）か #rrggbbaa（aa が透明度）。16 進で、大文字でも小文字でもよい。例 #ff8800
        #[arg(long, value_name = "#rrggbb", value_parser = commands::parse_rgba)]
        // value_parser に自分の関数 parse_rgba を渡して、文字を色にする。失敗は引数エラー（終了コード2）。
        color: Rgba,
        /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
        #[arg(long)]
        dry_run: bool,
        /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
        #[arg(long, value_name = "版")]
        expected_revision: Option<u64>,
        /// 塗る範囲の id。region add が返す。例 r1
        #[arg(long, value_name = "範囲の id")]
        // String は、持ち主のある文字。r1 のような範囲の id。
        region: String,
    },
    /// 決まった仕上げをかける（いまは hdr だけ）
    ///
    /// 調整とフィルターは、レイヤーにせず、ほかと同じ 1 回ごとの操作になる。値を変えたいときは、チェックポイントに戻してかけ直す。消す・写す・線を引くなどの直しを先に済ませ、仕上げは最後にかける。
    Filter {
        #[command(subcommand)]
        action: FilterAction,
    },
    // Gradient は、範囲を、移り変わる色で塗って、新しい画像にする。--region r1 --colors "#rrggbb #rrggbb" --start x,y --end x,y [--shape linear|radial]。
    // Gradient(GradientArgs) は、値を 1 つ持つ形。引数が多いので、struct（GradientArgs）にまとめた（Stroke と同じ）。
    /// 範囲を、移り変わる色で塗る（ぼかし塗り）
    ///
    /// --start から --end までに、色を等間隔で並べる。linear は向きに沿って、radial は --start を中心にして変わる。
    Gradient(GradientArgs),
    // Init { from: ... } のように名前つきの値を持つ。from が、--from に渡すファイルのパス。
    /// PNG か JPEG の絵から、プロジェクト（.paint）を作る
    ///
    /// EXIF の向きを反映して、画素を確定する。sRGB と確認できない画像には警告を出す（色は変換しない）。
    Init {
        /// もとにする画像のパス（PNG か JPEG）。例 in.png
        // arg(long) は、--from のように「--名前」で受け取る引数にする。
        #[arg(long, value_name = "画像のパス")]
        from: PathBuf,
    },
    // Patch は、範囲の窓に、ほかの画素を重ねる。引数が多いので、PatchArgs にまとめる。
    /// 範囲に、ほかの画素を重ねる（絵の別の場所、または外の PNG）
    ///
    /// --from self は、絵の別の場所（--offset だけずらした所）から写す。--from external は、外の PNG（--path）を --place の四角に拡大・縮小して貼る。
    Patch(PatchArgs),
    // Pick は、画像の 1 画素の色を sRGB・線形・OKLab で返す。位置で受け取る引数 x,y（paint pick 3,4）。
    /// 1 画素の色を、sRGB・リニア・OKLab で返す
    ///
    /// 座標は、絵の左上が 0,0。
    Pick {
        /// 調べる画素の位置 x,y。0 以上の整数で、左上が 0,0。--view を付けたときは、view の画像の座標で、絵の座標に直して切り下げる。例 3,4
        #[arg(value_name = "x,y", value_parser = commands::parse_point)]
        point: (u32, u32),
        /// view の記録の id（paint view が返す viewport_id）。付けると、座標を view の画像の座標として書き、絵の座標に直す（太さ・ぼかし・σ は直さない）。省くと座標は絵の座標。例 vp-0003
        #[arg(long, value_name = "view の id")]
        view: Option<String>,
    },
    // Diff は、2 つのチェックポイントを比べて、結果の JSON と、見比べる画像（.paint/diffs/ に保存）を返す。読むだけ。
    /// 2 つのチェックポイントを比べる（結果の JSON と、見比べる画像）
    ///
    /// 絵は変えない。画像（before・after・absdiff・bbox）は .paint/diffs/ に書き、JSON にそのパスを入れる。
    Diff {
        /// 比べる元のチェックポイントの id。例 cp-0001
        #[arg(long, value_name = "チェックポイントの id")]
        from: String,
        /// 比べる先のチェックポイントの id。例 cp-0002
        #[arg(long, value_name = "チェックポイントの id")]
        to: String,
    },
    // Serve は、閲覧専用の Web プレビューを 127.0.0.1 で起動する。--host は無い（127.0.0.1 固定）。
    /// 閲覧専用の Web プレビューを起動する（127.0.0.1 だけ）
    ///
    /// 絵は変えない。画面は paint のバイナリに入っている。
    Serve(ServeArgs),
    // Region は範囲の操作。いまは add だけ（サブコマンドの中のサブコマンド）。
    /// 範囲（ぼかし付きのマスク）を扱う
    ///
    /// いまは add だけ。範囲は塗る・写す・貼るコマンドの --region で使う。
    Region {
        // この項目の値を、サブコマンドとして読む指定。
        #[command(subcommand)]
        action: RegionAction,
    },
    // Rollback は、指定したチェックポイントの状態へ戻して、戻した状態を新しい id で残す。引数は RollbackArgs にまとめる。
    /// 指定したチェックポイントの絵へ戻す
    ///
    /// 履歴は消さず、戻した状態を新しいチェックポイントの id で残す。
    Rollback(RollbackArgs),
    // Smudge は、線に沿って色を引きのばす（指先ツール）。--points "x,y x,y ..." --width w --strength s。
    /// 線に沿って色を引きのばす（指先ツール）
    ///
    /// --points の順に 1 回だけなでる。塗りの中の色の段差をなじませるのに使う。--region を付けると、範囲の中だけをなでる（範囲の外の色は拾わない）。
    Smudge(SmudgeArgs),
    // Stroke は、太さの変わるなめらかな線を引いて、新しい画像にする。--points "x,y x,y ..." --width w1,w2,... --color '#rrggbb' --feather σ（必須）。
    // Stroke(StrokeArgs) は、値を 1 つ持つ形（Rollback と同じ）。引数は StrokeArgs にまとめる。
    /// 太さの変わるなめらかな線を引く
    ///
    /// --points の点を全部通る曲線を、--width の太さで引く。--region を付けると、範囲の中だけに引く（範囲のぼかしの所は薄くなる）。
    Stroke(StrokeArgs),
    // View は、画像の一部を切り出して拡大・縮小し、.paint/views/ に記録する。--bbox x,y,w,h と --scale は必須。
    // value_parser = 関数 は、文字を自分の関数で値にする（失敗は引数エラーになる）。default_value_t は、値で決める既定値。default_value は、文字で決める既定値（value_parser を通る）。
    /// 絵の一部を切り出して拡大・縮小し、見る画像を作る
    ///
    /// 絵は変えない。画像は .paint/views/ に、vp-0001 の形の id で記録する。--bbox が絵の右か下にはみ出したら、絵の中に切り詰めて続け、標準エラーに警告を 1 行出す。
    View {
        /// 切り出す四角 <x,y,幅,高さ>。左上の x,左上の y,幅,高さ（px）で、右下の点ではない。0 以上の整数。例 100,50,200,150
        #[arg(long, value_name = "x,y,幅,高さ", value_parser = commands::parse_bbox)]
        bbox: Bbox,
        /// bbox の 4 辺に足す余白（px）。絵の外には出ない。省くと 0
        #[arg(long, value_name = "px", default_value_t = 0)]
        context_pad: u32,
        /// 出力の長い辺の上限（px）。1〜8192。省くと 1092
        #[arg(long, value_name = "px", default_value_t = DEFAULT_MAX_SIDE)]
        max_side: u32,
        /// 拡大・縮小のやり方。lanczos（なめらか）か nearest（画素をそのまま写す）。省くと lanczos
        #[arg(long, value_name = "lanczos|nearest", default_value = "lanczos", value_parser = commands::parse_sampling)]
        sampling: Sampling,
        /// 倍率。0 より大きい数。長い辺が --max-side を超えるときは、収まる倍率になる。例 2
        #[arg(long, value_name = "倍率")]
        scale: f64,
    },
}

#[derive(Args)]
// file は名前なしの位置で受け取る（paint apply ops.ndjson）。
struct ApplyArgs {
    /// 元のプロジェクトの blobs フォルダ。付けると、file を再生するログとして読み、必要な画像をここから（ハッシュを確かめて）写す。省くと、file は操作の列として実行する。例 元/.paint/blobs
    #[arg(long, value_name = "blobs のフォルダ")]
    // --blobs があると、file を再生するログとして読む。
    blobs: Option<PathBuf>,
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    #[arg(long)]
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// 操作を 1 行に 1 つ書いた NDJSON のパス（--blobs を付けたときは log.ndjson）。例 ops.ndjson
    #[arg(value_name = "NDJSON のファイル")]
    file: PathBuf,
}

// checkpoint の引数。名前は、位置で受け取る（paint checkpoint 下書き。付けなくてもよい）。
#[derive(Args)]
struct CheckpointArgs {
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    #[arg(long)]
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// チェックポイントの名前。100 文字まで。省くと名前なし。例 下書き
    #[arg(value_name = "名前")]
    // Option<String> は、付けなければ None。
    name: Option<String>,
}

// serve の引数。--host は無い（127.0.0.1 固定）。--allow-host は何回でも付けられ、値は parse_allow_host で確かめる（失敗は引数エラー、終了コード2）。
#[derive(Args)]
struct ServeArgs {
    /// 追加で許す Host。何回でも付けられる。省くと 127.0.0.1 と localhost だけ。例 example.test:8787
    #[arg(long, value_name = "ホスト[:ポート]", value_parser = parse_allow_host)]
    // Vec<String> の引数は、--allow-host を何回付けてもよく、付けた値が全部入る（付けなければ空）。value_parser に自分の関数を渡して、1 つずつ確かめる。
    allow_host: Vec<String>,
    /// 待ち受けるポート。0〜65535 で、0 なら OS が空いているポートを選ぶ。省くと 8787
    // 0 なら、OS が空いているポートを選ぶ。
    // u16 は 0〜65535 の整数。範囲の外（70000 など）は clap が引数エラー（終了コード2）にする。default_value_t は、値で決める既定値。
    #[arg(long, value_name = "ポート", default_value_t = 8787)]
    port: u16,
}

// stroke の引数。--points と --width は、- で始まる値（負の座標・太さ）も値として受け取り、範囲の確かめはユースケースがする（終了コード2）。
#[derive(Args)]
// derive(Args) は、フィールドをコマンドラインの引数にする（clap）。ServeArgs と同じ形。
struct StrokeArgs {
    /// 線の色。#rrggbb（不透明）か #rrggbbaa（aa が透明度）。半透明でも、線が自分と重なる所は濃くならない。例 #ff8800
    // フィールド名 color が --color になる（long）。value_parser = 関数 で、#rrggbb の文を Rgba にする。
    #[arg(long, value_name = "#rrggbb", value_parser = commands::parse_rgba)]
    color: Rgba,
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    // bool は、付ければ true になる旗。dry_run は --dry-run という名前になる（_ は - に変わる）。
    #[arg(long)]
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    // Option は、付けなければ None。
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// 線のふちのぼかし（ガウスの σ、px）。0〜1000 で、必須。ふつうの線は 0
    // allow_hyphen_values は、-1 のように - で始まる値も値として受け取る指定。feather は必須（Option ではない）。
    #[arg(long, value_name = "σ", allow_hyphen_values = true)]
    feather: f64,
    /// 線が通る点。空白で区切った x,y を 1 つ以上（絵の座標。--view を付けたときは view の画像の座標）。1 つなら丸い点になる。例 "10,10 50,40 90,10"
    // Vec を直接受けると複数回渡す引数になるので、包んだ Polygon にして、1 つの値を自分の関数で読む。
    #[arg(long, value_name = "x,y x,y ...", allow_hyphen_values = true, value_parser = commands::parse_polygon)]
    points: commands::Polygon,
    /// 線を引く範囲の id。region add が返す。付けると、線の濃さに範囲の濃さ（範囲の中は 1、ぼかしの所は薄く、外は 0）を掛け、範囲の外は変えない。線が範囲に全く重ならなければ終了コード 2、無い範囲は 3。省くと範囲を使わず、画像のどこにでも引く。例 r1
    #[arg(long, value_name = "範囲の id")]
    region: Option<String>,
    /// view の記録の id（paint view が返す viewport_id）。付けると、座標を view の画像の座標として書き、絵の座標に直す（太さ・ぼかし・σ は直さない）。省くと座標は絵の座標。例 vp-0003
    #[arg(long, value_name = "view の id")]
    view: Option<String>,
    /// 線の太さ（直径、px）。カンマで区切って 1〜1000 個、各 0〜1000（全部 0 は不可）。線の長さを等分した位置に順に当て、間は直線でつなぐ。例 2,8,2
    // 太さも同じ。フィールド名は width で、--width になる（Widths に包む）。
    #[arg(long, value_name = "w1,w2,...", allow_hyphen_values = true, value_parser = commands::parse_widths)]
    width: commands::Widths,
}

// smudge の引数。--points と --width と --strength の確かめ（個数・範囲・NaN・計算の量・画像と重なる）は、ユースケースがする（終了コード2）。- で始まる値も受け取る。
#[derive(Args)]
// struct は、いくつかの値をまとめる型。clap が、この struct の項目を --名前 の引数として読む（StrokeArgs と同じ形）。項目は名前順に並べる。
struct SmudgeArgs {
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    // bool は、付ければ true になる旗。dry_run は --dry-run という名前になる（_ は - に変わる。説明済み）。
    #[arg(long)]
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    // Option<u64> は、付けなければ None（説明済み）。
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// なでる線が通る点。空白で区切った x,y を 2 つ以上（絵の座標。--view を付けたときは view の画像の座標）。書いた順に 1 回だけなでる。例 "10,10 50,40 90,10"
    // allow_hyphen_values は、-1 のように - で始まる値も受け取る指定（説明済み）。value_parser = 関数 で、"x,y x,y" の文を Polygon にする（説明済み。Polygon は点の並びを包んだ型）。
    #[arg(long, value_name = "x,y x,y ...", allow_hyphen_values = true, value_parser = commands::parse_polygon)]
    points: commands::Polygon,
    /// なでる範囲の id。region add が返す。付けると、範囲の外の色は拾わず、できあがりを元の絵から範囲の濃さだけ近づける（範囲の外は変えない）。筆が範囲に全く重ならなければ終了コード 2、無い範囲は 3。省くと範囲を使わない。例 r1
    #[arg(long, value_name = "範囲の id")]
    region: Option<String>,
    /// 色を運ぶ強さ。0 より大きく 1 以下。1 なら、始まりの色を最後まで運ぶ。例 0.5
    // strength は f64（小数）。付けないと clap が断る（Option ではないので必須）。NaN などの確かめはユースケースがする。
    #[arg(long, value_name = "強さ", allow_hyphen_values = true)]
    strength: f64,
    /// view の記録の id（paint view が返す viewport_id）。付けると、座標を view の画像の座標として書き、絵の座標に直す（太さ・ぼかし・σ は直さない）。省くと座標は絵の座標。例 vp-0003
    #[arg(long, value_name = "view の id")]
    view: Option<String>,
    /// 筆の直径（px）。1〜500 の 1 つの数。例 20
    // width も同じ。フィールド名が width なので --width になる。stroke の --width と違い、1 つの数。
    #[arg(long, value_name = "px", allow_hyphen_values = true)]
    width: f64,
}

// clone の引数。--source と --dest と --rotate の確かめ（有限・-360〜360・画像と重なる）は、ユースケースがする（終了コード2）。-1,2 のように - で始まる値も受け取る。
#[derive(Args)]
// #[derive(Args)]（上の行）は、struct の項目を、サブコマンドの引数として読めるようにする（説明済み）。項目は名前順に並べる。
struct CloneArgs {
    // long は --dest の形で受け取る。allow_hyphen_values = true は、-1,2 のように - で始まる値も受け取る。value_parser = 関数 は、文字を自作の関数（parse_xy）で読む（説明済み）。
    /// 写す先の点 x,y（絵の座標。--view を付けたときは view の画像の座標）。--source の点がここに重なる。--rotate と --flip の中心もこの点。例 120,80
    // paint_usecase::Point は、(f64, f64) の組。
    #[arg(long, value_name = "x,y", allow_hyphen_values = true, value_parser = commands::parse_xy)]
    dest: paint_usecase::Point,
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    // bool の引数は、付ければ true（値は取らない）。
    #[arg(long)]
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    // Option は、付けなければ None（説明済み）。
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// 裏返す向き。horizontal（左右）か vertical（上下）。省くと裏返さない
    // 付けなければ裏返さない。
    // value_enum は、列挙（FlipArg）の形の名前から値を選ぶ。default_value_t が無く、Option なので、付けなければ None（反転しない）。
    // Option<FlipArg> は、FlipArg があるか無いか。
    #[arg(long, value_name = "horizontal|vertical", value_enum)]
    flip: Option<FlipArg>,
    /// 写す先の範囲の id。region add が返す。例 r1
    // String は、持ち主のある文字（範囲の id）。
    #[arg(long, value_name = "範囲の id")]
    region: String,
    /// 回す角度（度）。画面で見て時計回りが正。-360〜360。省くと 0。例 -30
    // 画面で見て時計回りが正の度数。付けなければ 0。
    // default_value_t = 0.0 は、付けなかったときの既定値（説明済み）。-30 のような負の値も受け取る。
    // f64 は小数。
    #[arg(
        long,
        value_name = "度",
        allow_hyphen_values = true,
        default_value_t = 0.0
    )]
    rotate: f64,
    /// 写す元の点 x,y（絵の座標。--view を付けたときは view の画像の座標）。この点が --dest に重なる。例 40,30
    // dest と同じ。
    #[arg(long, value_name = "x,y", allow_hyphen_values = true, value_parser = commands::parse_xy)]
    source: paint_usecase::Point,
    /// view の記録の id（paint view が返す viewport_id）。付けると、座標を view の画像の座標として書き、絵の座標に直す（太さ・ぼかし・σ は直さない）。省くと座標は絵の座標。例 vp-0003
    #[arg(long, value_name = "view の id")]
    view: Option<String>,
}

// clone の --flip の値。none は付けられない（付けないことで表す）。
#[derive(Clone, Copy, ValueEnum)]
// ShapeArg と同じ（説明済み）。clap 用の型で、Flip（usecase の型）に直すのは、下の run_clone。形は 2 つだけ（none は付けられない）。
enum FlipArg {
    Horizontal,
    Vertical,
}

// gradient の引数。--colors の色の数（2〜16）と、--start と --end の確かめは、ユースケースがする（終了コード2）。-1,2 のように - で始まる座標も値として受け取る。
// #[derive(Args)] は、struct の項目を、サブコマンドの引数として読めるようにする（StrokeArgs と同じ）。
#[derive(Args)]
struct GradientArgs {
    /// 並べる色。空白で区切って 2〜16 色。各色は #rrggbb か #rrggbbaa。--start から --end までに等間隔で並べる。例 "#ff0000 #0000ff"
    // long は、--colors のように「--名前」で受け取る。value_parser = 関数 は、文字を自作の関数で読む（失敗は引数エラー）。commands:: は、commands モジュールの中。
    #[arg(long, value_name = "#rrggbb #rrggbb ...", value_parser = commands::parse_colors)]
    colors: commands::Colors,
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    // bool の引数は、付ければ true、付けなければ false（値は取らない）。
    #[arg(long)]
    dry_run: bool,
    /// 色の変わり終わりの点 x,y（絵の座標。--view を付けたときは view の画像の座標）。--start と同じ点は不可。radial では、--start からここまでの距離が半径になる。例 200,150
    // allow_hyphen_values = true は、-1,2 のように - で始まる値も、値として受け取る。paint_usecase::Point は (f64, f64) の組。
    #[arg(long, value_name = "x,y", allow_hyphen_values = true, value_parser = commands::parse_xy)]
    end: paint_usecase::Point,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    // Option は、付けなければ None。
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// 塗る範囲の id。region add が返す。例 r1
    #[arg(long, value_name = "範囲の id")]
    region: String,
    /// 色の変わり方。linear（--start から --end への向き）か radial（--start を中心にした円）。省くと linear
    // 付けなければ linear。
    // value_enum は、列挙（ShapeArg）の形の名前から値を選ぶ。default_value_t = 値 は、付けなかったときの既定値。
    #[arg(long, value_name = "linear|radial", value_enum, default_value_t = ShapeArg::Linear)]
    shape: ShapeArg,
    /// 色の変わり始めの点 x,y（絵の座標。--view を付けたときは view の画像の座標）。例 0,0
    #[arg(long, value_name = "x,y", allow_hyphen_values = true, value_parser = commands::parse_xy)]
    start: paint_usecase::Point,
    /// view の記録の id（paint view が返す viewport_id）。付けると、座標を view の画像の座標として書き、絵の座標に直す（太さ・ぼかし・σ は直さない）。省くと座標は絵の座標。例 vp-0003
    #[arg(long, value_name = "view の id")]
    view: Option<String>,
}

// gradient の --shape の値。
// ValueEnum は、列挙の形の名前（小文字にした linear・radial）を、--shape の値として読む約束。Clone と Copy は、値のコピーを許す。
// ShapeArg は clap 用の型。Shape（usecase の型）に直すのは、下の run_gradient。
#[derive(Clone, Copy, ValueEnum)]
enum ShapeArg {
    Linear,
    Radial,
}

// rollback の引数。戻し先のチェックポイントの id は、位置で受け取る（paint rollback cp-0001）。
#[derive(Args)]
struct RollbackArgs {
    /// 戻し先のチェックポイントの id。例 cp-0001
    #[arg(value_name = "チェックポイントの id")]
    // 戻し先の id。付けなければ clap が引数エラー（終了コード2）にする。
    checkpoint: String,
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    #[arg(long)]
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
}

// patch の引数。--from self は、画像の中の別の場所（コピー先 + --offset dx,dy）から写す。-3,4 のように - で始まる値も受け取る。
#[derive(Args)]
// Patch の引数をまとめた構造体。derive(Args) は、clap が引数の一式として読む指定（Subcommand の中に、引数のまとまりを入れられる）。
struct PatchArgs {
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    #[arg(long)]
    // bool の引数は、付ければ true、付けなければ false（--dry-run）。
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// 写す元。self（絵の別の場所。--offset が要る）か external（外の PNG。--path と --place が要る）
    #[arg(long, value_name = "self|external", value_enum)]
    // value_enum は、enum の形の名前だけを受け付ける指定。ほかの値は引数エラー（終了コード2）。
    from: PatchFrom,
    /// --from self のときだけ。写す元の位置 = 貼る先の位置 + この差 dx,dy（px、整数。負でもよい）。--view を付けたときは、view の画像での差で、倍率で割って四捨五入する。例 -30,0
    // allow_hyphen_values は、-3,4 のように - で始まる値を、別の引数と見なさず値として受け取る指定。
    #[arg(long, value_name = "dx,dy", allow_hyphen_values = true, value_parser = commands::parse_offset)]
    // --from self のときだけ使う。Option は、付けなければ None。
    offset: Option<(i32, i32)>,
    /// --from external のときだけ。貼る外の PNG のパス。例 face2.png
    // --from external のときだけ使う、外部の PNG のパス。
    #[arg(long, value_name = "PNG のパス")]
    // PathBuf は、ファイルの場所（パス）を持つ型。
    path: Option<PathBuf>,
    /// --from external のときだけ。PNG を貼る四角 <x,y,幅,高さ>。左上の x,左上の y,幅,高さ（px）で、右下の点ではない。x,y は負でもよく、幅と高さは 1 以上の整数。PNG はこの大きさに拡大・縮小する。--view を付けたときは、view の画像の座標で、左上の点を絵の座標に直し、幅と高さは倍率で割る（どれも四捨五入。幅か高さが 0 になれば終了コード 2）。例 100,50,200,150
    // --from external のときだけ使う、貼る長方形 x,y,w,h。x, y は負の値もよい。
    #[arg(long, value_name = "x,y,幅,高さ", allow_hyphen_values = true, value_parser = commands::parse_place)]
    // -5,-4,20,16 のように - で始まる値も受け取るので、allow_hyphen_values を付けた。
    place: Option<Place>,
    /// 貼る先の範囲の id。region add が返す。例 r1
    #[arg(long, value_name = "範囲の id")]
    region: String,
    /// view の記録の id（paint view が返す viewport_id）。付けると、座標を view の画像の座標として書き、絵の座標に直す（太さ・ぼかし・σ は直さない）。省くと座標は絵の座標。例 vp-0003
    #[arg(long, value_name = "view の id")]
    view: Option<String>,
}

// patch の --from の値。self は、画像の中の別の場所から写す（self は Rust の予約語なので、名前だけ Itself にして、書き方は self にする）。
#[derive(Clone, Copy, ValueEnum)]
enum PatchFrom {
    // 外部の PNG（--path）を、--place の長方形に拡大・縮小して写す。
    External,
    // コマンドラインで書く名前は self。Rust では self が予約語なので、enum の名前だけ Itself にする。
    #[value(name = "self")]
    // self の形。
    Itself,
}

// paint region の下のサブコマンド。add は、多角形とぼかしから範囲を作って project.json に足す。
#[derive(Subcommand)]
enum FilterAction {
    /// HDR 風の仕上げをかける
    ///
    /// 明暗、部分のコントラスト、肌の守り、彩度、光のにじみの順に、絵の全体で色を計算し、元の色から強さの分だけ近づける。--region を付けても計算は絵の全体で行い、混ぜる所だけを範囲に絞る。1 枚に 1 回だけ使う（2 回かけると、もう 1 段強くなる）。例 paint filter hdr --strength 60 --all
    Hdr(HdrArgs),
}

#[derive(Args)]
#[command(group(ArgGroup::new("scope").required(true).args(["all", "region"])))]
struct HdrArgs {
    /// 絵の全体にかける。--region とどちらか 1 つを必ず書く（両方・どちらも無しは終了コード 2）
    #[arg(long)]
    all: bool,
    /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
    #[arg(long)]
    dry_run: bool,
    /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
    #[arg(long, value_name = "版")]
    expected_revision: Option<u64>,
    /// かける範囲の id。region add が返す。付けると、範囲の濃さだけを混ぜる（ぼかしの所は薄く、外は変えない）。--all とどちらか 1 つを必ず書く。無い範囲は終了コード 3。例 r1
    #[arg(long, value_name = "範囲の id")]
    region: Option<String>,
    /// 仕上げの強さ。1〜100 の整数で、省けない（それ以外は終了コード 2）。100 で計算した色まで変わり、小さいほど元の色に近い。例 60
    #[arg(long, value_name = "1〜100", allow_hyphen_values = true, value_parser = commands::parse_strength)]
    strength: u32,
}

#[derive(Subcommand)]
// region の下の操作を並べる enum。1 つの形が 1 つのサブコマンド（Add → add）。
enum RegionAction {
    // --polygon "x,y x,y x,y" は、空白で区切った点（3 つ以上）。allow_hyphen_values は、"-5,3 ..." のように - で始まる値を、オプションの名前と間違えず値として受け取る指定。
    /// 多角形とぼかしから、範囲を作って記録する
    ///
    /// 新しい範囲の id（r1 の形）を返す。
    Add {
        /// 何も書かず、変わる範囲（bbox）と触れるタイルの数だけを返す
        #[arg(long)]
        // bool の引数は、付ければ true、付けなければ false（--dry-run）。
        dry_run: bool,
        /// 今の project_revision がこの値と違えば、何もせず終了コード 4 で断る。省くと確かめない。例 12
        #[arg(long, value_name = "版")]
        // Option は、付けなければ None。付ければ Some(値)。
        expected_revision: Option<u64>,
        /// 範囲のふちのぼかし（ガウスの σ、px）。0〜1000 で、必須。ぼかさないなら 0
        #[arg(long, value_name = "σ", allow_hyphen_values = true)]
        // f64 は小数。-1 のような負の値も、まず値として受け取り、範囲の確かめは、ユースケースがする（終了コード2）。
        feather: f64,
        /// 範囲の多角形の頂点。空白で区切った x,y を 3 つ以上（絵の座標。--view を付けたときは view の画像の座標）。例 "10,10 90,10 50,80"
        #[arg(long, value_name = "x,y x,y x,y ...", allow_hyphen_values = true, value_parser = commands::parse_polygon)]
        // value_parser に自分の関数を渡して、文字を Polygon にする。失敗は引数エラー（終了コード2）。
        polygon: commands::Polygon,
        /// 付けると、点を順に全部通る、閉じたなめらかな輪を範囲にする。付けないと、点を結んだ多角形のまま
        // 付ければ、点を順に全部通る閉じた曲線を割った多角形を、範囲にする。付けなければ、点を結んだ多角形のまま。
        #[arg(long)]
        // bool は true か false。#[arg(long)] の bool は、--smooth を付けると true、付けないと false（値は取らない旗）。
        smooth: bool,
        /// view の記録の id（paint view が返す viewport_id）。付けると、座標を view の画像の座標として書き、絵の座標に直す（太さ・ぼかし・σ は直さない）。省くと座標は絵の座標。例 vp-0003
        #[arg(long, value_name = "view の id")]
        view: Option<String>,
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
    // try_parse() の結果（Result）を、変数に入れずに、そのまま match する。
    match Cli::try_parse() {
        // match の中に match を入れて、サブコマンドごとの処理を呼ぶ。コマンドを足すときは、ここに腕を足す。
        Ok(cli) => match cli.command {
            // run の長さを抑えるため、checkpoint の分岐は run_checkpoint に分けた。
            Command::Apply(args) => run_apply(args),
            Command::Checkpoint(args) => run_checkpoint(args),
            // Clone の腕を足した。match は全部の形を書かないとコンパイルできない（説明済み）。分岐は run_clone に分けた。
            Command::Clone(args) => run_clone(args),
            Command::Export { out } => commands::run_export(&out),
            // 取り出した値から Fill を作って渡す。dry_run は、Fill には入れず、run_fill の別の引数にする。
            Command::Fill {
                color,
                dry_run,
                expected_revision,
                region,
            } => commands::run_fill(
                &Fill {
                    color,
                    expected_revision,
                    region,
                },
                dry_run,
            ),
            Command::Filter { action } => run_filter(action),
            Command::Init { from } => commands::run_init(&from),
            // タプルの形の値は、(args) で受け取る。patch の分岐は run_patch に分けて、run の長さを抑える。
            Command::Patch(args) => run_patch(args),
            Command::Pick { point, view } => run_pick(point, view.as_deref()),
            // region の分岐は、run の長さを抑えるため run_region に分けた。
            // { action } は、Region の中の action だけを取り出す書き方（名前だけ書く省略）。
            Command::Region { action } => run_region(action),
            // from と to は、そのまま DiffRequest の同じ名前の項目に入る（名前だけ書く省略）。
            Command::Diff { from, to } => commands::run_diff(&DiffRequest { from, to }),
            // タプルの形の値 Serve(args) を取り出して、run_serve に分ける（run の長さを抑える）。
            Command::Serve(args) => run_serve(args),
            // checkpoint と同じ形で、分岐は run_rollback に分けた。
            Command::Rollback(args) => run_rollback(args),
            // checkpoint と同じ形。分岐は run_stroke に分けた。
            // （上のコメントは stroke の腕のもの。gradient の腕を足したとき、間に入った。）Gradient も同じ形で、分岐は run_gradient に分けた。
            Command::Gradient(args) => run_gradient(args),
            // smudge の腕。Command::Smudge(args) で、中の SmudgeArgs を args に取り出す（Stroke と同じ形。説明済み）。分岐は run_smudge に分けた。
            Command::Smudge(args) => run_smudge(args),
            // stroke の腕。
            Command::Stroke(args) => run_stroke(args),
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

// patch の --from ごとに、必要な引数（self は --offset、external は --path と --place）がそろっているかを確かめて、ユースケースを呼ぶ。足りない・余計な引数は、引数のまちがい（終了コード2）。
// args は、持ち主ごと受け取る。下で、中の値を 1 つずつ取り出して使う。
fn run_filter(action: FilterAction) -> Result<(), Failure> {
    let FilterAction::Hdr(args) = action;
    let scope = match args.region {
        Some(id) => Scope::Region(id),
        None => Scope::All,
    };

    commands::run_filter(
        &Filter {
            expected_revision: args.expected_revision,
            name: FilterName::Hdr,
            scope,
            strength: args.strength,
        },
        args.dry_run,
    )
}

fn run_patch(args: PatchArgs) -> Result<(), Failure> {
    // 名前つきの構造体を、中の値の名前のまま分けて取り出す（分割代入）。持ち主ごと移るので、複製しない。
    let PatchArgs {
        dry_run,
        expected_revision,
        from,
        offset,
        path,
        place,
        region,
        view,
        // = の右の値（args）を、左の形で分ける。
    } = args;
    // --view があれば、座標を絵の座標に直す変換を、先に読む（無い id・壊れた記録は、ここで断る）。
    let map = commands::view_map(view.as_deref())?;

    // (from, offset, path, place) の組で分ける。_ は使わず、from の形ごとに、合う組と、合わない組を書く。
    // 4 つの値を () でひとまとめにして（タプル）、1 回の match で形を見る。
    match (from, offset, path, place) {
        // external は、--offset が無く（None）、--path と --place がある（Some）ときだけ。Some(path) の path は、中の値の名前になる。
        (PatchFrom::External, None, Some(path), Some(place)) => {
            // &path は、パスを借りて渡す。place は Copy。
            commands::run_patch_external(
                &path,
                map.place(place)?,
                region,
                expected_revision,
                dry_run,
            )
        }
        // .. は、残りの値は何でもよい、という印。上の腕に合わなかった external は、引数のまちがい（終了コード2）。
        (PatchFrom::External, ..) => Err(Failure::Usage(
            // to_string() は、借りた文字から持ち主のある String を作る。
            "--from external には、--path と --place が要ります（--offset は使えません）"
                .to_string(),
        )),
        // self は、--offset だけがあるとき。--path か --place が付いていれば、次の腕（引数のまちがい）に回る。
        (PatchFrom::Itself, Some(offset), None, None) => commands::run_patch_self(
            &PatchSelf {
                expected_revision,
                offset: map.offset(offset)?,
                region,
            },
            dry_run,
        ),
        // self の残り。
        (PatchFrom::Itself, ..) => Err(Failure::Usage(
            "--from self には、--offset が要ります（--path と --place は使えません）".to_string(),
        )),
    }
}

// 引数を組み立ての型に移して呼ぶ。
fn run_apply(args: ApplyArgs) -> Result<(), Failure> {
    let command = ApplyCommand {
        blobs: args.blobs,
        dry_run: args.dry_run,
        expected_revision: args.expected_revision,
        file: args.file,
    };

    apply_command::run_apply(&command)
}

// checkpoint の引数を、ユースケースの頼み方（CheckpointRequest）にして呼ぶ。dry_run は、頼み方には入れず、別の引数にする。
fn run_checkpoint(args: CheckpointArgs) -> Result<(), Failure> {
    commands::run_checkpoint(
        &CheckpointRequest {
            expected_revision: args.expected_revision,
            name: args.name,
        },
        args.dry_run,
    )
}

// region の下のサブコマンドを、ユースケースの頼み方（RegionAdd）にして呼ぶ。dry_run は、別の引数にする。
// action は、RegionAction を持ち主ごと受け取る（& が無い）。戻り値は run と同じ形。
fn run_region(action: RegionAction) -> Result<(), Failure> {
    // match は、形ごとに分ける。いまは Add だけ。{ } の中の名前で、値を取り出す。
    match action {
        // Add { ... } の形の値から、同じ名前の変数に取り出す。smooth は新しい項目。右の => 以降で、取り出した値を使って run_region_add を呼ぶ。
        RegionAction::Add {
            dry_run,
            expected_revision,
            feather,
            polygon,
            smooth,
            view,
        } => commands::run_region_add(
            // RegionAdd { ... } は、構造体の値を作る式。項目と同じ名前の変数は、名前だけ書ける（expected_revision・feather・smooth）。& で借りて渡す。
            &RegionAdd {
                expected_revision,
                feather,
                // polygon.0 は、Polygon の中の Vec。
                polygon: commands::view_map(view.as_deref())?.points(polygon.0),
                smooth,
            },
            dry_run,
        ),
    }
}

// rollback の引数を、ユースケースの頼み方（RollbackRequest）にして呼ぶ。dry_run は、別の引数にする。
fn run_rollback(args: RollbackArgs) -> Result<(), Failure> {
    commands::run_rollback(
        &RollbackRequest {
            checkpoint: args.checkpoint,
            expected_revision: args.expected_revision,
        },
        args.dry_run,
    )
}

// clone の引数を、ユースケースの頼み方（CloneRequest）にして呼ぶ。dry_run は、別の引数にする。
// run_gradient と同じ形（説明済み）。
fn run_clone(args: CloneArgs) -> Result<(), Failure> {
    let map = commands::view_map(args.view.as_deref())?;
    // 最後の式なので、その戻り値がそのまま返る（説明済み）。commands:: は、commands モジュールの中。
    commands::run_clone(
        // CloneRequest { ... } の値を作って、借りて（&）渡す。
        &CloneRequest {
            // args の項目を、頼み方に移す。
            dest: map.point(args.dest),
            expected_revision: args.expected_revision,
            // clap 用の Option<FlipArg> を、usecase の Flip に直す。match で、None と Some の形を全部書く。
            flip: match args.flip {
                // 付けなければ（None）、裏返さない。Flip::None は Flip の形で、Option の None とは別のもの。
                None => Flip::None,
                // Some(FlipArg::Horizontal) は、Some の中の形まで、一度に書くパターン。
                Some(FlipArg::Horizontal) => Flip::Horizontal,
                Some(FlipArg::Vertical) => Flip::Vertical,
            },
            region: args.region,
            rotate: args.rotate,
            source: map.point(args.source),
        },
        // dry_run は頼み方に入れず、別の引数で渡す（説明済み）。
        args.dry_run,
    )
}

// gradient の引数を、ユースケースの頼み方（Gradient）にして呼ぶ。dry_run は、別の引数にする。
fn run_gradient(args: GradientArgs) -> Result<(), Failure> {
    let map = commands::view_map(args.view.as_deref())?;
    // commands::run_gradient を呼ぶ。最後の式なので、その戻り値がそのまま返る。
    commands::run_gradient(
        // & で、作った頼み方を借りて渡す。args の項目は、持ち主ごと取り出して頼み方に移す（args.colors.0 は、タプル構造体の中の Vec）。
        &Gradient {
            colors: args.colors.0,
            end: map.point(args.end),
            expected_revision: args.expected_revision,
            region: args.region,
            // clap 用の ShapeArg を、usecase の Shape に直す。match で全部の形を書く（足し忘れるとコンパイルできない）。
            shape: match args.shape {
                ShapeArg::Linear => Shape::Linear,
                ShapeArg::Radial => Shape::Radial,
            },
            start: map.point(args.start),
        },
        // dry_run は頼み方に入れず、別の引数で渡す。
        args.dry_run,
    )
}

// smudge の引数を、ユースケースの頼み方（Smudge）にして呼ぶ。dry_run は、別の引数にする。
// 引数は SmudgeArgs を値で受け取る。Result<(), Failure> は、成功しても返す値は無い（説明済み）。
fn run_smudge(args: SmudgeArgs) -> Result<(), Failure> {
    let map = commands::view_map(args.view.as_deref())?;
    // commands:: は、commands モジュールの中の関数。同じ名前（run_smudge）でも、道が違う別のもの（説明済み）。
    commands::run_smudge(
        // &Smudge { ... } は、struct の値をその場で作って、借りて渡す。
        &Smudge {
            expected_revision: args.expected_revision,
            // args.points.0 は、Polygon（タプル構造体）の中の Vec を取り出す（.0 は 1 つ目の値。説明済み）。
            points: map.points(args.points.0),
            region: args.region,
            // strength と width は、args の同じ名前の値をそのまま入れる（Copy の f64）。
            strength: args.strength,
            width: args.width,
        },
        // dry_run は、頼み方に入れず、別の引数にして渡す。
        args.dry_run,
    )
}

// stroke の引数を、ユースケースの頼み方（Stroke）にして呼ぶ。dry_run は、別の引数にする。
fn run_stroke(args: StrokeArgs) -> Result<(), Failure> {
    let map = commands::view_map(args.view.as_deref())?;
    // commands:: は、commands モジュールの中の関数。同じ名前（run_stroke）でも、道が違う別のもの。
    commands::run_stroke(
        // Stroke { ... } の値を作って、借りて（&）渡す。
        &Stroke {
            color: args.color,
            expected_revision: args.expected_revision,
            feather: args.feather,
            // .0 は、タプル構造体 Polygon の中の Vec<Point> を取り出す。
            points: map.points(args.points.0),
            region: args.region,
            // Widths の中の Vec<f64> を取り出す。
            widths: args.width.0,
        },
        // 2 つ目の引数。dry_run は、頼み方（Stroke）には入れない。
        args.dry_run,
    )
}

// pick の点を、--view があれば絵の座標（切り下げ）に直して呼ぶ。
fn run_pick(point: (u32, u32), view: Option<&str>) -> Result<(), Failure> {
    let (x, y) = commands::view_map(view)?.pixel(point)?;

    commands::run_pick(x, y)
}

// serve の引数を、paint-web の起動の設定（Config）にして呼ぶ。
fn run_serve(args: ServeArgs) -> Result<(), Failure> {
    serve_command::run_serve(&Config {
        allow_hosts: args.allow_host,
        port: args.port,
    })
}

#[cfg(test)]
mod tests {
    use super::Cli;
    // CommandFactory は、Cli から clap の Command（コマンドの定義の木）を取り出す trait。
    use clap::{Command, CommandFactory};

    // 説明が空でなく、日本語を含むか（clap が自動で付ける英語の説明だけのものを見つけるため）。
    fn has_japanese(text: &str) -> bool {
        !text.is_ascii()
    }

    // コマンドの木を辿って、説明の無いコマンドと引数の名前を集める。help と version は clap が付けるので除く。
    fn missing(command: &Command, path: &str, found: &mut Vec<String>) {
        let about = command
            .get_about()
            .or_else(|| command.get_long_about())
            .map(ToString::to_string)
            .unwrap_or_default();
        if !has_japanese(&about) {
            found.push(format!("{path} の説明"));
        }
        for arg in command
            .get_arguments()
            .filter(|arg| !matches!(arg.get_id().as_str(), "help" | "version"))
        {
            let help = arg
                .get_help()
                .or_else(|| arg.get_long_help())
                .map(ToString::to_string)
                .unwrap_or_default();
            let takes_value = arg.get_action().takes_values();
            if !has_japanese(&help) {
                found.push(format!("{path} の {} の説明", arg.get_id()));
            }
            // 値の名前を書かないと、clap が引数の名前を大文字にしたもの（CONTEXT_PAD など）を付ける。それが残っていたら、書き忘れ。
            let derived = arg.get_id().as_str().to_uppercase();
            let named = arg
                .get_value_names()
                .is_some_and(|names| names.iter().all(|name| name.as_str() != derived));
            if takes_value && !named {
                found.push(format!("{path} の {} の値の名前", arg.get_id()));
            }
        }
        for sub in command
            .get_subcommands()
            .filter(|sub| sub.get_name() != "help")
        {
            missing(sub, &format!("{path} {}", sub.get_name()), found);
        }
    }

    #[test]
    fn 全部のコマンドと引数に日本語の説明と値の名前がある() {
        let command = Cli::command();
        let mut found = Vec::new();

        missing(&command, "paint", &mut found);

        assert!(found.is_empty(), "説明が無い: {found:?}");
    }
}
