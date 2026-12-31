// crate:: は、このクレート（paint-cli）の一番上から数えたパス。
use crate::bbox_warning::warn_if_bbox_clipped;
use crate::color_warning::warn_if_not_srgb;
use crate::failure::Failure;
// paint-cli は、本物の部品（paint-infra）を選んで usecase に渡す場所。read_file_limited は、読む前にファイルの大きさを見る。
use paint_infra::diffs::diff_json;
use paint_infra::fs_io::{is_inside, read_file_limited, write_atomic};
use paint_infra::fs_store::{FsReader, FsStore};
use paint_infra::input_codec::InputCodec;
use paint_infra::png_codec::PngCodec;
use paint_infra::views::{load_view_map, view_json};
// decode メソッドを使うには、その trait を use で読み込んでおく必要がある。
use paint_usecase::checkpoint::{
    CheckpointRequest, Planned, Saved, checkpoint, checkpoint_preview,
};
// { } で複数の名前をまとめて使う（説明済み）。CloneRequest は clone の頼み方の型、clone_preview は dry-run、clone_region は本番、flip_name は Flip を文字にする関数。
use paint_usecase::clone::{CloneRequest, clone_preview, clone_region, flip_name};
use paint_usecase::codec::ImageCodec;
// 出力先の誤りを、paint-usecase の Error（入力の誤り）にするために使う。
use paint_usecase::diff::{DiffRequest, diff};
use paint_usecase::error::Error;
use paint_usecase::export::export;
use paint_usecase::fill::{Fill, Filled, fill, fill_preview};
use paint_usecase::filter::{Filter, Scope, filter, filter_preview};
// Gradient は頼み方の型、gradient と gradient_preview は本番と dry-run の関数。shape_name は、形を "linear" か "radial" の文字にする。
use paint_usecase::gradient::{Gradient, gradient, gradient_preview, shape_name};
use paint_usecase::init::init;
use paint_usecase::{MAX_BYTES, MAX_EXTERNAL_BYTES};
// patch のユースケースと、頼み方の型。self（PatchSelf）と external（PatchExternal、本番と dry-run）。
use paint_usecase::patch::{
    PatchExternal, PatchSelf, patch_external, patch_external_preview, patch_self,
    patch_self_preview,
};
use paint_usecase::pick::{PickResult, pick};
use paint_usecase::region::{RegionAdd, RegionAdded, RegionPreview, region_add, region_preview};
use paint_usecase::rollback::{RollbackRequest, rollback, rollback_preview};
// Smudge は頼み方の型、smudge は本番、smudge_preview は --dry-run 用の関数。
use paint_usecase::smudge::{Smudge, smudge, smudge_preview};
use paint_usecase::store::Project;
// Stroke は頼み方の型、stroke は線を引く関数、stroke_preview は --dry-run 用の関数。
use paint_usecase::stroke::{Stroke, stroke, stroke_preview};
use paint_usecase::view::{ViewRequest, view};
use paint_usecase::view_map::ViewMap;
// Place は、貼る長方形（paint-usecase が再公開したもの）。
use paint_usecase::{
    Bbox, Bounds, ColorError, Place, Point, Rgba, Sampling, format_color, parse_color,
};
// json! で標準出力に出す1行を作る。
use serde_json::{Value, json};
use std::path::Path;

// --polygon の値。clap は、Vec をそのまま受けると「値を複数回渡す」引数にしてしまうので、1 つの値として読ませるために包む。
#[derive(Clone, Debug, PartialEq)]
// ( ) で値を持つ struct（タプル構造体）。中の値は .0 で取り出す。#[derive(Clone, Debug, PartialEq)] は、複製・デバッグ表示・== の比べ方を自動で作る。
pub struct Polygon(pub Vec<Point>);

// --colors の値。Polygon と同じ理由で、Vec を包む。
// derive は Polygon と同じ（複製・デバッグ表示・== の比べ方を自動で作る）。
#[derive(Clone, Debug, PartialEq)]
// Colors(pub Vec<Rgba>) は、Polygon と同じタプル構造体。中の Vec<Rgba>（色の並び）は .0 で取り出す。
pub struct Colors(pub Vec<Rgba>);

// --width の値。Polygon と同じ理由で、Vec を包む。
#[derive(Clone, Debug, PartialEq)]
// Polygon と同じ、Vec を包むタプル構造体。中の Vec<f64>（太さの並び）は .0 で取り出す。derive も Polygon と同じ。
pub struct Widths(pub Vec<f64>);

// --from に渡せる PNG ファイルの大きさの上限。
// --from に渡せる PNG ファイルの大きさの上限。意味は MAX_BYTES（画素列＝幅×高さ×4 の上限）とは違うが、同じ 512 MiB にそろえる。値は MAX_BYTES から作り、2か所に同じ数を書かない。u64::try_from は、usize を u64 に直す（入らなければ最大値）。const では try_from を使えないので、関数にしている。
fn max_input_bytes() -> u64 {
    u64::try_from(MAX_BYTES).unwrap_or(u64::MAX)
}

/// paint init --from <PNG か JPG>: 画像を読んで（JPG は EXIF の向きを反映して）、いまのフォルダに .paint/ を作る。
/// # Errors
/// 入力が無い（3）、PNG・JPG として読めない・JPG の EXIF が壊れている・CMYK など対応していない JPG（2）、すでに .paint がある（4）、保存に失敗（1）。
// 順番は、入力を読む → 画像として読む → 保存を組み立てる（一時フォルダ）→ 確定（.paint）。入力の失敗では何も作らず、保存の途中の失敗でも .paint は残らない。
pub fn run_init(from: &Path) -> Result<(), Failure> {
    // ? は、Err ならその場で返す。エラーは From で Failure に変わる。
    let bytes = read_file_limited(from, max_input_bytes())?;
    // 形式は拡張子ではなく先頭のバイトで見分ける。InputCodec は中身の無い型で、そのまま呼べる。
    let image = InputCodec.decode(&bytes)?;
    // Path::new(".") は、いまのフォルダ。すでに .paint があれば、ここで競合（終了コード4）になる。この時点では一時フォルダに組み立てるだけで、確定は init の最後（commit）。
    let mut store = FsStore::create(Path::new("."))?;

    // env!("CARGO_PKG_VERSION") は、ビルドのときに Cargo.toml の version を文字として埋める。ログのヘッダの「アプリの版」になる。
    let project = init(&mut store, env!("CARGO_PKG_VERSION"), &image)?;

    // sRGB と確認できない画像なら、標準エラーに警告を 1 行出す（色は変換しない。終了コードも変えない）。
    warn_if_not_srgb(&bytes);
    // 結果は標準出力に1行の JSON で出す（画像そのものは出さない）。
    // println! は標準出力に1行出す（eprintln! の標準エラーでないほう）。
    println!("{}", init_line(&project));
    // 成功。返す値は無い。
    Ok(())
}

// 出力先が .paint の中でも、既存のフォルダ（.paint 自体を含む）でもないことを確かめて、そのまま返す。.paint の中に書くと、保存の中身（blob や project.json）を壊しかねない。フォルダには、ファイルを書けない。&Path を借りて返すので、コピーしない。
fn checked_output(out: &Path) -> Result<&Path, Failure> {
    if is_inside(out, Path::new(".paint")) {
        // InvalidInput は、入力の誤り（終了コード2）。Failure::Usecase に包んで返す。
        return Err(Failure::Usecase(Error::InvalidInput(format!(
            "出力先 {} は .paint の中です。.paint の外に書いてください",
            out.display()
        ))));
    }
    // is_dir は、フォルダ（フォルダへのリンクも含む）かどうか。.paint、.paint/、./.paint、それらへのリンクもここで断る。書く前なので、中身は変わらない。
    if out.is_dir() {
        return Err(Failure::Usecase(Error::InvalidInput(format!(
            "出力先 {} はフォルダです。ファイルの名前を指定してください",
            out.display()
        ))));
    }
    Ok(out)
}

// init の結果の1行。Value は JSON の値の型。組み立てと表示を分けて、組み立てだけを単体で確かめられるようにしている。
fn init_line(project: &Project) -> Value {
    // json! は、JSON の値を書いたとおりに作る記法。
    json!({
        "command": "init",
        "blob": project.image.blob,
        "width": project.image.width,
        "height": project.image.height,
        "project_revision": project.project_revision,
    })
}

/// paint export <出力の PNG>: いまのフォルダのプロジェクトの画像を PNG に書く。
/// # Errors
/// .paint が無い・blob が無い・出力先のフォルダが無い（3）、blob の長さか中身が合わない（5）、出力先が .paint の中か既存のフォルダ（2）、ロックを取れない（4）、読めない・書けない（1）。
// 順番は、出力先を確かめる → 開く（ロックを取る）→ 読んで確かめて PNG にする → ファイルに書く。確かめに失敗したら、出力のファイルは作らない。
pub fn run_export(out: &Path) -> Result<(), Failure> {
    // 同じ名前 out で作り直す（let の作り直し）。出力先が .paint の中なら、ここで引数エラーとして止まる。
    let out = checked_output(out)?;
    // export は読むだけなので、書く側（FsStore）ではなく読む側（FsReader）で開く。共有ロックなので、他の読む paint と同時に動かせる。let mut ではなく let（書き換えない）。
    // Path::new(".") は、いまのフォルダ。open は、.paint が無ければ「対象なし」（終了コード3）、書く側が持っていれば「競合」（4）で失敗する。
    // Path::new(".") は、いまのフォルダ。? は、失敗ならその場で Err を返す（Error は Failure に直る）。
    let store = FsReader::open(Path::new("."))?;
    // &store は、読む約束 ProjectReader を満たす値として渡す。
    let exported = export(&store, &PngCodec)?;
    let line = json!({
        "command": "export",
        "out": out.display().to_string(),
        "width": exported.width,
        "height": exported.height,
    });

    // 出力の PNG は、一時ファイル経由の rename で置く（途中で止まっても、半分の PNG が残らない）。
    write_atomic(out, &exported.png)?;
    println!("{line}");
    Ok(())
}

/// --bbox の値 x,y,w,h（カンマで区切った 4 つの 0 以上の整数。空白や符号は許さない）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。
/// # Errors
/// 4 つの整数でないとき。
pub fn parse_bbox(text: &str) -> Result<Bbox, String> {
    // .split(',') は、カンマで区切る。map(parse_digits) で 1 つずつ整数にし、collect で Option の Vec にまとめる（1 つでも None なら全体が None）。空白は許さない。
    let parts: Option<Vec<u32>> = text.split(',').map(parse_digits).collect();
    // [x, y, w, h] は、長さがちょうど 4 の並びだけに合う形（スライスのパターン）。
    // as_deref は、Option<Vec<i32>> を Option<&[i32]>（借りたスライス）にする。スライスは、長さを見て形で分けられる。
    match parts.as_deref() {
        Some([x, y, w, h]) => Ok(Bbox {
            h: *h,
            w: *w,
            x: *x,
            y: *y,
        }),
        // | は「どちらでも」。enum の match は _ だけの腕を避けて、残りの形を全部書く。
        // | は「どちらでも」。要素が 2 つでない（Some）か、読めない値がある（None）。_ ではなく、形を全部書く。
        Some(_) | None => Err(format!(
            "x,y,w,h の4つの0以上の整数をカンマで区切って指定してください（受け取った値: {text}）"
        )),
    }
}

// 数字だけの文字（空・符号・空白・小数点を含まない）を u32 にする。先頭の 0 は許す（007 は 7）。u32 に入りきらない大きさは None。
fn parse_digits(part: &str) -> Option<u32> {
    if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// 位置で受け取る座標 x,y（カンマで区切った 2 つの 0 以上の整数。空白や符号は許さない）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。
/// # Errors
/// 2 つの整数でないとき。
pub fn parse_point(text: &str) -> Result<(u32, u32), String> {
    let parts: Option<Vec<u32>> = text.split(',').map(parse_digits).collect();
    match parts.as_deref() {
        // [x, y] は、ちょうど 2 つの要素の並びに合う。x と y は借りているので、* で値を取り出す（u32 はコピーできる）。
        Some([x, y]) => Ok((*x, *y)),
        Some(_) | None => Err(format!(
            "x,y の2つの0以上の整数をカンマで区切って指定してください（受け取った値: {text}）"
        )),
    }
}

/// --polygon の値 "x,y x,y x,y ..."（空白で区切った点。各点は、カンマで区切った 2 つの数）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。点の数や面積などの確かめは、範囲を作るときに paint-domain がする。
/// # Errors
/// 点が「数,数」の形でないとき。
// 失敗の中身は、人が読む文（String）。clap が、これを引数エラーとして出す。
pub fn parse_polygon(text: &str) -> Result<Polygon, String> {
    // split_whitespace は、空白（連続も可）で区切る。各点を parse_pair で (x, y) にし、collect で Result の Vec にまとめる（1 つでも失敗なら全体が失敗）。
    // 最後の式（; が無い）が、関数の戻り値になる。
    text.split_whitespace()
        // 関数の名前（parse_pair）をそのまま渡せる。|part| parse_pair(part) と同じ。
        .map(parse_pair)
        // ::<型> で、集める先の型を指定する（turbofish）。
        .collect::<Result<Vec<Point>, String>>()
        // Result の map は、Ok のときだけ中身を変える。タプル構造体の名前 Polygon は、値を包む関数として使える。
        .map(Polygon)
}

// "x,y" を点にする。数は f64 として読める書き方（小数・負・指数）。
// Point は (f64, f64) の別名。
fn parse_pair(text: &str) -> Result<Point, String> {
    // parse() は、文字を数にする（型は左の f64 から決まる）。ok() は、Result を Option にする（失敗は None）。Option の並びを collect すると、1 つでも None なら全体が None。
    let numbers: Option<Vec<f64>> = text.split(',').map(|part| part.parse().ok()).collect();
    // as_deref は、Option<Vec<f64>> を Option<&[f64]>（借りた並び）にする。
    match numbers.as_deref() {
        Some([x, y]) => Ok((*x, *y)),
        Some(_) | None => Err(format!(
            "点は x,y の形（2 つの数をカンマで区切る）で、空白で区切って指定してください（受け取った値: {text}）"
        )),
    }
}

/// --width の値 "w1,w2,..."（カンマで区切った数。1 個以上）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。範囲の確かめは、線を作るときに paint-domain がする。
/// # Errors
/// 数でない値があるとき。
// parse_polygon と同じ形。失敗は人が読む文（String）。
pub fn parse_widths(text: &str) -> Result<Widths, String> {
    text.split(',')
        // 各部分を数にして、ok() で Result を Option にする（失敗は None）。parse の型 f64 は、下の collect の型から決まる。
        .map(|part| part.parse().ok())
        // Option の並びを collect すると、1 つでも None なら全体が None（parse_pair と同じ）。
        .collect::<Option<Vec<f64>>>()
        // Option の map は、Some のときだけ中身を変える。タプル構造体の名前 Widths は、値を包む関数として渡せる。
        .map(Widths)
        // None のときだけ Err(文) にする。{text} は、変数を文に埋め込む。
        .ok_or_else(|| format!("太さは数のカンマ区切りで指定してください（受け取った値: {text}）"))
}

/// --colors の値 "#rrggbb #rrggbbaa ..."（空白で区切った色）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。色の数（2〜16）の確かめは、塗るときにユースケースがする。
/// # Errors
/// 色が `#rrggbb` か `#rrggbbaa` の形でないとき。
// parse_polygon と同じ形。失敗は人が読む文（String）。
pub fn parse_colors(text: &str) -> Result<Colors, String> {
    // 空白（連続も可）で区切る。最後の式（; が無い）が、戻り値。
    text.split_whitespace()
        // 1 つずつ parse_rgba で色にする。関数の名前をそのまま渡せる。
        .map(parse_rgba)
        // Result の並びを collect すると、1 つでも Err なら全体が最初の Err になる。::<型> で集める先を指定する。
        .collect::<Result<Vec<Rgba>, String>>()
        // Ok のときだけ、タプル構造体の名前 Colors で値を包む。
        .map(Colors)
}

/// --start と --end の値 x,y（カンマで区切った 2 つの数）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。有限かどうかの確かめは、塗るときにユースケースがする。
/// # Errors
/// 「数,数」の形でないとき。
// 戻り値の Point は (f64, f64) の別名。
pub fn parse_xy(text: &str) -> Result<Point, String> {
    // parse_pair は "x,y" を点にする関数（上）。map_err で、Err の文を、この引数の名前に合う文に変える。|_| は、元の文を使わない印。
    parse_pair(text).map_err(|_| {
        // {text} は、変数を文に埋め込む。
        format!("x,y の形（2 つの数をカンマで区切る）で指定してください（受け取った値: {text}）")
    })
}

/// --color の値 `#rrggbb`（不透明）か `#rrggbbaa` を読む。16 進の数字は大文字でも小文字でもよい。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。
/// # Errors
/// `#` が無いとき、桁の数が 6 でも 8 でもないとき、16 進の数字でない文字があるとき。
// Rgba は [u8; 4] の別名。失敗の中身は、人が読む文（String）。clap が、これを引数エラーとして出す。
pub fn parse_rgba(text: &str) -> Result<Rgba, String> {
    // map_err は、Err の中身だけを変える。ColorError を、どこが悪いかを伝える文にする。
    parse_color(text).map_err(|error| {
        // match は、形ごとに分ける。_ を使わず全部の形を書くので、ColorError に形が増えたらここでコンパイルが通らなくなる。
        let reason = match error {
            ColorError::BadDigit => "16 進の数字（0-9、a-f）だけを使ってください",
            ColorError::BadLength => "桁は 6 つ（#rrggbb）か 8 つ（#rrggbbaa）にしてください",
            ColorError::NoHash => "先頭に # を付けてください",
        };
        format!(
            "色は #rrggbb か #rrggbbaa の形で指定してください: {reason}（受け取った値: {text}）"
        )
    })
}

/// --offset の値 dx,dy（カンマで区切った 2 つの符号つき整数。空白や小数は許さない）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。
/// # Errors
/// 2 つの整数でないとき、整数が i32 に入りきらないとき。
// 戻り値は (i32, i32)。コピー元 = コピー先 + (dx, dy) なので、負の値もある。
pub fn parse_offset(text: &str) -> Result<(i32, i32), String> {
    // parse::<i32>() は、符号つきの整数だけを読む（空白・小数・空の文字は失敗）。ok() で Option にして、collect で全部が読めたときだけ Some の Vec にする。
    let parts: Option<Vec<i32>> = text.split(',').map(|part| part.parse().ok()).collect();
    match parts.as_deref() {
        // [dx, dy] は、ちょうど 2 つの要素のスライスにだけ合うパターン。* で、借りた数を取り出す。
        Some([dx, dy]) => Ok((*dx, *dy)),
        Some(_) | None => Err(format!(
            "dx,dy の2つの整数（負の値も可）をカンマで区切って指定してください（受け取った値: {text}）"
        )),
    }
}

// --place の値 x,y,w,h（カンマで区切った 4 つの整数。x, y は符号つき、w, h は 1 以上）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。空白や小数は許さない。
// # Errors
// 4 つの整数でないとき、w か h が 0 のとき、i32・u32 に入りきらないとき。
pub fn parse_place(text: &str) -> Result<Place, String> {
    // split(',') でカンマごとに区切り、collect で Vec に集める。&str は、元の文字を借りた一部分。
    let parts: Vec<&str> = text.split(',').collect();
    // [x, y, w, h] は、ちょうど 4 つの要素のスライスにだけ合うパターン。
    // as_slice は、Vec を借りたスライスにする。match は値を返せるので、let にそのまま入れる。
    let numbers = match parts.as_slice() {
        [x, y, w, h] => (
            // parse::<i32>() は、符号つきの整数だけを読む（空白・小数・空の文字は失敗）。ok() で、失敗を None にする。x, y は負の値もよい。
            x.parse::<i32>().ok(),
            y.parse::<i32>().ok(),
            // w, h は u32（符号なし）。-3 は読めない。
            w.parse::<u32>().ok(),
            h.parse::<u32>().ok(),
        ),
        // 4 つでないときは、全部 None にする。スライスは enum ではないので、_ を使ってよい。
        _ => (None, None, None, None),
    };

    // 4 つとも読めたか（Some）を、タプルの形で見る。
    match numbers {
        // if のついた腕（ガード）は、形が合って、条件も true のときだけ選ばれる。幅と高さが 0 の長方形は、貼るものが無い。
        (Some(x), Some(y), Some(w), Some(h)) if w > 0 && h > 0 => Ok(Place { h, w, x, y }),
        // それ以外（読めない・4 つでない・幅か高さが 0）は、まとめて Err。Err の中身は、clap が読む人向けの文として出す。
        _ => Err(format!(
            "x,y,w,h の4つの整数（x, y は負の値も可、w と h は1以上）をカンマで区切って指定してください（受け取った値: {text}）"
        )),
    }
}

/// --sampling の値（lanczos か nearest）を読む。clap の value_parser として使う。
/// # Errors
/// 知らない名前のとき。
pub fn parse_sampling(text: &str) -> Result<Sampling, String> {
    Sampling::from_name(text)
        .ok_or_else(|| format!("lanczos か nearest を指定してください（受け取った値: {text}）"))
}

/// --view の値から、座標を絵の座標に直す変換を作る。付けなければ、何も変えない変換を返す。
/// # Errors
/// id が vp- と数字だけの形でない・記録が無い（3）、記録が壊れている（1）。
pub fn view_map(view: Option<&str>) -> Result<ViewMap, Failure> {
    match view {
        Some(id) => Ok(load_view_map(Path::new("."), id)?),
        None => Ok(ViewMap::identity()),
    }
}

/// paint pick x,y: 画素 (x, y) の色を sRGB・線形・OKLab で標準出力に 1 行の JSON で出す。座標は 0 から数える。何も書かない。
/// # Errors
/// .paint が無い・blob が無い（3）、座標が画像の外（2）、blob の長さか中身が合わない（5）、ロックを取れない（4）、読めない（1）。
// 読むだけなので、export と同じ読む側（FsReader、共有ロック）で開く。views への記録はしない。
pub fn run_pick(x: u32, y: u32) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let result = pick(&store, x, y)?;

    println!("{}", pick_line(&result));
    Ok(())
}

// pick の結果の 1 行。linear と oklab は、小数 6 桁に丸める（計算の末尾の細かい誤差を出さない）。
fn pick_line(result: &PickResult) -> Value {
    let picked = &result.picked;
    let [r, g, b] = picked.srgb;
    let [linear_r, linear_g, linear_b] = picked.linear.map(round6);
    let [l, oklab_a, oklab_b] = picked.oklab.map(round6);

    json!({
        "command": "pick",
        "x": result.x,
        "y": result.y,
        "srgb": { "r": r, "g": g, "b": b },
        "alpha": picked.alpha,
        "linear": { "r": linear_r, "g": linear_g, "b": linear_b },
        "oklab": { "l": l, "a": oklab_a, "b": oklab_b },
        "project_revision": result.project_revision,
    })
}

// 小数 6 桁に丸める。+ 0.0 は、-0.0（符号つきのゼロ）を 0.0 にするため。
fn round6(value: f64) -> f64 {
    (value * 1e6).round() / 1e6 + 0.0
}

/// paint view --bbox x,y,w,h --scale S: 画像の一部を切り出して拡大・縮小し、.paint/views/ に vp-XXXX.png と vp-XXXX.json を書く。
/// プロジェクト（project.json・log.ndjson・blobs）は書き換えない（project_revision は上がらない）。
/// # Errors
/// .paint が無い・blob が無い（3）、bbox・倍率・上限の誤り（2）、blob の長さか中身が合わない（5）、ロックを取れない（4）、読めない・書けない（1）。
// 読むだけなので、export と同じ読む側（FsReader）で開く。共有ロックを持ったまま、記録は views の中にだけ書く。同じ FsReader が、読む約束と記録の約束の両方を満たす。
pub fn run_view(request: &ViewRequest) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let saved = view(&store, &PngCodec, &store, request)?;

    // 標準出力の 1 行は、記録（vp-XXXX.json）と同じ内容。
    println!("{}", view_json(&saved.id, &saved.info));
    // --bbox を切り詰めたときだけ、成功したあとに警告を標準エラーに出す（終了コードも標準出力も変えない）。
    warn_if_bbox_clipped(request.bbox, saved.clip.as_ref());
    Ok(())
}

/// paint diff --from cp-0001 --to cp-0002: 2 つのチェックポイントを比べて、結果の JSON を 1 行出す。画像（before・after・absdiff・bbox）は .paint/diffs/ に書き、JSON にはそのパスを入れる（画像は標準出力に出さない）。
/// # Errors
/// .paint かチェックポイントか blob が無い（3）、blob の中身が合わない（5）、台紙が大きすぎる（2）、ロックを取れない（4）、読めない・書けない（1）。
// 読むだけなので、view と同じ読む側（FsReader、共有ロック）で開く。同じ FsReader が、読む約束と記録の約束の両方を満たす。
pub fn run_diff(request: &DiffRequest) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let saved = diff(&store, &PngCodec, &store, request)?;

    println!("{}", diff_json(&saved.dir, &saved.info));
    Ok(())
}

/// paint region add --polygon "x,y x,y x,y" --feather S [--dry-run] [--expected-revision N]: 範囲を作って project.json に足す。画像は変わらない（blob は書かない）。
/// --dry-run は、何も書かずに、bbox（ぼかしの分を含む）と触れるタイルの数だけを返す。
/// # Errors
/// .paint が無い（3）、--expected-revision が違う・ロックを取れない（4）、多角形か feather が不正・範囲が画像の外・大きすぎる（2）、読めない・書けない（1）。
// &RegionAdd は借りる。dry_run は、読むだけの道と書く道を分ける。
pub fn run_region_add(request: &RegionAdd, dry_run: bool) -> Result<(), Failure> {
    // if は式なので、各枝の値がそのまま関数の戻り値になる。
    if dry_run {
        run_region_preview(request)
    } else {
        run_region_write(request)
    }
}

// --dry-run。読むだけなので、export と同じ読む側（FsReader、共有ロック）で開く。
// Failure は、終了コードと JSON を持つ型。? が、Error を Failure に変える（From）。
fn run_region_preview(request: &RegionAdd) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    // &store は、読む約束（ProjectReader）として借りて渡す。
    let preview = region_preview(&store, request)?;
    // println! は、標準出力に 1 行出す。{} は、値（Value）を JSON の文字にして入れる。
    println!("{}", region_preview_line(&preview, "region_add"));
    Ok(())
}

// 範囲を足す。書くので、排他ロックを取る書く側（FsStore）で開く。
// 書くので、ロックも排他にする。
fn run_region_write(request: &RegionAdd) -> Result<(), Failure> {
    // mut は、あとで書き換える変数の印。region_add が、store に書く。
    // 書くので mut。排他ロックはここで取り、store が消えるとき（関数の終わり）に外れる。
    let mut store = FsStore::open(Path::new("."))?;
    // &mut は、書き換える借り方。
    let added = region_add(&mut store, request)?;
    // feather は結果には入っていないので、頼んだ値を渡す。
    println!("{}", region_added_line(&added, request.feather));
    Ok(())
}

/// paint fill --region r1 --color '#rrggbb' [--dry-run] [--expected-revision N]: 範囲を単色で塗って、新しい画像（blob）にする。
/// --dry-run は、何も書かずに、bbox（ぼかしの分を含む）と触れるタイルの数だけを返す。
/// # Errors
/// .paint か範囲か blob が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、読めない・書けない（1）。
// dry-run は、読むだけの道（FsReader）と、書く道（FsStore）を分ける。run_region_add と同じ形。
pub fn run_fill(request: &Fill, dry_run: bool) -> Result<(), Failure> {
    if dry_run {
        run_fill_preview(request)
    } else {
        run_fill_write(request)
    }
}

// --dry-run。blob も読まず、読む側（FsReader、共有ロック）で開く。
fn run_fill_preview(request: &Fill) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let preview = fill_preview(&store, request)?;
    // dry-run の 1 行は、region add と同じ形で、コマンド名だけ fill にする。
    println!("{}", region_preview_line(&preview, "fill"));
    Ok(())
}

// 塗る。書くので、排他ロックを取る書く側（FsStore）で開く。
fn run_fill_write(request: &Fill) -> Result<(), Failure> {
    let mut store = FsStore::open(Path::new("."))?;
    let filled = fill(&mut store, request)?;
    println!("{}", fill_line(&filled, request));
    Ok(())
}

// 塗った結果の 1 行。blob は新しい画像の名前。
// region_id と color は、頼んだ値（request）から。blob と bbox は、結果（filled）から。
fn fill_line(filled: &Filled, request: &Fill) -> Value {
    json!({
        "command": "fill",
        "dry_run": false,
        "region_id": request.region,
        "color": format_color(request.color),
        "blob": filled.blob,
        "bbox": bbox_json(&filled.preview.bbox),
        "tiles": filled.preview.tiles,
        "project_revision": filled.project_revision,
    })
}

/// paint clone --region r1 --source x,y --dest x,y [--rotate 度] [--flip horizontal|vertical] [--dry-run] [--expected-revision N]: 範囲に、絵の別の場所を回したり裏返したりして写して、新しい画像（blob）にする。
/// --dry-run は、何も書かずに、bbox（ぼかしの分を含む）と触れるタイルの数だけを返す。
/// # Errors
/// .paint か範囲か blob が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、source・dest・rotate が不正か、写す元が画像と重ならない（2）、読めない・書けない（1）。
// run_gradient と同じ作り。dry-run は読む側、本番は書く側で開く。Result<(), Failure> は、成功しても返す値は無い。
pub fn run_clone(request: &CloneRequest, dry_run: bool) -> Result<(), Failure> {
    // if / else の腕の式が、そのまま関数の戻り値になる（説明済み）。
    if dry_run {
        run_clone_preview(request)
    } else {
        run_clone_write(request)
    }
}

// --dry-run。blob も読まず、読む側（FsReader、共有ロック）で開く。
// run_gradient_preview と同じ形（説明済み）。
fn run_clone_preview(request: &CloneRequest) -> Result<(), Failure> {
    // 読む側（共有ロック）で開く。? は Err ならここで抜ける。失敗は From で Failure に変わる（説明済み）。
    let store = FsReader::open(Path::new("."))?;
    // 読む側の store を借りて渡す。書けない（書く約束を持たない）。
    let preview = clone_preview(&store, request)?;
    // println! は 1 行を標準出力に出す。region_preview_line は、dry-run の結果を 1 行の JSON にする（2 つ目の引数は、command の名前）。
    println!("{}", region_preview_line(&preview, "clone"));
    // 成功。中身の無い値 () を Ok で返す。
    Ok(())
}

// 写す。書くので、排他ロックを取る書く側（FsStore）で開く。
// run_gradient_write と同じ形（説明済み）。
fn run_clone_write(request: &CloneRequest) -> Result<(), Failure> {
    // 書く側（排他ロック）で開く。mut は、clone_region が &mut（書き換える借り方）で使うため。
    let mut store = FsStore::open(Path::new("."))?;
    // 写した結果（Filled）を受け取る。
    let done = clone_region(&mut store, request)?;
    // 結果の 1 行（JSON）を出す。
    println!("{}", clone_line(&done, request));
    Ok(())
}

// 写した結果の 1 行。fill と同じ項目に、元・先・回転・反転を足す。
// Value は serde_json の JSON の値。json! で作って返す（gradient_line と同じ）。
fn clone_line(done: &Filled, request: &CloneRequest) -> Value {
    // json!({ ... }) は、JSON を書いたとおりに作る（説明済み）。最後の式なので、そのまま返す。
    json!({
        "command": "clone",
        "dry_run": false,
        // 借りた request の中の文字が、そのまま JSON の文字になる（説明済み）。
        "region_id": request.region,
        // request.source は (f64, f64) の組。.0 と .1 を [x, y] の配列にする（説明済み）。
        "source": [request.source.0, request.source.1],
        "dest": [request.dest.0, request.dest.1],
        // 小数は、JSON の数になる。
        "rotate": request.rotate,
        // flip_name は、Flip を "none"・"horizontal"・"vertical" の文字にする。
        "flip": flip_name(request.flip),
        "blob": done.blob,
        // json! の中に、別の関数が作った JSON の値を入れられる（説明済み）。
        "bbox": bbox_json(&done.preview.bbox),
        "tiles": done.preview.tiles,
        "project_revision": done.project_revision,
    })
}

/// paint gradient --region r1 --colors "#rrggbb #rrggbb" --start x,y --end x,y [--shape linear|radial] [--dry-run] [--expected-revision N]: 範囲を、移り変わる色で塗って、新しい画像（blob）にする。
/// --dry-run は、何も書かずに、bbox（ぼかしの分を含む）と触れるタイルの数だけを返す。
/// # Errors
/// .paint か範囲か blob が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、色の数・座標・向きが不正（2）、読めない・書けない（1）。
// run_stroke と同じ作り。dry-run は読む側、本番は書く側で開く。
// dry_run は true / false。Result<(), Failure> は、成功しても返す値は無い。
pub fn run_gradient(request: &Gradient, dry_run: bool) -> Result<(), Failure> {
    // if / else の腕の式が、そのまま関数の戻り値になる（; が無いので）。
    if dry_run {
        run_gradient_preview(request)
    } else {
        run_gradient_write(request)
    }
}

// --dry-run。blob も読まず、読む側（FsReader、共有ロック）で開く。
fn run_gradient_preview(request: &Gradient) -> Result<(), Failure> {
    // ? は Err ならここで抜ける。失敗は From で Failure に変わる（説明済み）。Path::new(".") は、いまのフォルダ。
    let store = FsReader::open(Path::new("."))?;
    // 読む側の store を借りて渡す。書けない（書く約束を持たない）。
    let preview = gradient_preview(&store, request)?;
    // println! は、1 行を標準出力に出す。{} に、2 つ目の引数が入る。
    println!("{}", region_preview_line(&preview, "gradient"));
    // 成功。中身の無い値 () を Ok で返す。
    Ok(())
}

// 塗る。書くので、排他ロックを取る書く側（FsStore）で開く。
fn run_gradient_write(request: &Gradient) -> Result<(), Failure> {
    // mut は、gradient が書き換える借り方（&mut）で使うため。
    let mut store = FsStore::open(Path::new("."))?;
    // 塗った結果（Filled）を受け取る。
    let painted = gradient(&mut store, request)?;
    // 結果の 1 行（JSON）を出す。
    println!("{}", gradient_line(&painted, request));
    Ok(())
}

// 塗った結果の 1 行。fill と同じ項目に、頼んだ色・形・始まりと終わりを足す。
// Value は serde_json の JSON の値。json! で作って返す。
fn gradient_line(painted: &Filled, request: &Gradient) -> Value {
    // json!({ ... }) は、JSON を書いたとおりに作る（説明済み）。最後の式なので、そのまま返す。
    json!({
        "command": "gradient",
        "dry_run": false,
        // 範囲の id。借りた request の中の文字が、そのまま JSON の文字になる。
        "region_id": request.region,
        // 色を 1 つずつ #rrggbbaa の文字にして、Vec にまとめる（paint-infra の gradient_log_json と同じ）。*color は、借りた値の中身を取り出す。
        "colors": request.colors.iter().map(|color| format_color(*color)).collect::<Vec<_>>(),
        // 形の名前（"linear" か "radial"）。
        "shape": shape_name(request.shape),
        // 組の .0 と .1 を [x, y] の配列にする。
        "start": [request.start.0, request.start.1],
        "end": [request.end.0, request.end.1],
        "blob": painted.blob,
        // json! の中に、別の関数が作った JSON の値を入れられる。
        "bbox": bbox_json(&painted.preview.bbox),
        "tiles": painted.preview.tiles,
        "project_revision": painted.project_revision,
    })
}

/// paint smudge --points "x,y x,y ..." --width w --strength s [--region r1] [--dry-run] [--expected-revision N]: 線に沿って色を引きのばして、新しい画像（blob）にする。
/// --dry-run は、何も書かずに、bbox（線を囲む四角に筆の半径を足したもの）と触れるタイルの数だけを返す。入力の確かめと計算量の上限は本番と同じ。
/// # Errors
/// .paint か blob が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、点・太さ・strength が不正・計算の量が上限を超える・筆が画像に届かない（2）、読めない・書けない（1）。
// stroke と同じ形（説明済み）。dry_run は true / false で、dry-run なら読む側、本番なら書く側で開く。成功しても返す値は無い。
pub fn run_smudge(request: &Smudge, dry_run: bool) -> Result<(), Failure> {
    if dry_run {
        // if ... { } else { } は、式として値を返す。どちらの腕も Result<(), Failure> で、最後の式なので ; は付けない。
        run_smudge_preview(request)
    } else {
        run_smudge_write(request)
    }
}

// --dry-run。blob も読まず、読む側（FsReader、共有ロック）で開く。
// request は Smudge を借りて読むだけ。
fn run_smudge_preview(request: &Smudge) -> Result<(), Failure> {
    // FsReader は読む側（共有ロック）。? で、Err は Failure に変わって抜ける（From。説明済み）。Path::new(".") は、いまのフォルダ。
    let store = FsReader::open(Path::new("."))?;
    // 読む側の store を借りて渡す。書く約束を持たないので、何も書けない。
    let preview = smudge_preview(&store, request)?;
    // println! は、1 行を標準出力に出す。{} に、2 つ目の引数が入る。region_preview_line は、bbox とタイルの数の 1 行（JSON）を作る関数。
    println!("{}", region_preview_line(&preview, "smudge"));
    // 成功。() は中身の無い値。
    Ok(())
}

// 引きのばす。書くので、排他ロックを取る書く側（FsStore）で開く。
fn run_smudge_write(request: &Smudge) -> Result<(), Failure> {
    // mut は、smudge が書き換える借り方（&mut）で使うため。FsStore は書く側（排他ロック）。
    let mut store = FsStore::open(Path::new("."))?;
    // 引きのばした結果（Filled）を受け取る。&mut store は、書き換える借り方。smeared は「引きのばしたもの」の意味の変数名。
    let smeared = smudge(&mut store, request)?;
    // 結果の 1 行（JSON）を出す。smudge_line が作った Value を、{} で文字にして出す。
    println!("{}", smudge_line(&smeared, request));
    Ok(())
}

// 引きのばした結果の 1 行。fill と同じ項目に、頼んだ点・太さ・strength を足す（--region を付けたときは region_id も足す）。
// Value は serde_json の JSON の値。json! で作って返す（stroke_line と同じ。説明済み）。
fn smudge_line(smeared: &Filled, request: &Smudge) -> Value {
    // json!({ ... }) は、JSON を書いたとおりに作る。{ } の中に Rust の値をそのまま書ける（説明済み）。
    let mut line = json!({
        "command": "smudge",
        "dry_run": false,
        // 点（(f64, f64) の組）を [x, y] の JSON の配列にして集める。point.0・point.1 は、組の 1 つ目・2 つ目（説明済み）。::<Vec<_>> は集め先の型の指定。
        "points": request.points.iter().map(|point| json!([point.0, point.1])).collect::<Vec<_>>(),
        // width と strength は、f64 がそのまま JSON の数になる。
        "width": request.width,
        "strength": request.strength,
        // blob は新しい blob の名前（文字）。
        "blob": smeared.blob,
        // bbox_json は、四角を {x, y, w, h} の JSON にする関数。json! の中に、別の関数が作った JSON の値を入れられる（説明済み）。
        "bbox": bbox_json(&smeared.preview.bbox),
        "tiles": smeared.preview.tiles,
        "project_revision": smeared.project_revision,
    });
    // --region を付けたときだけ、範囲の id を足す（付けないときの出力は今までと同じ）。
    if let Some(id) = &request.region {
        line["region_id"] = json!(id);
    }

    line
}

/// paint stroke --points "x,y x,y ..." --width w1,w2,... --color '#rrggbb' --feather σ [--region r1] [--dry-run] [--expected-revision N]: 太さの変わるなめらかな線を引いて、新しい画像（blob）にする。
/// --dry-run は、何も書かずに、bbox（ぼかしの分を含む）と触れるタイルの数だけを返す。
/// # Errors
/// .paint か blob が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、点・太さ・feather が不正・計算の量が上限を超える・線が画像に届かない（2）、読めない・書けない（1）。
// run_fill と同じ作り。dry-run は読む側、本番は書く側で開く。
// dry_run は true / false。Result<(), Failure> は、成功しても返す値は無い。
pub fn run_stroke(request: &Stroke, dry_run: bool) -> Result<(), Failure> {
    if dry_run {
        run_stroke_preview(request)
    } else {
        run_stroke_write(request)
    }
}

// --dry-run。blob も読まず、読む側（FsReader、共有ロック）で開く。
// FsReader は読む側（共有ロック）。
fn run_stroke_preview(request: &Stroke) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    // 読む側の store を借りて渡す。書けない（書く約束を持たない）。
    let preview = stroke_preview(&store, request)?;
    // println! は、1 行を標準出力に出す。{} に、2 つ目の引数が入る。
    println!("{}", region_preview_line(&preview, "stroke"));
    Ok(())
}

// 引く。書くので、排他ロックを取る書く側（FsStore）で開く。
// FsStore は書く側（排他ロック）。
fn run_stroke_write(request: &Stroke) -> Result<(), Failure> {
    // mut は、stroke が書き換える借り方（&mut）で使うため。
    let mut store = FsStore::open(Path::new("."))?;
    // 引いた結果（Filled）を受け取る。
    let drawn = stroke(&mut store, request)?;
    // 結果の 1 行（JSON）を出す。
    println!("{}", stroke_line(&drawn, request));
    Ok(())
}

// 引いた結果の 1 行。fill と同じ項目に、頼んだ点・太さ・ぼかしを足す（--region を付けたときは region_id も足す）。
// Value は serde_json の JSON の値。json! で作って返す。
fn stroke_line(drawn: &Filled, request: &Stroke) -> Value {
    let mut line = json!({
        // json!({ ... }) は、JSON を書いたとおりに作る。{ } の中に Rust の値をそのまま書ける。
        "command": "stroke",
        "dry_run": false,
        // 点（(f64, f64) の組）を [x, y] の JSON の配列にして集める。point.0・point.1 は、組の 1 つ目・2 つ目。
        "points": request.points.iter().map(|point| json!([point.0, point.1])).collect::<Vec<_>>(),
        // Vec<f64> は、そのまま JSON の配列になる。
        "widths": request.widths,
        // format_color は、色を #rrggbbaa の文にする。
        "color": format_color(request.color),
        "feather": request.feather,
        "blob": drawn.blob,
        // json! の中に、別の関数が作った JSON の値を入れられる。
        "bbox": bbox_json(&drawn.preview.bbox),
        "tiles": drawn.preview.tiles,
        "project_revision": drawn.project_revision,
    });
    // --region を付けたときだけ、範囲の id を足す（付けないときの出力は今までと同じ）。
    if let Some(id) = &request.region {
        line["region_id"] = json!(id);
    }

    line
}

/// paint filter hdr --strength 1〜100 (--region r1 | --all) [--dry-run] [--expected-revision N]: 絵の全体で計算した色を、範囲の濃さだけ混ぜて、新しい画像（blob）にする。
/// --dry-run は、何も書かずに、変わる範囲（bbox）と触れるタイルの数だけを返す。
///
/// # Errors
/// .paint か blob が無い・範囲が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、強さが 1〜100 でない・計算する四角が大きすぎる（2）、読めない・書けない（1）。
pub fn run_filter(request: &Filter, dry_run: bool) -> Result<(), Failure> {
    if dry_run {
        run_filter_preview(request)
    } else {
        run_filter_write(request)
    }
}

fn run_filter_preview(request: &Filter) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let preview = filter_preview(&store, request)?;

    println!("{}", region_preview_line(&preview, "filter"));
    Ok(())
}

fn run_filter_write(request: &Filter) -> Result<(), Failure> {
    let mut store = FsStore::open(Path::new("."))?;
    let filtered = filter(&mut store, request)?;

    println!("{}", filter_line(&filtered, request));
    Ok(())
}

// 仕上げをかけた結果の 1 行。範囲を使ったときは region_id、全体のときは all（true）を足す。
fn filter_line(filtered: &Filled, request: &Filter) -> Value {
    let mut line = json!({
        "command": "filter",
        "dry_run": false,
        "name": request.name.name(),
        "strength": request.strength,
        "blob": filtered.blob,
        "bbox": bbox_json(&filtered.preview.bbox),
        "tiles": filtered.preview.tiles,
        "project_revision": filtered.project_revision,
    });
    match &request.scope {
        Scope::All => line["all"] = json!(true),
        Scope::Region(id) => line["region_id"] = json!(id),
    }

    line
}

/// --strength の値（1〜100 の整数）を読む。clap の value_parser として使うので、失敗は引数エラー（終了コード2）になる。
///
/// # Errors
/// 整数でないとき、1〜100 に入らないとき。
pub fn parse_strength(text: &str) -> Result<u32, String> {
    text.parse::<u32>()
        .ok()
        .filter(|strength| (1..=100).contains(strength))
        .ok_or_else(|| {
            format!("--strength は 1 以上 100 以下の整数にしてください（受け取った値: {text}）")
        })
}

/// paint patch --region r1 --from self --offset dx,dy [--dry-run] [--expected-revision N]: 範囲の窓に、画像の中の別の場所（コピー先 + offset）の画素を重ねて、新しい画像（blob）にする。
/// --dry-run は、何も書かずに、bbox（ぼかしの分を含む）と触れるタイルの数だけを返す。
/// # Errors
/// .paint か範囲か blob が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、読めない・書けない（1）。
// run_fill と同じ作り。dry-run は読む側、本番は書く側で開く。
pub fn run_patch_self(request: &PatchSelf, dry_run: bool) -> Result<(), Failure> {
    if dry_run {
        run_patch_self_preview(request)
    } else {
        run_patch_self_write(request)
    }
}

// --dry-run。blob も読まず、読む側（FsReader、共有ロック）で開く。
fn run_patch_self_preview(request: &PatchSelf) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    // 読むだけのユースケース。blob は読まない。
    let preview = patch_self_preview(&store, request)?;
    // dry-run の 1 行は、region add と同じ形（command だけが違う）。println! は標準出力に 1 行出す。
    println!("{}", region_preview_line(&preview, "patch"));
    Ok(())
}

// 貼る。書くので、排他ロックを取る書く側（FsStore）で開く。
fn run_patch_self_write(request: &PatchSelf) -> Result<(), Failure> {
    let mut store = FsStore::open(Path::new("."))?;
    // &mut は、書き換える借り方。
    let done = patch_self(&mut store, request)?;
    // 結果を JSON の 1 行にして出す。
    println!("{}", patch_self_line(&done, request));
    Ok(())
}

// 外部の PNG ファイルの大きさの上限。復号後の画素列の上限（MAX_EXTERNAL_BYTES、64MiB）の 2 倍。圧縮しにくい画像でも、PNG のファイルは画素列よりわずかに大きいだけなので、2 倍あれば足りる。本当の上限は、復号のとき（decode_within）と、patch の確かめ（倍率）で守る。
fn external_input_bytes() -> u64 {
    // usize を u64 に直す（入らなければ Err）。
    u64::try_from(MAX_EXTERNAL_BYTES)
        // Err のときは u64 の最大値にする。
        .unwrap_or(u64::MAX)
        // saturating_mul は、あふれるときは最大値で止まる掛け算。2 倍にする。
        .saturating_mul(2)
}

// paint patch --region r1 --from external --path PNG --place x,y,w,h [--dry-run] [--expected-revision N]: 外部の PNG を place の大きさに拡大・縮小して、範囲の窓に重ねる。PNG は、復号した画素を .paint/blobs に写す（元のパスは、ログにも project.json にも残さない）。
// --dry-run は、何も書かずに、bbox（ぼかしの分を含む）と触れるタイルの数だけを返す。PNG の読み込みと place の確かめは、本番と同じ。
// # Errors
// PNG が無い・範囲が無い（3）、PNG として読めない・place が不正（2）、--expected-revision が違う・ロックを取れない（4）、blob の長さか中身が合わない（5）、読めない・書けない（1）。
// 順番は、PNG を読む → 復号する → .paint を開く。PNG の失敗では、ロックも取らず、何も書かない。
pub fn run_patch_external(
    // &Path は、借りたパス。
    path: &Path,
    // Place は Copy なので、借りずに渡す。
    place: Place,
    // 範囲の id は、持ち主ごと渡す（PatchExternal に移す）。
    region: String,
    // 指定されたときだけ、いまの版と合うか確かめる。
    expected_revision: Option<u64>,
    dry_run: bool,
) -> Result<(), Failure> {
    // 外部用の上限（external_input_bytes）で読む。無ければ「対象なし」（3）。
    let bytes = read_file_limited(path, external_input_bytes())?;
    // PNG として読めなければ、入力の誤り（2）。復号した画素が 64MiB（MAX_EXTERNAL_BYTES）を超える画像も、確保の前に入力の誤り（2）にする。
    // decode_within は、復号後の上限を引数で決める PngCodec のメソッド。
    let external = PngCodec.decode_within(&bytes, MAX_EXTERNAL_BYTES)?;
    // 借りた画像（&external）と、place・範囲・期待する版をまとめた頼み方。external は、この関数が持ち主で、request が借りている間は消えない。
    let request = PatchExternal {
        expected_revision,
        // &external は、復号した画像を借りる。
        external: &external,
        place,
        region,
    };

    // 結果の 1 行は、成功したときだけ作る（失敗は ? で、ここより前に抜ける）。if は値を返す式で、どちらの枝の値も、同じ型（Value）の line に入る。
    let line = if dry_run {
        // dry-run は、読む側だけで動く。
        run_patch_external_preview(&request)?
    } else {
        // 本番は、書く側（排他ロック）で動く。
        run_patch_external_write(&request)?
    };
    // init と同じく、成功したあとに警告を出す（失敗のとき、警告とエラーの 2 行にならない）。--dry-run でも出す（読み込みは本番と同じ）。
    warn_if_not_srgb(&bytes);
    // println!("{line}") は、{line} に変数の値を入れて標準出力に 1 行出す（Value は、そのまま JSON の文字として出る）。
    println!("{line}");
    Ok(())
}

// --dry-run。blob も読まず、読む側（FsReader、共有ロック）で開く。結果の 1 行を返す（表示は呼び出し側）。
// '_ は、ライフタイムの名前を省く書き方（借りた external が、この間は生きている）。
fn run_patch_external_preview(request: &PatchExternal<'_>) -> Result<Value, Failure> {
    let store = FsReader::open(Path::new("."))?;
    let preview = patch_external_preview(&store, request)?;
    Ok(region_preview_line(&preview, "patch"))
}

// 貼る。書くので、排他ロックを取る書く側（FsStore）で開く。結果の 1 行を返す（表示は呼び出し側）。
fn run_patch_external_write(request: &PatchExternal<'_>) -> Result<Value, Failure> {
    let mut store = FsStore::open(Path::new("."))?;
    let done = patch_external(&mut store, request)?;
    Ok(patch_external_line(&done, request))
}

// 貼った結果の 1 行。blob は新しい画像の名前。place は [x, y, w, h]。外部の画像の blob の名前は、ログ（log.ndjson の source）にある。
// place は [x, y, w, h] の配列にして出す。
fn patch_external_line(done: &Filled, request: &PatchExternal<'_>) -> Value {
    json!({
        "command": "patch",
        "dry_run": false,
        "from": "external",
        "region_id": request.region,
        // x, y は負の値もある。
        "place": [request.place.x, request.place.y, request.place.w, request.place.h],
        "blob": done.blob,
        "bbox": bbox_json(&done.preview.bbox),
        "tiles": done.preview.tiles,
        "project_revision": done.project_revision,
    })
}

// 貼った結果の 1 行。blob は新しい画像の名前。offset は [dx, dy]。
fn patch_self_line(done: &Filled, request: &PatchSelf) -> Value {
    json!({
        "command": "patch",
        "dry_run": false,
        "from": "self",
        "region_id": request.region,
        // 組の 1 つめと 2 つめを、配列 [dx, dy] にする。
        "offset": [request.offset.0, request.offset.1],
        "blob": done.blob,
        "bbox": bbox_json(&done.preview.bbox),
        "tiles": done.preview.tiles,
        "project_revision": done.project_revision,
    })
}

/// paint checkpoint [name] [--dry-run] [--expected-revision N]: いまの状態（画像と範囲の一覧）を、新しい id（cp-0001 の形）で残す。画像は変わらない（blob は書かない）。
/// --dry-run は、何も書かずに、次の id と、影響する範囲（画像の全体の bbox と触れるタイルの数）だけを返す。
/// # Errors
/// .paint が無い（3）、--expected-revision が違う・ロックを取れない（4）、名前が不正（2）、読めない・書けない（1）。
// run_fill と同じ作り。dry-run は読む側、本番は書く側で開く。
pub fn run_checkpoint(request: &CheckpointRequest, dry_run: bool) -> Result<(), Failure> {
    if dry_run {
        run_checkpoint_preview(request)
    } else {
        run_checkpoint_write(request)
    }
}

// --dry-run。読む側（FsReader、共有ロック）で開く。
fn run_checkpoint_preview(request: &CheckpointRequest) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let planned = checkpoint_preview(&store, request)?;
    println!("{}", planned_line(&planned, "checkpoint"));
    Ok(())
}

// 残す。書くので、排他ロックを取る書く側（FsStore）で開く。
fn run_checkpoint_write(request: &CheckpointRequest) -> Result<(), Failure> {
    let mut store = FsStore::open(Path::new("."))?;
    let saved = checkpoint(&mut store, request)?;
    println!(
        "{}",
        saved_line(&saved, "checkpoint", request.name.as_deref())
    );
    Ok(())
}

/// paint rollback <cp_id> [--dry-run] [--expected-revision N]: 指定したチェックポイントの状態（画像と範囲の一覧）へ戻して、戻した状態を新しい id（cp-0001 の形）で残す。既存のチェックポイントは消さない。
/// --dry-run は、何も書かずに、新しい id と、影響する範囲（画像の全体の bbox と触れるタイルの数）だけを返す。
/// # Errors
/// .paint かチェックポイントか、その blob が無い（3）、--expected-revision が違う・ロックを取れない（4）、blob の中身がハッシュと合わない（5）、読めない・書けない（1）。
// run_checkpoint と同じ作り。dry-run は読む側（戻し先の blob は読んで確かめるが、何も書かない）、本番は書く側で開く。
pub fn run_rollback(request: &RollbackRequest, dry_run: bool) -> Result<(), Failure> {
    if dry_run {
        run_rollback_preview(request)
    } else {
        run_rollback_write(request)
    }
}

// --dry-run。読む側（FsReader、共有ロック）で開く。
fn run_rollback_preview(request: &RollbackRequest) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let planned = rollback_preview(&store, request)?;
    println!("{}", rollback_planned_line(&planned, &request.checkpoint));
    Ok(())
}

// 戻す。書くので、排他ロックを取る書く側（FsStore）で開く。
fn run_rollback_write(request: &RollbackRequest) -> Result<(), Failure> {
    let mut store = FsStore::open(Path::new("."))?;
    let saved = rollback(&mut store, request)?;
    println!("{}", rollback_line(&saved, &request.checkpoint));
    Ok(())
}

// rollback の dry-run の 1 行。checkpoint の dry-run と同じ形に、戻し元の id（restored_from）を足す。
fn rollback_planned_line(planned: &Planned, restored_from: &str) -> Value {
    let mut line = planned_line(planned, "rollback");
    line["restored_from"] = json!(restored_from);
    line
}

// 戻した結果の 1 行。checkpoint_id は戻した状態に付けた新しい id、restored_from は戻し元の id。blob は戻した画像の名前。
fn rollback_line(saved: &Saved, restored_from: &str) -> Value {
    json!({
        "command": "rollback",
        "dry_run": false,
        "checkpoint_id": saved.id,
        "restored_from": restored_from,
        "blob": saved.blob,
        "project_revision": saved.project_revision,
    })
}

// dry-run の結果の 1 行（checkpoint と rollback で共通）。region add の dry-run と同じ形に、新しい id（checkpoint_id）を足す。
fn planned_line(planned: &Planned, command: &str) -> Value {
    let mut line = region_preview_line(&planned.preview, command);
    // Value は、キーで項目を足せる（line["名前"] = 値）。json! は、値を JSON にする。
    line["checkpoint_id"] = json!(planned.id);
    line
}

// 残した（戻した）結果の 1 行。name は、checkpoint のときだけ（rollback は、名前を付けない）。
fn saved_line(saved: &Saved, command: &str, name: Option<&str>) -> Value {
    json!({
        "command": command,
        "dry_run": false,
        "checkpoint_id": saved.id,
        "name": name,
        "blob": saved.blob,
        "project_revision": saved.project_revision,
    })
}

// bbox の JSON。x, y は左上、w, h は幅と高さ（view の --bbox と同じ並び）。
// Value は serde_json の JSON の値。
fn bbox_json(bbox: &Bounds) -> Value {
    // json! は、JSON を書いたとおりに作る。{ } の中に Rust の値をそのまま書ける。
    json!({ "x": bbox.x, "y": bbox.y, "w": bbox.width, "h": bbox.height })
}

// --dry-run の結果の 1 行。
// dry-run では、書いていないので、region_id と project_revision は出さない。
fn region_preview_line(preview: &RegionPreview, command: &str) -> Value {
    json!({
        "command": command,
        "dry_run": true,
        // json! の中に、別の json! の値を入れられる。
        "bbox": bbox_json(&preview.bbox),
        "tiles": preview.tiles,
    })
}

// 範囲を足した結果の 1 行。
// RegionAdded は、足した結果。
fn region_added_line(added: &RegionAdded, feather: f64) -> Value {
    json!({
        "command": "region_add",
        "dry_run": false,
        // json! は値を借りて読むので、String のままでよい。
        "region_id": added.region_id,
        "feather": feather,
        "bbox": bbox_json(&added.preview.bbox),
        "tiles": added.preview.tiles,
        "project_revision": added.project_revision,
    })
}

#[cfg(test)]
mod tests {
    // テストでは、組み立てた JSON を、書いたとおりの json! と比べる。
    // use super::{ ... } の { } の中身は、上の行から順に折り返してある。clone_line を足した（clone の結果の 1 行を作る関数）。
    // smudge_line も足した（引きのばした結果の 1 行を作る関数）。
    use super::{
        Colors, Polygon, Widths, clone_line, external_input_bytes, fill_line, gradient_line,
        init_line, max_input_bytes, parse_bbox, parse_colors, parse_offset, parse_place,
        parse_point, parse_polygon, parse_rgba, parse_sampling, parse_widths, parse_xy,
        patch_external_line, patch_self_line, pick_line, planned_line, region_added_line,
        region_preview_line, rollback_line, rollback_planned_line, round6, saved_line, smudge_line,
        stroke_line,
    };
    // Flip と CloneRequest は、テストで clone の頼み方を作るのに使う。
    use paint_usecase::Flip;
    use paint_usecase::Picked;
    // Shape は、gradient のテストで使う（Radial の形）。
    use paint_usecase::Shape;
    use paint_usecase::clone::CloneRequest;
    use paint_usecase::fill::{Fill, Filled};
    // テストで、gradient_line に渡す頼み方を作る。
    use paint_usecase::gradient::Gradient;
    // テストで、stroke_line に渡す頼み方を作るために使う。
    // テストで、smudge_line に渡す頼み方を作るために使う。
    use paint_usecase::smudge::Smudge;
    use paint_usecase::stroke::Stroke;
    // テストで、頼み方を作る。
    use paint_usecase::Place;
    use paint_usecase::checkpoint::{Planned, Saved};
    // テストで、頼み方を作る。
    use paint_usecase::patch::{PatchExternal, PatchSelf};
    use paint_usecase::pick::PickResult;
    use paint_usecase::region::{RegionAdded, RegionPreview};
    use paint_usecase::store::{ImageRef, Project};
    use paint_usecase::{Bbox, Bounds, Sampling};
    use serde_json::json;

    #[test]
    // 536_870_912 は 512 × 1024 × 1024。
    fn 入力の上限は画素列の上限と同じ値から作る() {
        assert_eq!(max_input_bytes(), 536_870_912);
    }

    #[test]
    fn 外部の_png_ファイルの上限は復号後の上限の_2_倍() {
        // 64MiB × 2 = 134_217_728。
        assert_eq!(external_input_bytes(), 134_217_728);
    }

    #[test]
    fn init_の結果の行は_blob_と大きさと版を持つ() {
        let project = Project {
            checkpoints: Vec::new(),
            image: ImageRef {
                blob: "abc".to_string(),
                height: 3,
                width: 2,
            },
            last_seq: 1,
            next_region: 1,
            project_revision: 1,
            regions: Vec::new(),
        };

        let line = init_line(&project);

        assert_eq!(
            line,
            json!({
                "command": "init", "blob": "abc", "width": 2, "height": 3,
                "project_revision": 1
            })
        );
    }

    #[test]
    fn bbox_は4つの整数をカンマで区切って読む() {
        assert_eq!(
            parse_bbox("1,2,30,40"),
            Ok(Bbox {
                h: 40,
                w: 30,
                x: 1,
                y: 2
            })
        );
    }

    #[test]
    // 007 は 7 として読む（エラー文の「0以上の整数」に合わせる。桁数で断る理由は無い）。
    fn 先頭の0があっても数として読める() {
        assert_eq!(
            parse_bbox("007,01,0,000"),
            Ok(Bbox {
                h: 0,
                w: 0,
                x: 7,
                y: 1
            })
        );
    }

    #[test]
    fn 整数が4つでない_bbox_は読めない() {
        for text in [
            "",
            "1,2,3",
            // 5 つは多い。
            "1,2,3,4,5",
            "1,2,3,x",
            "1,2,3,-4",
            "1,2,3,4.5",
            "1;2;3;4",
            " 1,2,3,4",
            "1, 2,3,4",
            "1,2,3,4 ",
            "+1,2,3,4",
            ",1,2,3",
            "4294967296,0,1,1",
        ] {
            assert!(parse_bbox(text).is_err(), "{text}");
        }
    }

    #[test]
    fn サンプリングは名前で選び知らない名前は読めない() {
        assert_eq!(parse_sampling("lanczos"), Ok(Sampling::Lanczos));
        assert_eq!(parse_sampling("nearest"), Ok(Sampling::Nearest));
        assert!(parse_sampling("bicubic").is_err());
    }

    #[test]
    fn 座標は2つの整数をカンマで区切って読む() {
        assert_eq!(parse_point("3,4"), Ok((3, 4)));
        assert_eq!(parse_point("0,0"), Ok((0, 0)));
    }

    #[test]
    // 007 は 7 として読む（parse_bbox と同じ）。
    fn 先頭の0があっても座標として読める() {
        assert_eq!(parse_point("007,01"), Ok((7, 1)));
        assert_eq!(parse_point("000,0"), Ok((0, 0)));
    }

    #[test]
    fn 整数が2つでない座標は読めない() {
        for text in [
            "",
            "1",
            "1,2,3",
            "a,b",
            "-1,2",
            "1,-2",
            " 1,2",
            "1, 2",
            "+1,2",
            "1.5,2",
            "4294967296,0",
        ] {
            assert!(parse_point(text).is_err(), "{text}");
        }
    }

    #[test]
    fn 小数は6桁に丸めて負のゼロは0にする() {
        assert_eq!(round6(0.123_456_789), 0.123_457);
        assert_eq!(round6(-0.000_000_4).to_string(), "0");
        assert_eq!(round6(1.0), 1.0);
    }

    #[test]
    fn pick_の結果の行は座標と色の3通りと版を持つ() {
        let result = PickResult {
            picked: Picked {
                alpha: 128,
                linear: [1.0, 0.000_000_1, 0.5],
                oklab: [0.627_955_44, -0.000_000_2, 0.125_846_5],
                srgb: [255, 0, 128],
            },
            project_revision: 3,
            x: 7,
            y: 9,
        };

        let line = pick_line(&result);

        assert_eq!(
            line,
            json!({
                "command": "pick", "x": 7, "y": 9,
                "srgb": { "r": 255, "g": 0, "b": 128 },
                "alpha": 128,
                "linear": { "r": 1.0, "g": 0.0, "b": 0.5 },
                "oklab": { "l": 0.627_955, "a": 0.0, "b": 0.125_847 },
                "project_revision": 3
            })
        );
    }

    #[test]
    // assert_eq! で、読んだ結果（Ok(Polygon(..))）を、期待どおりの値と比べる。5e1 は 50.0 と同じ書き方。
    fn 多角形は空白で区切った_x_y_の並びで読む() {
        assert_eq!(
            parse_polygon("1,2 3.5,-4 5e1,6"),
            Ok(Polygon(vec![(1.0, 2.0), (3.5, -4.0), (50.0, 6.0)]))
        );
    }

    #[test]
    fn 点の区切りの空白は何個でも前後にあってもよい() {
        assert_eq!(
            parse_polygon("  1,2   3,4\t5,6 "),
            Ok(Polygon(vec![(1.0, 2.0), (3.0, 4.0), (5.0, 6.0)]))
        );
    }

    #[test]
    // [ ... ] の配列を for で回し、1 つずつ is_err() で失敗を確かめる。{text} は、失敗したときに出す文に値を入れる。
    fn 点が_x_y_の形でない多角形は読めない() {
        for text in [
            "1,2 3",
            "1,2 3,4,5",
            "a,b 1,2",
            "1,2 3,",
            ",1 2,3",
            "1;2 3;4",
            "1, 2",
        ] {
            assert!(parse_polygon(text).is_err(), "{text}");
        }
    }

    #[test]
    // 点の数や面積は、ここでは確かめない（範囲を作るときに paint-domain が確かめる）。
    fn 空の多角形や2点の多角形も読むだけならできる() {
        assert_eq!(parse_polygon(""), Ok(Polygon(Vec::new())));
        assert_eq!(
            parse_polygon("1,2 3,4"),
            Ok(Polygon(vec![(1.0, 2.0), (3.0, 4.0)]))
        );
    }

    // テストで使う、決まった範囲。
    fn bounds() -> Bounds {
        Bounds {
            height: 5,
            width: 7,
            x: 1,
            y: 2,
        }
    }

    #[test]
    fn dry_run_の結果の行は_bbox_とタイルの数だけを持つ() {
        let preview = RegionPreview {
            bbox: bounds(),
            tiles: 3,
        };

        let line = region_preview_line(&preview, "region_add");

        assert_eq!(
            line,
            json!({
                "command": "region_add", "dry_run": true,
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3
            })
        );
    }

    #[test]
    fn checkpoint_の_dry_run_の行は新しい_id_と_bbox_とタイルの数を持つ() {
        let planned = Planned {
            id: "cp-0004".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
        };

        let line = planned_line(&planned, "checkpoint");

        assert_eq!(
            line,
            json!({
                "command": "checkpoint", "dry_run": true, "checkpoint_id": "cp-0004",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3
            })
        );
    }

    #[test]
    fn checkpoint_の結果の行は_id_と名前と_blob_と版を持つ() {
        let saved = Saved {
            blob: "abc".to_string(),
            id: "cp-0002".to_string(),
            project_revision: 6,
        };

        let named = saved_line(&saved, "checkpoint", Some("下書き"));
        let unnamed = saved_line(&saved, "checkpoint", None);

        assert_eq!(
            named,
            json!({
                "command": "checkpoint", "dry_run": false, "checkpoint_id": "cp-0002",
                "name": "下書き", "blob": "abc", "project_revision": 6
            })
        );
        assert_eq!(unnamed["name"], json!(null));
    }

    #[test]
    fn rollback_の_dry_run_の行は新しい_id_と戻し元と_bbox_とタイルの数を持つ() {
        let planned = Planned {
            id: "cp-0004".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
        };

        let line = rollback_planned_line(&planned, "cp-0001");

        assert_eq!(
            line,
            json!({
                "command": "rollback", "dry_run": true, "checkpoint_id": "cp-0004",
                "restored_from": "cp-0001",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3
            })
        );
    }

    #[test]
    fn rollback_の結果の行は新しい_id_と戻し元と_blob_と版を持つ() {
        let saved = Saved {
            blob: "abc".to_string(),
            id: "cp-0005".to_string(),
            project_revision: 9,
        };

        let line = rollback_line(&saved, "cp-0002");

        assert_eq!(
            line,
            json!({
                "command": "rollback", "dry_run": false, "checkpoint_id": "cp-0005",
                "restored_from": "cp-0002", "blob": "abc", "project_revision": 9
            })
        );
    }

    #[test]
    fn 範囲を足した結果の行は_id_と_bbox_とタイルの数と版を持つ() {
        let added = RegionAdded {
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 8,
            region_id: "r4".to_string(),
        };

        let line = region_added_line(&added, 1.5);

        assert_eq!(
            line,
            json!({
                "command": "region_add", "dry_run": false,
                "region_id": "r4", "feather": 1.5,
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 8
            })
        );
    }
    #[test]
    // assert_eq! で、Ok(配列) を、期待どおりの値と比べる。
    fn 色は_6桁と8桁で読み_8桁めが透明度() {
        assert_eq!(parse_rgba("#ff8000"), Ok([255, 128, 0, 255]));
        assert_eq!(parse_rgba("#FF800040"), Ok([255, 128, 0, 64]));
    }

    #[test]
    // expect_err は、Err の中身を取り出す（Ok なら、テストを止める）。contains は、文字が含まれるか。
    fn 読めない色はどこが悪いかを伝えるメッセージになる() {
        let cases = [
            ("ff0000", "先頭に #"),
            ("#ff00", "6 つ"),
            ("#gg0000", "16 進の数字"),
        ];
        for (text, hint) in cases {
            let message = parse_rgba(text).expect_err("読めない");

            assert!(message.contains(hint), "{message}");
            assert!(message.contains(text), "{message}");
        }
    }

    #[test]
    fn dry_run_の行は_fill_でも_bbox_とタイルの数だけを持つ() {
        let preview = RegionPreview {
            bbox: bounds(),
            tiles: 3,
        };

        let line = region_preview_line(&preview, "fill");

        assert_eq!(
            line,
            json!({
                "command": "fill", "dry_run": true,
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3
            })
        );
    }

    #[test]
    fn 塗った結果の行は範囲と色と新しい_blob_と版を持つ() {
        let filled = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        let request = Fill {
            color: [1, 171, 255, 0],
            expected_revision: None,
            region: "r2".to_string(),
        };

        let line = fill_line(&filled, &request);

        assert_eq!(
            line,
            json!({
                "command": "fill", "dry_run": false,
                "region_id": "r2", "color": "#01abff00", "blob": "abc",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 9
            })
        );
    }
    #[test]
    // stroke_line が作った JSON を、期待する JSON と比べる。
    fn 引いた結果の行は_fill_と同じ項目から範囲の_id_を除き点と太さとぼかしを足す() {
        let drawn = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        let request = Stroke {
            // 色は [R, G, B, A]。16 進にすると 01 ab ff 00（透明度 0）。
            color: [1, 171, 255, 0],
            expected_revision: None,
            feather: 0.5,
            // vec![...] で Vec を作る。点は (x, y) の組。負の座標もそのまま出る。
            points: vec![(1.0, 2.5), (-3.0, 4.0)],
            region: None,
            widths: vec![2.0, 0.0],
        };

        // JSON の値（Value）を受け取る。
        let line = stroke_line(&drawn, &request);

        assert_eq!(
            line,
            json!({
                // 期待する JSON を json! で書いて、assert_eq! で比べる（Value どうしは中身で比べられる）。
                "command": "stroke", "dry_run": false,
                "points": [[1.0, 2.5], [-3.0, 4.0]], "widths": [2.0, 0.0],
                "color": "#01abff00", "feather": 0.5, "blob": "abc",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 9
            })
        );
    }

    #[test]
    fn 引きのばした結果の行は_fill_と同じ項目から範囲の_id_を除き点と太さと_strength_を足す() {
        // 結果（Filled）を直接作る。blob は文字、preview は bbox とタイルの数。bounds() は、このテストの補助（x 1・y 2・幅 7・高さ 5 の四角）。
        let smeared = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        // 頼み方（Smudge）を直接作る。点には負の値（-3.0）も入れて、そのまま JSON に書かれることを確かめる。
        let request = Smudge {
            expected_revision: None,
            points: vec![(1.0, 2.5), (-3.0, 4.0)],
            region: None,
            strength: 0.75,
            width: 9.0,
        };

        // smudge_line は、結果と頼み方から、標準出力に出す 1 行（JSON の値）を作る。&smeared と &request は借りて渡す。
        let line = smudge_line(&smeared, &request);

        // JSON の値どうしを比べる。右の json! は、期待する形。fill と同じ項目に、points・width・strength が足されていて、region_id は無い。
        assert_eq!(
            line,
            json!({
                "command": "smudge", "dry_run": false,
                "points": [[1.0, 2.5], [-3.0, 4.0]], "width": 9.0, "strength": 0.75,
                "blob": "abc",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 9
            })
        );
    }

    #[test]
    fn stroke_と_smudge_の行は範囲を付けたときだけ_region_id_を足す() {
        let done = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        let stroke = Stroke {
            color: [1, 171, 255, 0],
            expected_revision: None,
            feather: 0.5,
            points: vec![(1.0, 2.5), (-3.0, 4.0)],
            region: Some("r2".to_string()),
            widths: vec![2.0],
        };
        let smudge = Smudge {
            expected_revision: None,
            points: vec![(1.0, 2.5), (-3.0, 4.0)],
            region: Some("r2".to_string()),
            strength: 0.75,
            width: 9.0,
        };

        assert_eq!(stroke_line(&done, &stroke)["region_id"], "r2");
        assert_eq!(smudge_line(&done, &smudge)["region_id"], "r2");
    }

    #[test]
    // clone_line が、fill と同じ項目に、元・先・回転・反転を足した JSON を作るか。
    fn 写した結果の行は_fill_と同じ項目に元と先と回転と反転を足す() {
        // Filled は、結果の型。テストでは、値を手で作る（blob・プレビュー・版）。
        let done = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                // bounds() は、テストで使う Bounds を作る補助。
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        // clone の頼み方を、手で作る。
        let request = CloneRequest {
            // 点は (x, y) の組。負の数も書ける。
            dest: (-3.0, 4.5),
            expected_revision: None,
            // Flip::Vertical は、enum の形を :: で指す書き方。
            flip: Flip::Vertical,
            region: "r2".to_string(),
            rotate: -90.5,
            source: (1.0, 2.5),
        };

        // 2 つとも借りて渡す。戻り値は JSON の値。
        let line = clone_line(&done, &request);

        // line と、json! で書いた期待する JSON を比べる。
        assert_eq!(
            line,
            json!({
                "command": "clone", "dry_run": false, "region_id": "r2",
                "source": [1.0, 2.5], "dest": [-3.0, 4.5],
                "rotate": -90.5, "flip": "vertical", "blob": "abc",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 9
            })
        );
    }

    #[test]
    fn 塗った結果の行は_fill_と同じ項目に色の並びと形と始まりと終わりを足す() {
        // 塗った結果（blob の名前・bbox とタイルの数・版）を、直接作る。bounds() は、テスト用の bbox を返す補助の関数。
        let painted = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        // 頼み方も直接作る。色は [R, G, B, A] の 4 つの数。座標は負の数も書ける。
        let request = Gradient {
            colors: vec![[1, 171, 255, 0], [0, 0, 255, 255]],
            end: (-3.0, 4.5),
            expected_revision: None,
            region: "r2".to_string(),
            shape: Shape::Radial,
            start: (1.0, 2.5),
        };

        let line = gradient_line(&painted, &request);

        // assert_eq!(左, 右) は、等しくなければテストを落とす。右は、期待する JSON を json! で書いたもの。#01abff00 は [1, 171, 255, 0] を小文字 8 桁にしたもの。
        assert_eq!(
            line,
            json!({
                "command": "gradient", "dry_run": false, "region_id": "r2",
                "colors": ["#01abff00", "#0000ffff"], "shape": "radial",
                "start": [1.0, 2.5], "end": [-3.0, 4.5], "blob": "abc",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 9
            })
        );
    }

    #[test]
    fn 色は空白で区切った_rrggbb_か_rrggbbaa_で読み_数は読む側では確かめない() {
        // 大文字の 16 進（FF）も読める。Ok(値) と比べるので、Result 全体を assert_eq! で比べられる。
        assert_eq!(
            parse_colors("#ff0000 #0000FF80"),
            Ok(Colors(vec![[255, 0, 0, 255], [0, 0, 255, 128]]))
        );
        // 前後の空白は無視する。1 色でも、ここでは断らない（数は塗るときに確かめる）。
        assert_eq!(
            parse_colors(" #ff0000  "),
            Ok(Colors(vec![[255, 0, 0, 255]]))
        );
        // 空の文字は、色が 0 個の Colors になる。Vec::new() は空の Vec。
        assert_eq!(parse_colors(""), Ok(Colors(Vec::new())));
        // 読めない例を 1 つずつ試す。色でない文字・# が無い・区切りがカンマ・桁が足りない。
        for text in ["#ff0000 red", "ff0000 #00ff00", "#ff0000,#00ff00", "#ff00"] {
            // expect_err は、Err なら中身（文）を取り出し、Ok ならテストを落とす（expect の反対）。
            let message = parse_colors(text).expect_err("読めない");

            // contains は、文字が含まれるか。落ちたとき、文を出す。
            assert!(message.contains("#rrggbb"), "{message}");
        }
    }

    #[test]
    fn 始まりと終わりは_x_y_の2つの数で読み_有限かどうかは読む側では確かめない() {
        // 小数と負の数、指数の書き方（1e2 は 100）も読める。
        assert_eq!(parse_xy("1.5,-2"), Ok((1.5, -2.0)));
        assert_eq!(parse_xy("1e2,0"), Ok((100.0, 0.0)));
        // "inf" は無限大として読める（有限かどうかは、塗るときに確かめる）。is_ok_and(|(x, _)| 条件) は、Ok で、中身が条件を満たすなら true。|(x, _)| は組を分けて、2 つ目は使わない。
        assert!(parse_xy("inf,0").is_ok_and(|(x, _)| x.is_infinite()));
        // 読めない例。空・数が 1 つ・3 つ・数でない・区切りが空白・カンマのあとに空白。
        for text in ["", "1", "1,2,3", "a,b", "1 2", "1, 2"] {
            let message = parse_xy(text).expect_err("読めない");

            // 文に、受け取った値（text）が入っている。
            assert!(message.contains(text), "{message}");
        }
    }

    #[test]
    // 読めるものと読めないものを、1 つずつ確かめる。
    fn 太さはカンマで区切った数で読み_数でなければ読めない() {
        // Ok(...) どうしを比べる。Widths は PartialEq を derive してあるので、== で比べられる。
        assert_eq!(parse_widths("1,4.5,0"), Ok(Widths(vec![1.0, 4.5, 0.0])));
        // 負の数も、読むだけならよい（範囲の確かめは、線を作るときにする）。
        assert_eq!(parse_widths("-2"), Ok(Widths(vec![-2.0])));
        // 読めない文の配列。空・空の要素・空白つき・数でない・末尾のカンマ。
        for text in ["", "1,,2", "1, 2", "a", "1,2,"] {
            // expect_err は、Err のときだけ中身（エラーの文）を返す。Ok ならテストが失敗する（expect の反対）。
            let message = parse_widths(text).expect_err("読めない");

            // エラーの文に、受け取った値が入っている。contains は、文字が含まれるか。
            assert!(message.contains(text), "{message}");
        }
    }

    #[test]
    // i32::MIN と i32::MAX は、i32 の最小と最大の値。
    fn offset_は符号つきの整数2つで読む() {
        assert_eq!(parse_offset("3,4"), Ok((3, 4)));
        // + の付いた数も読める。結果は Ok の中の組。
        assert_eq!(parse_offset("-3,+4"), Ok((-3, 4)));
        assert_eq!(parse_offset("0,0"), Ok((0, 0)));
        assert_eq!(
            parse_offset("-2147483648,2147483647"),
            Ok((i32::MIN, i32::MAX))
        );
    }

    #[test]
    // 読めない書き方を並べて、全部が Err になることを確かめる。
    fn 読めない_offset_は読めない() {
        for text in [
            "",
            "1",
            "1,2,3",
            "a,b",
            "1.5,2",
            " 1,2",
            "1, 2",
            "1,2 ",
            "1;2",
            ",1",
            "1,",
            "2147483648,0",
            "0,-2147483649",
            "--1,2",
            // 指数の書き方も、整数ではないので読めない。
            "1e2,3",
        ] {
            // {text:?} は、空白も見える形で埋める。
            assert!(parse_offset(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn 貼った結果の行は範囲と_offset_と新しい_blob_と版を持つ() {
        // ユースケースの結果の値を、手で作る。
        let done = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        let request = PatchSelf {
            expected_revision: None,
            offset: (-3, 12),
            region: "r2".to_string(),
        };

        let line = patch_self_line(&done, &request);

        assert_eq!(
            line,
            json!({
                "command": "patch", "dry_run": false, "from": "self",
                "region_id": "r2", "offset": [-3, 12], "blob": "abc",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 9
            })
        );
    }

    #[test]
    // クロージャで、Place を作る書き方を短くする。
    fn place_は_x_y_w_h_の整数4つで読む() {
        // |x, y, w, h| ... は、引数を 4 つ取るクロージャ（その場で書く無名関数）。
        let place = |x, y, w, h| Place { h, w, x, y };

        assert_eq!(parse_place("10,20,30,40"), Ok(place(10, 20, 30, 40)));
        assert_eq!(parse_place("-5,-6,3,4"), Ok(place(-5, -6, 3, 4)));
        assert_eq!(parse_place("0,0,1,1"), Ok(place(0, 0, 1, 1)));
        assert_eq!(
            parse_place("-2147483648,2147483647,4294967295,4294967295"),
            Ok(place(i32::MIN, i32::MAX, u32::MAX, u32::MAX))
        );
    }

    #[test]
    // 読めない書き方を並べて、全部が Err になることを確かめる。
    fn 読めない_place_は読めない() {
        for text in [
            "",
            "1,2,3",
            "1,2,3,4,5",
            // 幅 0 と高さ 0 は、貼るものが無いので断る。
            "1,2,0,4",
            "1,2,3,0",
            // 幅と高さは符号なし。
            "1,2,-3,4",
            "1,2,3,-4",
            "a,b,c,d",
            "1.5,2,3,4",
            " 1,2,3,4",
            "1, 2,3,4",
            "1,2,3,4 ",
            "2147483648,0,1,1",
            "0,-2147483649,1,1",
            // u32 の最大（4294967295）を超える。
            "0,0,4294967296,1",
            "1;2;3;4",
        ] {
            assert!(parse_place(text).is_err(), "{text:?}");
        }
    }

    #[test]
    // x が負の place でも、そのまま出ることを確かめる。
    fn 外部の画像を貼った結果の行は範囲と_place_と新しい_blob_と版を持つ() {
        let done = Filled {
            blob: "abc".to_string(),
            preview: RegionPreview {
                bbox: bounds(),
                tiles: 3,
            },
            project_revision: 9,
        };
        // 頼み方に入れるだけの、1×1 の画像。
        let external = paint_usecase::Image::new(1, 1, vec![0, 0, 0, 255]).expect("作れる");
        let request = PatchExternal {
            expected_revision: None,
            external: &external,
            place: Place {
                h: 20,
                w: 30,
                x: -4,
                y: 7,
            },
            region: "r2".to_string(),
        };

        let line = patch_external_line(&done, &request);

        assert_eq!(
            line,
            json!({
                "command": "patch", "dry_run": false, "from": "external",
                "region_id": "r2", "place": [-4, 7, 30, 20], "blob": "abc",
                "bbox": { "x": 1, "y": 2, "w": 7, "h": 5 },
                "tiles": 3, "project_revision": 9
            })
        );
    }
}
