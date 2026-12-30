// 本物の paint を、空の一時フォルダで動かして、終了コードと出力とファイルを確かめる（E2E）。
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
// Instant を足して取り込む。Instant は「ある瞬間の時刻」で、Instant::now() で作り、elapsed() で、そこからの経過時間を測れる。Duration は時間の長さ。
use std::time::{Duration, Instant, SystemTime};

// テストで使う画像の大きさ（4×3）。
const WIDTH: u32 = 4;
const HEIGHT: u32 = 3;

// 画像の中に収まる、見本用の四角形（x は 0.5〜3.5、y は 0.5〜2.5）。
const SQUARE: &str = "0.5,0.5 3.5,0.5 3.5,2.5 0.5,2.5";

// region add --smooth のテストで、順に通る 4 つの点（60×40 の画像の中）。
// const は定数。&str は借りた文字。点は x,y を空白でつなぐ。
const RING: &str = "10,8 50,10 45,32 14,30";

// region add の引数の誤り。(引数, 期待する error.kind) の組を並べる。
const BAD_REGION_ARGS: [(&[&str], &str); 15] = [
    (
        &["region", "add", "--polygon", "0,0 1,1", "--feather", "0"],
        "invalid_input",
    ),
    (
        &[
            "region",
            "add",
            "--polygon",
            "0,0 1,1 2,2",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    (
        &["region", "add", "--polygon", SQUARE, "--feather", "-1"],
        "invalid_input",
    ),
    (
        &["region", "add", "--polygon", SQUARE, "--feather", "1001"],
        "invalid_input",
    ),
    (
        &["region", "add", "--polygon", SQUARE, "--feather", "NaN"],
        "invalid_input",
    ),
    (
        &["region", "add", "--polygon", SQUARE, "--feather", "inf"],
        "invalid_input",
    ),
    (
        &[
            "region",
            "add",
            "--polygon",
            "10,10 12,10 12,12",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    (
        &[
            "region",
            "add",
            "--polygon",
            "0,0 NaN,1 2,2",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    (
        &[
            "region",
            "add",
            "--polygon",
            "0,0 1e10,1 2,2",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    (&["region", "add", "--feather", "0"], "usage"),
    (&["region", "add", "--polygon", SQUARE], "usage"),
    (
        &[
            "region",
            "add",
            "--polygon",
            "0,0 1,1 x,y",
            "--feather",
            "0",
        ],
        "usage",
    ),
    (
        &[
            "region",
            "add",
            "--polygon",
            "0,0,1 1,1 2,2",
            "--feather",
            "0",
        ],
        "usage",
    ),
    (
        &["region", "add", "--polygon", SQUARE, "--feather", "abc"],
        "usage",
    ),
    (
        &["region", "add", "--polygon", "", "--feather", "0"],
        "invalid_input",
    ),
];

// fill の引数の誤り。(引数, 期待する error.kind)。--region r1 の範囲は、見本の画像（4×3）に足してある前提。
const BAD_FILL_ARGS: [(&[&str], &str); 9] = [
    (&["fill", "--region", "r1", "--color", "ff0000"], "usage"),
    (&["fill", "--region", "r1", "--color", "#ff"], "usage"),
    (&["fill", "--region", "r1", "--color", "#gg0000"], "usage"),
    (&["fill", "--region", "r1", "--color", "#ff00000"], "usage"),
    (
        &["fill", "--region", "r1", "--color", "#ff0000001"],
        "usage",
    ),
    (&["fill", "--region", "r1", "--color", ""], "usage"),
    (&["fill", "--region", "r1"], "usage"),
    (&["fill", "--color", "#ff0000"], "usage"),
    (
        &["fill", "--region", "r1", "--color", "#ff0000", "extra"],
        "usage",
    ),
];

// patch の引数の誤り。(引数, 期待する error.kind)。範囲 r1 は、足してある前提。
// [T; 13] は、T が 13 個の配列。ここでの T は、(引数の並び, 期待する kind) の組。&[&str] は、文字の並びを借りたもの。
const BAD_PATCH_ARGS: [(&[&str], &str); 13] = [
    (
        &["patch", "--region", "r1", "--from", "self", "--offset", "1"],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "1,2,3",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "1.5,2",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "a,b",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "1, 2",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", " 1,2",
        ],
        "usage",
    ),
    (
        &["patch", "--region", "r1", "--from", "self", "--offset", ""],
        "usage",
    ),
    (
        &[
            "patch",
            "--region",
            "r1",
            "--from",
            "self",
            "--offset",
            "2147483648,0",
        ],
        "usage",
    ),
    // --offset が無いと、clap が引数エラーにする。
    (&["patch", "--region", "r1", "--from", "self"], "usage"),
    // --from が無い。
    (&["patch", "--region", "r1", "--offset", "1,2"], "usage"),
    (
        &[
            "patch", "--region", "r1", "--from", "nowhere", "--offset", "1,2",
        ],
        "usage",
    ),
    // --region が無い。
    (&["patch", "--from", "self", "--offset", "1,2"], "usage"),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "1,2", "extra",
        ],
        "usage",
    ),
];

// patch --from external の引数の誤り。(引数, 期待する error.kind)。--path は ext.png（無くてもよい。引数の誤りは、ファイルを読む前に見つかる）。
const BAD_PATCH_EXTERNAL_ARGS: [(&[&str], &str); 17] = [
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "1,2,3",
        ],
        "usage",
    ),
    (
        &[
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "ext.png",
            "--place",
            "1,2,3,4,5",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "1,2,0,4",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "1,2,3,0",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "1,2,-3,4",
        ],
        "usage",
    ),
    (
        &[
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "ext.png",
            "--place",
            "1.5,2,3,4",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "a,b,c,d",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "1, 2,3,4",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place", "",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--place", "1,2,3,4",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "1,2,3,4", "--offset", "1,2",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--offset", "1,2",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "1,2", "--path", "ext.png",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "1,2", "--place", "1,2,3,4",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--path", "ext.png", "--place", "1,2,3,4",
        ],
        "usage",
    ),
    (
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place",
            "1,2,3,4", "extra",
        ],
        "usage",
    ),
];

// y = 10 を x = 8 から 32 まで引く、太さ 4 の赤い線の引数。
// [&str; 9] は、借りた文字が 9 個の配列。const は変わらない値。--points の値 "8,10 32,10" は空白を含むが、引数としては 1 つ。
const RED_LINE: [&str; 9] = [
    "stroke",
    "--points",
    "8,10 32,10",
    "--width",
    "4",
    "--color",
    "#ff0000",
    "--feather",
    "0",
];

// stroke の引数の誤り。(引数, 期待する error.kind)。画像は 40×20（init_back）の前提。
// BAD_PATCH_EXTERNAL_ARGS と同じ形（上で説明済み）。(引数の並び, error.kind) の組が 21 個。usage は clap が断る誤り、invalid_input は、読めたあとにユースケースが断る誤り。
const BAD_STROKE_ARGS: [(&[&str], &str); 21] = [
    // --feather が無い（必須）。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
        ],
        "usage",
    ),
    // --points が無い。
    (
        &[
            "stroke",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "usage",
    ),
    // --width が無い。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "usage",
    ),
    // --color が無い。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "4",
            "--feather",
            "0",
        ],
        "usage",
    ),
    // 色が名前（#rrggbb の形でない）。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "4",
            "--color",
            "red",
            "--feather",
            "0",
        ],
        "usage",
    ),
    // 点が数でない。
    (
        &[
            "stroke",
            "--points",
            "8,10 x,y",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "usage",
    ),
    // 太さが数でない。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "a",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "usage",
    ),
    // ぼかしが数でない。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "z",
        ],
        "usage",
    ),
    // ここから下は、引数としては読めて、ユースケースが断る（invalid_input）。--points が空。
    (
        &[
            "stroke",
            "--points",
            "",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 同じ点が続く。
    (
        &[
            "stroke",
            "--points",
            "8,10 8,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 太さが 0。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "0",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 太さが全部 0。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "0,0,0",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 太さが上限（1000）より大きい。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "1001",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 太さが負。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "-1",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 太さが NaN（数でない特別な値）。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "NaN",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 点が 1 つなのに、太さが 2 個。
    (
        &[
            "stroke",
            "--points",
            "8,10",
            "--width",
            "2,3",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // ぼかしが負。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "-1",
        ],
        "invalid_input",
    ),
    // ぼかしが上限より大きい。
    (
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "1001",
        ],
        "invalid_input",
    ),
    // 点の座標が NaN。
    (
        &[
            "stroke",
            "--points",
            "NaN,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 点の座標が大きすぎる（1e10 は 10 の 10 乗）。
    (
        &[
            "stroke",
            "--points",
            "1e10,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
    // 線が画像（40×20）に届かない。
    (
        &[
            "stroke",
            "--points",
            "500,500 600,500",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        "invalid_input",
    ),
];

// 画像（40×20）の全体を覆う範囲。
// const は、変わらない値。&str は借りた文字（コードに書いた文字）。"x,y x,y ..." の形で、--polygon に渡す。
const WHOLE: &str = "0,0 40,0 40,20 0,20";

// 画像の中に収まる、ぼかし付き（σ 1 → 半径 3）の範囲。
const BOX: &str = "10,5 30,5 30,15 10,15";

// 赤から青へ、左端の画素の中心（0.5, 10）から右端の画素の中心（39.5, 10）まで塗る引数。範囲 r1 は足してある前提。
// [&str; 9] は、文字 9 個の配列（個数は型の一部）。paint にそのまま渡す引数の並び。
const RED_TO_BLUE: [&str; 9] = [
    "gradient",
    "--region",
    "r1",
    "--colors",
    "#ff0000 #0000ff",
    "--start",
    "0.5,10",
    "--end",
    "39.5,10",
];

// gradient の引数の誤り。(引数, 期待する error.kind)。範囲 r1 は、40×20 の画像に足してある前提。
// BAD_STROKE_ARGS と同じ形（上で説明済み）。(引数の並び, error.kind) の組が 20 個。usage は clap が断る誤り、invalid_input などは、読めたあとにユースケースが断る誤り。
const BAD_GRADIENT_ARGS: [(&[&str], &str); 20] = [
    // 最初の 10 個は、clap が引数として断る（usage、終了コード 2）。
    // --region が無い。
    (
        &[
            "gradient",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
            "--end",
            "1,0",
        ],
        "usage",
    ),
    // --colors が無い。
    (
        &[
            "gradient", "--region", "r1", "--start", "0,0", "--end", "1,0",
        ],
        "usage",
    ),
    // --start が無い。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--end",
            "1,0",
        ],
        "usage",
    ),
    // --end が無い。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
        ],
        "usage",
    ),
    // 色の 1 つが名前（#rrggbb の形でない）。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 blue",
            "--start",
            "0,0",
            "--end",
            "1,0",
        ],
        "usage",
    ),
    // 色に # が無い。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "ff0000 0000ff",
            "--start",
            "0,0",
            "--end",
            "1,0",
        ],
        "usage",
    ),
    // start が数でない（x,y）。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "x,y",
            "--end",
            "1,0",
        ],
        "usage",
    ),
    // start が 3 つの数（[x, y] でない）。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0,0",
            "--end",
            "1,0",
        ],
        "usage",
    ),
    // shape が知らない名前（conic）。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
            "--end",
            "1,0",
            "--shape",
            "conic",
        ],
        "usage",
    ),
    // shape の大文字小文字が違う（Linear）。名前は小文字だけ。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
            "--end",
            "1,0",
            "--shape",
            "Linear",
        ],
        "usage",
    ),
    // ここから下は、引数としては読めて、ユースケースが断る（invalid_input）。色が 1 色。
    (
        &[
            "gradient", "--region", "r1", "--colors", "#ff0000", "--start", "0,0", "--end", "1,0",
        ],
        "invalid_input",
    ),
    // 色が 0 色。
    (
        &[
            "gradient", "--region", "r1", "--colors", "", "--start", "0,0", "--end", "1,0",
        ],
        "invalid_input",
    ),
    // 色が 17 色。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#000000 #000001 #000002 #000003 #000004 #000005 #000006 #000007 #000008 #000009 #00000a #00000b #00000c #00000d #00000e #00000f #000010",
            "--start",
            "0,0",
            "--end",
            "1,0",
        ],
        "invalid_input",
    ),
    // start と end が同じ。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "5,5",
            "--end",
            "5,5",
        ],
        "invalid_input",
    ),
    // 同じ点を、違う書き方で。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "5,5",
            "--end",
            "5.0,5e0",
        ],
        "invalid_input",
    ),
    // start が NaN。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "NaN,0",
            "--end",
            "1,0",
        ],
        "invalid_input",
    ),
    // end が無限大。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
            "--end",
            "0,inf",
        ],
        "invalid_input",
    ),
    // end が -inf。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
            "--end",
            "-inf,0",
        ],
        "invalid_input",
    ),
    // 範囲が無い。
    (
        &[
            "gradient",
            "--region",
            "r9",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
            "--end",
            "1,0",
        ],
        "not_found",
    ),
    // 版が違う。
    (
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,0",
            "--end",
            "1,0",
            "--expected-revision",
            "99",
        ],
        "conflict",
    ),
];

// apply のテストで使う操作。すべての op を 1 回以上使う。SOURCE は、貼る外部の画像の blob の名前に置きかえる。
// r##"..."## は、中の " や # をそのまま書ける文字列。
const APPLY_OPS: &str = r##"{"op":"region_add","region":{"id":"r1","polygon":[[0.5,0.5],[3.5,0.5],[3.5,2.5],[0.5,2.5]],"feather":0.5}}
{"op":"checkpoint","name":"前"}
{"op":"fill","region":"r1","color":"#ff000080"}
{"op":"patch_self","region":"r1","offset":[1,0]}
{"op":"patch_external","region":"r1","source":{"blob":"SOURCE","width":4,"height":3},"place":[0,0,2,2]}

{"op":"region_add","region":{"polygon":[[0,0],[2,0],[2,2]],"feather":0}}
{"op":"rollback","restored_from":"cp-0001","id":"cp-0002"}
{"op":"region_add","region":{"polygon":[[0,0],[2,0],[2,2]],"feather":0}}
"##;

// clone の引数（--region r1 --source 12,9 --dest 10,8）。init_opaque_with_region（40×30、範囲 r1 は x 10〜20・y 8〜16）が前提。コピー元 = コピー先 + (2, 1)。
// [&str; 7] は、文字 7 個の配列（個数は型の一部。RED_TO_BLUE と同じ）。paint にそのまま渡す引数の並び。
const CLONE_SHIFT: [&str; 7] = [
    "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8",
];

// clone の引数の誤り。(引数, 期待する error.kind)。init_opaque_with_region の画像と範囲 r1 が前提。
// BAD_GRADIENT_ARGS と同じ形（説明済み）。(引数の並び, error.kind) の組が 19 個。usage は clap が断る誤り、invalid_input などは、読めたあとにユースケースが断る誤り。
const BAD_CLONE_ARGS: [(&[&str], &str); 19] = [
    // clap が引数として断る（usage、終了コード 2）。--region が無い。
    // (a, b) は組。&[ ... ] は、配列を借りた並び（&[&str]）。
    (&["clone", "--source", "12,9", "--dest", "10,8"], "usage"),
    (&["clone", "--region", "r1", "--dest", "10,8"], "usage"),
    (&["clone", "--region", "r1", "--source", "12,9"], "usage"),
    // --source が x,y の形でない。
    (
        &[
            "clone", "--region", "r1", "--source", "12", "--dest", "10,8",
        ],
        "usage",
    ),
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "a,b",
        ],
        "usage",
    ),
    // --rotate が数でない。
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--rotate", "ninety",
        ],
        "usage",
    ),
    // --flip が知らない名前（none も付けられない）。
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--flip", "both",
        ],
        "usage",
    ),
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--flip", "none",
        ],
        "usage",
    ),
    // 知らない引数。
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--offset", "2,1",
        ],
        "usage",
    ),
    // ここから、読めたあとにユースケースが断る誤り（invalid_input、終了コード 2）。--rotate が -360〜360 の外。
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--rotate", "360.5",
        ],
        "invalid_input",
    ),
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--rotate", "-361",
        ],
        "invalid_input",
    ),
    // 有限でない。
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--rotate", "NaN",
        ],
        "invalid_input",
    ),
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,8", "--rotate", "inf",
        ],
        "invalid_input",
    ),
    (
        &[
            "clone", "--region", "r1", "--source", "inf,9", "--dest", "10,8",
        ],
        "invalid_input",
    ),
    (
        &[
            "clone", "--region", "r1", "--source", "12,9", "--dest", "10,NaN",
        ],
        "invalid_input",
    ),
    // 範囲を元の側に移した四角が、画像に全く重ならない。
    (
        &[
            "clone", "--region", "r1", "--source", "1012,9", "--dest", "10,8",
        ],
        "invalid_input",
    ),
    (
        &[
            "clone", "--region", "r1", "--source", "12,-1009", "--dest", "10,8",
        ],
        "invalid_input",
    ),
    // 無い範囲は 3、版の違いは 4。
    (
        &[
            "clone", "--region", "r9", "--source", "12,9", "--dest", "10,8",
        ],
        "not_found",
    ),
    (
        &[
            "clone",
            "--region",
            "r1",
            "--source",
            "12,9",
            "--dest",
            "10,8",
            "--expected-revision",
            "9",
        ],
        "conflict",
    ),
];

// const 名前: 型 = 値; は、ずっと変わらない値（説明済み）。[u8; 4] は、4 バイト（赤・緑・青・透明度）の配列。次の SMUDGE_BLUE も同じ形。
const SMUDGE_RED: [u8; 4] = [200, 30, 30, 255];
const SMUDGE_BLUE: [u8; 4] = [30, 30, 200, 255];

// 128×41 の画像（左の 12 列が赤、残りが青）の、赤と青の境目を右へなでる線の引数。
// 筆の直径 9 の半径は 5。点は x が 10〜120、y が 20 に切り下がるので、bbox は x 5〜125、y 15〜25。
// [&str; 7] は、文字の借用 7 つの配列で、paint に渡す引数を 1 つずつ並べたもの（BAD_CLONE_ARGS と同じ作り。説明済み）。&SMUDGE_LINE で借りると、&[&str]（スライス）として dir.paint に渡せる。
const SMUDGE_LINE: [&str; 7] = [
    "smudge",
    "--points",
    "10.5,20.5 120.5,20.5",
    "--width",
    "9",
    "--strength",
    "0.9",
];

// テスト用の空の一時フォルダ。paint はこのフォルダを「いまのフォルダ」として動かす。Drop で片付ける（paint-infra の test_dir.rs と同じ形）。
struct Workdir {
    path: PathBuf,
}

impl Workdir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paint-e2e-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap_or_else(|error| panic!("作れません: {error}"));
        Self { path }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    // このフォルダで paint を動かし、終わるまで待って結果を集める。current_dir は、動かすときのいまのフォルダ。
    fn paint(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_paint"))
            .args(args)
            .current_dir(&self.path)
            .output()
            .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
    }

    // フォルダの中のファイルを JSON として読む。読めなければ、ファイル名つきでテストを落とす。
    fn read_json(&self, name: &str) -> Value {
        let text = fs::read_to_string(self.file(name))
            .unwrap_or_else(|error| panic!("{name} を読めません: {error}"));
        serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("{name} は JSON ではありません: {error}"))
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

// 4×3 画素の見本。透明度に 255・128・1・0 を順に入れる（不透明・半透明・ほぼ透明・透明）。
// u8::try_from(x) は、u8 に入りきるときだけ Ok。unwrap_or(値) は、失敗のときの代わりの値。
fn sample_pixels() -> Vec<u8> {
    let mut pixels = Vec::new();
    // 0..n は 0 から n 未満の範囲。for は、範囲の値を順に取り出して繰り返す。
    for index in 0..(WIDTH * HEIGHT) {
        let value = u8::try_from(index * 21).unwrap_or(255);
        let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
        // 1 画素 = 赤・緑・青・透明度の4バイトを、末尾に足す。
        pixels.extend_from_slice(&[value, 255 - value, 200, alpha]);
    }
    pixels
}

// 画素から PNG のファイルを作る。png クレートは、テストのために paint-cli の dev 依存にしている。
fn write_png(path: &Path, pixels: &[u8]) {
    write_png_sized(path, WIDTH, HEIGHT, pixels);
}

// 大きさを指定して PNG を作る（write_png は、見本の 4×3 でこれを呼ぶ）。
fn write_png_sized(path: &Path, width: u32, height: u32, pixels: &[u8]) {
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
    writer
        .write_image_data(pixels)
        .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
}

// 入力の PNG を作って、paint init --from in.png を動かす。
fn init_sample(dir: &Workdir, pixels: &[u8]) -> Output {
    write_png(&dir.file("in.png"), pixels);
    dir.paint(&["init", "--from", "in.png"])
}

// 標準エラーを JSON として読む。エラーの JSON は1行。
fn error_json(output: &Output) -> Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    serde_json::from_str(stderr.trim_end())
        .unwrap_or_else(|error| panic!("標準エラーは JSON ではありません: {error}: {stderr}"))
}

// 標準出力の JSON から、blob の名前（ハッシュ）を取り出す。
fn blob_name(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(stdout.trim_end())
        .unwrap_or_else(|error| panic!("標準出力は JSON ではありません: {error}: {stdout}"));
    value["blob"].as_str().unwrap_or_default().to_string()
}

// 書き出された PNG を読んで、幅・高さ・画素を返す。読み方は paint-infra の png_codec.rs と同じ。ここでは、色の種類と深さも確かめる（RGBA の8ビットのはず）。
// (u32, u32, Vec<u8>) は3つの値の組（タプル）を返す型。
fn read_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = fs::File::open(path)
        .unwrap_or_else(|error| panic!("{} を開けません: {error}", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap_or_else(|error| panic!("PNG として読めません: {error}"));
    let size = reader
        .output_buffer_size()
        .unwrap_or_else(|| panic!("大きさを数えられません"));
    let mut buffer = vec![0; size];
    let info = reader
        .next_frame(&mut buffer)
        .unwrap_or_else(|error| panic!("画素を読めません: {error}"));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    // truncate(n) は、先頭の n 個だけ残す。
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

// init の出力にある blob の名前から、blob のファイルの場所を作る。
fn blob_path(dir: &Workdir, init_output: &Output) -> PathBuf {
    dir.file(".paint/blobs").join(blob_name(init_output))
}

// フォルダの中を、(相対パス, 中身) の一覧にして、名前順に並べる。フォルダは中身を空にして入れる。前後で比べて、何も変わっていないことを見るために使う。
fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut entries = Vec::new();
    collect(root, root, &mut entries);
    entries.sort();
    entries
}

fn collect(root: &Path, path: &Path, entries: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(path).unwrap_or_else(|error| panic!("読めません: {error}")) {
        let entry = entry.unwrap_or_else(|error| panic!("読めません: {error}"));
        let name = entry
            .path()
            .strip_prefix(root)
            .unwrap_or_else(|error| panic!("相対にできません: {error}"))
            .display()
            .to_string();
        if entry.path().is_dir() {
            entries.push((name, Vec::new()));
            collect(root, &entry.path(), entries);
        } else {
            let bytes =
                fs::read(entry.path()).unwrap_or_else(|error| panic!("読めません: {error}"));
            entries.push((name, bytes));
        }
    }
}

#[test]
fn init_は終了コード0で結果を標準出力に1行だけ出す() {
    let dir = Workdir::new("init_stdout");

    let output = init_sample(&dir, &sample_pixels());

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.lines().count(), 1);
    let value: Value = serde_json::from_str(stdout.trim_end()).expect("標準出力は JSON");
    assert_eq!(value["command"], "init");
    assert_eq!(
        (value["width"].clone(), value["height"].clone()),
        (4.into(), 3.into())
    );
}

#[test]
fn init_の_blob_は入力の画素と透明度まで完全に一致する() {
    let dir = Workdir::new("init_blob");
    let pixels = sample_pixels();

    let output = init_sample(&dir, &pixels);

    // blob の中身を読む。出力の blob の名前で探す。
    let blob = fs::read(dir.file(".paint/blobs").join(blob_name(&output))).expect("blob がある");
    assert_eq!(blob, pixels);
}

#[test]
fn 透明な画素の色と半透明の画素の色は黒く変わらず_straight_のまま残る() {
    let dir = Workdir::new("init_straight");
    let mut pixels = sample_pixels();
    // 先頭の2画素を、透明（alpha 0）の白と、ほぼ透明（alpha 1）の色にする。premultiplied にすると、この色は黒に近づいて失われる。
    // pixels[..8] は先頭の8バイト。copy_from_slice は、そこへ上書きする。
    pixels[..8].copy_from_slice(&[255, 255, 255, 0, 250, 240, 230, 1]);

    let output = init_sample(&dir, &pixels);

    let blob = fs::read(dir.file(".paint/blobs").join(blob_name(&output))).expect("blob がある");
    assert_eq!(&blob[..8], &[255, 255, 255, 0, 250, 240, 230, 1]);
}

// テスト用の最小の JPEG を、バイト列から組み立てる（実在の絵は使わない）。8×8 のブロックごとに 1 色だけ持つ。成分は components 個、幅は width 画素、高さは 8 画素。scan は、画素の本体（圧縮したバイト列）。
// exif が Some(v) なら、向き v の EXIF（APP1）を SOI の直後に入れる。
// u8 は 0〜255 の整数。Option<u8> は、向きがある（Some(v)）か無い（None）か。
fn jpeg_bytes(components: u8, width: u8, scan: &[u8], exif: Option<u8>) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    // if let 形 = 値 { } は、形が合うときだけ中身を取り出して実行する。
    if let Some(value) = exif {
        // Exif の印、II（小さい順）、42、IFD の場所 8、項目 1 つ（Orientation=0x0112、SHORT=3、数 1、値）、次の IFD なし。
        // [a, b, c].concat() で、バイト列を 1 つにつなぐ。.as_slice() は、配列を借りたスライスにする。
        let body = [
            b"Exif\0\0II".as_slice(),
            &[
                42, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, value, 0, 0, 0,
            ],
            &[0, 0, 0, 0],
        ]
        .concat();
        out.extend([0xFF, 0xE1, 0, u8::try_from(body.len() + 2).unwrap_or(0)]);
        out.extend(body);
    }
    // 量子化の表（すべて 1）。
    out.extend([0xFF, 0xDB, 0, 0x43, 0]);
    out.extend([1; 64]);
    // フレームの見出し（8 ビット、高さ 8、幅、成分ごとに 番号・1×1・量子化の表 0）。
    out.extend([
        0xFF,
        0xC0,
        0,
        8 + 3 * components,
        8,
        0,
        8,
        0,
        width,
        components,
    ]);
    for id in 1..=components {
        out.extend([id, 0x11, 0]);
    }
    // ハフマンの表。DC は標準の表、AC は「ブロックの終わり」だけ。
    out.extend([
        0xFF, 0xC4, 0, 0x1F, 0x00, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0,
    ]);
    // 0..12 は 0 から 11 の範囲。extend は、範囲の値を後ろに足す。
    out.extend(0..12);
    out.extend([
        0xFF, 0xC4, 0, 0x14, 0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    // スキャンの見出し。
    out.extend([0xFF, 0xDA, 0, 6 + 2 * components, components]);
    for id in 1..=components {
        out.extend([id, 0]);
    }
    out.extend([0, 63, 0]);
    out.extend(scan);
    out.extend([0xFF, 0xD9]);
    out
}

// 16×8 の灰色の JPEG。左のブロックは 40、右のブロックは 200。
// &[0xFE, ...] は、圧縮した画素のバイト列（左のブロックが 40、右のブロックが 200）。
fn gray_jpeg(exif: Option<u8>) -> Vec<u8> {
    jpeg_bytes(1, 16, &[0xFE, 0x4F, 0xDF, 0xEA, 0x00], exif)
}

// 8×8 の 4 成分（CMYK）の JPEG。
fn cmyk_jpeg() -> Vec<u8> {
    jpeg_bytes(
        4,
        8,
        &[0xFE, 0x13, 0xDF, 0xC4, 0xFB, 0xF8, 0xEF, 0x7F, 0x27, 0xEF],
        None,
    )
}

// init のあと、blob（RGBA）の、(x, y) の画素の赤の値と、出力の幅と高さを返す。
// 戻り値の (u8, u64, u64) は、(赤の値, 幅, 高さ) の組。
fn blob_red(dir: &Workdir, output: &Output, x: usize, y: usize) -> (u8, u64, u64) {
    let blob = fs::read(blob_path(dir, output))
        .unwrap_or_else(|error| panic!("blob を読めません: {error}"));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(stdout.trim_end())
        .unwrap_or_else(|error| panic!("標準出力は JSON ではありません: {error}: {stdout}"));
    let width = value["width"].as_u64().unwrap_or_default();
    let height = value["height"].as_u64().unwrap_or_default();
    let index = (y * usize::try_from(width).unwrap_or(0) + x) * 4;
    (blob[index], width, height)
}

#[test]
// assert_eq! で組ごと比べる。(40, 16, 8) は (赤, 幅, 高さ)。
fn jpeg_は向きが無ければそのままの画素で確定する() {
    let dir = Workdir::new("init_jpeg");
    fs::write(dir.file("in.jpeg"), gray_jpeg(None)).expect("書ける");

    let output = dir.paint(&["init", "--from", "in.jpeg"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(blob_red(&dir, &output, 0, 0), (40, 16, 8));
    assert_eq!(blob_red(&dir, &output, 15, 7), (200, 16, 8));
}

#[test]
fn jpeg_の_exif_の向きを反映してから確定する() {
    // 向き 6（時計回りに 90 度）なら、左のブロックが上になる。向き 8（反時計回りに 90 度）なら、右のブロックが上になる。
    // 3 つの値の組を並べた配列を、順に取り出す。format! で、向きごとに違う名前の一時フォルダを作る。
    for (orientation, top, bottom) in [(6, 40, 200), (8, 200, 40)] {
        let dir = Workdir::new(&format!("init_jpeg_exif_{orientation}"));
        fs::write(dir.file("in.jpg"), gray_jpeg(Some(orientation))).expect("書ける");

        let output = dir.paint(&["init", "--from", "in.jpg"]);

        assert_eq!(output.status.code(), Some(0));
        assert_eq!(
            blob_red(&dir, &output, 0, 0),
            (top, 8, 16),
            "向き {orientation}"
        );
        assert_eq!(
            blob_red(&dir, &output, 7, 15),
            (bottom, 8, 16),
            "向き {orientation}"
        );
    }
}

#[test]
fn 形式は拡張子ではなく先頭のバイトで見分ける() {
    let dir = Workdir::new("init_magic");
    fs::write(dir.file("a.png"), gray_jpeg(None)).expect("書ける");

    let jpeg_named_png = dir.paint(&["init", "--from", "a.png"]);
    let png_named_jpg = Workdir::new("init_magic_png");
    write_png(&png_named_jpg.file("b.jpg"), &sample_pixels());
    let png_output = png_named_jpg.paint(&["init", "--from", "b.jpg"]);

    assert_eq!(jpeg_named_png.status.code(), Some(0));
    assert_eq!(blob_red(&dir, &jpeg_named_png, 0, 0), (40, 16, 8));
    assert_eq!(png_output.status.code(), Some(0));
    let blob = fs::read(blob_path(&png_named_jpg, &png_output)).expect("blob がある");
    assert_eq!(blob, sample_pixels());
}

#[test]
fn 壊れた_exif_の_jpeg_は終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_jpeg_bad_exif");
    fs::write(dir.file("in.jpg"), gray_jpeg(Some(9))).expect("書ける");

    let output = dir.paint(&["init", "--from", "in.jpg"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    assert!(!dir.file(".paint").exists());
}

#[test]
fn cmyk_の_jpeg_は終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_jpeg_cmyk");
    fs::write(dir.file("in.jpg"), cmyk_jpeg()).expect("書ける");

    let output = dir.paint(&["init", "--from", "in.jpg"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    assert!(!dir.file(".paint").exists());
}

#[test]
fn init_のプロジェクトは通し番号1と画像の参照を持つ() {
    let dir = Workdir::new("init_project");

    let output = init_sample(&dir, &sample_pixels());

    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["last_seq"], 1);
    assert_eq!(project["project_revision"], 1);
    assert_eq!(project["image"]["blob"], blob_name(&output));
    assert_eq!(project["image"]["width"], 4);
    assert_eq!(project["image"]["height"], 3);
}

#[test]
fn init_のログは先頭にヘッダを持ち次の行が通し番号1() {
    let dir = Workdir::new("init_log");

    let output = init_sample(&dir, &sample_pixels());

    let text = fs::read_to_string(dir.file(".paint/log.ndjson")).expect("ログがある");
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("1行ずつ JSON"))
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["type"], "header");
    assert_eq!(lines[0]["format"], 1);
    assert_eq!(lines[0]["app_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(lines[0]["input_blake3"], blob_name(&output));
    assert_eq!(lines[1]["seq"], 1);
    assert_eq!(lines[1]["op"], "init");
}

#[test]
// 2回目は別の画像を渡す。1回目の project.json が、そのまま残ることを見る。
fn すでにプロジェクトがあれば終了コード4で何も変えない() {
    let dir = Workdir::new("init_twice");
    init_sample(&dir, &sample_pixels());
    let before = fs::read(dir.file(".paint/project.json")).expect("読める");
    // iter().map(|v| ...) は、全部の値に同じ計算をする。collect() で Vec にそろえる。
    let other: Vec<u8> = sample_pixels().iter().map(|v| 255 - v).collect();

    let output = init_sample(&dir, &other);

    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty());
    assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    assert_eq!(
        fs::read(dir.file(".paint/project.json")).expect("読める"),
        before
    );
}

#[test]
fn 入力のファイルが無ければ終了コード3で_paint_も作らない() {
    let dir = Workdir::new("init_missing");

    let output = dir.paint(&["init", "--from", "none.png"]);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(error_json(&output)["error"]["kind"], "not_found");
    assert!(!dir.file(".paint").exists());
}

#[test]
fn png_として読めない入力は終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_not_png");
    fs::write(dir.file("in.png"), b"not a png").expect("書ける");

    let output = dir.paint(&["init", "--from", "in.png"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    assert!(!dir.file(".paint").exists());
}

#[test]
fn from_を付けない_init_は引数エラーで終了コード2() {
    let dir = Workdir::new("init_no_from");

    let output = dir.paint(&["init"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "usage");
}

#[test]
// フォルダの中の名前を並べて、入力の in.png と .paint だけが残っていることを見る（.paint.tmp-* が残らない）。
fn init_のあとに残るのは_paint_だけで一時フォルダは残らない() {
    let dir = Workdir::new("init_no_temp");

    init_sample(&dir, &sample_pixels());

    // read_dir はフォルダの中身を並べる。file_name() は名前、to_string_lossy は文字にする。sort() で順番をそろえる。
    let mut names: Vec<String> = fs::read_dir(&dir.path)
        .expect("読める")
        .map(|entry| {
            entry
                .expect("読める")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    names.sort();
    assert_eq!(names, [".paint", "in.png"]);
}

#[test]
// set_len(n) でファイルの大きさだけを n バイトにする（中身は書かない穴あきファイルなので、ディスクはほとんど使わない）。上限は 512 MiB なので、600 MiB で断られる。
fn 大きすぎる入力は読まずに終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_too_big");
    let file = fs::File::create(dir.file("in.png")).expect("作れる");
    file.set_len(600 * 1024 * 1024).expect("伸ばせる");

    let output = dir.paint(&["init", "--from", "in.png"]);

    assert_eq!(output.status.code(), Some(2));
    let message = error_json(&output)["error"]["message"].to_string();
    assert!(message.contains("大きすぎ"), "{message}");
    assert!(!dir.file(".paint").exists());
}

// #[cfg(unix)] は、macOS や Linux のときだけ入れる印（/dev/zero は Windows に無い）。/dev/zero は読むと 0 が終わりなく出るので、通常のファイルでないと先に断られなければ終わらない。
#[cfg(unix)]
#[test]
fn 終わりの無いデバイスを入力にしても読まずに終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_dev_zero");

    let output = dir.paint(&["init", "--from", "/dev/zero"]);

    assert_eq!(output.status.code(), Some(2));
    let message = error_json(&output)["error"]["message"].to_string();
    assert!(message.contains("通常のファイル"), "{message}");
    assert!(!dir.file(".paint").exists());
}

#[test]
// 16 ビットの RGBA 1 画素。0x40FF（64.74）は 65 に、0x00FF（0.99）は 1 になる。切り捨てなら 64 と 0 になる。
fn 十六ビットの_png_は四捨五入で八ビットになって保存される() {
    let dir = Workdir::new("init_sixteen_bit");
    let file = fs::File::create(dir.file("in.png")).expect("作れる");
    let mut encoder = png::Encoder::new(file, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Sixteen);
    let mut writer = encoder.write_header().expect("ヘッダを書ける");
    writer
        .write_image_data(&[0x40, 0xFF, 0x00, 0xFF, 0x80, 0x00, 0xFF, 0xFF])
        .expect("画素を書ける");
    drop(writer);

    let output = dir.paint(&["init", "--from", "in.png"]);

    let blob = fs::read(dir.file(".paint/blobs").join(blob_name(&output))).expect("blob がある");
    assert_eq!(blob, [0x41, 0x01, 0x80, 0xFF]);
}

#[test]
// 入力の画素と、出力の PNG の画素が、すべて同じ（半透明の画素も含めて）ことを見る。
fn export_は_init_した画素を1つも違えず書き出す() {
    let dir = Workdir::new("export_roundtrip");
    let pixels = sample_pixels();
    init_sample(&dir, &pixels);

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let (width, height, written) = read_png(&dir.file("out.png"));
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(written, pixels);
}

#[test]
fn export_は結果を標準出力に1行だけ出す() {
    let dir = Workdir::new("export_stdout");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&["export", "out.png"]);

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.lines().count(), 1);
    let value: Value = serde_json::from_str(stdout.trim_end()).expect("標準出力は JSON");
    assert_eq!(value["command"], "export");
    assert_eq!(value["out"], "out.png");
    assert_eq!(
        (value["width"].clone(), value["height"].clone()),
        (4.into(), 3.into())
    );
}

#[test]
// 色は全部 (250, 250, 250)、透明度だけ 0 から 255 まで変える。premultiplied にして戻すと、透明に近い画素の色が 0 に近づく（黒縁）。
// 色が元のままなら、黒縁は出ない。16×16 = 256 画素で、画素ごとに透明度が違う。
fn 透過の縁は黒くならず色が元のまま残る() {
    let dir = Workdir::new("export_fringe");
    let side = 16_u32;
    let mut pixels = Vec::new();
    for index in 0..(side * side) {
        let alpha = u8::try_from(index).unwrap_or(255);
        pixels.extend_from_slice(&[250, 250, 250, alpha]);
    }
    let file = fs::File::create(dir.file("in.png")).expect("作れる");
    let mut encoder = png::Encoder::new(file, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("ヘッダを書ける");
    writer.write_image_data(&pixels).expect("画素を書ける");
    // 画素を書き終えた。drop で Writer を捨てる。
    drop(writer);
    dir.paint(&["init", "--from", "in.png"]);

    dir.paint(&["export", "out.png"]);

    let (_, _, written) = read_png(&dir.file("out.png"));
    assert_eq!(written, pixels);
    // chunks(4) は4バイトずつ（1画素ずつ）。pixel[..3] は先頭の3バイト（赤・緑・青）。全部の画素で、色が元のままか。
    assert!(written.chunks(4).all(|pixel| pixel[..3] == [250, 250, 250]));
}

#[test]
fn 同じプロジェクトからの書き出しは何度でも同じバイト列になる() {
    let dir = Workdir::new("export_twice");
    init_sample(&dir, &sample_pixels());

    dir.paint(&["export", "a.png"]);
    dir.paint(&["export", "b.png"]);

    assert_eq!(
        fs::read(dir.file("a.png")).expect("読める"),
        fs::read(dir.file("b.png")).expect("読める")
    );
}

#[test]
fn プロジェクトが無ければ終了コード3で何も書かない() {
    let dir = Workdir::new("export_no_project");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(error_json(&output)["error"]["kind"], "not_found");
    assert!(!dir.file("out.png").exists());
    assert!(!dir.file(".paint").exists());
}

#[test]
// blob の最初の1バイトの最下位ビットを反転する（^= は排他的論理和で書き換える）。名前（ハッシュ）はそのまま。
fn blob_が壊れていれば終了コード5で何も書かない() {
    let dir = Workdir::new("export_broken_blob");
    let init = init_sample(&dir, &sample_pixels());
    let mut blob = fs::read(blob_path(&dir, &init)).expect("読める");
    blob[0] ^= 1;
    fs::write(blob_path(&dir, &init), blob).expect("書ける");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(5));
    assert!(output.stdout.is_empty());
    assert_eq!(error_json(&output)["error"]["kind"], "hash_mismatch");
    assert!(!dir.file("out.png").exists());
}

#[test]
// 最後の1バイトを落とす（&blob[..blob.len() - 1]）。
fn blob_が途中で切れていても終了コード5になる() {
    let dir = Workdir::new("export_truncated_blob");
    let init = init_sample(&dir, &sample_pixels());
    let blob = fs::read(blob_path(&dir, &init)).expect("読める");
    fs::write(blob_path(&dir, &init), &blob[..blob.len() - 1]).expect("書ける");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(5));
    assert!(!dir.file("out.png").exists());
}

#[test]
fn blob_が無ければ終了コード3で何も書かない() {
    let dir = Workdir::new("export_missing_blob");
    let init = init_sample(&dir, &sample_pixels());
    fs::remove_file(blob_path(&dir, &init)).expect("消せる");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(error_json(&output)["error"]["kind"], "not_found");
    assert!(!dir.file("out.png").exists());
}

#[test]
fn project_json_が壊れていれば終了コード1になる() {
    let dir = Workdir::new("export_broken_project");
    init_sample(&dir, &sample_pixels());
    fs::write(dir.file(".paint/project.json"), b"{").expect("書ける");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(error_json(&output)["error"]["kind"], "internal");
}

#[test]
// lock が消えていても、読み取り用の export は lock を作らず、対象なし（3）で止まる。
fn lock_が無ければ_export_は作らずに終了コード3で何も書かない() {
    let dir = Workdir::new("export_no_lock");
    init_sample(&dir, &sample_pixels());
    fs::remove_file(dir.file(".paint/lock")).expect("消せる");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(3));
    assert!(!dir.file(".paint/lock").exists());
    assert!(!dir.file("out.png").exists());
}

#[test]
// 別の手が共有ロック（読むためのロック）を持っていても、export は同じく共有ロックを取れるので、書き出せる。
fn 別の手が読み取りのロックを持っていても_export_はできる() {
    let dir = Workdir::new("export_shared");
    init_sample(&dir, &sample_pixels());
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock_shared().expect("共有ロックを取れる");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(dir.file("out.png").is_file());
}

#[test]
// 別のファイルの手（File）で、同じ lock を先に取っておく。paint は、ロックを取れずに終了コード4で止まる。
// 持ち手の holder は、読み取りで開いた lock に排他ロック（try_lock）を取る。書く paint が動いている状態の代わり。export は共有ロックを取れず、競合（終了コード4）で止まり、out.png も作らない。
fn 書く側が排他ロックを持っていれば_export_は終了コード4で何も書かない() {
    let dir = Workdir::new("export_locked");
    init_sample(&dir, &sample_pixels());
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(4));
    assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    assert!(!dir.file("out.png").exists());
}

#[test]
fn 出力先を付けない_export_は引数エラーで終了コード2() {
    let dir = Workdir::new("export_no_out");

    let output = dir.paint(&["export"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "usage");
}

#[test]
// .paint/out.png と、.. を通る .paint/blobs/../out2.png の2つ。どちらも断り、project.json も変えない。
fn 出力先が_paint_の中なら終了コード2で何も書かない() {
    let dir = Workdir::new("export_inside_paint");
    init_sample(&dir, &sample_pixels());
    let before = fs::read(dir.file(".paint/project.json")).expect("読める");

    let direct = dir.paint(&["export", ".paint/out.png"]);
    let sneaky = dir.paint(&["export", ".paint/blobs/../out2.png"]);

    assert_eq!(direct.status.code(), Some(2));
    assert_eq!(sneaky.status.code(), Some(2));
    assert_eq!(error_json(&direct)["error"]["kind"], "invalid_input");
    assert!(!dir.file(".paint/out.png").exists());
    assert!(!dir.file(".paint/out2.png").exists());
    assert_eq!(
        fs::read(dir.file(".paint/project.json")).expect("読める"),
        before
    );
}

#[test]
// blob の最後に 16 バイトを足す。長さが project.json の 幅×高さ×4 と違うので、中身を読む前に断る。
fn blob_が長くなっていても終了コード5で何も書かない() {
    let dir = Workdir::new("export_longer_blob");
    let init = init_sample(&dir, &sample_pixels());
    let mut blob = fs::read(blob_path(&dir, &init)).expect("読める");
    blob.extend_from_slice(&[0; 16]);
    fs::write(blob_path(&dir, &init), blob).expect("書ける");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(5));
    assert!(
        error_json(&output)["error"]["message"]
            .to_string()
            .contains("大きすぎ")
    );
    assert!(!dir.file("out.png").exists());
}

#[test]
// 出力先のフォルダが無いときは、書き込みが対象なし（3）で止まる。
fn 出力先のフォルダが無ければ終了コード3のまま() {
    let dir = Workdir::new("export_no_out_dir");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&["export", "no_such_dir/out.png"]);

    assert_eq!(output.status.code(), Some(3));
}

#[test]
// 出力 PNG は、out.png.tmp-... のような一時ファイルに書いてから rename する。rename のあとは、名前に .tmp を含むものが残らない（snapshot で、フォルダの中の名前を全部見る）。
fn 出力のあとに一時ファイルが残らない() {
    let dir = Workdir::new("export_no_temp");
    init_sample(&dir, &sample_pixels());

    dir.paint(&["export", "out.png"]);

    assert!(dir.file("out.png").is_file());
    let names: Vec<String> = snapshot(&dir.path)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(names.iter().all(|name| !name.contains(".tmp")), "{names:?}");
}

#[test]
// .paint 自体を指す書き方を、4つ試す。どれも断り、フォルダの中身（名前と中身の一覧）は前と同じで、一時ファイルも増えない。
fn 出力先が_paint_そのものなら終了コード2で何も変えない() {
    let dir = Workdir::new("export_to_paint_itself");
    init_sample(&dir, &sample_pixels());
    let before = snapshot(&dir.path);

    for target in [".paint", ".paint/", "./.paint", "./.paint/"] {
        let output = dir.paint(&["export", target]);

        assert_eq!(output.status.code(), Some(2), "{target}");
        assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
        assert_eq!(snapshot(&dir.path), before, "{target}");
    }
}

#[cfg(unix)]
#[test]
// #[cfg(unix)] は、macOS や Linux のときだけ入れる印（シンボリックリンクを作る std::os::unix は、Windows に無い）。link は .paint を指すリンク。
fn 出力先が_paint_へのリンクでも終了コード2で何も変えない() {
    let dir = Workdir::new("export_to_paint_link");
    init_sample(&dir, &sample_pixels());
    std::os::unix::fs::symlink(dir.file(".paint"), dir.file("link"))
        .unwrap_or_else(|error| panic!("リンクを作れません: {error}"));
    let before = snapshot(&dir.path);

    let output = dir.paint(&["export", "link"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(snapshot(&dir.path), before);
}

#[test]
// out と out/ のどちらも、既存のフォルダなので書く前に断る。
fn 出力先が既存のフォルダなら終了コード2で何も書かない() {
    let dir = Workdir::new("export_to_dir");
    init_sample(&dir, &sample_pixels());
    fs::create_dir(dir.file("out")).expect("作れる");
    let before = snapshot(&dir.path);

    let plain = dir.paint(&["export", "out"]);
    let slash = dir.paint(&["export", "out/"]);

    assert_eq!(plain.status.code(), Some(2));
    assert_eq!(slash.status.code(), Some(2));
    assert_eq!(error_json(&plain)["error"]["kind"], "invalid_input");
    assert_eq!(snapshot(&dir.path), before);
}

#[test]
// blob のファイルをフォルダに置き換える。通常のファイルでないので、読まずに断る。
fn blob_が通常のファイルでなければ終了コード5で何も書かない() {
    let dir = Workdir::new("export_blob_is_dir");
    let init = init_sample(&dir, &sample_pixels());
    fs::remove_file(blob_path(&dir, &init)).expect("消せる");
    fs::create_dir(blob_path(&dir, &init)).expect("作れる");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(5));
    assert!(!dir.file("out.png").exists());
}

#[cfg(unix)]
#[test]
// blob を .paint の外（outside.bin）に動かし、元の場所からリンクを張る。外のファイルは正しい画素なので、リンクを許していれば export が成功してしまう。断られ、外のファイルも変わらない。
fn blob_が外のファイルを指すリンクなら終了コード5で外を読まず何も書かない() {
    let dir = Workdir::new("export_blob_link");
    let init = init_sample(&dir, &sample_pixels());
    let outside = dir.file("outside.bin");
    fs::rename(blob_path(&dir, &init), &outside).expect("動かせる");
    std::os::unix::fs::symlink(&outside, blob_path(&dir, &init)).expect("リンクを作れる");
    let outside_before = fs::read(&outside).expect("読める");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(5));
    assert!(
        error_json(&output)["error"]["message"]
            .to_string()
            .contains("リンク")
    );
    assert!(!dir.file("out.png").exists());
    assert_eq!(fs::read(&outside).expect("読める"), outside_before);
}

#[cfg(unix)]
#[test]
// --from の入力側は、利用者が選ぶファイルなので、リンクでも読んでよい。
fn init_の入力がリンクでも読める() {
    let dir = Workdir::new("init_from_link");
    write_png(&dir.file("real.png"), &sample_pixels());
    std::os::unix::fs::symlink(dir.file("real.png"), dir.file("in.png")).expect("リンクを作れる");

    let output = dir.paint(&["init", "--from", "in.png"]);

    assert_eq!(output.status.code(), Some(0));
}

// project.json の image の幅と高さを書き換える。
fn set_size(dir: &Workdir, width: u64, height: u64) {
    let mut value = dir.read_json(".paint/project.json");
    value["image"]["width"] = width.into();
    value["image"]["height"] = height.into();
    fs::write(dir.file(".paint/project.json"), value.to_string())
        .unwrap_or_else(|error| panic!("書けません: {error}"));
}

#[test]
// 16384×8193×4 は、上限（512 MiB）より 1 行ぶん大きい。blob を読む前に、内部エラー（1）で断る。
fn project_json_の大きさが上限を超えていれば終了コード1で何も書かない() {
    let dir = Workdir::new("export_size_over");
    init_sample(&dir, &sample_pixels());
    set_size(&dir, 16384, 8193);

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(error_json(&output)["error"]["kind"], "internal");
    assert!(!dir.file("out.png").exists());
}

#[test]
// 幅だけ 0、高さだけ 0、両方 0。for は、組を順に取り出して繰り返す。blob の長さは合わないが、それを見る前に、大きさが不正として内部エラー（1）になる。
fn project_json_の幅か高さが0なら終了コード1で何も書かない() {
    let dir = Workdir::new("export_size_zero");
    init_sample(&dir, &sample_pixels());

    for (width, height) in [(0, 3), (4, 0), (0, 0)] {
        set_size(&dir, width, height);

        let output = dir.paint(&["export", "out.png"]);

        assert_eq!(output.status.code(), Some(1), "{width}x{height}");
        assert!(!dir.file("out.png").exists());
    }
}

#[test]
// ログの末尾に、last_seq（1）より後ろの行（seq=9）と、改行のない半端な行を足す。export は読むだけ（共有ロック）なので、切り詰めない。書き換えるのは、record が呼ぶ discard_unconfirmed だけ。
fn 未確定のログ行があっても_export_はログを書き換えない() {
    let dir = Workdir::new("export_keeps_log");
    init_sample(&dir, &sample_pixels());
    let mut log = fs::read(dir.file(".paint/log.ndjson")).expect("読める");
    log.extend_from_slice(b"{\"type\":\"op\",\"seq\":9}\n{\"seq\":10");
    fs::write(dir.file(".paint/log.ndjson"), &log).expect("書ける");

    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        fs::read(dir.file(".paint/log.ndjson")).expect("読める"),
        log
    );
}

// 強制終了で残った一時フォルダの代わりを、1時間前に作った lock つきで置く。
// Duration と SystemTime は、時間の長さと時刻。set_modified で、lock の時刻を過去に変える。
fn place_orphan(dir: &Workdir, name: &str) -> PathBuf {
    let path = dir.file(name);
    fs::create_dir_all(path.join("blobs")).unwrap_or_else(|error| panic!("作れません: {error}"));
    let lock =
        fs::File::create(path.join("lock")).unwrap_or_else(|error| panic!("作れません: {error}"));
    lock.set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap_or_else(|error| panic!("時刻を変えられません: {error}"));
    path
}

#[test]
// 持ち主がいない（誰もロックを持たない）古い一時フォルダ。init が掃除して、普通に .paint を作る。
fn 強制終了で残った古い一時フォルダは_init_が掃除する() {
    let dir = Workdir::new("init_cleans_orphan");
    let orphan = place_orphan(&dir, ".paint.tmp-99999-0");

    let output = init_sample(&dir, &sample_pixels());

    assert_eq!(output.status.code(), Some(0));
    assert!(!orphan.exists());
    assert!(dir.file(".paint/project.json").is_file());
}

#[test]
// holder がロックを持つ間は、別の paint が作業中のフォルダと同じ。古くても消さない。
fn 別の手がロックを持つ一時フォルダは_init_が消さない() {
    let dir = Workdir::new("init_keeps_alive_temp");
    let alive = place_orphan(&dir, ".paint.tmp-99999-1");
    let holder = fs::File::open(alive.join("lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");

    let output = init_sample(&dir, &sample_pixels());

    assert_eq!(output.status.code(), Some(0));
    assert!(alive.join("blobs").is_dir());
}

// 標準出力の 1 行を JSON として読む。
fn stdout_json(output: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.trim_end())
        .unwrap_or_else(|error| panic!("標準出力は JSON ではありません: {error}: {stdout}"))
}

// .paint の中身の一覧から、views と lock を除いたもの。view の前後で比べて、プロジェクト本体が変わっていないことを見る。
fn project_snapshot(dir: &Workdir) -> Vec<(String, Vec<u8>)> {
    snapshot(&dir.file(".paint"))
        .into_iter()
        .filter(|(name, _)| !name.starts_with("views"))
        .collect()
}

// 画素 (x, y) の 4 バイト。
fn pixel_at(pixels: &[u8], width: u32, x: u32, y: u32) -> &[u8] {
    let at = ((y * width + x) * 4) as usize;
    &pixels[at..at + 4]
}

#[test]
// 2 倍の最近傍。出力は 8×6 で、元の画素がそのまま 2×2 のブロックになる（透明度 0 の画素の色も残る）。
fn view_は切り出して拡大した画像と記録を_views_に書く() {
    let dir = Workdir::new("view_basic");
    let pixels = sample_pixels();
    init_sample(&dir, &pixels);

    let output = dir.paint(&[
        "view",
        "--bbox",
        "0,0,4,3",
        "--scale",
        "2",
        "--sampling",
        "nearest",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["viewport_id"], "vp-0001");
    assert_eq!(line["image"], ".paint/views/vp-0001.png");
    let (width, height, out) = read_png(&dir.file(".paint/views/vp-0001.png"));
    assert_eq!((width, height), (8, 6));
    for (x, y) in [(0, 0), (1, 1), (7, 5), (5, 2)] {
        assert_eq!(
            pixel_at(&out, width, x, y),
            pixel_at(&pixels, WIDTH, x / 2, y / 2)
        );
    }
    assert_eq!(dir.read_json(".paint/views/vp-0001.json"), line);
}

#[test]
// 記録の JSON は、viewport_to_canvas に要る値（origin・scale_x・scale_y）と、頼まれた値を持つ。
fn view_の記録は原点と実際の倍率と頼まれた値を持つ() {
    let dir = Workdir::new("view_record");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&[
        "view",
        "--bbox",
        "1,1,2,1",
        "--context-pad",
        "1",
        "--scale",
        "0.5",
        "--sampling",
        "nearest",
    ]);

    // 余白 1 で (0,0)〜幅 4・高さ 3（画像の端で切れる）。0.5 倍で 2×1.5 → 2×2 に丸まる。
    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(
        line["bbox"],
        serde_json::json!({ "x": 1, "y": 1, "w": 2, "h": 1 })
    );
    assert_eq!(
        line["padded_bbox"],
        serde_json::json!({ "x": 0, "y": 0, "w": 4, "h": 3 })
    );
    assert_eq!(line["origin"], serde_json::json!({ "x": 0, "y": 0 }));
    assert_eq!(
        (line["out_width"].as_u64(), line["out_height"].as_u64()),
        (Some(2), Some(2))
    );
    assert_eq!(line["scale_x"].as_f64(), Some(0.5));
    assert_eq!(line["scale_y"].as_f64(), Some(2.0 / 3.0));
    assert_eq!(line["scale"].as_f64(), Some(0.5));
    assert_eq!(line["context_pad"], 1);
    assert_eq!(line["sampling"], "nearest");
    assert_eq!(line["max_side"], 1092);
    assert_eq!(line["project_revision"], 1);
}

#[test]
// 既定は lanczos と --max-side 1092。長い辺が上限を超える倍率は、上限に収まるまで下がる。
fn view_の既定は_lanczos_で長い辺は_max_side_に収まる() {
    let dir = Workdir::new("view_defaults");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&[
        "view",
        "--bbox",
        "0,0,4,3",
        "--scale",
        "1000",
        "--max-side",
        "40",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["sampling"], "lanczos");
    // 長い辺 4 が 40 になる倍率 10。短い辺は 30。
    assert_eq!(
        (line["out_width"].as_u64(), line["out_height"].as_u64()),
        (Some(40), Some(30))
    );
    assert_eq!(line["scale_x"].as_f64(), Some(10.0));
    let (width, height, _) = read_png(&dir.file(".paint/views/vp-0001.png"));
    assert_eq!((width, height), (40, 30));
}

#[test]
// view は読むだけ。project.json（project_revision）・log.ndjson・blobs は 1 バイトも変わらない。
fn view_はプロジェクトを書き換えず_project_revision_も上げない() {
    let dir = Workdir::new("view_readonly");
    init_sample(&dir, &sample_pixels());
    let before = project_snapshot(&dir);

    let output = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "3"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(project_snapshot(&dir), before);
    assert_eq!(dir.read_json(".paint/project.json")["project_revision"], 1);
}

#[test]
fn view_を続けると番号が増えて前の記録は残る() {
    let dir = Workdir::new("view_numbers");
    init_sample(&dir, &sample_pixels());

    let first = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "1"]);
    let second = dir.paint(&["view", "--bbox", "2,0,2,2", "--scale", "1"]);

    assert_eq!(stdout_json(&first)["viewport_id"], "vp-0001");
    assert_eq!(stdout_json(&second)["viewport_id"], "vp-0002");
    assert_eq!(dir.read_json(".paint/views/vp-0001.json")["bbox"]["x"], 0);
    assert_eq!(dir.read_json(".paint/views/vp-0002.json")["bbox"]["x"], 2);
}

#[test]
// 別の手が共有ロックを持っていても、view は同じ共有ロックを取れる。
fn 別の手が読み取りのロックを持っていても_view_はできる() {
    let dir = Workdir::new("view_shared");
    init_sample(&dir, &sample_pixels());
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock_shared().expect("共有ロックを取れる");

    let output = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(0));
}

#[test]
// 書く paint（排他ロック）が動いている間は、view は競合（4）で止まり、views も作らない。
fn 書く側が排他ロックを持っていれば_view_は終了コード4で何も書かない() {
    let dir = Workdir::new("view_locked");
    init_sample(&dir, &sample_pixels());
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");

    let output = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(4));
    assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    assert!(!dir.file(".paint/views").exists());
}

#[test]
fn プロジェクトが無ければ_view_は終了コード3で何も作らない() {
    let dir = Workdir::new("view_no_project");

    let output = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert!(!dir.file(".paint").exists());
}

#[test]
fn blob_が壊れていれば_view_は終了コード5で何も書かない() {
    let dir = Workdir::new("view_broken_blob");
    let init = init_sample(&dir, &sample_pixels());
    let mut blob = fs::read(blob_path(&dir, &init)).expect("読める");
    blob[0] ^= 1;
    fs::write(blob_path(&dir, &init), blob).expect("書ける");

    let output = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(5));
    assert_eq!(error_json(&output)["error"]["kind"], "hash_mismatch");
    assert!(!dir.file(".paint/views").exists());
}

#[test]
// project.json はあるが blob が消えているときは、見つからない（3）。export と同じ。画像を読めないので、views も作らない。
fn blob_が無ければ_view_は終了コード3で何も書かない() {
    let dir = Workdir::new("view_missing_blob");
    let init = init_sample(&dir, &sample_pixels());
    fs::remove_file(blob_path(&dir, &init)).expect("消せる");

    let output = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(error_json(&output)["error"]["kind"], "not_found");
    assert!(!dir.file(".paint/views").exists());
}

#[test]
// 頼み方の誤りは、どれも引数の誤り（2）。画像を読む前に断るので、views も作らない。
fn view_の頼み方の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("view_bad_args");
    init_sample(&dir, &sample_pixels());
    let cases: [&[&str]; 16] = [
        &["view", "--scale", "1"],
        &["view", "--bbox", "0,0,2,2"],
        &["view", "--bbox", "0,0,2", "--scale", "1"],
        &["view", "--bbox", "0,0,0,2", "--scale", "1"],
        &["view", "--bbox", "4,0,2,2", "--scale", "1"],
        &["view", "--bbox", "0,0,2,2", "--scale", "0"],
        &["view", "--bbox", "0,0,2,2", "--scale", "nan"],
        &[
            "view",
            "--bbox",
            "0,0,2,2",
            "--scale",
            "1",
            "--max-side",
            "0",
        ],
        &[
            "view",
            "--bbox",
            "0,0,2,2",
            "--scale",
            "1",
            "--max-side",
            "9000",
        ],
        &[
            "view",
            "--bbox",
            "0,0,2,2",
            "--scale",
            "1",
            "--sampling",
            "bicubic",
        ],
        &["view", "--bbox", "0,0,2,2", "--scale", "-1"],
        &["view", "--bbox", "0,0,2,2", "--scale=-1"],
        &["view", "--bbox", "0,0,2,2", "--scale", "inf"],
        &["view", "--bbox", "4294967296,0,1,1", "--scale", "1"],
        &["view", "--bbox", "4294967295,0,2,2", "--scale", "1"],
        &["view", "--bbox", " 0,0,2,2", "--scale", "1"],
    ];

    for args in cases {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(!dir.file(".paint/views").exists(), "{args:?}");
    }
}

#[test]
// 見本の絵は 4×3。--bbox が右か下にはみ出したら、切り詰めて成功し、標準エラーに warning を 1 行出す。標準出力と終了コードは変えない。
fn view_は_bbox_が絵の右か下にはみ出したら切り詰めて成功し警告を出す() {
    let dir = Workdir::new("view_bbox_clipped");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&["view", "--bbox", "2,1,5,9", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(
        line["padded_bbox"],
        serde_json::json!({ "x": 2, "y": 1, "w": 2, "h": 2 })
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.trim_end().lines().count(), 1);
    let warning = error_json(&output);
    assert_eq!(warning["warning"]["kind"], "bbox_clipped");
    let message = warning["warning"]["message"].as_str().expect("文");
    assert!(message.contains("2,1,5,9"), "{message}");
    assert!(message.contains("幅 4、高さ 3"), "{message}");
    assert!(message.contains("2,1,2,2"), "{message}");
    assert!(message.contains("右下の点ではありません"), "{message}");
}

#[test]
// 余白（--context-pad）だけが絵からはみ出したときと、収まる --bbox のときは、警告を出さない。
fn view_は余白だけがはみ出したときと収まるときは警告を出さない() {
    let dir = Workdir::new("view_bbox_no_warning");
    init_sample(&dir, &sample_pixels());

    let padded = dir.paint(&[
        "view",
        "--bbox",
        "2,1,2,2",
        "--scale",
        "1",
        "--context-pad",
        "9",
    ]);
    let inside = dir.paint(&["view", "--bbox", "0,0,4,3", "--scale", "1"]);

    for output in [padded, inside] {
        assert_eq!(output.status.code(), Some(0));
        assert!(output.stderr.is_empty());
    }
}

#[test]
// --bbox が絵に全く重ならないエラー（終了コード 2）の文には、書いた四角・絵の大きさ・値の形が入る。
fn view_は_bbox_が絵に重ならないエラーの文に絵の大きさと値の形を入れる() {
    let dir = Workdir::new("view_bbox_outside");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&["view", "--bbox", "4,0,2,2", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = error_json(&output);
    assert_eq!(error["error"]["kind"], "invalid_input");
    let message = error["error"]["message"].as_str().expect("文");
    assert!(message.contains("4,0,2,2"), "{message}");
    assert!(message.contains("幅 4、高さ 3"), "{message}");
    assert!(message.contains("右下の点ではありません"), "{message}");
}

#[test]
// views がリンクなら、リンクの先（.paint の外）には何も書かず、内部エラー（1）で止まる。
fn views_がリンクなら_view_は外に書かず終了コード1で止まる() {
    let dir = Workdir::new("view_link");
    let outside = Workdir::new("view_link_outside");
    init_sample(&dir, &sample_pixels());
    std::os::unix::fs::symlink(&outside.path, dir.file(".paint/views")).expect("作れる");

    let output = dir.paint(&["view", "--bbox", "0,0,2,2", "--scale", "1"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read_dir(&outside.path).expect("読める").count(), 0);
}

#[test]
// --context-pad を付けなければ余白は 0。切り出す範囲は --bbox のまま。
fn view_は余白を付けなければ_bbox_そのままを切り出す() {
    let dir = Workdir::new("view_no_pad");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&[
        "view",
        "--bbox",
        "1,1,2,1",
        "--scale",
        "1",
        "--sampling",
        "nearest",
    ]);

    let line = stdout_json(&output);
    assert_eq!(line["context_pad"], 0);
    assert_eq!(line["padded_bbox"], line["bbox"]);
    assert_eq!(
        (line["out_width"].as_u64(), line["out_height"].as_u64()),
        (Some(2), Some(1))
    );
}

#[test]
// 余白が巨大でも、幅の足し算があふれても、panic せずに画像の範囲へ切り詰めて成功する（誤りではないので終了コード 0）。
fn 巨大な余白や幅でも_view_は画像の範囲に切り詰めて成功する() {
    let dir = Workdir::new("view_huge");
    init_sample(&dir, &sample_pixels());

    let padded = dir.paint(&[
        "view",
        "--bbox",
        "1,1,1,1",
        "--context-pad",
        "4294967295",
        "--scale",
        "1",
        "--sampling",
        "nearest",
    ]);
    let wide = dir.paint(&[
        "view",
        "--bbox",
        "2,0,4294967295,2",
        "--scale",
        "1",
        "--sampling",
        "nearest",
    ]);

    assert_eq!(padded.status.code(), Some(0));
    assert_eq!(
        stdout_json(&padded)["padded_bbox"],
        serde_json::json!({ "x": 0, "y": 0, "w": 4, "h": 3 })
    );
    assert_eq!(wide.status.code(), Some(0));
    assert_eq!(
        stdout_json(&wide)["padded_bbox"],
        serde_json::json!({ "x": 2, "y": 0, "w": 2, "h": 2 })
    );
}

// 先頭の画素 (0, 0) を不透明な赤にした、4×3 の見本。
fn red_first_pixels() -> Vec<u8> {
    let mut pixels = sample_pixels();
    pixels[..4].copy_from_slice(&[255, 0, 0, 255]);
    pixels
}

#[test]
// 赤 (255, 0, 0) の OKLab は、公開されている値（L=0.627955, a=0.224863, b=0.125846）。linear は 1, 0, 0。
fn pick_は赤の画素を_srgb_線形_oklab_で標準出力に1行だけ出す() {
    let dir = Workdir::new("pick_red");
    init_sample(&dir, &red_first_pixels());

    let output = dir.paint(&["pick", "0,0"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    let line = stdout_json(&output);
    assert_eq!(line["command"], "pick");
    assert_eq!((line["x"].as_u64(), line["y"].as_u64()), (Some(0), Some(0)));
    assert_eq!(
        line["srgb"],
        serde_json::json!({ "r": 255, "g": 0, "b": 0 })
    );
    assert_eq!(line["alpha"], 255);
    assert_eq!(
        line["linear"],
        serde_json::json!({ "r": 1.0, "g": 0.0, "b": 0.0 })
    );
    assert_eq!(
        line["oklab"],
        serde_json::json!({ "l": 0.627_955, "a": 0.224_863, "b": 0.125_846 })
    );
    assert_eq!(line["project_revision"], 1);
}

#[test]
// (1, 1) は 5 番目の画素（番号は y*幅+x）。値 105、透明度 128（半透明）。色は透明度を掛けずに返り、透明度は別の項目。
fn pick_は座標の画素を選び透明度は色に掛けず別に返す() {
    let dir = Workdir::new("pick_alpha");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&["pick", "1,1"]);

    let line = stdout_json(&output);
    assert_eq!(
        line["srgb"],
        serde_json::json!({ "r": 105, "g": 150, "b": 200 })
    );
    assert_eq!(line["alpha"], 128);
    // 105 の線形は約 0.1413。透明度 128/255 を掛けた値ではない。
    let red = line["linear"]["r"].as_f64().unwrap_or_default();
    assert!((red - 0.1413).abs() < 1e-3);
}

#[test]
// 右下の端 (3, 2) も取れる。透明度 0 の画素でも、色は保存されたまま返る（11 番目の画素。値 231、透明度 0）。
fn pick_は画像の端の画素も取れる() {
    let dir = Workdir::new("pick_edge");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&["pick", "3,2"]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(
        line["srgb"],
        serde_json::json!({ "r": 231, "g": 24, "b": 200 })
    );
    assert_eq!(line["alpha"], 0);
}

#[test]
// pick は読むだけ。.paint の中は 1 バイトも変わらず、views も作らない。
fn pick_はプロジェクトを書き換えず_views_も作らない() {
    let dir = Workdir::new("pick_readonly");
    init_sample(&dir, &sample_pixels());
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&["pick", "2,1"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
fn 別の手が読み取りのロックを持っていても_pick_はできる() {
    let dir = Workdir::new("pick_shared");
    init_sample(&dir, &sample_pixels());
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock_shared().expect("共有ロックを取れる");

    let output = dir.paint(&["pick", "0,0"]);

    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn 書く側が排他ロックを持っていれば_pick_は終了コード4で何も出さない() {
    let dir = Workdir::new("pick_locked");
    init_sample(&dir, &sample_pixels());
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");

    let output = dir.paint(&["pick", "0,0"]);

    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty());
    assert_eq!(error_json(&output)["error"]["kind"], "conflict");
}

#[test]
fn プロジェクトが無ければ_pick_は終了コード3で何も作らない() {
    let dir = Workdir::new("pick_no_project");

    let output = dir.paint(&["pick", "0,0"]);

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert!(!dir.file(".paint").exists());
}

#[test]
fn blob_が壊れていれば_pick_は終了コード5で何も出さない() {
    let dir = Workdir::new("pick_broken_blob");
    let init = init_sample(&dir, &sample_pixels());
    let mut blob = fs::read(blob_path(&dir, &init)).expect("読める");
    blob[0] ^= 1;
    fs::write(blob_path(&dir, &init), blob).expect("書ける");

    let output = dir.paint(&["pick", "0,0"]);

    assert_eq!(output.status.code(), Some(5));
    assert!(output.stdout.is_empty());
    assert_eq!(error_json(&output)["error"]["kind"], "hash_mismatch");
}

#[test]
// project.json はあるが blob が消えているときは、見つからない（3）。何も出さない。
fn blob_が無ければ_pick_は終了コード3で何も出さない() {
    let dir = Workdir::new("pick_missing_blob");
    let init = init_sample(&dir, &sample_pixels());
    fs::remove_file(blob_path(&dir, &init)).expect("消せる");

    let output = dir.paint(&["pick", "0,0"]);

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert_eq!(error_json(&output)["error"]["kind"], "not_found");
}

#[test]
// 座標の誤りは、どれも終了コード 2。何も出さず、何も書かない。画像の外（幅 4・高さ 3 なので x は 0〜3、y は 0〜2）は invalid_input、読めない書き方は usage と、種類まで 1 つずつ確かめる。
fn pick_の座標の誤りは終了コード2で何も出さない() {
    let dir = Workdir::new("pick_bad_args");
    init_sample(&dir, &sample_pixels());
    let before = snapshot(&dir.file(".paint"));
    // (引数, 期待する error.kind) の組を並べる。
    let cases: [(&[&str], &str); 12] = [
        (&["pick"], "usage"),
        (&["pick", "4,0"], "invalid_input"),
        (&["pick", "0,3"], "invalid_input"),
        (&["pick", "4294967295,0"], "invalid_input"),
        (&["pick", "4294967296,0"], "usage"),
        (&["pick", "1"], "usage"),
        (&["pick", "1,2,3"], "usage"),
        (&["pick", "a,b"], "usage"),
        (&["pick", "-1,2"], "usage"),
        (&["pick", " 1,2"], "usage"),
        (&["pick", "1.5,2"], "usage"),
        (&["pick", "1,2", "3,4"], "usage"),
    ];

    for (args, kind) in cases {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        // 書き方の誤りは usage、画像の外は invalid_input（どちらも終了コード 2）。
        assert_eq!(error_json(&output)["error"]["kind"], kind, "{args:?}");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから region add の E2E。見本の画像は 4×3 なので、多角形はその中に収める。
// project.json と log.ndjson から、前後で比べる値を取り出す。log は 1 行ずつ JSON にして、配列で返す。
fn log_lines(dir: &Workdir) -> Vec<Value> {
    let text = fs::read_to_string(dir.file(".paint/log.ndjson"))
        .unwrap_or_else(|error| panic!("ログを読めません: {error}"));
    text.lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("JSON ではありません: {error}"))
        })
        .collect()
}

// blobs の中のファイルの名前を、名前順に並べる。
fn blob_names(dir: &Workdir) -> Vec<String> {
    let entries = fs::read_dir(dir.file(".paint/blobs"))
        .unwrap_or_else(|error| panic!("blobs を読めません: {error}"));
    let mut names: Vec<String> = entries
        .map(|entry| {
            let entry = entry.unwrap_or_else(|error| panic!("読めません: {error}"));
            entry.file_name().to_string_lossy().to_string()
        })
        .collect();
    names.sort();
    names
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。region_id は r1、project_revision は init の 1 から 2 に上がる。bbox はぼかし（feather 1 → 半径 3）を含む。
fn region_add_は範囲を足して_json_を1行だけ出す() {
    let dir = Workdir::new("region_add_ok");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "1"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.lines().count(), 1);
    let line: Value = serde_json::from_str(stdout.trim_end()).expect("JSON");
    assert_eq!(line["command"], "region_add");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["region_id"], "r1");
    assert_eq!(line["feather"], 1.0);
    assert_eq!(line["project_revision"], 2);
    // 範囲は x 0〜3、y 0〜2 の画素に触れ、ぼかしの半径 3 だけ広がっても画像の中（4×3）に切り詰められる。
    assert_eq!(line["bbox"]["x"], 0);
    assert_eq!(line["bbox"]["y"], 0);
    assert_eq!(line["bbox"]["w"], 4);
    assert_eq!(line["bbox"]["h"], 3);
    assert_eq!(line["tiles"], 1);
}

#[test]
// 範囲は project.json にだけ置く。log には region_add の行が 1 本増え、通し番号は 2。画像の blob は増えず、project.json の image も変わらない。
fn region_add_は_project_json_とログに書き_blob_は増やさない() {
    let dir = Workdir::new("region_add_files");
    let init = init_sample(&dir, &sample_pixels());
    let blobs_before = blob_names(&dir);
    let image_before = dir.read_json(".paint/project.json")["image"].clone();

    let output = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "1.5"]);

    assert_eq!(output.status.code(), Some(0));
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 2);
    assert_eq!(project["last_seq"], 2);
    assert_eq!(project["image"], image_before);
    assert_eq!(project["image"]["blob"], blob_name(&init));
    assert_eq!(project["regions"].as_array().map(Vec::len), Some(1));
    assert_eq!(project["regions"][0]["id"], "r1");
    assert_eq!(project["regions"][0]["feather"], 1.5);
    assert_eq!(project["regions"][0]["polygon"][0][0], 0.5);
    assert_eq!(project["regions"][0]["polygon"][2][1], 2.5);
    assert_eq!(blob_names(&dir), blobs_before);
    let lines = log_lines(&dir);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2]["seq"], 2);
    assert_eq!(lines[2]["op"], "region_add");
    // ログの region は、apply で再生できるよう、id・多角形・ぼかしを project.json と同じ形で持つ。
    assert_eq!(lines[2]["region"], project["regions"][0]);
}

#[test]
// 2 つめの範囲は r2。1 つめは残り、版と通し番号は 1 ずつ上がる。
fn region_add_を重ねると_id_は_r1_r2_と増える() {
    let dir = Workdir::new("region_add_twice");
    init_sample(&dir, &sample_pixels());
    dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);

    let output = dir.paint(&[
        "region",
        "add",
        "--polygon",
        "0,0 2,0 2,2",
        "--feather",
        "0",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 3);
    assert_eq!(project["last_seq"], 3);
    assert_eq!(project["regions"][0]["id"], "r1");
    assert_eq!(project["regions"][1]["id"], "r2");
    assert_eq!(project["regions"][1]["polygon"][1][0], 2.0);
}

#[test]
// 小数は丸めずにそのまま保存する（0.1 のような 2 進数で割り切れない値でも、読み戻して同じ）。
fn region_add_の小数は保存しても値が変わらない() {
    let dir = Workdir::new("region_add_float");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&[
        "region",
        "add",
        "--polygon",
        "0.1,0.30000000000000004 3.7,0.1 2.2999999999999998,2.9",
        "--feather",
        "0.1",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["regions"][0]["polygon"][0][0].as_f64(), Some(0.1));
    assert_eq!(
        project["regions"][0]["polygon"][0][1].as_f64(),
        Some(0.300_000_000_000_000_04)
    );
    assert_eq!(project["regions"][0]["polygon"][2][0].as_f64(), Some(2.3));
    assert_eq!(project["regions"][0]["feather"].as_f64(), Some(0.1));
}

#[test]
// 範囲を足しても画像は変わらない。export した PNG は、足す前と画素まで同じ。
fn region_add_のあとも画像は変わらない() {
    let dir = Workdir::new("region_add_image");
    let pixels = sample_pixels();
    init_sample(&dir, &pixels);

    dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "1"]);
    let output = dir.paint(&["export", "out.png"]);

    assert_eq!(output.status.code(), Some(0));
    let (width, height, exported) = read_png(&dir.file("out.png"));
    assert_eq!((width, height), (WIDTH, HEIGHT));
    // 透明な画素（透明度 0）の色は、書き出しで 0 に揃う。比べるのは透明度が 0 でない画素だけ。
    for (before, after) in pixels.chunks(4).zip(exported.chunks(4)) {
        if before[3] != 0 {
            assert_eq!(before, after);
        }
    }
}

#[test]
// --dry-run は本物のファイルを 1 バイトも変えない。出すのは bbox とタイルの数だけ（region_id も project_revision も出さない）。
fn region_add_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("region_add_dry");
    init_sample(&dir, &sample_pixels());
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&[
        "region",
        "add",
        "--polygon",
        SQUARE,
        "--feather",
        "0",
        "--dry-run",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let line: Value =
        serde_json::from_str(String::from_utf8_lossy(&output.stdout).trim_end()).expect("JSON");
    assert_eq!(line["command"], "region_add");
    assert_eq!(line["dry_run"], true);
    assert_eq!(line["bbox"]["x"], 0);
    assert_eq!(line["bbox"]["w"], 4);
    assert_eq!(line["bbox"]["h"], 3);
    assert_eq!(line["tiles"], 1);
    assert!(line.get("region_id").is_none());
    assert!(line.get("project_revision").is_none());
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// ぼかしなしなら、範囲に触れる画素だけが bbox になる。dry-run で、x 1〜2・y 1 の 2 画素に収まる小さな四角を見る。
fn region_add_の_dry_run_のぼかしなしの_bbox_は触れる画素だけ() {
    let dir = Workdir::new("region_add_dry_bbox");
    init_sample(&dir, &sample_pixels());

    let output = dir.paint(&[
        "region",
        "add",
        "--polygon",
        "1,1 3,1 3,2 1,2",
        "--feather",
        "0",
        "--dry-run",
    ]);

    let line: Value =
        serde_json::from_str(String::from_utf8_lossy(&output.stdout).trim_end()).expect("JSON");
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 1, "y": 1, "w": 2, "h": 1})
    );
}

#[test]
// --expected-revision が合えば成功し、違えば終了コード 4（conflict）で何も書かない。dry-run でも同じ。
fn region_add_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("region_add_revision");
    init_sample(&dir, &sample_pixels());
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec![
            "region",
            "add",
            "--polygon",
            SQUARE,
            "--feather",
            "0",
            "--expected-revision",
            "5",
        ];
        args.extend_from_slice(extra);

        let output = dir.paint(&args);

        assert_eq!(output.status.code(), Some(4), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let ok = dir.paint(&[
        "region",
        "add",
        "--polygon",
        SQUARE,
        "--feather",
        "0",
        "--expected-revision",
        "1",
    ]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(dir.read_json(".paint/project.json")["project_revision"], 2);
}

#[test]
// 引数の誤りは、どれも終了コード 2。何も出さず、何も書かない。多角形が作れない・ぼかしが範囲外・画像の外・書き方の誤りを、種類まで 1 つずつ確かめる。
fn region_add_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("region_add_bad_args");
    init_sample(&dir, &sample_pixels());
    let before = snapshot(&dir.file(".paint"));

    for (args, kind) in BAD_REGION_ARGS {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], kind, "{args:?}");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// プロジェクトが無いフォルダでは、終了コード 3（not_found）。dry-run でも同じ。.paint は作らない。
fn プロジェクトが無ければ_region_add_は終了コード3() {
    let dir = Workdir::new("region_add_no_project");

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec!["region", "add", "--polygon", SQUARE, "--feather", "0"];
        args.extend_from_slice(extra);

        let output = dir.paint(&args);

        assert_eq!(output.status.code(), Some(3), "{args:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(error_json(&output)["error"]["kind"], "not_found");
        assert!(!dir.file(".paint").exists());
    }
}

#[test]
// 書く側が排他ロックを持っていれば、region add は競合（4）で止まり、何も書かない。
fn 書く側が排他ロックを持っていれば_region_add_は終了コード4() {
    let dir = Workdir::new("region_add_locked");
    init_sample(&dir, &sample_pixels());
    let before = snapshot(&dir.file(".paint"));
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");

    let output = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);

    assert_eq!(output.status.code(), Some(4));
    assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから fill の E2E。

// 見本の画像（4×3）を init して、x 1〜2・y 0〜1 の 2×2 画素を覆う範囲 r1（ぼかしなし）を足す。
fn init_with_region(dir: &Workdir) {
    init_sample(dir, &sample_pixels());
    let output = dir.paint(&[
        "region",
        "add",
        "--polygon",
        "1,0 3,0 3,2 1,2",
        "--feather",
        "0",
    ]);
    assert_eq!(output.status.code(), Some(0));
}

// export して、書き出された PNG の画素を返す。
fn exported_pixels(dir: &Workdir) -> Vec<u8> {
    let output = dir.paint(&["export", "out.png"]);
    assert_eq!(output.status.code(), Some(0));
    read_png(&dir.file("out.png")).2
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。bbox はぼかしの分を含み、tiles は触れるタイルの数。project_revision は init の 1、region add の 2 から 3 に上がる。
fn fill_は範囲を塗って_json_を1行だけ出す() {
    let dir = Workdir::new("fill_ok");
    init_with_region(&dir);

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#FF0000"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let line = stdout_json(&output);
    assert_eq!(line["command"], "fill");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["region_id"], "r1");
    assert_eq!(line["color"], "#ff0000ff");
    assert_eq!(line["project_revision"], 3);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 1, "y": 0, "w": 2, "h": 2})
    );
    assert_eq!(line["tiles"], 1);
    assert_eq!(line["blob"].as_str().map(str::len), Some(64));
}

#[test]
// 新しい画像は、新しい blob（名前は出力の blob）に書かれ、元の blob は残る。ログには fill の行（範囲・色・結果の blob）が増え、project.json の image は新しい blob を指す。範囲の一覧は変わらない。
fn fill_は新しい_blob_とログと_project_json_を書く() {
    let dir = Workdir::new("fill_files");
    init_with_region(&dir);
    let before = dir.read_json(".paint/project.json");
    let blobs_before = blob_names(&dir);

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#ff000080"]);

    assert_eq!(output.status.code(), Some(0));
    let blob = stdout_json(&output)["blob"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 3);
    assert_eq!(project["last_seq"], 3);
    assert_eq!(project["image"]["blob"], blob.as_str());
    assert_ne!(project["image"]["blob"], before["image"]["blob"]);
    assert_eq!(
        (
            project["image"]["width"].as_u64(),
            project["image"]["height"].as_u64()
        ),
        (Some(4), Some(3))
    );
    assert_eq!(project["regions"], before["regions"]);
    let blobs_after = blob_names(&dir);
    assert_eq!(blobs_after.len(), blobs_before.len() + 1);
    assert!(blobs_after.contains(&blob));
    assert!(blobs_before.iter().all(|name| blobs_after.contains(name)));
    let lines = log_lines(&dir);
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[3]["seq"], 3);
    assert_eq!(lines[3]["op"], "fill");
    assert_eq!(lines[3]["region"], "r1");
    assert_eq!(lines[3]["color"], "#ff000080");
    assert_eq!(lines[3]["image"], project["image"]);
}

#[test]
// 範囲の中は不透明な色になり、範囲の外の画素は 8bit で 1 つも変わらない。
fn fill_の範囲の外の画素は変わらない() {
    let dir = Workdir::new("fill_outside");
    init_with_region(&dir);
    let before = exported_pixels(&dir);

    dir.paint(&["fill", "--region", "r1", "--color", "#00ff00"]);

    let after = exported_pixels(&dir);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let inside = (1..3).contains(&x) && (0..2).contains(&y);
            let expected: &[u8] = if inside {
                &[0, 255, 0, 255]
            } else {
                pixel_at(&before, WIDTH, x, y)
            };
            assert_eq!(pixel_at(&after, WIDTH, x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
// 半透明の色は、下の画素と線形で混ざる。左上の画素は (0, 255, 200, 255)。赤（透明度 128）を重ねると (188, 187, 146, 255)。
fn fill_の半透明の色は下の色と混ざる() {
    let dir = Workdir::new("fill_alpha");
    init_sample(&dir, &sample_pixels());
    dir.paint(&[
        "region",
        "add",
        "--polygon",
        "0,0 1,0 1,1 0,1",
        "--feather",
        "0",
    ]);

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#ff000080"]);

    assert_eq!(output.status.code(), Some(0));
    let pixels = exported_pixels(&dir);
    assert_eq!(pixel_at(&pixels, WIDTH, 0, 0), &[188, 187, 146, 255]);
    assert_eq!(
        pixel_at(&pixels, WIDTH, 1, 0),
        pixel_at(&sample_pixels(), WIDTH, 1, 0)
    );
}

#[test]
// 大きい画像（40×30）で、ぼかしのある範囲を塗る。出力の bbox（ぼかしを含む）の外の画素は 8bit で 1 つも変わらず、中は塗られている。
fn fill_のぼかしの外の画素も変わらない() {
    let dir = Workdir::new("fill_blur");
    let (width, height) = (40_u32, 30_u32);
    let mut pixels = Vec::new();
    for index in 0..(width * height) {
        let value = u8::try_from(index % 251).unwrap_or(0);
        let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
        pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
    }
    write_png_sized(&dir.file("in.png"), width, height, &pixels);
    dir.paint(&["init", "--from", "in.png"]);
    let region = dir.paint(&[
        "region",
        "add",
        "--polygon",
        "10,8 22.5,8 22.5,19.5 10,19.5",
        "--feather",
        "2",
    ]);
    assert_eq!(region.status.code(), Some(0));

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#fa0a0ac8"]);

    assert_eq!(output.status.code(), Some(0));
    let bbox = stdout_json(&output)["bbox"].clone();
    let (bx, by) = (
        bbox["x"].as_u64().unwrap_or(0),
        bbox["y"].as_u64().unwrap_or(0),
    );
    let (bw, bh) = (
        bbox["w"].as_u64().unwrap_or(0),
        bbox["h"].as_u64().unwrap_or(0),
    );
    assert_eq!((bx, by, bw, bh), (4, 2, 25, 24));
    let after = exported_pixels(&dir);
    let mut changed = 0;
    for y in 0..height {
        for x in 0..width {
            let (px, py) = (u64::from(x), u64::from(y));
            let inside = px >= bx && px < bx + bw && py >= by && py < by + bh;
            let same = pixel_at(&after, width, x, y) == pixel_at(&pixels, width, x, y);
            if !inside {
                assert!(same, "bbox の外が変わった: ({x}, {y})");
            } else if !same {
                changed += 1;
            }
        }
    }
    assert!(changed > 200, "bbox の中は塗られている: {changed}");
}

#[test]
// ぼかし σ = 1.5 の半径は ceil(4.5) = 5。3σ が整数でないときも、bbox は範囲（10..20 × 8..16）を 5 だけ広げた (5, 3, 20, 18) で、その外の画素は 8bit で 1 つも変わらない。
fn fill_のぼかしの半径は3シグマの切り上げでその外の画素は変わらない() {
    // Workdir は、このファイルの上のほうで説明した、テスト用の空の一時フォルダ。
    let dir = Workdir::new("fill_ceil_radius");
    // init と region add（feather 1.5）までを流し、init したときの画素を返す補助。
    let before = init_opaque_with_region(&dir, "1.5");

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#fa0a0a"]);

    assert_eq!(output.status.code(), Some(0));
    // ["bbox"] は JSON の項目の取り出し。clone() は、借りた値の複製（値を持ち出すため）。
    let bbox = stdout_json(&output)["bbox"].clone();
    // 5.into() は、数 5 を JSON の値（Value）にする。(a, b) のタプルどうしを == で比べるので、右辺も Value にそろえる。
    assert_eq!((bbox["x"].clone(), bbox["y"].clone()), (5.into(), 3.into()));
    assert_eq!(
        (bbox["w"].clone(), bbox["h"].clone()),
        (20.into(), 18.into())
    );
    let after = exported_pixels(&dir);
    let mut changed = 0;
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            // (5..25) は 5 から 24 までの範囲。.contains(&x) は、その範囲に x が入るか。範囲 10..20 を半径 5 だけ広げた (5..25 × 3..21) の中か。
            let inside = (5..25).contains(&x) && (3..21).contains(&y);
            // 画素 (x, y) の 4 バイトが、塗る前と同じか。
            let same = pixel_at(&after, 40, x, y) == pixel_at(&before, 40, x, y);
            if !inside {
                // 半径の外は、8bit で 1 つも変わってはいけない。{x} は変数 x を埋める。
                assert!(same, "半径 5 の外が変わった: ({x}, {y})");
            } else if !same {
                // 半径の中で変わった画素を数える（何も塗らなくても「外が変わらない」は成り立つので、中が塗られていることも確かめる）。
                changed += 1;
            }
        }
    }
    assert!(changed > 100, "半径の中は塗られている: {changed}");
}

#[test]
// 何も無い（透明な）絵に、ぼかしのある範囲を塗る。縁の半透明の画素も、書き出した PNG では色が塗った色のまま（黒く沈まない）。透明度が 0 の画素は、元の色（0, 0, 0）のまま。
fn 透明な絵に塗ったぼかしの縁は黒縁にならず塗った色のまま書き出される() {
    let dir = Workdir::new("fill_fringe");
    // [0; 40 * 30 * 4] は、0 を 4800 個並べた配列（全部の画素が透明な黒）。&[...] で借りて、PNG を書く補助に渡す。
    write_png_sized(&dir.file("in.png"), 40, 30, &[0; 40 * 30 * 4]);
    assert_eq!(
        dir.paint(&["init", "--from", "in.png"]).status.code(),
        Some(0)
    );
    let region = dir.paint(&[
        "region",
        "add",
        "--polygon",
        "10,8 20,8 20,16 10,16",
        "--feather",
        "2",
    ]);
    assert_eq!(region.status.code(), Some(0));
    // 不透明な色（#fa0a0a = 250, 10, 10）で塗る。呼び出しをつなげて、終了コードだけを取り出す。
    assert_eq!(
        dir.paint(&["fill", "--region", "r1", "--color", "#fa0a0a"])
            .status
            .code(),
        Some(0)
    );

    // export して、書き出された PNG の画素（4 バイトずつ）を読む。
    let pixels = exported_pixels(&dir);

    // 縁の（半透明の）画素の数。
    let mut edge = 0;
    // chunks(4) は、4 バイト（1 画素）ずつに分ける。
    for pixel in pixels.chunks(4) {
        // match は、透明度（4 番目のバイト）の値ごとに処理を分ける。0 と 255 は値そのものの腕、alpha は残り全部を変数 alpha に入れる腕。
        match pixel[3] {
            // 完全に透明な画素は、元の色のバイトのまま。
            0 => assert_eq!(pixel, [0, 0, 0, 0]),
            // 完全に塗られた画素は、塗った色そのまま。
            255 => assert_eq!(pixel, [250, 10, 10, 255]),
            alpha => {
                edge += 1;
                // pixel[..3] は先頭の 3 バイト（赤・緑・青）。zip は、2 つの並びを組にして同時に進める。
                for (channel, expected) in pixel[..3].iter().zip([250_u8, 10, 10]) {
                    // abs_diff は、符号なしの 2 つの数の差の絶対値。8bit の丸めで 1 まではずれてよい。黒く沈むと、ここで大きくずれる。
                    assert!(
                        channel.abs_diff(expected) <= 1,
                        "縁の色が沈んだ: {pixel:?}（透明度 {alpha}）"
                    );
                }
            }
        }
    }
    // 縁の画素が実際にある（何も塗られていない絵でも、上の確認は通ってしまうので）。
    assert!(edge > 100, "縁の半透明の画素がある: {edge}");
}

#[test]
// 同じ範囲を続けて塗ると、2 回目は 1 回目の結果の上に塗る。blob は 1 つずつ増え、版も 1 ずつ上がる。
fn fill_を重ねると2回目は1回目の結果に塗る() {
    let dir = Workdir::new("fill_twice");
    init_with_region(&dir);

    dir.paint(&["fill", "--region", "r1", "--color", "#ff0000"]);
    let output = dir.paint(&["fill", "--region", "r1", "--color", "#0000ff80"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)["project_revision"], 4);
    assert_eq!(blob_names(&dir).len(), 3);
    let pixels = exported_pixels(&dir);
    // 不透明な赤の上に、青（透明度 128）。赤は線形で (1 − 128/255) だけ残って 187、青は 188。
    assert_eq!(pixel_at(&pixels, WIDTH, 1, 0), &[187, 0, 188, 255]);
}

#[test]
// --dry-run は本物のファイルを 1 バイトも変えない。出すのは bbox とタイルの数だけ。
fn fill_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("fill_dry");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#ff0000", "--dry-run"]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "fill");
    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 1, "y": 0, "w": 2, "h": 2})
    );
    assert_eq!(line["tiles"], 1);
    assert!(line.get("blob").is_none());
    assert!(line.get("project_revision").is_none());
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 知らない範囲は終了コード 3（not_found）。dry-run でも同じ。何も書かない。
fn fill_は知らない範囲を終了コード3で何も書かない() {
    let dir = Workdir::new("fill_unknown");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec!["fill", "--region", "r9", "--color", "#ff0000"];
        args.extend_from_slice(extra);

        let output = dir.paint(&args);

        assert_eq!(output.status.code(), Some(3), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "not_found");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
}

#[test]
// プロジェクトが無いフォルダでは、終了コード 3。.paint は作らない。
fn プロジェクトが無ければ_fill_は終了コード3() {
    let dir = Workdir::new("fill_no_project");

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#ff0000"]);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(error_json(&output)["error"]["kind"], "not_found");
    assert!(!dir.file(".paint").exists());
}

#[test]
// --expected-revision が合えば成功し、違えば終了コード 4（conflict）で何も書かない。dry-run でも同じ。
fn fill_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("fill_revision");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec![
            "fill",
            "--region",
            "r1",
            "--color",
            "#ff0000",
            "--expected-revision",
            "1",
        ];
        args.extend_from_slice(extra);

        let output = dir.paint(&args);

        assert_eq!(output.status.code(), Some(4), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let ok = dir.paint(&[
        "fill",
        "--region",
        "r1",
        "--color",
        "#ff0000",
        "--expected-revision",
        "2",
    ]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(dir.read_json(".paint/project.json")["project_revision"], 3);
}

#[test]
// 色や引数の書き方の誤りは、終了コード 2（usage）。何も出さず、何も書かない。
fn fill_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("fill_bad_args");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));

    for (args, kind) in BAD_FILL_ARGS {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], kind, "{args:?}");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// blob が壊れていれば、終了コード 5（hash_mismatch）で何も書かない。
fn blob_が壊れていれば_fill_は終了コード5で何も書かない() {
    let dir = Workdir::new("fill_corrupt");
    let init = init_sample(&dir, &sample_pixels());
    dir.paint(&[
        "region",
        "add",
        "--polygon",
        "1,0 3,0 3,2 1,2",
        "--feather",
        "0",
    ]);
    let path = blob_path(&dir, &init);
    let mut bytes = fs::read(&path).expect("読める");
    bytes[0] ^= 1;
    fs::write(&path, &bytes).expect("書ける");
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#ff0000"]);

    assert_eq!(output.status.code(), Some(5));
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 書く側が排他ロックを持っていれば、fill は競合（4）で止まり、何も書かない。
fn 書く側が排他ロックを持っていれば_fill_は終了コード4() {
    let dir = Workdir::new("fill_locked");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");

    let output = dir.paint(&["fill", "--region", "r1", "--color", "#ff0000"]);

    assert_eq!(output.status.code(), Some(4));
    assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// --dry-run と --expected-revision の組み合わせ。版が合えば bbox とタイルの数を返し、違えば終了コード 4 で何も書かず何も出さない。
fn fill_の_dry_run_は期待する版が合えば通り違えば終了コード4() {
    let dir = Workdir::new("fill_dry_revision");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));

    let stale = dir.paint(&[
        "fill",
        "--region",
        "r1",
        "--color",
        "#ff0000",
        "--dry-run",
        "--expected-revision",
        "1",
    ]);
    let current = dir.paint(&[
        "fill",
        "--region",
        "r1",
        "--color",
        "#ff0000",
        "--expected-revision",
        "2",
        "--dry-run",
    ]);

    assert_eq!(stale.status.code(), Some(4));
    assert!(stale.stdout.is_empty());
    assert_eq!(error_json(&stale)["error"]["kind"], "conflict");
    assert_eq!(current.status.code(), Some(0));
    let line = stdout_json(&current);
    assert_eq!(line["dry_run"], true);
    assert_eq!(line["tiles"], 1);
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから patch --from self の E2E。

// 40×30 の不透明な画像（色は位置で決まる）を init して、範囲 r1 を足す。多角形は x 10〜20・y 8〜16 の四角で、feather は引数。
// 戻り値は、init したときの画素（あとで、変わっていないことを比べる）。
fn init_opaque_with_region(dir: &Workdir, feather: &str) -> Vec<u8> {
    let mut pixels = Vec::new();
    // 30_u32 は、型を u32 と決めた 30。
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            pixels.extend_from_slice(&[
                // 色は位置で決まる（同じ色の画素が無いので、どこから写したかが分かる）。try_from は、u8 に入りきらなければ Err。
                u8::try_from(x * 6).unwrap_or(0),
                u8::try_from(y * 8).unwrap_or(0),
                u8::try_from((x + y) % 256).unwrap_or(0),
                255,
            ]);
        }
    }
    // 40×30 の PNG を書いて、init の入力にする。
    write_png_sized(&dir.file("in.png"), 40, 30, &pixels);
    assert_eq!(
        dir.paint(&["init", "--from", "in.png"]).status.code(),
        Some(0)
    );
    // x 10〜20・y 8〜16 の四角の範囲を足す（r1、版は 2 になる）。
    let region = dir.paint(&[
        "region",
        "add",
        "--polygon",
        "10,8 20,8 20,16 10,16",
        "--feather",
        feather,
    ]);
    assert_eq!(region.status.code(), Some(0));
    // init したときの画素を返す。
    pixels
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。project_revision は init の 1、region add の 2 から 3 に上がる。
fn patch_self_は範囲に別の場所を貼って_json_を1行だけ出す() {
    let dir = Workdir::new("patch_self_ok");
    init_opaque_with_region(&dir, "0");

    let output = dir.paint(&[
        "patch", "--region", "r1", "--from", "self", "--offset", "12,5",
    ]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let line = stdout_json(&output);
    assert_eq!(line["command"], "patch");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["from"], "self");
    assert_eq!(line["region_id"], "r1");
    // json! で、期待する JSON を書く。配列も比べられる。
    assert_eq!(line["offset"], serde_json::json!([12, 5]));
    assert_eq!(line["project_revision"], 3);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 10, "y": 8, "w": 10, "h": 8})
    );
    assert_eq!(line["tiles"], 1);
    // BLAKE3 の 16 進は 64 文字。as_str は、文字なら Some。
    assert_eq!(line["blob"].as_str().map(str::len), Some(64));
}

#[test]
// コピー先 (x, y) には、コピー元 (x + dx, y + dy) の画素が入る。範囲の外の画素は、8bit で 1 つも変わらない。コピー元とコピー先が重なる貼り方（offset 2,1）でも、重ねる前の画像から読む。
fn patch_self_はコピー先にコピー元の画素を写し範囲の外は変えない() {
    let dir = Workdir::new("patch_self_pixels");
    let before = init_opaque_with_region(&dir, "0");

    dir.paint(&[
        "patch", "--region", "r1", "--from", "self", "--offset", "2,1",
    ]);

    let after = exported_pixels(&dir);
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            // (a..b).contains(&x) は、x が a 以上 b 未満か。範囲の窓の中（ぼかし 0）。
            let inside = (10..20).contains(&x) && (8..16).contains(&y);
            // 窓の中は、コピー元（x+2, y+1）の画素。窓の外は、元のまま。
            let expected: &[u8] = if inside {
                pixel_at(&before, 40, x + 2, y + 1)
            } else {
                pixel_at(&before, 40, x, y)
            };
            assert_eq!(pixel_at(&after, 40, x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
// 負の offset（-4,-3）も、そのまま受け取る。コピー先 (x, y) には、(x - 4, y - 3) の画素が入る。
fn patch_self_は負の_offset_も受け取る() {
    let dir = Workdir::new("patch_self_negative");
    let before = init_opaque_with_region(&dir, "0");

    let output = dir.paint(&[
        "patch", "--region", "r1", "--from", "self", "--offset", "-4,-3",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let after = exported_pixels(&dir);
    assert_eq!(pixel_at(&after, 40, 10, 8), pixel_at(&before, 40, 6, 5));
    assert_eq!(pixel_at(&after, 40, 19, 15), pixel_at(&before, 40, 15, 12));
}

#[test]
// ぼかし（feather 2）のある範囲でも、出力の bbox（ぼかしを含む）の外の画素は 8bit で 1 つも変わらず、中は貼られている。
fn patch_self_のぼかしの外の画素も変わらない() {
    let dir = Workdir::new("patch_self_blur");
    let before = init_opaque_with_region(&dir, "2");

    let output = dir.paint(&[
        "patch", "--region", "r1", "--from", "self", "--offset", "9,6",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let bbox = stdout_json(&output)["bbox"].clone();
    // (a, b) = (..., ...) は、組を 2 つの変数に分ける。as_u64 は、整数なら Some。unwrap_or(0) は、テストの部品なので、落とさない書き方。
    let (bx, by) = (
        bbox["x"].as_u64().unwrap_or(0),
        bbox["y"].as_u64().unwrap_or(0),
    );
    let (bw, bh) = (
        bbox["w"].as_u64().unwrap_or(0),
        bbox["h"].as_u64().unwrap_or(0),
    );
    // ぼかし 2（半径 6）の分だけ、bbox が窓より広い（10-6=4, 8-6=2, 10+12=22, 8+12=20）。
    // ぼかし 2（半径 6）の分だけ、bbox が窓より広い。patch self のテストと同じ値。
    assert_eq!((bx, by, bw, bh), (4, 2, 22, 20));
    let after = exported_pixels(&dir);
    let mut changed = 0;
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            let (px, py) = (u64::from(x), u64::from(y));
            // bbox の中か。bbox の外は、8bit で 1 つも変わってはいけない。
            let inside = px >= bx && px < bx + bw && py >= by && py < by + bh;
            let same = pixel_at(&after, 40, x, y) == pixel_at(&before, 40, x, y);
            if !inside {
                assert!(same, "bbox の外が変わった: ({x}, {y})");
            } else if !same {
                changed += 1;
            }
        }
    }
    // 窓の中が実際に貼られていることも確かめる（何も貼らなくても「外が変わらない」は成り立ってしまう）。
    assert!(changed > 100, "bbox の中は貼られている: {changed}");
}

#[test]
// offset 0,0 は画素を変えない。ただし fill と同じく、版・ログ・project.json は進む（画素が同じなので、blob の名前は元と同じ）。
fn patch_self_の_offset_0_0_は画素を変えず版とログは進む() {
    let dir = Workdir::new("patch_self_zero");
    let before = init_opaque_with_region(&dir, "1");
    let blobs_before = blob_names(&dir);

    let output = dir.paint(&[
        "patch", "--region", "r1", "--from", "self", "--offset", "0,0",
    ]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(exported_pixels(&dir), before);
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 3);
    assert_eq!(project["last_seq"], 3);
    // 画素が同じなので、blob の名前（BLAKE3）も同じ。新しい blob は増えない。
    assert_eq!(blob_names(&dir), blobs_before);
    let lines = log_lines(&dir);
    // ログは、先頭の header 行・init・region_add・patch_self の 4 行。
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[3]["op"], "patch_self");
    assert_eq!(lines[3]["offset"], serde_json::json!([0, 0]));
}

#[test]
// コピー元（窓を offset だけずらした長方形）が画像と 1 画素も重ならないときは、入力の誤り（終了コード 2、error.kind は invalid_input）。dry-run も同じで、何も書かず、何も出さない。窓は x 10〜20・y 8〜16、画像は 40×30。
fn patch_self_はコピー元が画像とまったく重ならないと断り何も書かない() {
    let dir = Workdir::new("patch_self_outside");
    // 40×30 の画像と、範囲 r1（x 10〜20・y 8〜16）を作る。
    init_opaque_with_region(&dir, "0");
    // .paint の中身を丸ごと控える。
    let before = snapshot(&dir.file(".paint"));

    // 右・左・下・上に、ちょうど外れる offset（右は 10+30 = 40 で左端が幅と同じ、左は 20-20 = 0 で右端が 0）と、遠い offset。
    let offsets = ["30,0", "-20,0", "0,22", "0,-16", "100,0", "-100,-100"];
    // 本番と dry-run を順に。
    for extra in [&[][..], &["--dry-run"][..]] {
        // offset を 1 つずつ。
        for offset in offsets {
            let mut args = vec![
                "patch", "--region", "r1", "--from", "self", "--offset", offset,
            ];
            // --dry-run の有無を足す。
            args.extend_from_slice(extra);

            // paint を動かす。
            let output = dir.paint(&args);

            // 終了コードは 2。
            assert_eq!(output.status.code(), Some(2), "{args:?}");
            // 標準出力には何も出さない。
            assert!(output.stdout.is_empty(), "{args:?}");
            assert_eq!(
                error_json(&output)["error"]["kind"],
                "invalid_input",
                "{args:?}"
            );
            // .paint は変わっていない。
            assert_eq!(snapshot(&dir.file(".paint")), before, "{args:?}");
        }
    }
}

#[test]
// コピー元が 1 画素でも画像に重なれば、これまでどおり成功する（外の画素は透明扱いで触れない）。境目は、右が 29（左端 39 で 1 列だけ重なる）、左が -19（右端が 1）、下が 21、上が -15。
fn patch_self_はコピー元が一部だけ画像に重なれば貼れる() {
    let dir = Workdir::new("patch_self_partial");
    // 40×30 の画像と、範囲 r1 を作る。
    init_opaque_with_region(&dir, "0");

    // 先に dry-run、あとで本番。
    for extra in [&["--dry-run"][..], &[][..]] {
        // 1 画素ぶんだけ重なる境目の offset。
        for offset in ["29,0", "-19,0", "0,21", "0,-15"] {
            let mut args = vec![
                "patch", "--region", "r1", "--from", "self", "--offset", offset,
            ];
            // --dry-run の有無を足す。
            args.extend_from_slice(extra);

            // paint を動かす。
            let output = dir.paint(&args);

            // 終了コードは 0。
            assert_eq!(output.status.code(), Some(0), "{args:?}");
        }
    }
}

#[test]
// 新しい blob とログと project.json。ログの patch_self 行は、範囲・offset・結果の画像・通し番号を持つ。元の blob は残る。
fn patch_self_は新しい_blob_とログと_project_json_を書く() {
    let dir = Workdir::new("patch_self_files");
    init_opaque_with_region(&dir, "0");
    let before = dir.read_json(".paint/project.json");
    let blobs_before = blob_names(&dir);

    let output = dir.paint(&[
        "patch", "--region", "r1", "--from", "self", "--offset", "-3,4",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let blob = stdout_json(&output)["blob"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["image"]["blob"], blob.as_str());
    assert_ne!(project["image"]["blob"], before["image"]["blob"]);
    assert_eq!(project["regions"], before["regions"]);
    let blobs_after = blob_names(&dir);
    assert_eq!(blobs_after.len(), blobs_before.len() + 1);
    assert!(blobs_before.iter().all(|name| blobs_after.contains(name)));
    let lines = log_lines(&dir);
    assert_eq!(lines[3]["seq"], 3);
    assert_eq!(lines[3]["op"], "patch_self");
    assert_eq!(lines[3]["region"], "r1");
    assert_eq!(lines[3]["offset"], serde_json::json!([-3, 4]));
    assert_eq!(lines[3]["image"], project["image"]);
}

#[test]
// --dry-run は本物のファイルを 1 バイトも変えない。出すのは bbox とタイルの数だけ。
fn patch_self_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("patch_self_dry");
    init_opaque_with_region(&dir, "0");
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "self",
        "--offset",
        "1,1",
        "--dry-run",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "patch");
    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 10, "y": 8, "w": 10, "h": 8})
    );
    assert_eq!(line["tiles"], 1);
    assert!(line.get("blob").is_none());
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 知らない範囲は終了コード 3、--expected-revision の違いは 4。どちらも dry-run でも同じで、何も書かない。合う版なら通る。
fn patch_self_は知らない範囲と違う版を断り何も書かない() {
    let dir = Workdir::new("patch_self_reject");
    init_opaque_with_region(&dir, "0");
    let before = snapshot(&dir.file(".paint"));

    // [&[][..], &["--dry-run"][..]] は、「何も足さない」と「--dry-run を足す」の 2 通り。[..] は、配列を全部スライスにする。
    for extra in [&[][..], &["--dry-run"][..]] {
        // vec![ ... ] は Vec を作る。mut は、あとで足すため。
        let mut unknown = vec![
            "patch", "--region", "r9", "--from", "self", "--offset", "1,1",
        ];
        // extend_from_slice は、スライスの中身を後ろに足す。
        unknown.extend_from_slice(extra);
        let output = dir.paint(&unknown);
        // {unknown:?} は、失敗したときに、どの引数かを出す。
        assert_eq!(output.status.code(), Some(3), "{unknown:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(error_json(&output)["error"]["kind"], "not_found");

        let mut stale = vec![
            "patch",
            "--region",
            "r1",
            "--from",
            "self",
            "--offset",
            "1,1",
            "--expected-revision",
            "1",
        ];
        stale.extend_from_slice(extra);
        let output = dir.paint(&stale);
        assert_eq!(output.status.code(), Some(4), "{stale:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let ok = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "self",
        "--offset",
        "1,1",
        "--expected-revision",
        "2",
    ]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(dir.read_json(".paint/project.json")["project_revision"], 3);
}

#[test]
// offset や引数の書き方の誤りは、終了コード 2（usage）。何も出さず、何も書かない。
fn patch_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("patch_bad_args");
    init_opaque_with_region(&dir, "0");
    let before = snapshot(&dir.file(".paint"));

    // 配列の要素（組）を、args と kind に分けて取り出す。
    for (args, kind) in BAD_PATCH_ARGS {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], kind, "{args:?}");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// プロジェクトが無いフォルダでは終了コード 3。blob が壊れていれば 5、書く側がロックを持っていれば 4。どれも何も書かない。
fn patch_self_は_paint_が無い_blob_が壊れた_ロック中を断る() {
    let empty = Workdir::new("patch_self_no_project");
    let output = empty.paint(&[
        "patch", "--region", "r1", "--from", "self", "--offset", "1,1",
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert!(!empty.file(".paint").exists());

    let dir = Workdir::new("patch_self_broken");
    init_opaque_with_region(&dir, "0");
    let project = dir.read_json(".paint/project.json");
    let blob = dir
        .file(".paint/blobs")
        .join(project["image"]["blob"].as_str().unwrap_or_default());
    let mut bytes = fs::read(&blob).expect("読める");
    // ^= は、ビットを反転して入れ直す。blob を 1 ビットだけ壊す。
    bytes[0] ^= 1;
    fs::write(&blob, &bytes).expect("書ける");
    let before = snapshot(&dir.file(".paint"));
    let args = [
        "patch", "--region", "r1", "--from", "self", "--offset", "1,1",
    ];
    assert_eq!(dir.paint(&args).status.code(), Some(5));
    assert_eq!(snapshot(&dir.file(".paint")), before);

    // 別のプロセスが、書く側のロックを持っている状態を作る（holder が生きている間、ロックが続く）。
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    // try_lock は、待たずにロックを取ろうとする。
    holder.try_lock().expect("ロックを取れる");
    let locked = dir.paint(&args);
    assert_eq!(locked.status.code(), Some(4));
    assert_eq!(error_json(&locked)["error"]["kind"], "conflict");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから patch --from external の E2E。

// 幅 w・高さ h の外部の PNG を dir/name に書く。色は位置で決まる（init_opaque_with_region の画像とは違う色）。書いた画素を返す。
// PNG を書いて、書いた画素（RGBA の並び）を返す。あとで、blob や貼った結果と比べる。
fn write_external(dir: &Workdir, name: &str, width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[
                // 色は位置で決まる。画像（init_opaque_with_region）とは違う色なので、貼られたかが分かる。
                u8::try_from(255 - x * 9 % 256).unwrap_or(0),
                u8::try_from(y * 20 % 256).unwrap_or(0),
                77,
                255,
            ]);
        }
    }
    // PNG は、既存の部品（write_png_sized）で書く。
    write_png_sized(&dir.file(name), width, height, &pixels);
    pixels
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。place は [x, y, w, h]。
// 範囲 r1 の窓は x 10〜20・y 8〜16。10×8 の PNG を、同じ位置・同じ大きさに貼る。
fn patch_external_は範囲に外部の_png_を貼って_json_を1行だけ出す() {
    let dir = Workdir::new("patch_external_ok");
    init_opaque_with_region(&dir, "0");
    write_external(&dir, "ext.png", 10, 8);

    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "ext.png",
        "--place",
        "10,8,10,8",
    ]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let line = stdout_json(&output);
    assert_eq!(line["command"], "patch");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["from"], "external");
    assert_eq!(line["region_id"], "r1");
    assert_eq!(line["place"], serde_json::json!([10, 8, 10, 8]));
    assert_eq!(line["project_revision"], 3);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 10, "y": 8, "w": 10, "h": 8})
    );
    assert_eq!(line["tiles"], 1);
    assert_eq!(line["blob"].as_str().map(str::len), Some(64));
}

#[test]
// place と同じ大きさの PNG は、範囲の窓にそのまま入る（1 倍の Lanczos は元の画素と同じ）。窓の外の画素は、8bit で 1 つも変わらない。
// pixel_at(&external, 10, ...) の 10 は、外部の画像の幅。
fn patch_external_は窓に外部の画素を写し窓の外は変えない() {
    let dir = Workdir::new("patch_external_pixels");
    let before = init_opaque_with_region(&dir, "0");
    let external = write_external(&dir, "ext.png", 10, 8);

    dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "ext.png",
        "--place",
        "10,8,10,8",
    ]);

    let after = exported_pixels(&dir);
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            let inside = (10..20).contains(&x) && (8..16).contains(&y);
            let expected: &[u8] = if inside {
                // 窓の中の (x, y) は、外部の画像の (x - 10, y - 8)。
                pixel_at(&external, 10, x - 10, y - 8)
            } else {
                pixel_at(&before, 40, x, y)
            };
            assert_eq!(pixel_at(&after, 40, x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
// place が範囲の窓より小さければ、place の中だけが貼られる（範囲の中でも、place の外は触らない）。
// 4×3 の PNG を (12, 9) に貼る。窓（10〜20）の中でも、place の外は触らない。
fn patch_external_は_place_の外を範囲の中でも変えない() {
    let dir = Workdir::new("patch_external_small_place");
    let before = init_opaque_with_region(&dir, "0");
    let external = write_external(&dir, "ext.png", 4, 3);

    let output = dir.paint(&[
        "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place", "12,9,4,3",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let after = exported_pixels(&dir);
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            let inside = (12..16).contains(&x) && (9..12).contains(&y);
            let expected: &[u8] = if inside {
                pixel_at(&external, 4, x - 12, y - 9)
            } else {
                pixel_at(&before, 40, x, y)
            };
            assert_eq!(pixel_at(&after, 40, x, y), expected, "({x}, {y})");
        }
    }
}

// 灰色 60 と 180 の境目のある PNG（20×4）を、範囲 r1 の窓（x 10〜20・y 8〜16）に、横は縮小・縦は拡大して貼る。(貼る前の画素, 貼ったあとの書き出し, 貼ったフォルダ) を返す。
fn patch_edge_external(label: &str) -> (Vec<u8>, Vec<u8>, Workdir) {
    let dir = Workdir::new(label);
    let before = init_opaque_with_region(&dir, "0");
    let edge: Vec<u8> = (0..4_u32)
        .flat_map(|_| {
            (0..20_u32).flat_map(|x| [if x < 10 { 60 } else { 180 }; 3].into_iter().chain([255]))
        })
        .collect();
    write_png_sized(&dir.file("ext.png"), 20, 4, &edge);
    ran(
        &dir,
        &[
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "ext.png",
            "--place",
            "10,8,10,8",
        ],
    );
    let after = exported_pixels(&dir);
    (before, after, dir)
}

#[test]
// 境目を縮小・拡大して貼っても、窓の中は読んだ画素の最小〜最大（60〜180）に収まり、窓の外は変わらない。ログの行の形（キーの名前）は、これまでと同じ。
fn patch_external_は読んだ画素の最小から最大に収め窓の外は変えない() {
    let (before, after, dir) = patch_edge_external("patch_external_clamp");

    for y in 0..30_u32 {
        for x in 0..40_u32 {
            let inside = (10..20).contains(&x) && (8..16).contains(&y);
            let pixel = pixel_at(&after, 40, x, y);
            if inside {
                assert!((60..=180).contains(&pixel[0]), "({x}, {y}): {pixel:?}");
                assert!(pixel[..3].iter().all(|v| *v == pixel[0]), "({x}, {y})");
            } else {
                assert_eq!(pixel, pixel_at(&before, 40, x, y), "({x}, {y})");
            }
        }
    }
    let line = log_lines(&dir).pop().expect("ログがある");
    let mut keys: Vec<&str> = line
        .as_object()
        .expect("オブジェクト")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["image", "op", "place", "region", "seq", "source", "type"]
    );
}

#[test]
// 前のコミットで作ったのと同じ形の ops.ndjson（blob 名だけ差し替える）を apply しても、元のログを空のフォルダでリプレイしても、同じ絵になる。--dry-run も通る。
fn patch_external_の古い形のログは同じ入力なら新しい決まりの絵になる() {
    let (_, after, original) = patch_edge_external("patch_external_old_log");
    let source = logged_blob(&original, "patch_external", "source");
    let old_ops = format!(
        "{{\"op\":\"patch_external\",\"region\":\"r1\",\"source\":{{\"blob\":\"{source}\",\"width\":20,\"height\":4}},\"place\":[10,8,10,8]}}\n"
    );
    let applied = Workdir::new("patch_external_old_log_applied");
    init_opaque_with_region(&applied, "0");
    let blob = Path::new(".paint/blobs").join(&source);
    fs::copy(
        original.file(&blob.to_string_lossy()),
        applied.file(&blob.to_string_lossy()),
    )
    .expect("複製できる");
    write_ops(&applied, &old_ops);

    assert_eq!(
        ran(&applied, &["apply", "ops.ndjson", "--dry-run"])["dry_run"],
        true
    );
    ran(&applied, &["apply", "ops.ndjson"]);
    assert_eq!(exported_pixels(&applied), after);

    let empty = Workdir::new("patch_external_old_log_replay");
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson")).expect("複製できる");
    ran(&empty, &replay_args(&relative_blobs(&original)));
    assert_eq!(exported_pixels(&empty), after);
}

#[test]
// ぼかし（feather 2）のある範囲でも、出力の bbox の外の画素は 8bit で 1 つも変わらず、中は貼られている。place は画像の大半をおおう（拡大）。
// 7×5 の PNG を、36×26 に拡大して貼る。
fn patch_external_のぼかしの外の画素も変わらない() {
    let dir = Workdir::new("patch_external_blur");
    let before = init_opaque_with_region(&dir, "2");
    write_external(&dir, "ext.png", 7, 5);

    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "ext.png",
        "--place",
        "2,2,36,26",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let bbox = stdout_json(&output)["bbox"].clone();
    let (bx, by) = (
        bbox["x"].as_u64().unwrap_or(0),
        bbox["y"].as_u64().unwrap_or(0),
    );
    let (bw, bh) = (
        bbox["w"].as_u64().unwrap_or(0),
        bbox["h"].as_u64().unwrap_or(0),
    );
    assert_eq!((bx, by, bw, bh), (4, 2, 22, 20));
    let after = exported_pixels(&dir);
    let mut changed = 0;
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            let (px, py) = (u64::from(x), u64::from(y));
            let inside = px >= bx && px < bx + bw && py >= by && py < by + bh;
            let same = pixel_at(&after, 40, x, y) == pixel_at(&before, 40, x, y);
            if !inside {
                assert!(same, "bbox の外が変わった: ({x}, {y})");
            } else if !same {
                changed += 1;
            }
        }
    }
    assert!(changed > 100, "bbox の中は貼られている: {changed}");
}

#[test]
// 画像からはみ出す place でも貼れる。左上が負の place（-5,-4）では、画像の (10, 8) に、外部の画像の (15, 12) が入る。右下にはみ出す place も通る（窓の外なので、画素は変わらない）。
fn patch_external_は画像からはみ出す_place_も貼れる() {
    let dir = Workdir::new("patch_external_off_image");
    let before = init_opaque_with_region(&dir, "0");
    let external = write_external(&dir, "ext.png", 20, 16);

    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "ext.png",
        "--place",
        "-5,-4,20,16",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let after = exported_pixels(&dir);
    assert_eq!(pixel_at(&after, 40, 10, 8), pixel_at(&external, 20, 15, 12));
    let corner = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "ext.png",
        "--place",
        "35,25,20,16",
    ]);
    assert_eq!(corner.status.code(), Some(0));
    assert_eq!(
        pixel_at(&exported_pixels(&dir), 40, 19, 15),
        pixel_at(&after, 40, 19, 15)
    );
    assert_ne!(pixel_at(&before, 40, 10, 8), pixel_at(&after, 40, 10, 8));
}

#[test]
// 外部の画像は、復号した画素が .paint/blobs に写される（名前は画素の BLAKE3）。ログの patch_external の行は、blob の名前・幅・高さ・place・範囲・結果の画像・通し番号を持ち、元のパスは残らない。元の PNG を消しても、blob は残る。
// blob が 2 つ増える（外部の画像と、結果）。ログは 4 行（header・init・region_add・patch_external）。
fn patch_external_は外部の画像の_blob_とログと_project_json_を書く() {
    let dir = Workdir::new("patch_external_files");
    init_opaque_with_region(&dir, "0");
    let external = write_external(&dir, "ext.png", 5, 4);
    let before = dir.read_json(".paint/project.json");
    let blobs_before = blob_names(&dir);

    let output = dir.paint(&[
        "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place", "11,9,5,4",
    ]);
    // 元の PNG を消しても、blob から辿れることを確かめる（元のパスを参照しない）。
    fs::remove_file(dir.file("ext.png")).expect("消せる");

    assert_eq!(output.status.code(), Some(0));
    let blob = stdout_json(&output)["blob"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["image"]["blob"], blob.as_str());
    assert_eq!(project["regions"], before["regions"]);
    assert_eq!(project["project_revision"], 3);
    let lines = log_lines(&dir);
    assert_eq!(lines.len(), 4);
    let line = &lines[3];
    assert_eq!(line["op"], "patch_external");
    assert_eq!(line["seq"], 3);
    assert_eq!(line["region"], "r1");
    assert_eq!(line["place"], serde_json::json!([11, 9, 5, 4]));
    assert_eq!(line["image"], project["image"]);
    assert_eq!(line["source"]["width"], 5);
    assert_eq!(line["source"]["height"], 4);
    // source の blob は、blobs に新しく増えたファイル。中身は、復号した画素そのまま。
    let source = line["source"]["blob"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let blobs_after = blob_names(&dir);
    assert_eq!(blobs_after.len(), blobs_before.len() + 2);
    assert!(blobs_after.contains(&source));
    assert!(blobs_after.contains(&blob));
    let stored = fs::read(dir.file(".paint/blobs").join(&source)).expect("読める");
    // blobs に写された中身は、PNG を復号した画素そのまま。
    assert_eq!(stored, external);
    let text = fs::read_to_string(dir.file(".paint/log.ndjson")).expect("読める");
    // contains は、文字が含まれるか。ログにパスが残っていないことを確かめる。
    assert!(!text.contains("ext.png"), "元のパスが残っている");
    let project_text = fs::read_to_string(dir.file(".paint/project.json")).expect("読める");
    assert!(!project_text.contains("ext.png"), "元のパスが残っている");
}

#[test]
// --dry-run は本物のファイルを 1 バイトも変えない。出すのは bbox とタイルの数だけ。PNG の読み込みと place の確かめは、本番と同じ。
fn patch_external_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("patch_external_dry");
    init_opaque_with_region(&dir, "0");
    write_external(&dir, "ext.png", 5, 4);
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "ext.png",
        "--place",
        "11,9,5,4",
        "--dry-run",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "patch");
    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 10, "y": 8, "w": 10, "h": 8})
    );
    assert_eq!(line["tiles"], 1);
    assert!(line.get("blob").is_none());
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 外部の PNG が無ければ終了コード 3、PNG として読めなければ 2、place が画像と重ならなければ 2。dry-run でも同じで、何も書かず、何も出さない。
fn patch_external_は_png_の誤りと_place_の誤りを断り何も書かない() {
    let dir = Workdir::new("patch_external_bad_input");
    init_opaque_with_region(&dir, "0");
    write_external(&dir, "ext.png", 5, 4);
    fs::write(dir.file("text.png"), b"not a png").expect("書ける");
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        // (パス, place, 終了コード, error.kind) の組を 3 つ並べる。
        let cases: [(&str, &str, i32, &str); 3] = [
            // PNG が無い。
            ("missing.png", "11,9,5,4", 3, "not_found"),
            // PNG ではないファイル。
            ("text.png", "11,9,5,4", 2, "invalid_input"),
            // place が画像と重ならない。
            ("ext.png", "100,100,5,4", 2, "invalid_input"),
        ];
        // 組を、4 つの変数に分けて取り出す。
        for (path, place, code, kind) in cases {
            let mut args = vec![
                "patch", "--region", "r1", "--from", "external", "--path", path, "--place", place,
            ];
            args.extend_from_slice(extra);

            let output = dir.paint(&args);

            assert_eq!(output.status.code(), Some(code), "{args:?}");
            assert!(output.stdout.is_empty(), "{args:?}");
            assert_eq!(error_json(&output)["error"]["kind"], kind, "{args:?}");
            assert_eq!(snapshot(&dir.file(".paint")), before, "{args:?}");
        }
    }
}

#[test]
// 外部の画像の幅（高さ）が place の 64 倍までなら通り、65 倍なら終了コード 2（dry-run でも同じ）。断るときは何も書かず、何も出さない。
fn patch_external_は縮小の倍率が上限を超えると断り何も書かない() {
    // テスト用の作業フォルダ。
    let dir = Workdir::new("patch_external_shrink");
    init_opaque_with_region(&dir, "0");
    // 幅 64・高さ 1 の外部の PNG（place の幅 1 の 64 倍）。
    write_external(&dir, "wide64.png", 64, 1);
    // 幅 65（65 倍）。
    write_external(&dir, "wide65.png", 65, 1);
    // 高さ 65（65 倍）。
    write_external(&dir, "tall65.png", 1, 65);
    // .paint の中身を丸ごと控える（書いていないことを比べる）。
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        // (パス, 終了コード) の組。place はどれも 1×1（x 10・y 8、範囲の窓の中）。
        // (パス, 終了コード) の組を 1 つずつ。
        for (path, code) in [("wide65.png", 2), ("tall65.png", 2)] {
            let mut args = vec![
                "patch", "--region", "r1", "--from", "external", "--path", path, "--place",
                "10,8,1,1",
            ];
            // extend_from_slice は、スライスの要素を Vec の後ろに足す（--dry-run の有無）。
            args.extend_from_slice(extra);

            // paint を動かす。
            let output = dir.paint(&args);

            // 終了コードは 2。
            assert_eq!(output.status.code(), Some(code), "{args:?}");
            // 標準出力には何も出さない。
            assert!(output.stdout.is_empty(), "{args:?}");
            // 標準エラーの JSON の種類は入力の誤り。
            assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
            // .paint は変わっていない。
            assert_eq!(snapshot(&dir.file(".paint")), before, "{args:?}");
        }
    }

    // ちょうど 64 倍は通る。
    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "wide64.png",
        "--place",
        "10,8,1,1",
    ]);
    // ちょうど 64 倍は成功する。
    assert_eq!(output.status.code(), Some(0));
}

#[test]
// 復号した画素列が 64MiB を超える外部の PNG（4097×4096）は、place が大きくても、終了コード 2。ファイルは小さい（同じ色が続くので圧縮される）。何も書かない。
fn patch_external_は復号後の大きさが上限を超えると断り何も書かない() {
    // テスト用の作業フォルダ。
    let dir = Workdir::new("patch_external_huge");
    init_opaque_with_region(&dir, "0");
    write_png_sized(
        // 4097×4096 の PNG を書く（画素列は 4097×4096×4 バイトで、64MiB を超える）。
        &dir.file("huge.png"),
        4_097,
        4_096,
        // vec![0; n] は、0 を n 個並べた Vec（全部同じ色なので、ファイルは小さい）。
        &vec![0; 4_097 * 4_096 * 4],
    );
    // .paint の中身を丸ごと控える。
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec![
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "huge.png",
            "--place",
            "0,0,4097,4096",
        ];
        args.extend_from_slice(extra);

        // paint を動かす（本番と dry-run）。
        let output = dir.paint(&args);

        // 終了コードは 2。
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        // 標準出力には何も出さない。
        assert!(output.stdout.is_empty(), "{args:?}");
        // 種類は入力の誤り。
        assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
        // .paint は変わっていない。
        assert_eq!(snapshot(&dir.file(".paint")), before, "{args:?}");
    }
}

#[test]
// 外部の画像が、いまの画像と同じ画素のとき、外部の blob と結果の blob は同じ名前になる（同じ名前を 2 回書く）。失敗せず、終了コード 0。blob は 1 つのまま。
fn patch_external_は外部の画像と結果が同じ画素でも貼れる() {
    // テスト用の作業フォルダ。
    let dir = Workdir::new("patch_external_same_blob");
    init_opaque_with_region(&dir, "0");
    // in.png は init の入力（いまの画像と同じ画素）。画像全体に貼る。
    // blob を置くフォルダ。
    let blobs = dir.file(".paint/blobs");
    // 貼る前の blob の数（init の画像の 1 つ）。
    let count_before = fs::read_dir(&blobs).expect("読める").count();

    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "in.png",
        "--place",
        "0,0,40,30",
    ]);

    // 失敗せず、終了コードは 0。
    assert_eq!(output.status.code(), Some(0));
    // 標準出力の JSON。
    let line = stdout_json(&output);
    // blob は増えない（外部の blob と結果の blob は、init の画像と同じ名前）。
    assert_eq!(fs::read_dir(&blobs).expect("読める").count(), count_before);
    // 結果の blob のファイルがある。
    assert!(blobs.join(line["blob"].as_str().expect("文字列")).is_file());
}

#[test]
// 知らない範囲は終了コード 3、--expected-revision の違いは 4。どちらも dry-run でも同じで、何も書かない。合う版なら通る。
fn patch_external_は知らない範囲と違う版を断り何も書かない() {
    let dir = Workdir::new("patch_external_reject");
    init_opaque_with_region(&dir, "0");
    write_external(&dir, "ext.png", 5, 4);
    let before = snapshot(&dir.file(".paint"));
    // どの呼び方にも共通の引数（--from external と、PNG と place）。
    let base = [
        "--from", "external", "--path", "ext.png", "--place", "11,9,5,4",
    ];

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut unknown = vec!["patch", "--region", "r9"];
        unknown.extend_from_slice(&base);
        unknown.extend_from_slice(extra);
        let output = dir.paint(&unknown);
        assert_eq!(output.status.code(), Some(3), "{unknown:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "not_found");

        let mut stale = vec!["patch", "--region", "r1", "--expected-revision", "1"];
        stale.extend_from_slice(&base);
        stale.extend_from_slice(extra);
        let output = dir.paint(&stale);
        assert_eq!(output.status.code(), Some(4), "{stale:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let mut ok = vec!["patch", "--region", "r1", "--expected-revision", "2"];
    ok.extend_from_slice(&base);
    assert_eq!(dir.paint(&ok).status.code(), Some(0));
    assert_eq!(dir.read_json(".paint/project.json")["project_revision"], 3);
}

#[test]
// 引数の足りない・余る・書き方の誤りは、終了コード 2（usage）。何も出さず、何も書かない。
fn patch_external_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("patch_external_bad_args");
    init_opaque_with_region(&dir, "0");
    write_external(&dir, "ext.png", 5, 4);
    let before = snapshot(&dir.file(".paint"));

    // 表の行を順に取り出す。
    for (args, kind) in BAD_PATCH_EXTERNAL_ARGS {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], kind, "{args:?}");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// プロジェクトが無いフォルダでは終了コード 3。blob が壊れていれば 5、書く側がロックを持っていれば 4。どれも何も書かない。
fn patch_external_は_paint_が無い_blob_が壊れた_ロック中を断る() {
    let empty = Workdir::new("patch_external_no_project");
    write_external(&empty, "ext.png", 5, 4);
    let args = [
        "patch", "--region", "r1", "--from", "external", "--path", "ext.png", "--place", "11,9,5,4",
    ];
    assert_eq!(empty.paint(&args).status.code(), Some(3));
    assert!(!empty.file(".paint").exists());

    let dir = Workdir::new("patch_external_broken");
    init_opaque_with_region(&dir, "0");
    write_external(&dir, "ext.png", 5, 4);
    let project = dir.read_json(".paint/project.json");
    let blob = dir
        .file(".paint/blobs")
        .join(project["image"]["blob"].as_str().unwrap_or_default());
    let mut bytes = fs::read(&blob).expect("読める");
    bytes[0] ^= 1;
    fs::write(&blob, &bytes).expect("書ける");
    let before = snapshot(&dir.file(".paint"));
    assert_eq!(dir.paint(&args).status.code(), Some(5));
    assert_eq!(snapshot(&dir.file(".paint")), before);

    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");
    let locked = dir.paint(&args);
    assert_eq!(locked.status.code(), Some(4));
    assert_eq!(error_json(&locked)["error"]["kind"], "conflict");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから、チェックポイントの保存の形（next_region・checkpoints）の E2E。

#[test]
// init した直後は next_region が 1、範囲を足すたびに 1 ずつ進む。チェックポイントはまだ無いので、checkpoints は空の配列。
fn project_json_は次の範囲の番号とチェックポイントの空の一覧を持つ() {
    let dir = Workdir::new("next_region_basic");
    init_sample(&dir, &sample_pixels());
    let first = dir.read_json(".paint/project.json");

    dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);
    dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);

    assert_eq!(first["next_region"], 1);
    assert_eq!(first["checkpoints"], serde_json::json!([]));
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["next_region"], 3);
    assert_eq!(project["regions"][1]["id"], "r2");
}

#[test]
// next_region も checkpoints も無い古い project.json でも読める。次の範囲の番号は、使われた番号の最大（r1）の次（r2）になり、書き直した project.json には next_region が入る。
fn 古い_project_json_でも_region_add_は読めて次の番号を書き足す() {
    let dir = Workdir::new("next_region_old");
    init_with_region(&dir);
    let mut project = dir.read_json(".paint/project.json");
    let object = project.as_object_mut().expect("オブジェクト");
    object.remove("checkpoints");
    object.remove("next_region");
    fs::write(dir.file(".paint/project.json"), project.to_string()).expect("書ける");

    let added = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);

    assert_eq!(added.status.code(), Some(0));
    assert_eq!(stdout_json(&added)["region_id"], "r2");
    let after = dir.read_json(".paint/project.json");
    assert_eq!(after["next_region"], 3);
    assert_eq!(after["checkpoints"], serde_json::json!([]));
}

#[test]
// next_region が、使われた番号（r1）以下の project.json は壊れているので、終了コード 1 で断り、何も書かない（戻した範囲と新しい範囲の id が重なるのを防ぐ）。
fn 次の範囲の番号が使われた番号以下の_project_json_は終了コード1で何も書かない() {
    let dir = Workdir::new("next_region_broken");
    init_with_region(&dir);
    let mut project = dir.read_json(".paint/project.json");
    project["next_region"] = serde_json::json!(1);
    fs::write(dir.file(".paint/project.json"), project.to_string()).expect("書ける");
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(error_json(&output)["error"]["kind"], "internal");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから checkpoint の E2E。見本の画像（4×3）に、範囲 r1 を足した状態から始める。

#[test]
// 名前つきで残すと、標準出力に JSON を 1 行だけ出す。画像は変わらないので、blob は増えない。project_revision は init の 1、region add の 2 から 3 に上がる。
fn checkpoint_は名前つきで残して_json_を1行だけ出す() {
    let dir = Workdir::new("cp_ok");
    init_with_region(&dir);
    let before = dir.read_json(".paint/project.json");
    let blobs_before = blob_names(&dir);

    let output = dir.paint(&["checkpoint", "下書き"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let line = stdout_json(&output);
    assert_eq!(line["command"], "checkpoint");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["checkpoint_id"], "cp-0001");
    assert_eq!(line["name"], "下書き");
    assert_eq!(line["blob"], before["image"]["blob"]);
    assert_eq!(line["project_revision"], 3);
    assert_eq!(blob_names(&dir), blobs_before);
}

#[test]
// project.json には、残した時点の画像・範囲・版・通し番号が入る。画像と範囲と次の範囲の番号は、そのまま。ログには checkpoint の行（id・名前・画像・通し番号）が増える。
fn checkpoint_は_project_json_とログに残した状態を書く() {
    let dir = Workdir::new("cp_files");
    init_with_region(&dir);
    let before = dir.read_json(".paint/project.json");

    dir.paint(&["checkpoint", "下書き"]);

    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 3);
    assert_eq!(project["last_seq"], 3);
    assert_eq!(project["image"], before["image"]);
    assert_eq!(project["regions"], before["regions"]);
    assert_eq!(project["next_region"], 2);
    let checkpoint = &project["checkpoints"][0];
    assert_eq!(checkpoint["id"], "cp-0001");
    assert_eq!(checkpoint["name"], "下書き");
    assert_eq!(checkpoint["image"], before["image"]);
    assert_eq!(checkpoint["regions"], before["regions"]);
    assert_eq!(checkpoint["project_revision"], 3);
    assert_eq!(checkpoint["seq"], 3);
    assert_eq!(checkpoint["restored_from"], serde_json::Value::Null);
    let lines = log_lines(&dir);
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[3]["seq"], 3);
    assert_eq!(lines[3]["op"], "checkpoint");
    assert_eq!(lines[3]["id"], "cp-0001");
    assert_eq!(lines[3]["name"], "下書き");
    assert_eq!(lines[3]["image"], before["image"]);
}

#[test]
// 名前なしでも残せる（name は null）。続けて残すと id が増え、前のチェックポイントも残る。画素は 1 つも変わらない。
fn checkpoint_を重ねると_id_が増えて前のも残り画素は変わらない() {
    let dir = Workdir::new("cp_twice");
    init_with_region(&dir);
    let pixels = exported_pixels(&dir);

    dir.paint(&["checkpoint", "一つめ"]);
    let second = dir.paint(&["checkpoint"]);

    let line = stdout_json(&second);
    assert_eq!(line["checkpoint_id"], "cp-0002");
    assert_eq!(line["name"], serde_json::Value::Null);
    let project = dir.read_json(".paint/project.json");
    let ids: Vec<&str> = project["checkpoints"]
        .as_array()
        .expect("配列")
        .iter()
        .map(|checkpoint| checkpoint["id"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(ids, ["cp-0001", "cp-0002"]);
    assert_eq!(project["checkpoints"][0]["name"], "一つめ");
    assert_eq!(exported_pixels(&dir), pixels);
}

#[test]
// --dry-run は、実ファイルを 1 バイトも変えない。出すのは、次の id と、画像全体の bbox とタイルの数だけ。
fn checkpoint_の_dry_run_は何も書かず次の_id_と画像全体の範囲だけ出す() {
    let dir = Workdir::new("cp_dry");
    init_with_region(&dir);
    dir.paint(&["checkpoint"]);
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&["checkpoint", "x", "--dry-run"]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "checkpoint");
    assert_eq!(line["dry_run"], true);
    assert_eq!(line["checkpoint_id"], "cp-0002");
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 0, "y": 0, "w": 4, "h": 3})
    );
    assert_eq!(line["tiles"], 1);
    assert!(line.get("blob").is_none());
    assert!(line.get("project_revision").is_none());
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// checkpoints も next_region も無い古い project.json でも、読めて checkpoint できる。次の範囲の番号は、使われた番号の最大（r1）の次になる。
fn 古い_project_json_でも_checkpoint_と次の範囲の_id_が決まる() {
    let dir = Workdir::new("cp_old_format");
    init_with_region(&dir);
    let mut project = dir.read_json(".paint/project.json");
    let object = project.as_object_mut().expect("オブジェクト");
    object.remove("checkpoints");
    object.remove("next_region");
    fs::write(dir.file(".paint/project.json"), project.to_string()).expect("書ける");

    let output = dir.paint(&["checkpoint"]);
    let added = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout_json(&output)["checkpoint_id"], "cp-0001");
    assert_eq!(stdout_json(&added)["region_id"], "r2");
    assert_eq!(dir.read_json(".paint/project.json")["next_region"], 3);
}

#[test]
// 期待する版が違えば終了コード 4 で何も書かない（dry-run も同じ）。合えば残せる。
fn checkpoint_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("cp_revision");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec!["checkpoint", "--expected-revision", "1"];
        args.extend_from_slice(extra);

        let output = dir.paint(&args);

        assert_eq!(output.status.code(), Some(4), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let ok = dir.paint(&["checkpoint", "--expected-revision", "2"]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(dir.read_json(".paint/project.json")["project_revision"], 3);
}

#[test]
// プロジェクトが無ければ 3（.paint は作らない）、書く側がロックを持っていれば 4、名前が不正なら 2。どれも何も書かない。
fn checkpoint_は_paint_が無い_ロック中_名前の誤りを断る() {
    let empty = Workdir::new("cp_no_project");
    assert_eq!(empty.paint(&["checkpoint"]).status.code(), Some(3));
    assert!(!empty.file(".paint").exists());

    let dir = Workdir::new("cp_locked");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));
    let long = "あ".repeat(101);
    for name in ["", " ", "a\nb", long.as_str()] {
        let output = dir.paint(&["checkpoint", name]);

        assert_eq!(output.status.code(), Some(2), "{name:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");
    let locked = dir.paint(&["checkpoint"]);
    assert_eq!(locked.status.code(), Some(4));
    assert_eq!(error_json(&locked)["error"]["kind"], "conflict");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 余計な位置の引数と、知らない引数は、終了コード 2（usage）。
fn checkpoint_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("cp_bad_args");
    init_with_region(&dir);
    let before = snapshot(&dir.file(".paint"));

    for args in [
        &["checkpoint", "a", "b"][..],
        &["checkpoint", "--bogus"][..],
        &["checkpoint", "--expected-revision", "x"][..],
    ] {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "usage");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから rollback の E2E。

// 見本の画像（4×3）に範囲 r1 を足し、チェックポイント cp-0001 を残す。そのあと、範囲 r2 を足し、r1 を赤で塗って、cp-0002 を残す。版は 6、通し番号は 6。
fn init_with_two_checkpoints(dir: &Workdir) {
    init_with_region(dir);
    for args in [
        &["checkpoint", "最初"][..],
        &["region", "add", "--polygon", SQUARE, "--feather", "0"][..],
        &["fill", "--region", "r1", "--color", "#ff0000"][..],
        &["checkpoint", "塗ったあと"][..],
    ] {
        assert_eq!(dir.paint(args).status.code(), Some(0), "{args:?}");
    }
}

#[test]
// 戻すと、画素が戻し先と 1 つも違わなくなり、標準出力に JSON を 1 行だけ出す。新しい id は cp-0003、戻し元は cp-0001、blob は戻した画像（もう blobs にあるもの）で、blob は増えない。
fn rollback_は画像を戻し先と同じにして_json_を1行だけ出す() {
    let dir = Workdir::new("rb_ok");
    init_with_region(&dir);
    dir.paint(&["checkpoint", "最初"]);
    let pixels = exported_pixels(&dir);
    dir.paint(&["fill", "--region", "r1", "--color", "#ff0000"]);
    let blobs = blob_names(&dir);
    assert_ne!(exported_pixels(&dir), pixels);

    let output = dir.paint(&["rollback", "cp-0001"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let line = stdout_json(&output);
    assert_eq!(line["command"], "rollback");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["checkpoint_id"], "cp-0002");
    assert_eq!(line["restored_from"], "cp-0001");
    assert_eq!(line["project_revision"], 5);
    assert_eq!(
        line["blob"],
        dir.read_json(".paint/project.json")["checkpoints"][0]["image"]["blob"]
    );
    assert_eq!(exported_pixels(&dir), pixels);
    assert_eq!(blob_names(&dir), blobs);
}

#[test]
// 履歴は追記だけ。既存のチェックポイントとログの行は 1 つも変わらず、戻した状態が新しい id のチェックポイントとして末尾に足される。ログには rollback の行（新しい id・戻し元・戻した画像）が増え、版と通し番号は進む（戻らない）。
fn rollback_は履歴を追記するだけで既存のチェックポイントとログを消さない() {
    let dir = Workdir::new("rb_append");
    init_with_two_checkpoints(&dir);
    let before = dir.read_json(".paint/project.json");
    let log_before = log_lines(&dir);

    dir.paint(&["rollback", "cp-0001"]);

    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 7);
    assert_eq!(project["last_seq"], 7);
    let checkpoints = project["checkpoints"].as_array().expect("配列");
    assert_eq!(checkpoints.len(), 3);
    assert_eq!(
        checkpoints[..2],
        before["checkpoints"].as_array().expect("配列")[..]
    );
    let restored = &checkpoints[2];
    assert_eq!(restored["id"], "cp-0003");
    assert_eq!(restored["restored_from"], "cp-0001");
    assert_eq!(restored["name"], serde_json::Value::Null);
    assert_eq!(restored["image"], before["checkpoints"][0]["image"]);
    assert_eq!(restored["regions"], before["checkpoints"][0]["regions"]);
    assert_eq!(restored["seq"], 7);
    assert_eq!(restored["project_revision"], 7);
    assert_eq!(project["image"], restored["image"]);
    assert_eq!(project["regions"], restored["regions"]);
    let log_after = log_lines(&dir);
    assert_eq!(log_after[..log_before.len()], log_before[..]);
    assert_eq!(log_after.len(), log_before.len() + 1);
    let last = &log_after[log_after.len() - 1];
    assert_eq!(last["op"], "rollback");
    assert_eq!(last["seq"], 7);
    assert_eq!(last["id"], "cp-0003");
    assert_eq!(last["restored_from"], "cp-0001");
    assert_eq!(last["image"], restored["image"]);
}

#[test]
// 範囲の一覧も戻る（cp-0001 の時点には r2 は無い）。戻したあとに足した範囲は、戻して消えた r2 ではなく r3 になる。戻して消えた r2 は、あとから足した範囲に使い回されず、fill --region r2 は対象なし（3）のまま。
fn rollback_で消えた範囲の_id_はあとから足した範囲に使い回されない() {
    let dir = Workdir::new("rb_region_id");
    init_with_two_checkpoints(&dir);
    dir.paint(&["rollback", "cp-0001"]);
    let ids = |dir: &Workdir| -> Vec<String> {
        dir.read_json(".paint/project.json")["regions"]
            .as_array()
            .expect("配列")
            .iter()
            .map(|region| region["id"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    assert_eq!(ids(&dir), ["r1"]);
    assert_eq!(dir.read_json(".paint/project.json")["next_region"], 3);

    let added = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);

    assert_eq!(stdout_json(&added)["region_id"], "r3");
    assert_eq!(ids(&dir), ["r1", "r3"]);
    let fill = dir.paint(&["fill", "--region", "r2", "--color", "#00ff00"]);
    assert_eq!(fill.status.code(), Some(3));
    // r2 を持つ cp-0002 へ戻すと r2 が戻る。次の範囲の番号は戻らず、そのあとの範囲は r4。
    dir.paint(&["rollback", "cp-0002"]);
    assert_eq!(ids(&dir), ["r1", "r2"]);
    let again = dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);
    assert_eq!(stdout_json(&again)["region_id"], "r4");
}

#[test]
// 戻したあと、元の状態（cp-0002）へも戻せる。戻すたびに新しい id が増え、画素は戻し先と同じになる。
fn rollback_は何度でも行き来でき_そのたびに新しい_id_が増える() {
    let dir = Workdir::new("rb_roundtrip");
    init_with_two_checkpoints(&dir);
    let painted = exported_pixels(&dir);

    let first = dir.paint(&["rollback", "cp-0001"]);
    let back = dir.paint(&["rollback", "cp-0002"]);

    assert_eq!(stdout_json(&first)["checkpoint_id"], "cp-0003");
    assert_eq!(stdout_json(&back)["checkpoint_id"], "cp-0004");
    assert_eq!(exported_pixels(&dir), painted);
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["checkpoints"][3]["restored_from"], "cp-0002");
}

#[test]
// --dry-run は、実ファイルを 1 バイトも変えない。出すのは、新しい id・戻し元・画像全体の bbox とタイルの数だけ。戻し先の blob は本番と同じに読んで確かめる（欠けや破損の dry-run は下のテスト）。
fn rollback_の_dry_run_は何も書かず新しい_id_と画像全体の範囲だけ出す() {
    let dir = Workdir::new("rb_dry");
    init_with_two_checkpoints(&dir);
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&["rollback", "cp-0001", "--dry-run"]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "rollback");
    assert_eq!(line["dry_run"], true);
    assert_eq!(line["checkpoint_id"], "cp-0003");
    assert_eq!(line["restored_from"], "cp-0001");
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 0, "y": 0, "w": 4, "h": 3})
    );
    assert_eq!(line["tiles"], 1);
    assert!(line.get("blob").is_none());
    assert!(line.get("project_revision").is_none());
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 戻し先の blob が無ければ 3、壊れていれば 5。dry-run でも本番と同じ結果で、何も書かない。
fn rollback_の_dry_run_も戻し先の_blob_の欠けと破損を本番と同じに断る() {
    let dir = Workdir::new("rb_dry_blob");
    init_with_two_checkpoints(&dir);
    let name = dir.read_json(".paint/project.json")["checkpoints"][0]["image"]["blob"]
        .as_str()
        .unwrap()
        .to_string();
    let blob = dir.file(".paint/blobs").join(name);
    let original = fs::read(&blob).unwrap();
    let mut broken = original.clone();
    broken[0] ^= 1;
    fs::write(&blob, &broken).unwrap();
    let broken_before = snapshot(&dir.file(".paint"));

    let corrupt_dry = dir.paint(&["rollback", "cp-0001", "--dry-run"]);
    let corrupt_real = dir.paint(&["rollback", "cp-0001"]);

    assert_eq!(corrupt_dry.status.code(), Some(5));
    assert_eq!(corrupt_real.status.code(), Some(5));
    assert_eq!(error_json(&corrupt_dry)["error"]["kind"], "hash_mismatch");
    assert!(corrupt_dry.stdout.is_empty());
    assert_eq!(snapshot(&dir.file(".paint")), broken_before);
    fs::remove_file(&blob).unwrap();
    let gone_before = snapshot(&dir.file(".paint"));

    let gone_dry = dir.paint(&["rollback", "cp-0001", "--dry-run"]);
    let gone_real = dir.paint(&["rollback", "cp-0001"]);

    assert_eq!(gone_dry.status.code(), Some(3));
    assert_eq!(gone_real.status.code(), Some(3));
    assert_eq!(snapshot(&dir.file(".paint")), gone_before);
}

#[test]
// 無いチェックポイントは終了コード 3。dry-run でも同じ。cp-0003 のように、まだ無い id も同じ。何も書かない。
fn rollback_は無いチェックポイントを終了コード3で何も書かない() {
    let dir = Workdir::new("rb_unknown");
    init_with_two_checkpoints(&dir);
    let before = snapshot(&dir.file(".paint"));

    for id in ["cp-0003", "cp-9999", "r1", "x"] {
        for extra in [&[][..], &["--dry-run"][..]] {
            let mut args = vec!["rollback", id];
            args.extend_from_slice(extra);

            let output = dir.paint(&args);

            assert_eq!(output.status.code(), Some(3), "{args:?}");
            assert!(output.stdout.is_empty(), "{args:?}");
            assert_eq!(error_json(&output)["error"]["kind"], "not_found");
            assert_eq!(snapshot(&dir.file(".paint")), before);
        }
    }
}

#[test]
// --expected-revision が合えば戻せ、違えば終了コード 4 で何も書かない。dry-run でも同じ。
fn rollback_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("rb_revision");
    init_with_two_checkpoints(&dir);
    let before = snapshot(&dir.file(".paint"));

    for extra in [&[][..], &["--dry-run"][..]] {
        let mut args = vec!["rollback", "cp-0001", "--expected-revision", "5"];
        args.extend_from_slice(extra);

        let output = dir.paint(&args);

        assert_eq!(output.status.code(), Some(4), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let ok = dir.paint(&["rollback", "cp-0001", "--expected-revision", "6"]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(dir.read_json(".paint/project.json")["project_revision"], 7);
}

#[test]
// プロジェクトが無ければ 3（.paint は作らない）、書く側がロックを持っていれば 4、戻し先の blob が無ければ 3、壊れていれば 5。どれも何も書かない。
fn rollback_は_paint_が無い_ロック中_blob_の欠けと破損を断る() {
    let empty = Workdir::new("rb_no_project");
    assert_eq!(empty.paint(&["rollback", "cp-0001"]).status.code(), Some(3));
    assert!(!empty.file(".paint").exists());

    let dir = Workdir::new("rb_blob");
    init_with_two_checkpoints(&dir);
    let project = dir.read_json(".paint/project.json");
    // cp-0001 の画像は、塗る前のもの（いまの画像とは別の blob）。
    let blob = dir.file(".paint/blobs").join(
        project["checkpoints"][0]["image"]["blob"]
            .as_str()
            .unwrap_or_default(),
    );
    assert_ne!(project["checkpoints"][0]["image"], project["image"]);
    let original = fs::read(&blob).expect("読める");
    let before = snapshot(&dir.file(".paint"));
    let mut bytes = original.clone();
    bytes[0] ^= 1;
    fs::write(&blob, &bytes).expect("書ける");
    let broken_before = snapshot(&dir.file(".paint"));

    let broken = dir.paint(&["rollback", "cp-0001"]);

    assert_eq!(broken.status.code(), Some(5));
    assert_eq!(error_json(&broken)["error"]["kind"], "hash_mismatch");
    assert_eq!(snapshot(&dir.file(".paint")), broken_before);
    fs::remove_file(&blob).expect("消せる");
    let gone_before = snapshot(&dir.file(".paint"));

    let gone = dir.paint(&["rollback", "cp-0001"]);

    assert_eq!(gone.status.code(), Some(3));
    assert_eq!(snapshot(&dir.file(".paint")), gone_before);
    fs::write(&blob, &original).expect("書ける");
    assert_eq!(snapshot(&dir.file(".paint")), before);
    let holder = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    holder.try_lock().expect("ロックを取れる");
    let locked = dir.paint(&["rollback", "cp-0001"]);
    assert_eq!(locked.status.code(), Some(4));
    assert_eq!(error_json(&locked)["error"]["kind"], "conflict");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// id を付けない・余計な引数・知らない引数は、終了コード 2（usage）。何も出さず、何も書かない。
fn rollback_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("rb_bad_args");
    init_with_two_checkpoints(&dir);
    let before = snapshot(&dir.file(".paint"));

    for args in [
        &["rollback"][..],
        &["rollback", "cp-0001", "cp-0002"][..],
        &["rollback", "cp-0001", "--bogus"][..],
        &["rollback", "cp-0001", "--expected-revision", "x"][..],
    ] {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "usage");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// ここから diff の E2E。

// .paint の中身の一覧から、diffs（diff が書く画像）を除いたもの。diff の前後で比べて、プロジェクト本体が変わっていないことを見る。
fn without_diffs(dir: &Workdir) -> Vec<(String, Vec<u8>)> {
    snapshot(&dir.file(".paint"))
        .into_iter()
        .filter(|(name, _)| !name.starts_with("diffs"))
        .collect()
}

#[test]
// cp-0001（塗る前、範囲は r1 だけ）と cp-0002（r2 を足し、r1 = 画素 (1,0)〜(2,1) の 4 つを赤で塗ったあと）を比べる。標準出力は JSON 1 行だけ（画像は出さない）。変わった画素は 4、bbox は塗った範囲、画像は .paint/diffs/cp-0001_cp-0002/ の 4 枚の PNG。
fn diff_は差を_json_に出し_4枚の_png_を_diffs_に書く() {
    let dir = Workdir::new("diff_ok");
    init_with_two_checkpoints(&dir);

    let output = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let line = stdout_json(&output);
    assert_eq!(line["command"], "diff");
    assert_eq!(line["from"]["checkpoint_id"], "cp-0001");
    assert_eq!(line["to"]["checkpoint_id"], "cp-0002");
    assert_eq!(line["size_changed"], false);
    assert_eq!(
        line["canvas"],
        serde_json::json!({ "width": 4, "height": 3 })
    );
    assert_eq!(line["changed_pixels"], 4);
    assert_eq!(
        line["bbox"],
        serde_json::json!({ "x": 1, "y": 0, "w": 2, "h": 2 })
    );
    assert_eq!(line["tiles"], 1);
    assert_eq!(
        line["regions"],
        serde_json::json!({ "added": ["r2"], "changed": [], "removed": [] })
    );
    let before = read_png(&dir.file(".paint/diffs/cp-0001_cp-0002/before.png"));
    let after = read_png(&dir.file(".paint/diffs/cp-0001_cp-0002/after.png"));
    let absdiff = read_png(&dir.file(".paint/diffs/cp-0001_cp-0002/absdiff.png"));
    let boxed = read_png(&dir.file(".paint/diffs/cp-0001_cp-0002/bbox.png"));
    assert_eq!(before.2, sample_pixels());
    assert_eq!(after.2, exported_pixels(&dir));
    assert_eq!((absdiff.0, absdiff.1, boxed.0, boxed.1), (4, 3, 4, 3));
    // (1, 0) は、塗る前は [21, 234, 200, 128]、塗ったあとは赤 [255, 0, 0, 255]。差は [234, 234, 200]、透明度は 255 に固定。
    assert_eq!(&absdiff.2[4..8], &[234, 234, 200, 255]);
    assert_eq!(&boxed.2[4..8], &[255, 0, 0, 255]);
    assert_eq!(
        line["images"]["before"],
        ".paint/diffs/cp-0001_cp-0002/before.png"
    );
    assert_eq!(
        line["images"]["bbox"],
        ".paint/diffs/cp-0001_cp-0002/bbox.png"
    );
}

#[test]
// diff は読むだけ。project.json・log.ndjson・blobs・lock は 1 バイトも変わらず、project_revision も上がらない（書くのは diffs だけ）。
fn diff_はプロジェクトを書き換えず_project_revision_も上げない() {
    let dir = Workdir::new("diff_readonly");
    init_with_two_checkpoints(&dir);
    let before = without_diffs(&dir);
    let revision = dir.read_json(".paint/project.json")["project_revision"].clone();

    let output = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(without_diffs(&dir), before);
    assert_eq!(
        dir.read_json(".paint/project.json")["project_revision"],
        revision
    );
    assert_eq!(stdout_json(&output)["project_revision"], revision);
    assert_eq!(log_lines(&dir).len(), 7);
}

#[test]
// 同じチェックポイントどうしの差は 0。bbox は null で、画像は書く（before と after は同じ）。
fn 同じチェックポイントどうしの_diff_は差が無く_bbox_は_null() {
    let dir = Workdir::new("diff_same");
    init_with_two_checkpoints(&dir);

    let output = dir.paint(&["diff", "--from", "cp-0002", "--to", "cp-0002"]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["changed_pixels"], 0);
    assert_eq!(line["bbox"], serde_json::Value::Null);
    assert_eq!(line["tiles"], 0);
    assert_eq!(
        line["max_channel_diff"],
        serde_json::json!({ "r": 0, "g": 0, "b": 0, "a": 0 })
    );
    let target = dir.file(".paint/diffs/cp-0002_cp-0002");
    assert_eq!(
        fs::read(target.join("before.png")).unwrap(),
        fs::read(target.join("after.png")).unwrap()
    );
}

#[test]
// 範囲は id ごとに、足された・消えた（from から見て）・中身が変わったものを出す。cp-0001 は r1 だけ、cp-0002 は r1 と r2。
fn diff_は範囲の足された消えたを_id_で出す() {
    let dir = Workdir::new("diff_regions");
    init_with_region(&dir);
    dir.paint(&["checkpoint"]);
    dir.paint(&["region", "add", "--polygon", SQUARE, "--feather", "0"]);
    dir.paint(&["checkpoint"]);

    let forward = stdout_json(&dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]));
    let backward = stdout_json(&dir.paint(&["diff", "--from", "cp-0002", "--to", "cp-0001"]));

    assert_eq!(forward["regions"]["added"], serde_json::json!(["r2"]));
    assert_eq!(forward["regions"]["removed"], serde_json::json!([]));
    assert_eq!(backward["regions"]["removed"], serde_json::json!(["r2"]));
    assert_eq!(backward["regions"]["added"], serde_json::json!([]));
    assert_eq!(forward["changed_pixels"], 0);
}

#[test]
// 同じ 2 つを比べ直すと、同じフォルダの同じ名前に同じ中身を書く（増えない）。
fn 同じ組の_diff_は同じ場所に同じ画像を書く() {
    let dir = Workdir::new("diff_again");
    init_with_two_checkpoints(&dir);
    let args = ["diff", "--from", "cp-0001", "--to", "cp-0002"];
    dir.paint(&args);
    let first = snapshot(&dir.file(".paint/diffs"));

    let output = dir.paint(&args);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(snapshot(&dir.file(".paint/diffs")), first);
}

#[test]
// 大きさの違う 2 つ（cp-0002 だけ 2×2 に差し替えた project.json）は、大きいほう（4×3）の台紙の左上に置き、画像の外は透明として比べる。size_changed が真になる。
fn 大きさが違う_diff_は台紙を大きいほうに合わせる() {
    let dir = Workdir::new("diff_size");
    init_with_two_checkpoints(&dir);
    let small = Workdir::new("diff_size_small");
    write_png_sized(&small.file("in.png"), 2, 2, &[255; 16]);
    let init = small.paint(&["init", "--from", "in.png"]);
    let blob = blob_name(&init);
    fs::copy(
        small.file(".paint/blobs").join(&blob),
        dir.file(".paint/blobs").join(&blob),
    )
    .unwrap();
    let mut project = dir.read_json(".paint/project.json");
    project["checkpoints"][1]["image"] =
        serde_json::json!({ "blob": blob, "width": 2, "height": 2 });
    fs::write(dir.file(".paint/project.json"), project.to_string()).unwrap();

    let output = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["size_changed"], true);
    assert_eq!(
        line["canvas"],
        serde_json::json!({ "width": 4, "height": 3 })
    );
    assert_eq!(line["to"]["width"], 2);
    let after = read_png(&dir.file(".paint/diffs/cp-0001_cp-0002/after.png"));
    assert_eq!((after.0, after.1), (4, 3));
    assert_eq!(&after.2[0..4], &[255, 255, 255, 255]);
    assert_eq!(&after.2[8..12], &[0, 0, 0, 0]);
}

#[test]
// 無い id は、from でも to でも終了コード 3。何も書かず、diffs も作らない。
fn 無いチェックポイントの_diff_は終了コード3で何も書かない() {
    let dir = Workdir::new("diff_unknown");
    init_with_two_checkpoints(&dir);
    let before = snapshot(&dir.file(".paint"));

    for args in [
        ["diff", "--from", "cp-0009", "--to", "cp-0001"],
        ["diff", "--from", "cp-0001", "--to", "cp-0009"],
        // current は paint serve の画面用。paint diff はチェックポイントだけ（動きを変えない）。
        ["diff", "--from", "cp-0001", "--to", "current"],
        ["diff", "--from", "current", "--to", "cp-0001"],
    ] {
        let output = dir.paint(&args);

        assert_eq!(output.status.code(), Some(3), "{args:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(error_json(&output)["error"]["kind"], "not_found");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// プロジェクトが無ければ 3（.paint は作らない）、書く側がロックを持っていれば 4。
fn diff_は_paint_が無ければ3_ロック中なら4で何も書かない() {
    let bare = Workdir::new("diff_bare");
    let none = bare.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);
    assert_eq!(none.status.code(), Some(3));
    assert!(!bare.file(".paint").exists());

    let dir = Workdir::new("diff_locked");
    init_with_two_checkpoints(&dir);
    let before = snapshot(&dir.file(".paint"));
    let holder = fs::File::open(dir.file(".paint/lock")).unwrap();
    holder.try_lock().unwrap();

    let locked = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(locked.status.code(), Some(4));
    assert_eq!(error_json(&locked)["error"]["kind"], "conflict");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 別の手が読み取りのロック（共有）を持っていても、diff はできる（読む側どうしは並べる）。
fn 別の手が読み取りのロックを持っていても_diff_はできる() {
    let dir = Workdir::new("diff_shared");
    init_with_two_checkpoints(&dir);
    let holder = fs::File::open(dir.file(".paint/lock")).unwrap();
    holder.try_lock_shared().unwrap();

    let output = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(output.status.code(), Some(0));
}

#[test]
// blob が無ければ 3、中身が壊れていれば 5。何も書かない（diffs も作らない）。
fn diff_は_blob_の欠けと破損を断る() {
    let dir = Workdir::new("diff_blob");
    init_with_two_checkpoints(&dir);
    let name = dir.read_json(".paint/project.json")["checkpoints"][0]["image"]["blob"]
        .as_str()
        .unwrap()
        .to_string();
    let blob = dir.file(".paint/blobs").join(name);
    let original = fs::read(&blob).unwrap();
    let mut broken = original.clone();
    broken[0] ^= 1;
    fs::write(&blob, &broken).unwrap();
    let before = snapshot(&dir.file(".paint"));

    let corrupt = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(corrupt.status.code(), Some(5));
    assert_eq!(error_json(&corrupt)["error"]["kind"], "hash_mismatch");
    assert_eq!(snapshot(&dir.file(".paint")), before);
    fs::remove_file(&blob).unwrap();
    let gone_before = snapshot(&dir.file(".paint"));

    let gone = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(gone.status.code(), Some(3));
    assert_eq!(snapshot(&dir.file(".paint")), gone_before);
}

#[test]
// diffs がリンクなら、その先（.paint の外）に書かず、内部エラー（1）で断る。
fn diffs_がリンクなら_diff_は外に書かず終了コード1() {
    let dir = Workdir::new("diff_link");
    init_with_two_checkpoints(&dir);
    let outside = Workdir::new("diff_link_outside");
    std::os::unix::fs::symlink(outside.file(""), dir.file(".paint/diffs")).unwrap();

    let output = dir.paint(&["diff", "--from", "cp-0001", "--to", "cp-0002"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read_dir(outside.file("")).unwrap().count(), 0);
}

#[test]
// --from か --to が無い・余計な引数・知らない引数は、終了コード 2（usage）。何も出さず、何も書かない。
fn diff_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("diff_bad_args");
    init_with_two_checkpoints(&dir);
    let before = snapshot(&dir.file(".paint"));

    for args in [
        &["diff"][..],
        &["diff", "--from", "cp-0001"][..],
        &["diff", "--to", "cp-0001"][..],
        &["diff", "--from", "cp-0001", "--to", "cp-0002", "cp-0003"][..],
        &["diff", "--from", "cp-0001", "--to", "cp-0002", "--bogus"][..],
    ] {
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(error_json(&output)["error"]["kind"], "usage");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

// 成功するはずのコマンドを動かして、出力の JSON を返す。
fn ran(dir: &Workdir, args: &[&str]) -> Value {
    let output = dir.paint(args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout_json(&output)
}

// init して、外部の画像の blob を .paint/blobs に置く。別のフォルダで init して作った blob を複製する。
fn init_with_source(dir: &Workdir) -> String {
    let pixels = [0, 200, 40, 255].repeat(12);
    write_png(&dir.file("src.png"), &pixels);
    let name = dir.path.file_name().unwrap_or_default().to_string_lossy();
    let other = Workdir::new(&format!("source-of-{name}"));
    let blob = blob_name(&init_sample(&other, &pixels));
    assert!(init_sample(dir, &sample_pixels()).status.success());
    fs::copy(
        other.file(".paint/blobs").join(&blob),
        dir.file(".paint/blobs").join(&blob),
    )
    .unwrap_or_else(|error| panic!("複製できません: {error}"));
    blob
}

fn write_ops(dir: &Workdir, text: &str) {
    fs::write(dir.file("ops.ndjson"), text).unwrap_or_else(|error| panic!("書けません: {error}"));
}

// APPLY_OPS と同じことを、コマンドを 1 つずつ動かして行う。
fn run_apply_ops_as_commands(dir: &Workdir) {
    let square = "0.5,0.5 3.5,0.5 3.5,2.5 0.5,2.5";
    let corner = "0,0 2,0 2,2";
    let steps: [&[&str]; 8] = [
        &["region", "add", "--polygon", square, "--feather", "0.5"],
        &["checkpoint", "前"],
        &["fill", "--region", "r1", "--color", "#ff000080"],
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "1,0",
        ],
        &[
            "patch", "--region", "r1", "--from", "external", "--path", "src.png", "--place",
            "0,0,2,2",
        ],
        &["region", "add", "--polygon", corner, "--feather", "0"],
        &["rollback", "cp-0001"],
        &["region", "add", "--polygon", corner, "--feather", "0"],
    ];
    for args in steps {
        ran(dir, args);
    }
}

#[test]
fn apply_はコマンドを順に動かしたのと同じ_project_json_とログと_blob_を作る() {
    let together = Workdir::new("apply_same_a");
    let one_by_one = Workdir::new("apply_same_b");
    let source = init_with_source(&together);
    init_with_source(&one_by_one);
    write_ops(&together, &APPLY_OPS.replace("SOURCE", &source));

    let line = ran(&together, &["apply", "ops.ndjson"]);
    run_apply_ops_as_commands(&one_by_one);

    assert_eq!(project_snapshot(&together), project_snapshot(&one_by_one));
    assert_eq!(line["command"], "apply");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["ops"], 8);
    assert_eq!(line["project_revision"], 9);
    assert_eq!(line["steps"][7]["line"], 9);
    assert_eq!(line["steps"][7]["id"], "r3");
    assert_eq!(line["steps"][6]["id"], "cp-0002");
}

#[test]
fn apply_は途中の行で失敗したら何も変えず行番号を返す() {
    let dir = Workdir::new("apply_atomic");
    let source = init_with_source(&dir);
    let ops = APPLY_OPS.replace("SOURCE", &source);
    let cases = [
        (r##"{"op":"fill","region":"r99","color":"#ff0000"}"##, 3),
        (r#"{"op":"patch_self","region":"r1","offset":[100,0]}"#, 2),
        (r#"{"op":"checkpoint","id":"cp-0009"}"#, 2),
        (r#"{"op":"smudge"}"#, 2),
        (r#"{"op":"checkpoint","extra":1}"#, 2),
    ];

    for (last, code) in cases {
        write_ops(&dir, &format!("{ops}{last}\n"));
        let before = snapshot(&dir.path);

        let output = dir.paint(&["apply", "ops.ndjson"]);

        assert_eq!(output.status.code(), Some(code), "{last}");
        assert_eq!(error_json(&output)["error"]["line"], 10, "{last}");
        assert_eq!(snapshot(&dir.path), before, "{last}");
    }
}

#[test]
fn apply_の_dry_run_は何も書かず全部の操作を含む範囲とタイル数を出す() {
    let dir = Workdir::new("apply_dry_run");
    let source = init_with_source(&dir);
    write_ops(&dir, &APPLY_OPS.replace("SOURCE", &source));
    let before = snapshot(&dir.path);

    let line = ran(&dir, &["apply", "ops.ndjson", "--dry-run"]);

    assert_eq!(line["dry_run"], true);
    assert_eq!(line["ops"], 8);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 0, "y": 0, "w": 4, "h": 3})
    );
    assert_eq!(line["tiles"], 1);
    assert_eq!(snapshot(&dir.path), before);
}

#[test]
fn apply_は版の違いとロックと無いファイルと無いプロジェクトを断り何も書かない() {
    let dir = Workdir::new("apply_refused");
    assert!(init_sample(&dir, &sample_pixels()).status.success());
    write_ops(&dir, "{\"op\":\"checkpoint\"}\n");
    let before = snapshot(&dir.path);
    let cases: [(&[&str], i32); 3] = [
        (&["apply", "ops.ndjson", "--expected-revision", "9"], 4),
        (&["apply", "none.ndjson"], 3),
        (&["apply"], 2),
    ];

    for (args, code) in cases {
        assert_eq!(dir.paint(args).status.code(), Some(code), "{args:?}");
    }
    assert_eq!(snapshot(&dir.path), before);

    let lock = fs::File::open(dir.file(".paint/lock")).expect("開ける");
    lock.try_lock().expect("ロックできる");
    let locked = dir.paint(&["apply", "ops.ndjson"]);
    assert_eq!(locked.status.code(), Some(4));
    drop(lock);

    let empty = Workdir::new("apply_no_project");
    write_ops(&empty, "{\"op\":\"checkpoint\"}\n");
    assert_eq!(empty.paint(&["apply", "ops.ndjson"]).status.code(), Some(3));
}

#[test]
fn apply_がログを足して_project_json_を書く前に止まっても次の書き込みで切り詰める() {
    let dir = Workdir::new("apply_crash");
    let clean = Workdir::new("apply_crash_clean");
    let ops = "{\"op\":\"checkpoint\"}\n{\"op\":\"checkpoint\"}\n";
    for each in [&dir, &clean] {
        assert!(init_sample(each, &sample_pixels()).status.success());
        write_ops(each, ops);
    }
    let old_project = fs::read(dir.file(".paint/project.json")).expect("読める");

    // ログは足し終わり、project.json だけが前のまま、という状態を作る。最後の行は書きかけにする。
    ran(&dir, &["apply", "ops.ndjson"]);
    fs::write(dir.file(".paint/project.json"), old_project).expect("書ける");
    let mut log = fs::read(dir.file(".paint/log.ndjson")).expect("読める");
    log.extend_from_slice(b"{\"type\":\"op\",\"se");
    fs::write(dir.file(".paint/log.ndjson"), log).expect("書ける");
    ran(&dir, &["apply", "ops.ndjson"]);
    ran(&clean, &["apply", "ops.ndjson"]);

    assert_eq!(project_snapshot(&dir), project_snapshot(&clean));
}

// 元のプロジェクトをコマンドで作り、そのログを、空のフォルダに log.ndjson として置く。返すのは (元, 空) の 2 つ。
fn original_and_empty(label: &str) -> (Workdir, Workdir) {
    let original = Workdir::new(&format!("{label}_original"));
    let empty = Workdir::new(&format!("{label}_empty"));
    init_with_source(&original);
    run_apply_ops_as_commands(&original);
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson"))
        .unwrap_or_else(|error| panic!("複製できません: {error}"));
    (original, empty)
}

// --blobs に渡す相対パス。空のフォルダ（いまのフォルダ）から、元のフォルダの blobs を指す。
fn relative_blobs(original: &Workdir) -> String {
    let name = original.path.file_name().unwrap_or_default();
    format!("../{}/.paint/blobs", name.to_string_lossy())
}

// [&str; 4] は、文字の借用 4 つの配列。
fn replay_args(blobs: &str) -> [&str; 4] {
    ["apply", "log.ndjson", "--blobs", blobs]
}

// 元の blobs を、別のフォルダに 1 つずつ複製する。
fn copy_blobs(original: &Workdir, into: &Path) {
    fs::create_dir_all(into).unwrap_or_else(|error| panic!("作れません: {error}"));
    for name in blob_names(original) {
        fs::copy(original.file(".paint/blobs").join(&name), into.join(&name))
            .unwrap_or_else(|error| panic!("複製できません: {error}"));
    }
}

// ログの行にある blob の名前を取り出す。
fn logged_blob(dir: &Workdir, op: &str, field: &str) -> String {
    log_lines(dir)
        .iter()
        .find(|line| line["op"] == op)
        .and_then(|line| line[field]["blob"].as_str())
        .unwrap_or_else(|| panic!("{op} の行がありません"))
        .to_string()
}

#[test]
fn 空のフォルダでログを再生すると_project_json_とログと_blob_と画素が元と同じになる() {
    let (original, empty) = original_and_empty("replay_same");
    let blobs = relative_blobs(&original);
    let source_before = snapshot(&original.path);

    let line = ran(&empty, &replay_args(&blobs));
    ran(&original, &["export", "out.png"]);
    ran(&empty, &["export", "out.png"]);

    assert_eq!(project_snapshot(&empty), project_snapshot(&original));
    assert_eq!(
        read_png(&empty.file("out.png")),
        read_png(&original.file("out.png"))
    );
    assert_eq!(line["replay"], true);
    assert_eq!(line["ops"], 9);
    assert_eq!(line["warnings"], serde_json::json!([]));
    assert_eq!(line["skipped_line"], Value::Null);
    assert_eq!(line["steps"][8]["id"], "r3");
    fs::remove_file(original.file("out.png")).expect("消せる");
    assert_eq!(snapshot(&original.path), source_before);
}

#[test]
fn 再生は入力と外部の画像の_blob_の欠けを終了コード3_改変を5で断り何も残さない() {
    let (original, empty) = original_and_empty("replay_bad_blob");
    let copied = empty.file("source");
    fs::create_dir(&copied).expect("作れる");
    let blobs = [
        logged_blob(&original, "init", "image"),
        logged_blob(&original, "patch_external", "source"),
    ];

    for bad in blobs {
        for code in [3, 5] {
            for entry in fs::read_dir(original.file(".paint/blobs")).expect("読める") {
                let entry = entry.expect("読める");
                fs::copy(entry.path(), copied.join(entry.file_name())).expect("複製できる");
            }
            if code == 3 {
                fs::remove_file(copied.join(&bad)).expect("消せる");
            } else {
                let mut bytes = fs::read(copied.join(&bad)).expect("読める");
                bytes[0] ^= 1;
                fs::write(copied.join(&bad), bytes).expect("書ける");
            }
            let before = snapshot(&empty.path);

            let output = empty.paint(&replay_args("source"));

            assert_eq!(output.status.code(), Some(code), "{bad}");
            assert!(error_json(&output)["error"]["line"].is_number());
            assert_eq!(snapshot(&empty.path), before, "{bad}");
        }
    }
}

#[test]
fn 再生の_dry_run_は何も書かず画像全体の範囲を出す() {
    let (original, empty) = original_and_empty("replay_dry_run");
    let blobs = relative_blobs(&original);
    let before = snapshot(&empty.path);

    let line = ran(
        &empty,
        &["apply", "log.ndjson", "--blobs", &blobs, "--dry-run"],
    );

    assert_eq!(line["dry_run"], true);
    assert_eq!(line["ops"], 9);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 0, "y": 0, "w": 4, "h": 3})
    );
    assert_eq!(line["tiles"], 1);
    assert_eq!(line["warnings"], serde_json::json!([]));
    assert_eq!(snapshot(&empty.path), before);
}

#[test]
fn 再生は画素のハッシュが違えば警告し_書きかけの最後の行は飛ばす() {
    let (original, empty) = original_and_empty("replay_warning");
    let blobs = relative_blobs(&original);
    let actual = logged_blob(&original, "fill", "image");
    let text = fs::read_to_string(empty.file("log.ndjson")).expect("読める");
    let changed: Vec<String> = text
        .lines()
        .map(|line| {
            if line.contains("\"op\":\"fill\"") {
                line.replace(&actual, &"0".repeat(64))
            } else {
                line.to_string()
            }
        })
        .collect();
    let partial = format!("{}\n{{\"type\":\"op\"", changed.join("\n"));
    fs::write(empty.file("log.ndjson"), partial).expect("書ける");

    let line = ran(&empty, &replay_args(&blobs));

    assert_eq!(
        line["warnings"][0]["expected"],
        serde_json::json!({"blob": "0".repeat(64), "width": 4, "height": 3})
    );
    assert_eq!(
        line["warnings"][0]["actual"],
        serde_json::json!({"blob": actual, "width": 4, "height": 3})
    );
    assert_eq!(line["warnings"][0]["line"], 5);
    assert_eq!(line["warnings"].as_array().map(Vec::len), Some(1));
    assert_eq!(line["skipped_line"], 11);
    assert_eq!(project_snapshot(&empty), project_snapshot(&original));
}

#[test]
fn 再生は作成済みの場所と版の指定と無い_blobs_と_blobs_の付け忘れを断る() {
    let (original, empty) = original_and_empty("replay_refused");
    let blobs = relative_blobs(&original);
    let before = snapshot(&empty.path);
    let cases: [(&[&str], i32); 3] = [
        (
            &[
                "apply",
                "log.ndjson",
                "--blobs",
                &blobs,
                "--expected-revision",
                "1",
            ],
            2,
        ),
        (&["apply", "log.ndjson", "--blobs", "none"], 3),
        (&["apply", "log.ndjson"], 2),
    ];

    for (args, code) in cases {
        assert_eq!(empty.paint(args).status.code(), Some(code), "{args:?}");
        assert_eq!(snapshot(&empty.path), before, "{args:?}");
    }

    ran(&empty, &replay_args(&blobs));
    let done = snapshot(&empty.path);
    // &[][..] は、空の並び。[a, b].concat() は、2 つの並びをつないだ Vec を作る。
    for extra in [&[][..], &["--dry-run"]] {
        let args = [&replay_args(&blobs)[..], extra].concat();
        assert_eq!(empty.paint(&args).status.code(), Some(4), "{args:?}");
    }
    assert_eq!(snapshot(&empty.path), done);
}

#[test]
fn 再生は_blobs_の_blob_がシンボリックリンクなら終了コード5で何も残さない() {
    let (original, empty) = original_and_empty("replay_link");
    let copied = empty.file("source");
    copy_blobs(&original, &copied);
    let name = logged_blob(&original, "init", "image");
    fs::remove_file(copied.join(&name)).expect("消せる");
    std::os::unix::fs::symlink(
        original.file(".paint/blobs").join(&name),
        copied.join(&name),
    )
    .expect("リンクを作れる");
    let before = snapshot(&empty.path);

    let output = empty.paint(&replay_args("source"));

    assert_eq!(output.status.code(), Some(5));
    assert_eq!(snapshot(&empty.path), before);
    assert!(!empty.file(".paint").exists());
}

#[test]
fn 再生は作成用の一時フォルダの中の_blobs_を終了コード2で断り何も作らない() {
    let (original, empty) = original_and_empty("replay_temp");
    let inside = empty.file(".paint.tmp-old/blobs");
    copy_blobs(&original, &inside);
    std::os::unix::fs::symlink(&inside, empty.file("linked")).expect("リンクを作れる");
    let before = snapshot(&empty.path);

    for blobs in [".paint.tmp-old/blobs", ".paint.tmp-old", "linked"] {
        let output = empty.paint(&replay_args(blobs));

        assert_eq!(output.status.code(), Some(2), "{blobs}");
        assert_eq!(snapshot(&empty.path), before, "{blobs}");
    }
}

// ここから stroke の E2E。

// 幅×高さの、一色の画像を init する。
fn init_canvas(dir: &Workdir, width: u32, height: u32, rgba: [u8; 4]) {
    // repeat は、1 画素の 4 バイトを、画素の数だけ並べる（一色の画像）。
    let pixels = rgba.repeat((width * height) as usize);
    // write_png_sized は、大きさを指定して PNG を書く補助。
    write_png_sized(&dir.file("in.png"), width, height, &pixels);
    // init が成功（終了コード 0）することを確かめる。Some(0) は、Option に包んだ 0。
    assert_eq!(
        dir.paint(&["init", "--from", "in.png"]).status.code(),
        Some(0)
    );
}

// 40×20 の不透明な (50, 60, 70) の画像を init する。
fn init_back(dir: &Workdir) {
    // init_canvas を、決まった大きさと色で呼ぶ。
    init_canvas(dir, 40, 20, [50, 60, 70, 255]);
}

// 画素の透明度（0〜1）を全部足したもの。透明な画像に不透明な色で引いたとき、線の面積になる。
fn covered_area(pixels: &[u8]) -> f64 {
    pixels
        // chunks(4) は、並びを 4 つずつ区切る（1 画素 = 4 バイト）。
        .chunks(4)
        // pixel[3] は 4 番目（A）。f64::from で小数にして 255 で割り、0〜1 の透明度にする。
        .map(|pixel| f64::from(pixel[3]) / 255.0)
        // sum() は、全部を足す。戻り値の型（f64）から、足す型が決まる。
        .sum()
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。fill と同じ項目（region_id は無し）に、点・太さ・ぼかしを足す。project_revision は init の 1 から 2 に上がる。
fn stroke_は線を引いて_json_を1行だけ出す() {
    let dir = Workdir::new("stroke_ok");
    init_back(&dir);

    // &RED_LINE は、配列を借りて、引数の並び（&[&str]）として渡す。
    let output = dir.paint(&RED_LINE);

    assert_eq!(output.status.code(), Some(0));
    // 成功したときの標準エラーは空。
    assert!(output.stderr.is_empty());
    // from_utf8_lossy は、バイト列を文にする。lines().count() は、行の数。JSON が 1 行だけ。
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    // 標準出力を JSON の値にする補助。
    let line = stdout_json(&output);
    // line["名前"] は、JSON の項目を取り出す。JSON の値と文字を == で比べられる。
    assert_eq!(line["command"], "stroke");
    assert_eq!(line["dry_run"], false);
    // get は、項目が無ければ None。fill と違って、region_id は出さない。
    assert!(line.get("region_id").is_none());
    // 点は [x, y] の配列の配列。serde_json::json! で、期待する JSON を書く。
    assert_eq!(
        line["points"],
        serde_json::json!([[8.0, 10.0], [32.0, 10.0]])
    );
    assert_eq!(line["widths"], serde_json::json!([4.0]));
    // 不透明の赤を、小文字 8 桁（#rrggbbaa）で出す。
    assert_eq!(line["color"], "#ff0000ff");
    assert_eq!(line["feather"], 0.0);
    assert_eq!(line["project_revision"], 2);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 5, "y": 7, "w": 29, "h": 5})
    );
    assert_eq!(line["tiles"], 1);
    // as_str は、文字のときだけ Some(&str)。map(str::len) は、その長さ（関数の名前をそのまま渡せる）。BLAKE3 の 16 進は 64 文字。
    assert_eq!(line["blob"].as_str().map(str::len), Some(64));
}

#[test]
// 新しい画像は新しい blob に書かれ、元の blob は残る。ログには stroke の行（元の点・太さ・色・ぼかし・結果の blob）が増え、project.json の image は新しい blob を指す。
fn stroke_は新しい_blob_とログと_project_json_を書く() {
    let dir = Workdir::new("stroke_files");
    init_back(&dir);
    let before = dir.read_json(".paint/project.json");
    // 最初の blob の名前の一覧（Vec<String>）。
    let blobs_before = blob_names(&dir);

    // 引数は、その場で配列に書いて、借りて渡す。
    let output = dir.paint(&[
        "stroke",
        "--points",
        "8,10 20,4 32,10",
        "--width",
        "4,1",
        "--color",
        "#ff000080",
        "--feather",
        "0.5",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let blob = blob_name(&output);
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 2);
    assert_eq!(project["last_seq"], 2);
    // ["a"]["b"] で、入れ子の項目を取り出す。JSON の値と &str を比べる。
    assert_eq!(project["image"]["blob"], blob.as_str());
    assert_ne!(project["image"]["blob"], before["image"]["blob"]);
    // 範囲は変わらない。
    assert_eq!(project["regions"], before["regions"]);
    let blobs_after = blob_names(&dir);
    assert_eq!(blobs_after.len(), blobs_before.len() + 1);
    // all は、全部が条件を満たすか。元の blob は全部残っている。
    assert!(blobs_before.iter().all(|name| blobs_after.contains(name)));
    // ログを 1 行ずつ JSON にした Vec。
    let lines = log_lines(&dir);
    // ログは、ヘッダ・init・stroke の 3 行。
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2]["type"], "op");
    assert_eq!(lines[2]["seq"], 2);
    assert_eq!(lines[2]["op"], "stroke");
    assert_eq!(
        lines[2]["points"],
        serde_json::json!([[8.0, 10.0], [20.0, 4.0], [32.0, 10.0]])
    );
    assert_eq!(lines[2]["widths"], serde_json::json!([4.0, 1.0]));
    assert_eq!(lines[2]["color"], "#ff000080");
    assert_eq!(lines[2]["feather"], 0.5);
    assert_eq!(lines[2]["image"], project["image"]);
}

#[test]
// 線の中は塗った色になり、bbox（ぼかしを含む）の外の画素は 8bit で 1 つも変わらない。
fn stroke_の線の外の画素は変わらない() {
    let dir = Workdir::new("stroke_outside");
    init_back(&dir);
    // 書き出した画素（Vec<u8>）。
    let before = exported_pixels(&dir);

    let output = dir.paint(&[
        "stroke",
        "--points",
        "8,10 20,5 32,10",
        "--width",
        "3",
        "--color",
        "#00ff00",
        "--feather",
        "1.2",
    ]);

    assert_eq!(output.status.code(), Some(0));
    // bbox の JSON を、clone で複製して取っておく。
    let bbox = stdout_json(&output)["bbox"].clone();
    // as_u64 は、整数なら Some。unwrap_or(0) は、そうでなければ 0。左の ( , ) は、組を 2 つの変数に分ける。
    let (x0, y0) = (
        bbox["x"].as_u64().unwrap_or(0),
        bbox["y"].as_u64().unwrap_or(0),
    );
    let (x1, y1) = (
        x0 + bbox["w"].as_u64().unwrap_or(0),
        y0 + bbox["h"].as_u64().unwrap_or(0),
    );
    let after = exported_pixels(&dir);
    // bbox の中で変わった画素を数える。
    let mut changed = 0;
    // 0..20 は 0 から 19。_u32 は、数の型を u32 に決める書き方。
    for y in 0..20_u32 {
        for x in 0..40_u32 {
            // (a..b).contains(&n) は、n が a 以上 b 未満か。u64::from は、u32 を失敗なしで u64 にする。&& は「かつ」。
            let inside = (x0..x1).contains(&u64::from(x)) && (y0..y1).contains(&u64::from(y));
            // ! は否定。bbox の外では 1 画素も変わらず、中では、変わった画素を数える（else if）。
            if !inside {
                assert_eq!(
                    pixel_at(&after, 40, x, y),
                    pixel_at(&before, 40, x, y),
                    "({x}, {y})"
                );
            } else if pixel_at(&after, 40, x, y) != pixel_at(&before, 40, x, y) {
                changed += 1;
            }
        }
    }
    // 第 2 引数は、失敗したときに出す文。{changed} は変数を埋める。
    assert!(changed > 20, "{changed}");
    // 線の頂上（20, 5）は、ぼかしても緑がはっきり出る。
    // pixel_at は、4 バイトの並び（&[u8]）を返す。[1] は G（緑）。
    assert!(pixel_at(&after, 40, 20, 5)[1] > 150);
}

#[test]
// 太さ 10・3・0.5 の線を透明な画像に引き、塗った面積（透明度の合計）が、理論の値（長さ × 太さ ＋ 両端の半円）の 1% 以内になる。細い線は、細さに合わせて薄くなる。
fn stroke_の太さ一定でぼかし0の線の面積は理論の値の1パーセント以内() {
    // 太さを、引数にそのまま渡せる文のまま配列に並べて、1 つずつ試す。
    for width in ["10", "3", "0.5"] {
        // 名前に太さを入れて、別のフォルダにする。&format!(...) は、作った文を借りて渡す。
        let dir = Workdir::new(&format!("stroke_area_{width}"));
        // 透明な画像に引く。塗った面積だけが、画素の透明度に残る。
        init_canvas(&dir, 120, 80, [0, 0, 0, 0]);

        let output = dir.paint(&[
            "stroke",
            "--points",
            "20.3,15.7 100.1,60.9",
            "--width",
            width,
            "--color",
            "#ffffff",
            "--feather",
            "0",
        ]);

        assert_eq!(output.status.code(), Some(0), "{width}");
        // 型の注釈（: f64）が、parse の結果の型を決める。unwrap_or(0.0) は、失敗のときの代わりの値。
        let thickness: f64 = width.parse().unwrap_or(0.0);
        // 79.8_f64 は、型を f64 にした小数。hypot は、2 辺から斜辺の長さ（√(a² + b²)）を出す。
        let length = (79.8_f64).hypot(45.2);
        // 理論の面積 = 長さ × 太さ + 円の面積（両端の半円 2 つ）。PI は円周率、powi(2) は 2 乗。
        let expected = length * thickness + std::f64::consts::PI * (thickness / 2.0).powi(2);
        let area = covered_area(&exported_pixels(&dir));
        // abs は絶対値。面積の差が、理論の値の 1% 以内か。第 2 引数は、失敗したときに出す文。
        assert!(
            (area - expected).abs() <= expected * 0.01,
            "太さ {width}: 面積 {area}、理論 {expected}"
        );
    }
}

#[test]
// 太さ 3 の線の縁（y = 11 の画素）の被覆率は 0.5。半透明の線が右へ行って同じ道を戻っても、重なった縁は、1 回だけ引いたときと同じ色で、濃くならない。
fn stroke_の半透明の線は自分と重なっても濃くならない() {
    let once = Workdir::new("stroke_alpha_once");
    let twice = Workdir::new("stroke_alpha_twice");
    init_back(&once);
    init_back(&twice);
    // クロージャ |引数: 型| { 本体 }。&'static str は、直接書いた "..." の文。点だけ違う引数の配列を返す。
    let args = |points: &'static str| {
        [
            "stroke",
            "--points",
            points,
            "--width",
            "3",
            "--color",
            "#ff000080",
            "--feather",
            "0",
        ]
    };

    // 1 回だけ引く。
    assert_eq!(once.paint(&args("8,10 32,10")).status.code(), Some(0));
    // 同じ道を戻る線（点が 3 つ）。
    assert_eq!(
        twice.paint(&args("8,10 32,10 8.5,10")).status.code(),
        Some(0)
    );

    // 2 つの値を組にして、同時に変数 a・b に分ける。
    let (a, b) = (exported_pixels(&once), exported_pixels(&twice));
    // 縁の画素が、1 回引いたときと同じ色（濃くならない）。
    assert_eq!(pixel_at(&a, 40, 20, 11), pixel_at(&b, 40, 20, 11));
    // assert_ne! は、等しくないことの確かめ。縁は、芯（y = 10）より薄い。
    assert_ne!(pixel_at(&a, 40, 20, 11), pixel_at(&a, 40, 20, 10));
    // 元の色のままでもない。&[...] は、配列を借りたもので、&[u8] と比べられる。
    assert_ne!(pixel_at(&a, 40, 20, 11), &[50, 60, 70, 255]);
}

#[test]
// 太さは線の長さを等分した位置に当てる。--width 2,10,2 なら、真ん中（x = 20）の太さが 10 で、両端は 2。
fn stroke_の太さは長さを等分した位置に当て_間は直線でつなぐ() {
    let dir = Workdir::new("stroke_taper");
    init_back(&dir);

    let output = dir.paint(&[
        "stroke",
        "--points",
        "4,10 36,10",
        "--width",
        "2,10,2",
        "--color",
        "#ff0000",
        "--feather",
        "0",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let pixels = exported_pixels(&dir);
    // 2 つの配列を組にして、同時に変数へ分ける。
    let (red, back) = ([255, 0, 0, 255], [50, 60, 70, 255]);
    // 真ん中の半径は 5 で、y = 6〜13 の画素は丸ごと線の中。y = 4 と 15 は半径の外。
    assert_eq!(pixel_at(&pixels, 40, 20, 6), &red);
    assert_eq!(pixel_at(&pixels, 40, 20, 13), &red);
    assert_eq!(pixel_at(&pixels, 40, 20, 4), &back);
    assert_eq!(pixel_at(&pixels, 40, 20, 15), &back);
    // 始まりの近く（x = 6）の半径は 1.6 なので、y = 5 には届かず、芯の y = 10 は塗られる。
    assert_eq!(pixel_at(&pixels, 40, 6, 5), &back);
    assert_eq!(pixel_at(&pixels, 40, 6, 10), &red);
}

#[test]
// --dry-run は何も書かず、command・dry_run・bbox・tiles だけを出す。
fn stroke_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("stroke_dry");
    init_back(&dir);
    // snapshot は、フォルダの中身（名前とバイト）を、比べられる形にする補助。
    let before = snapshot(&dir.file(".paint"));

    // RED_LINE[..] は、配列の全部を、長さの決まらない並び（&[&str]）として借りる。[a, b].concat() は、並びを 1 つにつなげた Vec を作る。
    let output = dir.paint(&[&RED_LINE[..], &["--dry-run"]].concat());

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "stroke");
    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 5, "y": 7, "w": 29, "h": 5})
    );
    assert_eq!(line["tiles"], 1);
    // 何も書いていないので、blob と project_revision は無い。
    assert!(line.get("blob").is_none());
    assert!(line.get("project_revision").is_none());
    // .paint の中身が、前と同じ。
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 期待する版が違えば終了コード 4（conflict）で何も書かない。dry-run でも同じ。合えば通る。
fn stroke_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("stroke_revision");
    init_back(&dir);
    let before = snapshot(&dir.file(".paint"));

    // 追加の引数の配列。&[...][..] で、長さの違う並びを同じ型（&[&str]）にそろえる。
    for extra in [
        &["--expected-revision", "9"][..],
        &["--expected-revision", "9", "--dry-run"][..],
    ] {
        let output = dir.paint(&[&RED_LINE[..], extra].concat());

        // {extra:?} は、中身をデバッグの形で出す。
        assert_eq!(output.status.code(), Some(4), "{extra:?}");
        assert!(output.stdout.is_empty());
        // error_json は、標準エラーを JSON にする補助。
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 版が合えば通る（init の直後は 1）。
    let output = dir.paint(&[&RED_LINE[..], &["--expected-revision", "1"]].concat());
    assert_eq!(output.status.code(), Some(0));
}

#[test]
// 引数の誤り・上限超え・線が画像に届かない、は終了コード 2 で、何も書かない。--feather が無いのも 2（usage）。
fn stroke_の引数の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("stroke_bad_args");
    init_back(&dir);
    let before = snapshot(&dir.file(".paint"));

    // 組の配列を、(args, kind) に分けて 1 つずつ取り出す。
    for (args, kind) in BAD_STROKE_ARGS {
        // 本番と --dry-run の両方で試す。&[][..] は、空の並び。
        for extra in [&[][..], &["--dry-run"][..]] {
            let output = dir.paint(&[args, extra].concat());

            assert_eq!(output.status.code(), Some(2), "{args:?}");
            assert!(output.stdout.is_empty(), "{args:?}");
            assert_eq!(error_json(&output)["error"]["kind"], kind, "{args:?}");
        }
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 点が 1,000 個を超えると終了コード 2。1,000 個までは通る。
fn stroke_の点の数の上限は千個() {
    let dir = Workdir::new("stroke_points");
    init_back(&dir);
    // count 個の点を "x,y x,y ..." の文にするクロージャ。
    let points = |count: u32| {
        // 0 から count - 1 までの並び。
        (0..count)
            // x は 2 と 32 を交互に、y は 3 から 16 を巡る（% は余り）。隣り合う点は同じ場所にならない。
            .map(|index| format!("{},{}", 2 + index % 2 * 30, 3 + index % 14))
            .collect::<Vec<_>>()
            // join(" ") は、文の並びを空白でつなげて 1 つの文にする。
            .join(" ")
    };

    // 点が 1001 個（上限 1000 を超える）。--dry-run で、書かずに確かめる。
    let over = dir.paint(&[
        "stroke",
        "--points",
        &points(1001),
        "--width",
        "1",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--dry-run",
    ]);
    // ちょうど 1000 個（上限まで）は通る。
    let ok = dir.paint(&[
        "stroke",
        "--points",
        &points(1000),
        "--width",
        "1",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--dry-run",
    ]);

    assert_eq!(over.status.code(), Some(2));
    assert_eq!(ok.status.code(), Some(0));
}

#[test]
// 計算の量（直線ごとに調べる四角の画素数の合計）が 2^28 を超えると終了コード 2 で、何も書かない。2000×2000 の画像に、太さ 1000 の直線を 399 本（太さの変わり目が 398 個）重ねる。
fn stroke_の計算の量が上限を超えると終了コード2で何も書かない() {
    let dir = Workdir::new("stroke_heavy");
    init_canvas(&dir, 2000, 2000, [0, 0, 0, 0]);
    let before = snapshot(&dir.file(".paint"));
    // ["1000"; 400] は、"1000" を 400 個並べた配列。join(",") は、, でつなぐ。
    let widths = ["1000"; 400].join(",");

    let output = dir.paint(&[
        "stroke",
        "--points",
        "1000,1000 1010,1000",
        "--width",
        // String を借りて渡す。
        &widths,
        "--color",
        "#ff0000",
        "--feather",
        "0",
    ]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 線のマスクが 2^25 画素を超える（ぼかしの分も含めて数える）と終了コード 2 で、何も書かない。5800×5800 の画像の真ん中に、ぼかし 1000 の細い線を引く。
fn stroke_のマスクが上限を超えると終了コード2で何も書かない() {
    let dir = Workdir::new("stroke_mask_large");
    // 大きな透明の画像（5800 × 5800 × 4 バイト）。
    init_canvas(&dir, 5800, 5800, [0, 0, 0, 0]);
    let before = snapshot(&dir.file(".paint"));

    let output = dir.paint(&[
        "stroke",
        "--points",
        "2900,2900 2910,2900",
        "--width",
        "10",
        "--color",
        "#ff0000",
        "--feather",
        "1000",
    ]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// プロジェクトが無ければ 3、blob が壊れていれば 5、書く側が排他ロックを持っていれば 4。
fn stroke_は_paint_が無い_blob_が壊れた_ロック中を断り何も書かない() {
    let missing = Workdir::new("stroke_missing");
    // init していないフォルダ。.paint が無いので、終了コード 3。
    assert_eq!(missing.paint(&RED_LINE).status.code(), Some(3));

    let broken = Workdir::new("stroke_corrupt");
    init_back(&broken);
    // remove(0) は、先頭の要素を取り出して返す。
    let name = blob_names(&broken).remove(0);
    // join は、道に名前をつなぐ（PathBuf を返す）。
    let path = broken.file(".paint/blobs").join(&name);
    // ファイルをバイト列で読む。
    let mut bytes = fs::read(&path).expect("読める");
    // 最初のバイトの最下位ビットを反転して、名前（ハッシュ）と合わなくする。
    bytes[0] ^= 1;
    // 壊した中身を書き戻す。
    fs::write(&path, bytes).expect("書ける");
    let before = snapshot(&broken.file(".paint"));
    let output = broken.paint(&RED_LINE);
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(snapshot(&broken.file(".paint")), before);

    let locked = Workdir::new("stroke_locked");
    init_back(&locked);
    // lock ファイルを開く。
    let lock = fs::File::open(locked.file(".paint/lock")).expect("開ける");
    // 排他ロックを取ったまま（lock が消えるまで）にする。書く paint は取れず、終了コード 4。
    lock.lock().expect("ロックを取れる");
    assert_eq!(locked.paint(&RED_LINE).status.code(), Some(4));
}

#[test]
// apply の stroke の行は、コマンドを 1 つずつ動かしたのと同じ project.json・ログ・blob を作る。
fn apply_の_stroke_はコマンドを順に動かしたのと同じ結果になる() {
    let together = Workdir::new("stroke_apply_a");
    let one_by_one = Workdir::new("stroke_apply_b");
    init_back(&together);
    init_back(&one_by_one);
    // write_ops は、ops.ndjson を書く補助。r##"..."## の中は、1 行に 1 操作の JSON。
    write_ops(
        &together,
        r##"{"op":"stroke","points":[[8,10],[20,4],[32,10]],"widths":[4,1],"color":"#ff000080","feather":0.5}
{"op":"stroke","points":[[5,15]],"widths":[6],"color":"#00ff00","feather":0}
"##,
    );

    // ran は、paint を動かして成功（終了コード 0）を確かめ、標準出力の JSON を返す補助。
    let line = ran(&together, &["apply", "ops.ndjson"]);
    ran(
        &one_by_one,
        &[
            "stroke",
            "--points",
            "8,10 20,4 32,10",
            "--width",
            "4,1",
            "--color",
            "#ff000080",
            "--feather",
            "0.5",
        ],
    );
    ran(
        &one_by_one,
        &[
            "stroke",
            "--points",
            "5,15",
            "--width",
            "6",
            "--color",
            "#00ff00",
            "--feather",
            "0",
        ],
    );

    // project.json・ログ・blob が、全部同じか。
    assert_eq!(project_snapshot(&together), project_snapshot(&one_by_one));
    assert_eq!(line["ops"], 2);
    assert_eq!(line["project_revision"], 3);
    // steps の 2 番目の結果は、ops.ndjson の 2 行目。
    assert_eq!(line["steps"][1]["line"], 2);
}

#[test]
// apply の --dry-run は何も書かず、操作の範囲を出す。
fn apply_の_stroke_の_dry_run_は何も書かず線の範囲を出す() {
    let dir = Workdir::new("stroke_apply_dry");
    init_back(&dir);
    write_ops(
        &dir,
        r##"{"op":"stroke","points":[[8,10],[32,10]],"widths":[4],"color":"#ff0000","feather":0}
"##,
    );
    let before = snapshot(&dir.file(".paint"));

    let line = ran(&dir, &["apply", "ops.ndjson", "--dry-run"]);

    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 5, "y": 7, "w": 29, "h": 5})
    );
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// apply の stroke の行の誤り（feather が無い・形の違う値・上限超え・知らない項目）は、行番号つきの終了コード 2 で、何も書かない。
fn apply_の_stroke_の誤りは行番号つきの終了コード2で何も書かない() {
    let dir = Workdir::new("stroke_apply_bad");
    init_back(&dir);
    let before = snapshot(&dir.file(".paint"));
    // 誤りの行の配列。
    let bad = [
        // feather が無い。
        r##"{"op":"stroke","points":[[8,10],[32,10]],"widths":[4],"color":"#ff0000"}"##,
        // 太さが文字。
        r##"{"op":"stroke","points":[[8,10],[32,10]],"widths":["4"],"color":"#ff0000","feather":0}"##,
        // 点が 3 つの数（[x, y] でない）。
        r##"{"op":"stroke","points":[[8,10,1],[32,10]],"widths":[4],"color":"#ff0000","feather":0}"##,
        // 知らない項目（region）。
        r##"{"op":"stroke","points":[[8,10],[32,10]],"widths":[4],"color":"#ff0000","feather":0,"region":"r1"}"##,
        // 同じ点が続く。
        r##"{"op":"stroke","points":[[8,10],[8,10]],"widths":[4],"color":"#ff0000","feather":0}"##,
        // 太さが 0。
        r##"{"op":"stroke","points":[[8,10],[32,10]],"widths":[0],"color":"#ff0000","feather":0}"##,
        // 線が画像の外。
        r##"{"op":"stroke","points":[[500,500],[600,500]],"widths":[4],"color":"#ff0000","feather":0}"##,
    ];

    for text in bad {
        // 1 行目は正しい行（checkpoint）、2 行目が誤りの行。format! の {{ と }} は、{ } の文字そのもの。
        write_ops(&dir, &format!("{{\"op\":\"checkpoint\"}}\n{text}\n"));

        let output = dir.paint(&["apply", "ops.ndjson"]);

        assert_eq!(output.status.code(), Some(2), "{text}");
        // 誤りは、2 行目と報告される。
        assert_eq!(error_json(&output)["error"]["line"], 2, "{text}");
        assert_eq!(snapshot(&dir.file(".paint")), before, "{text}");
    }
}

#[test]
// 空のフォルダで `paint apply log.ndjson --blobs <元>/.paint/blobs` を動かすと、project.json・ログ・blob・書き出した画素が、元と同じになる。
fn 空のフォルダで_stroke_のログを再生すると元と同じになる() {
    let original = Workdir::new("stroke_replay_original");
    let empty = Workdir::new("stroke_replay_empty");
    init_back(&original);
    ran(
        &original,
        &[
            "stroke",
            "--points",
            "6,14 14,4 26,16 34,6",
            "--width",
            "1,7,2",
            "--color",
            "#ff000080",
            "--feather",
            "1",
        ],
    );
    ran(
        &original,
        &[
            "stroke",
            "--points",
            "10,10",
            "--width",
            "9",
            "--color",
            "#00ffff",
            "--feather",
            "0",
        ],
    );
    // 元のログを、空のフォルダに複製する（blob は --blobs で、元のフォルダを見る）。
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson")).expect("複製できる");
    // 元の blob のフォルダへの、相対の道。
    let blobs = relative_blobs(&original);

    let line = ran(&empty, &replay_args(&blobs));
    ran(&original, &["export", "out.png"]);
    ran(&empty, &["export", "out.png"]);

    assert_eq!(project_snapshot(&empty), project_snapshot(&original));
    // 書き出した PNG の画素も同じ。
    assert_eq!(
        read_png(&empty.file("out.png")),
        read_png(&original.file("out.png"))
    );
    assert_eq!(line["replay"], true);
    // 操作は、init と stroke 2 つの 3 つ。
    assert_eq!(line["ops"], 3);
    // serde_json::json!([]) は、空の JSON の配列。
    assert_eq!(line["warnings"], serde_json::json!([]));
}

#[test]
// 旧版の paint が知らない op は、終了コード 2 で止まる（既存の仕組み）。stroke の行を知らない版の代わりに、知らない名前の行で確かめる。
fn 知らない_op_のログの行は終了コード2で止まり何も残さない() {
    let original = Workdir::new("stroke_unknown_original");
    let empty = Workdir::new("stroke_unknown_empty");
    init_back(&original);
    ran(&original, &RED_LINE);
    // ログを文として読む。
    let log = fs::read_to_string(original.file(".paint/log.ndjson")).expect("読める");
    // replace は、文の中の指定の所を別の文に置きかえる。stroke を、知らない名前 brush にする。
    fs::write(
        empty.file("log.ndjson"),
        log.replace("\"op\":\"stroke\"", "\"op\":\"brush\""),
    )
    .expect("書ける");

    let output = empty.paint(&replay_args(&relative_blobs(&original)));

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["line"], 3);
    // exists は、あるか。止まったので、.paint は残らない。
    assert!(!empty.file(".paint").exists());
}

// ここから region add --smooth の E2E。

// 60×40 の不透明な (50, 60, 70) の画像を init する。
// &Workdir は、テスト用の作業フォルダを借りる。
fn init_wide(dir: &Workdir) {
    // 幅・高さ・色 [R, G, B, A]（u8 が 4 つの配列）。
    init_canvas(dir, 60, 40, [50, 60, 70, 255]);
}

// project.json の最初の範囲の多角形（点の並び）。
// Vec<Value> は、JSON の値の並び。
fn saved_polygon(dir: &Workdir) -> Vec<Value> {
    // ["regions"] は JSON のオブジェクトのキー、[0] は配列の番号。値をたどって取り出す。as_array は、配列なら Some、違えば None。cloned で複製し、unwrap_or_default は None なら空の Vec にする。
    dir.read_json(".paint/project.json")["regions"][0]["polygon"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

// 範囲 r1 を赤で塗って、書き出した画素を返す。
// 戻り値の Vec<u8> は、画素の並び（R・G・B・A の順）。
fn fill_and_export(dir: &Workdir) -> Vec<u8> {
    // ran は、成功するはずの paint を動かして、出力の JSON を返す補助。&[...] は、文字の配列を借りて、引数の並びにする。
    ran(dir, &["fill", "--region", "r1", "--color", "#ff0000"]);
    ran(dir, &["export", "out.png"]);

    // read_png は、(幅, 高さ, 画素) の組を返す。.2 は、組の 3 番目（画素）。
    read_png(&dir.file("out.png")).2
}

#[test]
// 書いた点を順に通る輪が範囲になり、fill で塗って書き出すと、輪の中だけが赤く、外は元のまま。
fn region_add_の_smooth_は輪を範囲にして_fill_と_export_で絵になる() {
    // Workdir::new は、名前をつけた一時の作業フォルダを作る。
    let dir = Workdir::new("smooth_paint");
    init_wide(&dir);
    // 元の画素の色（配列）。
    let back = [50, 60, 70, 255];

    // --smooth は、値を取らない旗。
    let line = ran(
        &dir,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "0",
            "--smooth",
        ],
    );
    let pixels = fill_and_export(&dir);

    // JSON の値（Value）は、文字・bool・数と、そのまま == で比べられる。
    assert_eq!(line["command"], "region_add");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["region_id"], "r1");
    assert_eq!(line["project_revision"], 2);
    // 輪の中（点が囲む真ん中あたり）は赤。
    // pixel_at(画素の並び, 幅, x, y) は、1 画素の 4 バイト。配列と中身を比べる。
    assert_eq!(pixel_at(&pixels, 60, 30, 20), [255, 0, 0, 255]);
    // 四隅は元のまま。
    // 四隅の組を、x と y に分けて 1 つずつ。
    for (x, y) in [(0, 0), (59, 0), (0, 39), (59, 39)] {
        assert_eq!(pixel_at(&pixels, 60, x, y), back, "{x},{y}");
    }
    // 範囲の bbox の外の画素は、全部元のまま。
    // & は借りる（複製しない）。
    let bbox = &line["bbox"];
    // (a, b) = (c, d) は、組を 2 つの変数に分ける。as_u64 は、非負の整数なら Some(u64)。unwrap_or(0) は、無ければ 0。
    let (left, top) = (
        bbox["x"].as_u64().unwrap_or(0),
        bbox["y"].as_u64().unwrap_or(0),
    );
    // 左 + 幅が、右の端。下の bottom も、上 + 高さ。
    let right = left + bbox["w"].as_u64().unwrap_or(0);
    let bottom = top + bbox["h"].as_u64().unwrap_or(0);
    // 0..40 は 0 から 39。_u32 は、数の型を u32 にする書き方。
    for y in 0..40_u32 {
        for x in 0..60_u32 {
            // (a..b).contains(&n) は、n が a 以上 b 未満か。x と y は u32 なので、u64 に広げて比べる。&& は「かつ」。
            let inside =
                (left..right).contains(&u64::from(x)) && (top..bottom).contains(&u64::from(y));
            // ! は否定。bbox の外だけ確かめる。
            if !inside {
                assert_eq!(pixel_at(&pixels, 60, x, y), back, "{x},{y}");
            }
        }
    }
}

#[test]
// 曲線を割った点が範囲として保存され、書いた点を全部含む（輪は書いた点を全部通る）。最初の点を最後に繰り返さない。
fn region_add_の_smooth_は書いた点を全部通る多角形を保存する() {
    let dir = Workdir::new("smooth_points");
    init_wide(&dir);
    // 書いた点の配列（RING と同じ 4 点）。f64 の組。
    let points = [(10.0, 8.0), (50.0, 10.0), (45.0, 32.0), (14.0, 30.0)];

    ran(
        &dir,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "1",
            "--smooth",
        ],
    );

    let polygon = saved_polygon(&dir);
    // 曲線を割った点は、書いた点より多い。
    assert!(polygon.len() > points.len());
    // 配列を 1 組ずつ取り出して、x と y に分ける。
    for (x, y) in points {
        // json! で [x, y] の JSON の値を作る。contains は、並びにその要素があるか。最後の文は、失敗したとき出す。{x},{y} は変数の値を埋める。
        assert!(polygon.contains(&serde_json::json!([x, y])), "{x},{y}");
    }
    // 最後の点は最初の点と違う（閉じた多角形として、最初を繰り返さない）。
    // first と last は Option<&Value>。assert_ne! は、等しくないことを確かめる。
    assert_ne!(polygon.first(), polygon.last());
    // feather は JSON の数。1.0 と比べる。
    assert_eq!(
        dir.read_json(".paint/project.json")["regions"][0]["feather"],
        1.0
    );
}

#[test]
// ログの行は、なめらかにした後の点を polygon に書き、smooth は書かない。project.json の範囲と同じ中身で、形は --smooth なしと同じ。
fn region_add_の_smooth_のログと_project_json_は_smooth_を書かず形が変わらない() {
    let dir = Workdir::new("smooth_log");
    init_wide(&dir);
    // blob_names は、保存した blob の名前の並び。あとで、増えていないか比べる。
    let blobs_before = blob_names(&dir);

    ran(
        &dir,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "0",
            "--smooth",
        ],
    );

    // log_lines は、ログの各行の JSON の並び。
    let lines = log_lines(&dir);
    // 3 行は、ヘッダ・init・region_add。
    assert_eq!(lines.len(), 3);
    // lines[2] は 3 行目（番号は 0 から）。
    assert_eq!(lines[2]["op"], "region_add");
    assert_eq!(lines[2]["seq"], 2);
    assert_eq!(lines[2]["region"]["id"], "r1");
    assert_eq!(
        lines[2]["region"]["polygon"],
        // json!(..) に変数を入れて、JSON の値にして比べる。
        serde_json::json!(saved_polygon(&dir))
    );
    // get は、JSON のオブジェクトの項目（無ければ None）。is_none は、None か。smooth の項目が無いこと。
    assert!(lines[2]["region"].get("smooth").is_none());
    // op の直下にも無い。
    assert!(lines[2].get("smooth").is_none());
    // 範囲だけを足すので、画像の blob は増えない。
    assert_eq!(blob_names(&dir), blobs_before);
    let project = dir.read_json(".paint/project.json");
    assert!(project["regions"][0].get("smooth").is_none());
    assert_eq!(project["next_region"], 2);
}

#[test]
// --smooth を付けない範囲は、書いた点そのままの多角形で、Phase 1 と同じ絵になる（四角の中だけが赤で、画素の線に合う）。
fn region_add_の_smooth_なしは書いた点そのままで_phase_1_と同じ絵になる() {
    let dir = Workdir::new("smooth_off");
    init_wide(&dir);

    ran(
        &dir,
        &[
            "region",
            "add",
            "--polygon",
            "10,8 30,8 30,28 10,28",
            "--feather",
            "0",
        ],
    );
    let pixels = fill_and_export(&dir);

    assert_eq!(
        saved_polygon(&dir),
        // json! で [[x, y], ...] の JSON を作り、as_array で並びとして取り出して、saved_polygon と同じ Vec<Value> にそろえる。
        serde_json::json!([[10.0, 8.0], [30.0, 8.0], [30.0, 28.0], [10.0, 28.0]])
            .as_array()
            .cloned()
            .unwrap_or_default()
    );
    for y in 0..40_u32 {
        for x in 0..60_u32 {
            // 四角の中（x が 10〜29、y が 8〜27）か。
            let red = (10..30).contains(&x) && (8..28).contains(&y);
            // if は式。赤か元の色を、expected に入れる。
            let expected = if red {
                [255, 0, 0, 255]
            } else {
                [50, 60, 70, 255]
            };
            assert_eq!(pixel_at(&pixels, 60, x, y), expected, "{x},{y}");
        }
    }
}

#[test]
// apply の region_add に smooth: true を書くと、コマンドの --smooth と同じ project.json・ログ・blob になる。smooth を省く・false は、--smooth なしと同じ。
fn apply_の_region_add_の_smooth_はコマンドと同じ結果になる() {
    // 4 つの作業フォルダ。by_ は smooth が true、plain_ は smooth が false か省略。
    let by_apply = Workdir::new("smooth_apply_a");
    let by_command = Workdir::new("smooth_apply_b");
    let plain_apply = Workdir::new("smooth_apply_c");
    let plain_command = Workdir::new("smooth_apply_d");
    // 借りた（&）4 つの配列を、1 つずつ取り出す。dir は &Workdir。
    for dir in [&by_apply, &by_command, &plain_apply, &plain_command] {
        init_wide(dir);
    }
    // write_ops は、ops.ndjson に文を書く補助。r##"..."## は、中に " と # を書ける文字列（"#ff0000" があるので # を 2 つ）。
    write_ops(
        &by_apply,
        r##"{"op":"region_add","region":{"id":"r1","polygon":[[10,8],[50,10],[45,32],[14,30]],"feather":0.5,"smooth":true}}
{"op":"fill","region":"r1","color":"#ff0000"}
"##,
    );
    // こちらは "# が出てこないので、r#"..."# で足りる。
    write_ops(
        &plain_apply,
        r#"{"op":"region_add","region":{"polygon":[[10,8],[50,10],[45,32],[14,30]],"feather":0.5,"smooth":false}}
{"op":"region_add","region":{"polygon":[[10,8],[50,10],[45,32],[14,30]],"feather":0.5}}
"#,
    );

    let line = ran(&by_apply, &["apply", "ops.ndjson"]);
    ran(
        &by_command,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "0.5",
            "--smooth",
        ],
    );
    ran(
        &by_command,
        &["fill", "--region", "r1", "--color", "#ff0000"],
    );
    ran(&plain_apply, &["apply", "ops.ndjson"]);
    // _ は、回数だけ使い、値は使わない印。同じ region add を 2 回足す。
    for _ in 0..2 {
        ran(
            &plain_command,
            &["region", "add", "--polygon", RING, "--feather", "0.5"],
        );
    }

    // project_snapshot は、.paint の中身（名前と byte の組の Vec）を返す補助。== で、全部同じか比べる。
    assert_eq!(project_snapshot(&by_apply), project_snapshot(&by_command));
    // steps は JSON の配列。[0] は最初の要素。
    assert_eq!(line["steps"][0]["id"], "r1");
    assert_eq!(
        project_snapshot(&plain_apply),
        project_snapshot(&plain_command)
    );
    // smooth: true と false で、保存される点の数が違う。
    assert!(saved_polygon(&by_apply).len() > saved_polygon(&plain_apply).len());
}

#[test]
// --dry-run は何も書かず、割った後の点の bbox とタイルの数を出す（書いたときと同じ）。
fn region_add_の_smooth_の_dry_run_は何も書かず本番と同じ_bbox_を出す() {
    let dry = Workdir::new("smooth_dry");
    let real = Workdir::new("smooth_real");
    init_wide(&dry);
    init_wide(&real);
    // snapshot は、フォルダの中身の記録。dry.file は、作業フォルダの中の道。あとで、変わっていないか比べる。
    let before = snapshot(&dry.file(".paint"));

    let preview = ran(
        &dry,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "2",
            "--smooth",
            "--dry-run",
        ],
    );
    let written = ran(
        &real,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "2",
            "--smooth",
        ],
    );

    assert_eq!(preview["dry_run"], true);
    assert_eq!(preview["bbox"], written["bbox"]);
    assert_eq!(preview["tiles"], written["tiles"]);
    // dry-run には region_id の項目が無い（get が None）。
    assert!(preview.get("region_id").is_none());
    assert_eq!(snapshot(&dry.file(".paint")), before);
}

#[test]
// 期待する版が違えば終了コード 4（--dry-run も）、合えば通る。何も書かない。
fn region_add_の_smooth_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("smooth_revision");
    init_wide(&dir);
    let before = snapshot(&dir.file(".paint"));

    // &[...][..] は、配列を借りて、全部の並び（&[&str]）にする。長さの違う配列を、同じ型にそろえられる。
    for extra in [
        &["--expected-revision", "9"][..],
        &["--expected-revision", "9", "--dry-run"][..],
    ] {
        // mut は、あとで足すため。vec! は Vec を作る。
        let mut args = vec![
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "0",
            "--smooth",
        ];
        // extend_from_slice は、並びの全部を末尾に足す。
        args.extend_from_slice(extra);

        // &args は、Vec を並びとして借りる。paint は、動かして結果（終了コードと出力）を返す。ran と違い、失敗しても止まらない。
        let output = dir.paint(&args);

        // code() は Option<i32>（信号で終わると None）。Some(4) と比べる。{extra:?} は、値をデバッグの形で埋める。
        assert_eq!(output.status.code(), Some(4), "{extra:?}");
        assert_eq!(snapshot(&dir.file(".paint")), before);
    }
    let ok = dir.paint(&[
        "region",
        "add",
        "--polygon",
        RING,
        "--feather",
        "0",
        "--smooth",
        "--expected-revision",
        "1",
    ]);
    assert_eq!(ok.status.code(), Some(0));
}

#[test]
// 点の数の上限（1,000 個）・3 点未満・続けて同じ点・最後が最初と同じ点・一直線・画像の外は、終了コード 2 で何も書かない。--dry-run も同じ。
fn region_add_の_smooth_の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("smooth_bad");
    init_wide(&dir);
    let before = snapshot(&dir.file(".paint"));
    // クロージャ。count 個の点を x,y の文にして、空白でつないだ文字を返す。
    let many = |count: u32| {
        (0..count)
            // {} は、後ろの引数を順に埋める。% は余りで、* と同じ強さ（左から）。x は 2 か 32、y は 3〜16。
            .map(|index| format!("{},{}", 2 + index % 2 * 30, 3 + index % 14))
            // collect::<Vec<_>>() は、並びを Vec にする（_ は型を任せる）。
            .collect::<Vec<_>>()
            // join は、文字の Vec を空白でつなぐ。
            .join(" ")
    };
    // クロージャを呼ぶ。1,000 個を超える。
    let over = many(1001);
    // 型は、(&str, &str) の組が 7 つの配列。(多角形, feather) の順。
    let cases: [(&str, &str); 7] = [
        ("10,8 50,10", "0"),
        ("10,8 50,10 50,10 45,32", "0"),
        // 最後が最初と同じ点（輪を閉じる書き方）は、続けて同じ点として断る。
        ("10,8 50,10 45,32 10,8", "0"),
        // &over は、String を &str として借りる。
        (&over, "0"),
        ("10,8 20,18 30,28", "0"),
        ("500,500 600,500 600,600 500,600", "0"),
        // feather が負。
        (RING, "-1"),
    ];

    for (polygon, feather) in cases {
        // bool の配列。本番と --dry-run の両方で確かめる。
        for dry_run in [false, true] {
            let mut args = vec![
                "region",
                "add",
                "--polygon",
                polygon,
                "--feather",
                feather,
                "--smooth",
            ];
            // args.push は、末尾に 1 つ足す。
            if dry_run {
                args.push("--dry-run");
            }

            let output = dir.paint(&args);

            assert_eq!(output.status.code(), Some(2), "{polygon} {dry_run}");
            // stdout は byte の Vec。空なら、成功の JSON は出ていない。
            assert!(output.stdout.is_empty(), "{polygon}");
            assert_eq!(
                // error_json は、標準エラーの JSON。kind が invalid_input か。
                error_json(&output)["error"]["kind"],
                "invalid_input",
                "{polygon}"
            );
        }
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 1,000 個ちょうどは通る。
    let ok = dir.paint(&[
        "region",
        "add",
        "--polygon",
        // &many(1000) は、一時の文字を借りる（この式の間だけ生きる）。
        &many(1000),
        "--feather",
        "0",
        "--smooth",
        "--dry-run",
    ]);
    assert_eq!(ok.status.code(), Some(0));
}

#[test]
// apply の region_add の smooth の誤り（true か false でない・点が足りない・続けて同じ点・最後が最初と同じ点）は、行番号つきの終了コード 2 で、何も書かない。
fn apply_の_region_add_の_smooth_の誤りは行番号つきの終了コード2で何も書かない() {
    let dir = Workdir::new("smooth_apply_bad");
    init_wide(&dir);
    let before = snapshot(&dir.file(".paint"));
    // r#"..."# は、中に " を書ける文字列。誤りの行を並べる。
    let bad = [
        r#"{"op":"region_add","region":{"polygon":[[10,8],[50,10],[45,32]],"feather":0,"smooth":"true"}}"#,
        r#"{"op":"region_add","region":{"polygon":[[10,8],[50,10],[45,32]],"feather":0,"smooth":1}}"#,
        r#"{"op":"region_add","region":{"polygon":[[10,8],[50,10]],"feather":0,"smooth":true}}"#,
        r#"{"op":"region_add","region":{"polygon":[[10,8],[50,10],[50,10],[45,32]],"feather":0,"smooth":true}}"#,
        r#"{"op":"region_add","region":{"polygon":[[10,8],[50,10],[45,32],[10,8]],"feather":0,"smooth":true}}"#,
        // smooth は region の中の項目で、op の直下には書けない。
        r#"{"op":"region_add","smooth":true,"region":{"polygon":[[10,8],[50,10],[45,32]],"feather":0}}"#,
    ];

    for text in bad {
        // 1 行目は checkpoint（正しい行）、2 行目が誤りの行。{{ と }} は { と } の 1 文字。&format! は、作った文字を借りる。
        write_ops(&dir, &format!("{{\"op\":\"checkpoint\"}}\n{text}\n"));

        let output = dir.paint(&["apply", "ops.ndjson"]);

        assert_eq!(output.status.code(), Some(2), "{text}");
        // error.line は、誤りの行番号（2 行目）。
        assert_eq!(error_json(&output)["error"]["line"], 2, "{text}");
        assert_eq!(snapshot(&dir.file(".paint")), before, "{text}");
    }
}

#[test]
// 空のフォルダで `paint apply log.ndjson --blobs <元>/.paint/blobs` を動かすと、smooth の範囲を足して塗った project.json・ログ・blob・書き出した画素が、元と同じになる。
fn 空のフォルダで_smooth_のログを再生すると元と同じになる() {
    let original = Workdir::new("smooth_replay_original");
    let empty = Workdir::new("smooth_replay_empty");
    init_wide(&original);
    ran(
        &original,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "1",
            "--smooth",
        ],
    );
    ran(
        &original,
        &["fill", "--region", "r1", "--color", "#00ffff80"],
    );
    // fs::copy は、ファイルを複製する。expect は、失敗なら panic。
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson")).expect("複製できる");
    let blobs = relative_blobs(&original);

    // replay_args は、再生の引数（4 つの文字の配列）を作る補助。
    let line = ran(&empty, &replay_args(&blobs));
    ran(&original, &["export", "out.png"]);
    ran(&empty, &["export", "out.png"]);

    assert_eq!(project_snapshot(&empty), project_snapshot(&original));
    assert_eq!(
        // read_png の組（幅・高さ・画素）を、そのまま比べる。
        read_png(&empty.file("out.png")),
        read_png(&original.file("out.png"))
    );
    assert_eq!(line["replay"], true);
    assert_eq!(line["ops"], 3);
    // json!([]) は、空の JSON の配列。
    assert_eq!(line["warnings"], serde_json::json!([]));
}

#[test]
// ログを読むときの region_add は smooth を許さない。false でも、知らない項目として終了コード 2 で止まり、何も残さない。
fn ログの_region_add_に_smooth_があると終了コード2で止まり何も残さない() {
    let original = Workdir::new("smooth_logbad_original");
    let empty = Workdir::new("smooth_logbad_empty");
    init_wide(&original);
    ran(
        &original,
        &[
            "region",
            "add",
            "--polygon",
            RING,
            "--feather",
            "1",
            "--smooth",
        ],
    );
    // read_to_string は、ファイルを文字として読む。
    let log = fs::read_to_string(original.file(".paint/log.ndjson")).expect("読める");

    for smooth in ["true", "false"] {
        // log の region の { の直後に smooth の項目を差し込んで書く。format! の {{ は { の 1 文字、{smooth} は変数の値。
        fs::write(
            empty.file("log.ndjson"),
            log.replace(
                "\"region\":{",
                &format!("\"region\":{{\"smooth\":{smooth},"),
            ),
        )
        .expect("書ける");

        let output = empty.paint(&replay_args(&relative_blobs(&original)));

        assert_eq!(output.status.code(), Some(2), "{smooth}");
        assert_eq!(error_json(&output)["error"]["line"], 3, "{smooth}");
        assert!(!empty.file(".paint").exists(), "{smooth}");
    }
}

// ここから gradient の E2E。

// 40×20 の画像に、全体を覆う範囲 r1 を足す。
// &Workdir は、テスト用の作業フォルダを借りる。
fn init_with_whole(dir: &Workdir) {
    // 40×20 の画像を init する（init_back は上の補助の関数）。
    init_back(dir);
    // ran は、成功するはずのコマンドを動かす補助。&[...] は、引数の配列を借りて渡す。--feather 0 は、ぼかし無し。
    ran(
        dir,
        &["region", "add", "--polygon", WHOLE, "--feather", "0"],
    );
}

// 40×20 の画像に、ぼかし付きの範囲 r1 を足す。
fn init_with_box(dir: &Workdir) {
    init_back(dir);
    // 引数が短いので、1 行に収まる（cargo fmt の整え方）。--feather 1 は、ぼかしの σ が 1。
    ran(dir, &["region", "add", "--polygon", BOX, "--feather", "1"]);
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。fill と同じ項目に、色・形・始まり・終わりを足す。shape を省くと linear。
// #[test] は、テストの関数の印。名前は日本語（決まり）。
fn gradient_は範囲を塗って_json_を1行だけ出す() {
    // Workdir::new は、空の一時フォルダを作る（Drop で片付ける）。label は、フォルダの名前に入る。
    let dir = Workdir::new("gradient_ok");
    init_with_whole(&dir);

    // dir.paint は、本物の paint をこのフォルダで動かして、終了コードと出力を集める。&RED_TO_BLUE は、配列を借りて渡す。
    let output = dir.paint(&RED_TO_BLUE);

    // status.code() は Option<i32>。Some(0) は終了コード 0（成功）。
    assert_eq!(output.status.code(), Some(0));
    // 標準エラーは空。
    assert!(output.stderr.is_empty());
    // from_utf8_lossy は、バイト列を文字にする。lines().count() は行の数。1 行だけ。
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    // stdout_json は、標準出力の 1 行を JSON の値（Value）にする補助。
    let line = stdout_json(&output);
    // line["名前"] は、JSON の項目を取り出す（無ければ null）。文字や真偽値と、そのまま == で比べられる。
    assert_eq!(line["command"], "gradient");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["region_id"], "r1");
    // 配列は、serde_json::json! で期待する値を書いて比べる。色は #rrggbbaa の小文字 8 桁で出る。
    assert_eq!(
        line["colors"],
        serde_json::json!(["#ff0000ff", "#0000ffff"])
    );
    // shape を省いたので linear。
    assert_eq!(line["shape"], "linear");
    // 座標は小数で出る（10 は 10.0）。
    assert_eq!(line["start"], serde_json::json!([0.5, 10.0]));
    assert_eq!(line["end"], serde_json::json!([39.5, 10.0]));
    // init が 1、region add が 2、gradient で 3。
    assert_eq!(line["project_revision"], 3);
    // 全体を覆う範囲（ぼかし無し）の bbox は、画像の全体。
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 0, "y": 0, "w": 40, "h": 20})
    );
    assert_eq!(line["tiles"], 1);
    // as_str() は、文字なら Some(&str)。map(str::len) で長さにして、64 文字（BLAKE3 の 16 進）と比べる。
    assert_eq!(line["blob"].as_str().map(str::len), Some(64));
}

#[test]
// 新しい画像は新しい blob に書かれ、元の blob は残る。ログには gradient の行（範囲・色・形・始まり・終わり・結果の blob）が増え、範囲は変わらない。
fn gradient_は新しい_blob_とログと_project_json_を書く() {
    let dir = Workdir::new("gradient_files");
    init_with_whole(&dir);
    // read_json は、フォルダの中のファイルを JSON として読む補助。塗る前の project.json と blob の名前を控える。
    let before = dir.read_json(".paint/project.json");
    let blobs_before = blob_names(&dir);

    // 引数の配列をその場で書く。3 色、radial。--end の -4.5 のように - で始まる値も、値として受け取る。
    let output = dir.paint(&[
        "gradient",
        "--region",
        "r1",
        "--colors",
        "#ff0000 #00ff0080 #0000ff",
        "--start",
        "2,3",
        "--end",
        "20,-4.5",
        "--shape",
        "radial",
    ]);

    assert_eq!(output.status.code(), Some(0));
    // blob_name は、標準出力の JSON から、blob の名前（String）を取り出す補助。
    let blob = blob_name(&output);
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 3);
    assert_eq!(project["last_seq"], 3);
    // blob.as_str() は、String を &str として借りる。JSON の文字と比べるため。
    assert_eq!(project["image"]["blob"], blob.as_str());
    // assert_ne! は、等しくないことを確かめる（画像の blob は新しくなる）。
    assert_ne!(project["image"]["blob"], before["image"]["blob"]);
    // 範囲の一覧は変わらない。
    assert_eq!(project["regions"], before["regions"]);
    let blobs_after = blob_names(&dir);
    // blob は 1 つ増える。元の blob は消えずに残る（all(|name| 条件) は、全部が条件を満たすか）。
    assert_eq!(blobs_after.len(), blobs_before.len() + 1);
    assert!(blobs_before.iter().all(|name| blobs_after.contains(name)));
    // log_lines は、ログを 1 行ずつ JSON にして、配列で返す補助。
    let lines = log_lines(&dir);
    // ログは、ヘッダ・init・region_add・gradient の 4 行。
    assert_eq!(lines.len(), 4);
    // lines[3] は 4 行目（番号は 0 から）。gradient の行。
    assert_eq!(lines[3]["type"], "op");
    assert_eq!(lines[3]["seq"], 3);
    assert_eq!(lines[3]["op"], "gradient");
    assert_eq!(lines[3]["region"], "r1");
    assert_eq!(
        lines[3]["colors"],
        serde_json::json!(["#ff0000ff", "#00ff0080", "#0000ffff"])
    );
    assert_eq!(lines[3]["shape"], "radial");
    assert_eq!(lines[3]["start"], serde_json::json!([2.0, 3.0]));
    assert_eq!(lines[3]["end"], serde_json::json!([20.0, -4.5]));
    // ログの image は、project.json の image と同じ。
    assert_eq!(lines[3]["image"], project["image"]);
}

#[test]
// 両端の画素の中心では、指定した色がそのまま出る。3 色のとき、真ん中の色の位置の画素は、その色そのもの。間は混ざる。
fn gradient_の両端の色は指定どおりで_間の色は混ざる() {
    let dir = Workdir::new("gradient_ends");
    init_with_whole(&dir);

    // 戻り値（JSON）は使わない。ran は、失敗したらテストを落とす。
    ran(&dir, &RED_TO_BLUE);
    // exported_pixels は、export して、書き出された PNG の画素（R・G・B・A の並び）を返す補助。
    let pixels = exported_pixels(&dir);

    // 0..20 は 0 から 19 までの範囲（終わりを含まない）。全部の行の両端を見る。
    for y in 0..20 {
        // pixel_at(画素の並び, 幅, x, y) は、画素 (x, y) の 4 バイトを借りる。配列 [u8; 4] と比べられる。
        assert_eq!(pixel_at(&pixels, 40, 0, y), [255, 0, 0, 255], "左端 {y}");
        assert_eq!(pixel_at(&pixels, 40, 39, y), [0, 0, 255, 255], "右端 {y}");
    }
    let middle = pixel_at(&pixels, 40, 20, 10);
    // assert!(条件, 文) は、条件が false なら落ちる。&& は「かつ」。赤と青の値が、0 と 255 の間にある（混ざっている）。{middle:?} は、デバッグの形で埋める。
    assert!(middle[0] > 0 && middle[0] < 255, "{middle:?}");
    assert!(middle[2] > 0 && middle[2] < 255, "{middle:?}");

    // 3 色。x = 19 の画素の中心（19.5）が、0.5 から 38.5 の真ん中に当たる。
    let three = Workdir::new("gradient_three");
    init_with_whole(&three);
    ran(
        &three,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #00ff00 #0000ff",
            "--start",
            "0.5,0",
            "--end",
            "38.5,0",
        ],
    );
    // 同じ名前 pixels を、let で作り直す（前の pixels は、これ以降は使わない）。
    let pixels = exported_pixels(&three);
    assert_eq!(pixel_at(&pixels, 40, 0, 7), [255, 0, 0, 255]);
    assert_eq!(pixel_at(&pixels, 40, 19, 7), [0, 255, 0, 255]);
    assert_eq!(pixel_at(&pixels, 40, 38, 7), [0, 0, 255, 255]);
    // end の先は、最後の色のまま。
    assert_eq!(pixel_at(&pixels, 40, 39, 7), [0, 0, 255, 255]);
}

#[test]
// 色の位置は start → end の向きで決まる。縦の向きなら、同じ行は同じ色になる。start の手前は最初の色。
fn gradient_の_linear_は向きに沿って変わり手前と先は端の色() {
    let dir = Workdir::new("gradient_linear");
    init_with_whole(&dir);

    // 縦の向き（y = 5 から y = 15）に、赤から青へ。
    ran(
        &dir,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "0,5",
            "--end",
            "0,15",
        ],
    );
    let pixels = exported_pixels(&dir);

    // 配列を 1 つずつ取り出す。左端・途中・右端の 3 つの列を見る。
    for x in [0, 17, 39] {
        // start（y = 5）の手前の行は最初の色、end（y = 15）の先の行は最後の色。
        assert_eq!(pixel_at(&pixels, 40, x, 3), [255, 0, 0, 255], "手前 {x}");
        assert_eq!(pixel_at(&pixels, 40, x, 17), [0, 0, 255, 255], "先 {x}");
        // 同じ行は、どの列でも同じ色（x の値で色が変わらない）。
        assert_eq!(pixel_at(&pixels, 40, x, 10), pixel_at(&pixels, 40, 0, 10));
    }
    // 真ん中の行は、どちらの端の色でもない（混ざっている）。
    assert_ne!(pixel_at(&pixels, 40, 0, 10), [255, 0, 0, 255]);
    assert_ne!(pixel_at(&pixels, 40, 0, 10), [0, 0, 255, 255]);
}

#[test]
// radial は start を中心、end までの距離を半径とする円。中心の画素は最初の色、半径の外は最後の色、同じ距離の画素は同じ色。
fn gradient_の_radial_は中心から半径までで変わり外は最後の色() {
    let dir = Workdir::new("gradient_radial");
    init_with_whole(&dir);

    // ran が返す JSON の値を、line で受け取る（shape の確かめに使う）。
    let line = ran(
        &dir,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "19.5,9.5",
            "--end",
            "29.5,9.5",
            "--shape",
            "radial",
        ],
    );
    let pixels = exported_pixels(&dir);

    assert_eq!(line["shape"], "radial");
    // 中心の画素の中心が start。
    assert_eq!(pixel_at(&pixels, 40, 19, 9), [255, 0, 0, 255]);
    // 半径 10 の外（四隅）は最後の色。
    // 組の配列を、(x, y) の 2 つの変数に分けて 1 つずつ取り出す。
    for (x, y) in [(0, 0), (39, 0), (0, 19), (39, 19), (29, 9)] {
        assert_eq!(pixel_at(&pixels, 40, x, y), [0, 0, 255, 255], "({x}, {y})");
    }
    // 中心から同じ距離（5）の 4 つの画素は、同じ色で、中心とも外とも違う。
    // ring は、その 1 つ目（右）の画素。残りの 3 つ（左・上・下）を、これと比べる。
    let ring = pixel_at(&pixels, 40, 24, 9);
    for (x, y) in [(14, 9), (19, 4), (19, 14)] {
        assert_eq!(pixel_at(&pixels, 40, x, y), ring, "({x}, {y})");
    }
    assert_ne!(ring, [255, 0, 0, 255]);
    assert_ne!(ring, [0, 0, 255, 255]);
}

#[test]
// 色が全部同じなら、どの形でも、ぼかし付きの範囲でも、半透明でも、fill と同じ blob（バイトまで同じ絵）になる。
fn gradient_は全部同じ色なら_fill_と同じ絵になる() {
    // 組の配列を (shape, color) に分けて 1 つずつ取り出す。形と色（不透明・半透明・透明）の組み合わせを試す。
    for (shape, color) in [
        ("linear", "#10c85a"),
        ("radial", "#10c85a"),
        ("linear", "#10c85a80"),
        ("radial", "#10c85a80"),
        ("linear", "#10c85a00"),
    ] {
        // フォルダの名前が組ごとに重ならないよう、format! で形と色を入れる。&format!(...) は、作った文字を借りて渡す。
        let by_gradient = Workdir::new(&format!("gradient_same_g_{shape}_{color}"));
        let by_fill = Workdir::new(&format!("gradient_same_f_{shape}_{color}"));
        init_with_box(&by_gradient);
        init_with_box(&by_fill);
        // 同じ色を 3 つ、空白でつなぐ。
        let colors = format!("{color} {color} {color}");

        // 引数の配列に、変数（&colors、shape）も入れる。&colors は String を &str として借りる。
        let painted = by_gradient.paint(&[
            "gradient", "--region", "r1", "--colors", &colors, "--start", "11,7", "--end", "28,13",
            "--shape", shape,
        ]);
        // 同じ色を fill で塗る。
        let filled = by_fill.paint(&["fill", "--region", "r1", "--color", color]);

        // 落ちたとき、どの組か分かるように、文に shape と color を埋める。
        assert_eq!(painted.status.code(), Some(0), "{shape} {color}");
        assert_eq!(filled.status.code(), Some(0), "{shape} {color}");
        // blob の名前は画素の BLAKE3 なので、同じなら絵がバイトまで同じ。
        assert_eq!(blob_name(&painted), blob_name(&filled), "{shape} {color}");
        // 書き出した画素も同じ。
        assert_eq!(
            exported_pixels(&by_gradient),
            exported_pixels(&by_fill),
            "{shape} {color}"
        );
    }
}

#[test]
// 範囲の bbox（ぼかしを含む）の外の画素は、8bit で 1 つも変わらない。中では変わる。start と end が画像の外でも塗れる。
fn gradient_の範囲の外は変わらない() {
    let dir = Workdir::new("gradient_outside");
    init_with_box(&dir);
    // 塗る前の画素を控える。
    let before = exported_pixels(&dir);

    // start と end が画像の外（負の数や、画像より大きい数）でも塗れる。
    let line = ran(
        &dir,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #00ff0080 #0000ff",
            "--start",
            "-50,-50",
            "--end",
            "60,30",
        ],
    );

    // &line["bbox"] は、bbox の JSON を借りる。
    let bbox = &line["bbox"];
    // 組で 2 つの変数を同時に作る。as_u64() は、JSON の数を Option<u64> にする。unwrap_or(0) は、None なら 0。
    let (x0, y0) = (
        bbox["x"].as_u64().unwrap_or(0),
        bbox["y"].as_u64().unwrap_or(0),
    );
    // 右端と下端は、始まりに幅と高さを足す。
    let (x1, y1) = (
        x0 + bbox["w"].as_u64().unwrap_or(0),
        y0 + bbox["h"].as_u64().unwrap_or(0),
    );
    // ぼかしの半径は 3 なので、範囲（10〜30, 5〜15）の外へ 3 画素広がる。
    // 4 つの値の組どうしを比べる。
    assert_eq!((x0, y0, x1, y1), (7, 2, 33, 18));
    let after = exported_pixels(&dir);
    // 変わった画素の数を数える。型は、あとの += 1 と比べる数から決まる。
    let mut changed = 0;
    // 0..20_u32 の _u32 は、数の型を決める書き方（説明済み）。二重の for で、全部の画素を見る。
    for y in 0..20_u32 {
        for x in 0..40_u32 {
            // (x0..x1) は範囲（終わりを含まない）。contains(&値) は、範囲に入るか。u64::from(x) は、u32 を u64 に広げる（失敗しない変換）。横も縦も入っていれば、bbox の中。
            let inside = (x0..x1).contains(&u64::from(x)) && (y0..y1).contains(&u64::from(y));
            // bbox の外は、塗る前と 1 つも変わらない。
            if !inside {
                assert_eq!(
                    pixel_at(&after, 40, x, y),
                    pixel_at(&before, 40, x, y),
                    "({x}, {y})"
                );
            // bbox の中で、画素が変わったものを数える。
            } else if pixel_at(&after, 40, x, y) != pixel_at(&before, 40, x, y) {
                changed += 1;
            }
        }
    }
    // 中では、たくさん変わっている（何も塗れていないテストにならないため）。
    assert!(changed > 100, "{changed}");
}

#[test]
// 半透明の色は、下の絵と混ざる。透明な色（アルファ 0）の端へ薄れても、間に別の色は出ない（赤から透明な赤へ、で、緑や青が出ない）。
fn gradient_の半透明の色は下の絵と混ざり透明へ薄れても別の色が出ない() {
    let dir = Workdir::new("gradient_alpha");
    init_with_whole(&dir);

    // 赤から、アルファ 0 の赤へ（#ff000000 の最後の 00 が透明度 0）。
    ran(
        &dir,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #ff000000",
            "--start",
            "0.5,0",
            "--end",
            "39.5,0",
        ],
    );
    let pixels = exported_pixels(&dir);

    // 左端は赤、右端は下の絵のまま。
    assert_eq!(pixel_at(&pixels, 40, 0, 5), [255, 0, 0, 255]);
    assert_eq!(pixel_at(&pixels, 40, 39, 5), [50, 60, 70, 255]);
    // 間は、下の絵の色と赤の間（緑と青は、下の絵の値 60・70 以下に収まる）。
    // 1..39 は 1 から 38 までの範囲。両端の列は、上で確かめた。
    for x in 1..39 {
        let pixel = pixel_at(&pixels, 40, x, 5);
        // 赤の値は 50 以上、緑は 60 以下、青は 70 以下。別の色（緑や青の混じり）が出ていない。
        assert!(
            pixel[0] >= 50 && pixel[1] <= 60 && pixel[2] <= 70,
            "{x}: {pixel:?}"
        );
    }
}

#[test]
// --dry-run は何も書かず、command・dry_run・bbox・tiles だけを出す。本番と同じ bbox。
fn gradient_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("gradient_dry");
    init_with_box(&dir);
    // snapshot は、フォルダの中身を (相対パス, 中身) の一覧にする補助。前後で比べるために控える。
    let before = snapshot(&dir.file(".paint"));

    // [&RED_TO_BLUE[..], &["--dry-run"]].concat() は、2 つの並びをつなげて 1 つの Vec にする。[..] は、配列の全部を並び（&[&str]）として借りる。
    let output = dir.paint(&[&RED_TO_BLUE[..], &["--dry-run"]].concat());

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "gradient");
    assert_eq!(line["dry_run"], true);
    // 範囲（10〜30, 5〜15）にぼかしの半径 3 を足した bbox。
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 7, "y": 2, "w": 26, "h": 16})
    );
    assert_eq!(line["tiles"], 1);
    // get("名前") は、無ければ None。is_none() で、項目が無いことを確かめる。
    assert!(line.get("blob").is_none());
    assert!(line.get("project_revision").is_none());
    // .paint の中身は、何も変わっていない。
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 本番を動かして、同じ bbox とタイルの数になることを確かめる。
    let written = ran(&dir, &RED_TO_BLUE);
    assert_eq!(written["bbox"], line["bbox"]);
    assert_eq!(written["tiles"], line["tiles"]);
}

#[test]
// 期待する版が違えば終了コード 4（conflict）で何も書かない。dry-run でも同じ。合えば通る（init が 1、region add が 2）。
fn gradient_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("gradient_revision");
    init_with_whole(&dir);
    let before = snapshot(&dir.file(".paint"));

    // 足す引数の並びを 2 つ（本番と --dry-run）。[..] で、長さの違う配列を同じ &[&str] にそろえる。
    for extra in [
        &["--expected-revision", "9"][..],
        &["--expected-revision", "9", "--dry-run"][..],
    ] {
        // RED_TO_BLUE に extra をつなげた引数で動かす。
        let output = dir.paint(&[&RED_TO_BLUE[..], extra].concat());

        // 版が違うので、終了コード 4。{extra:?} は、落ちたとき引数をデバッグの形で出す。
        assert_eq!(output.status.code(), Some(4), "{extra:?}");
        // 何も標準出力に出さない。
        assert!(output.stdout.is_empty());
        // error_json は、標準エラーの JSON。error.kind が conflict。
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    }
    // 何も書かれていない。
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 版が合う（2）なら通る。
    let output = dir.paint(&[&RED_TO_BLUE[..], &["--expected-revision", "2"]].concat());
    assert_eq!(output.status.code(), Some(0));
}

#[test]
// 引数の誤り・色の数・start と end・無い範囲・違う版は、決まった終了コードで何も書かない。本番と --dry-run の両方。
fn gradient_の誤りは終了コードで断り何も書かない() {
    let dir = Workdir::new("gradient_bad_args");
    init_with_whole(&dir);
    let before = snapshot(&dir.file(".paint"));

    // 表の組を (引数, kind) に分けて 1 つずつ取り出す（説明済み）。
    for (args, kind) in BAD_GRADIENT_ARGS {
        // kind から期待する終了コードを決める。文字の値で match し、_ は「それ以外の全部」。usage と invalid_input は 2。
        let code = match kind {
            "not_found" => 3,
            "conflict" => 4,
            _ => 2,
        };
        // [&[][..], &["--dry-run"][..]] は、足さない場合と、--dry-run を足す場合。
        for extra in [&[][..], &["--dry-run"][..]] {
            let output = dir.paint(&[args, extra].concat());

            assert_eq!(output.status.code(), Some(code), "{args:?} {extra:?}");
            assert!(output.stdout.is_empty(), "{args:?} {extra:?}");
            assert_eq!(
                error_json(&output)["error"]["kind"],
                kind,
                "{args:?} {extra:?}"
            );
        }
    }
    // 全部の誤りを試したあとも、何も書かれていない。
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 色は 2 色から 16 色まで塗れる。
fn gradient_の色の数は2色から16色まで() {
    let dir = Workdir::new("gradient_count");
    init_with_whole(&dir);
    // ["#ff0000"; 16] は、同じ文字を 16 個並べた配列。join(" ") は、空白でつないで 1 つの String にする。
    let sixteen = ["#ff0000"; 16].join(" ");

    // 境目の 2 色と 16 色を試す。sixteen.as_str() は、String を &str として借りる（配列の中の型をそろえるため）。
    for colors in ["#ff0000 #0000ff", sixteen.as_str()] {
        let output = dir.paint(&[
            "gradient", "--region", "r1", "--colors", colors, "--start", "0,0", "--end", "40,0",
        ]);

        assert_eq!(output.status.code(), Some(0), "{colors}");
    }
}

#[test]
// .paint が無いと終了コード 3、blob が壊れていると 5、ロック中は 4。どれも何も書かない。
fn gradient_は_paint_が無い_blob_が壊れた_ロック中を断り何も書かない() {
    // init していないフォルダ。.paint が無いので 3。
    let missing = Workdir::new("gradient_missing");
    assert_eq!(missing.paint(&RED_TO_BLUE).status.code(), Some(3));

    let broken = Workdir::new("gradient_corrupt");
    init_with_whole(&broken);
    // remove(0) は、並びの 1 つ目を取り出して（並びからは消して）返す。blob の名前。
    let name = blob_names(&broken).remove(0);
    // join は、フォルダの道に名前をつないで、ファイルの道にする。
    let path = broken.file(".paint/blobs").join(&name);
    // fs::read は、ファイルをバイト列として読む。expect は、失敗したらテストを落とす。
    let mut bytes = fs::read(&path).expect("読める");
    // ^= 1 は、1 つ目のバイトの最下位のビットを反転する（1 バイトだけ壊す）。
    bytes[0] ^= 1;
    fs::write(&path, bytes).expect("書ける");
    let before = snapshot(&broken.file(".paint"));
    // blob の中身が名前（ハッシュ）と合わないので 5。
    let output = broken.paint(&RED_TO_BLUE);
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(snapshot(&broken.file(".paint")), before);

    let locked = Workdir::new("gradient_locked");
    init_with_whole(&locked);
    // lock ファイルを開いて、排他ロックを取ったままにする（lock 変数が生きている間、持ち続ける）。
    let lock = fs::File::open(locked.file(".paint/lock")).expect("開ける");
    lock.lock().expect("ロックを取れる");
    // 書く側が排他ロックを取れないので 4。
    assert_eq!(locked.paint(&RED_TO_BLUE).status.code(), Some(4));
}

#[test]
// apply の gradient の行は、コマンドを 1 つずつ動かしたのと同じ project.json・ログ・blob を作る。shape を省くと linear。
fn apply_の_gradient_はコマンドを順に動かしたのと同じ結果になる() {
    // together はまとめて apply、one_by_one はコマンドを 1 つずつ。
    let together = Workdir::new("gradient_apply_a");
    let one_by_one = Workdir::new("gradient_apply_b");
    init_back(&together);
    init_back(&one_by_one);
    // write_ops は、ops.ndjson を書く補助。r##"..."## は、中の " や # をそのまま書ける文字列（説明済み）。1 行 1 操作。2 つ目の gradient は shape を省いている（linear）。
    write_ops(
        &together,
        r##"{"op":"region_add","region":{"polygon":[[10,5],[30,5],[30,15],[10,15]],"feather":1}}
{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff80"],"start":[10,5],"end":[30,15]}
{"op":"gradient","region":"r1","colors":["#00ff00","#ff00ff","#ffff00"],"shape":"radial","start":[20,10],"end":[30,10]}
"##,
    );

    // apply の結果の JSON を line で受け取る。
    let line = ran(&together, &["apply", "ops.ndjson"]);
    // 同じことを、コマンドを 1 つずつ動かして行う。
    ran(
        &one_by_one,
        &["region", "add", "--polygon", BOX, "--feather", "1"],
    );
    ran(
        &one_by_one,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff80",
            "--start",
            "10,5",
            "--end",
            "30,15",
        ],
    );
    ran(
        &one_by_one,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#00ff00 #ff00ff #ffff00",
            "--start",
            "20,10",
            "--end",
            "30,10",
            "--shape",
            "radial",
        ],
    );

    // project_snapshot は、.paint の中身（views と lock を除く）の一覧。バイトまで同じ。
    assert_eq!(project_snapshot(&together), project_snapshot(&one_by_one));
    // 操作は 3 つ。版は init の 1 から、3 つ分進んで 4。
    assert_eq!(line["ops"], 3);
    assert_eq!(line["project_revision"], 4);
    // steps[2] は 3 つ目の操作。その行番号は 3（行は 1 から数える）。
    assert_eq!(line["steps"][2]["line"], 3);
}

#[test]
// apply の --dry-run は何も書かず、gradient の範囲（bbox）を出す。
fn apply_の_gradient_の_dry_run_は何も書かず塗る範囲を出す() {
    let dir = Workdir::new("gradient_apply_dry");
    init_with_box(&dir);
    // 範囲 r1 に、gradient を 1 行だけ書く。
    write_ops(
        &dir,
        r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[40,0]}
"##,
    );
    let before = snapshot(&dir.file(".paint"));

    let line = ran(&dir, &["apply", "ops.ndjson", "--dry-run"]);

    // apply の --dry-run の JSON は dry_run が true で、範囲の bbox を出す。
    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 7, "y": 2, "w": 26, "h": 16})
    );
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// apply の gradient の行の誤りは、行番号つきで、引数の誤りなら終了コード 2、無い範囲なら 3 で、何も書かない。
fn apply_の_gradient_の誤りは行番号つきの終了コードで何も書かない() {
    let dir = Workdir::new("gradient_apply_bad");
    init_with_whole(&dir);
    let before = snapshot(&dir.file(".paint"));
    // (行の JSON, 期待する終了コード) の組の配列。r##"..."## は、中の " や # をそのまま書ける文字列。
    let bad = [
        // 色が 1 色。
        (
            r##"{"op":"gradient","region":"r1","colors":["#ff0000"],"start":[0,0],"end":[1,0]}"##,
            2,
        ),
        // 色が 17 色。
        (
            r##"{"op":"gradient","region":"r1","colors":["#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000","#000000"],"start":[0,0],"end":[1,0]}"##,
            2,
        ),
        // 色の書き方が違う。
        (
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","blue"],"start":[0,0],"end":[1,0]}"##,
            2,
        ),
        // start と end が同じ。
        (
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[3,3],"end":[3,3]}"##,
            2,
        ),
        // shape が知らない名前。
        (
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0],"shape":"conic"}"##,
            2,
        ),
        // start が無い。
        (
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"end":[1,0]}"##,
            2,
        ),
        // 知らない項目。
        (
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0],"feather":1}"##,
            2,
        ),
        // 無い範囲。
        (
            r##"{"op":"gradient","region":"r9","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0]}"##,
            3,
        ),
    ];

    // 組を (text, code) に分けて 1 つずつ取り出す。
    for (text, code) in bad {
        // 1 行目は正しい checkpoint、2 行目に誤りの行を置く。{{ と }} は { と } の文字そのもの、\" は文字列の中の "、\n は改行。
        write_ops(&dir, &format!("{{\"op\":\"checkpoint\"}}\n{text}\n"));

        let output = dir.paint(&["apply", "ops.ndjson"]);

        // 終了コードと、誤りの行番号（2 行目）。何も書かれていない。
        assert_eq!(output.status.code(), Some(code), "{text}");
        assert_eq!(error_json(&output)["error"]["line"], 2, "{text}");
        assert_eq!(snapshot(&dir.file(".paint")), before, "{text}");
    }
}

#[test]
// 空のフォルダで `paint apply log.ndjson --blobs <元>/.paint/blobs` を動かすと、project.json・ログ・blob・書き出した画素が、元と同じになる。
fn 空のフォルダで_gradient_のログを再生すると元と同じになる() {
    // original で gradient を 2 回塗り、そのログを empty（空のフォルダ）で再生する。
    let original = Workdir::new("gradient_replay_original");
    let empty = Workdir::new("gradient_replay_empty");
    init_with_box(&original);
    // 1 回目は linear（shape を省く）の 3 色。
    ran(
        &original,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #00ff0080 #0000ff",
            "--start",
            "8,4",
            "--end",
            "31,16",
        ],
    );
    // 2 回目は radial。#00000000 は、透明な黒。
    ran(
        &original,
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ffffff #00000000",
            "--start",
            "19.5,9.5",
            "--end",
            "25,9.5",
            "--shape",
            "radial",
        ],
    );
    // fs::copy は、ファイルを複製する。元のログを、空のフォルダに置く。
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson")).expect("複製できる");
    // relative_blobs は、空のフォルダから元の blobs への相対パス。replay_args は、apply log.ndjson --blobs <道> の引数。
    let blobs = relative_blobs(&original);

    let line = ran(&empty, &replay_args(&blobs));
    // 両方を書き出して、PNG（幅・高さ・画素の組）を比べる。
    ran(&original, &["export", "out.png"]);
    ran(&empty, &["export", "out.png"]);

    // .paint の中身も、書き出した絵も、元と同じ。
    assert_eq!(project_snapshot(&empty), project_snapshot(&original));
    assert_eq!(
        read_png(&empty.file("out.png")),
        read_png(&original.file("out.png"))
    );
    assert_eq!(line["replay"], true);
    // 操作は、init・region_add・gradient 2 つの 4 つ。
    assert_eq!(line["ops"], 4);
    // 警告は 1 つも無い（空の配列）。
    assert_eq!(line["warnings"], serde_json::json!([]));
}

#[test]
// 旧版の paint が知らない op は、終了コード 2 で止まる（既存の仕組み）。gradient の行を知らない版の代わりに、知らない名前の行で確かめる。
fn 知らない_op_に変えた_gradient_のログの行は終了コード2で止まり何も残さない() {
    let original = Workdir::new("gradient_unknown_original");
    let empty = Workdir::new("gradient_unknown_empty");
    init_with_whole(&original);
    ran(&original, &RED_TO_BLUE);
    // fs::read_to_string は、ファイルを文字として読む。
    let log = fs::read_to_string(original.file(".paint/log.ndjson")).expect("読める");
    // replace(a, b) は、文字の中の a を b に替えた新しい文字を返す。\" は文字列の中の "。gradient の行の op の名前だけを、知らない名前に替える。
    fs::write(
        empty.file("log.ndjson"),
        log.replace("\"op\":\"gradient\"", "\"op\":\"brush\""),
    )
    .expect("書ける");

    let output = empty.paint(&replay_args(&relative_blobs(&original)));

    // 知らない op は、終了コード 2。ログの 4 行目（ヘッダ・init・region_add・その行）で止まる。
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["line"], 4);
    // 失敗したら何も残さない（.paint ができない）。exists() は、ファイルやフォルダがあるか。
    assert!(!empty.file(".paint").exists());
}

// ここから clone の E2E。

// 40×30 の画像に、範囲 r1（x 10〜20・y 8〜16）と、正方形の範囲 r2（x 10〜18・y 8〜16。中心は (14, 12)）を足す。戻り値は、init したときの画素。
// dir: &Workdir は、一時フォルダを借りる。feather は文字（paint の引数にそのまま使う）。戻り値の Vec<u8> は、画素のバイト列。
fn init_with_clone_regions(dir: &Workdir, feather: &str) -> Vec<u8> {
    // init_opaque_with_region は、init と範囲 r1 の追加までする補助（説明済み）。戻り値は、init したときの画素。
    let before = init_opaque_with_region(dir, feather);
    // ran は、paint を動かして、成功なら標準出力の JSON を返す補助（説明済み）。ここでは戻り値を使わない。
    ran(
        dir,
        &[
            "region",
            "add",
            "--polygon",
            "10,8 18,8 18,16 10,16",
            "--feather",
            feather,
        ],
    );
    // 最後の式なので、; なしで返す。
    before
}

// 窓の中の画素 (x, y) が、元の絵の (from_x, from_y) の画素と同じかを、全部の画素で確かめる。窓の外は、元のまま。
// テストの補助。窓の中の画素が、from が返す元の位置の画素と同じで、窓の外は変わらないことを確かめる。
fn assert_window_copied(
    // &[u8] は、バイト列を借りた並び（スライス）。
    before: &[u8],
    after: &[u8],
    // 4 つの数の組。窓の (左, 上, 右, 下)。右と下は含まない。
    window: (u32, u32, u32, u32),
    // impl Fn(A, B) -> C は、「A と B を受け取って C を返す関数やクロージャ」なら何でも受け取る型（説明済み）。窓の画素 (x, y) に入る、元の画素の位置を返す。
    from: impl Fn(u32, u32) -> (u32, u32),
) {
    // 0..30_u32 は 0 から 29 までの範囲（終わりを含まない）。_u32 は、数の型の指定。画像の高さ 30。
    for y in 0..30_u32 {
        // 幅 40。
        for x in 0..40_u32 {
            // window.0 は組の 1 つ目。(a..b).contains(&x) は、x が a 以上 b 未満か（説明済み）。&& は「かつ」。窓の中か。
            let inside = (window.0..window.2).contains(&x) && (window.1..window.3).contains(&y);
            // if は値を返す式。窓の中なら from(x, y)、外なら (x, y) 自身。返った組を 2 つの変数に分ける。
            let (from_x, from_y) = if inside { from(x, y) } else { (x, y) };

            // pixel_at(画素の並び, 幅, x, y) は、画素 (x, y) の 4 バイトを借りる（説明済み）。after の (x, y) が、before の (from_x, from_y) と同じか。
            assert_eq!(
                pixel_at(after, 40, x, y),
                pixel_at(before, 40, from_x, from_y),
                // 失敗したとき出す文。{x} と {y} は、変数の値を埋める。
                "({x}, {y})"
            );
        }
    }
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。fill と同じ項目に、元・先・回転・反転を足す。rotate と flip を省くと、0 と none。
// clone が成功したとき、JSON が 1 行だけ出て、項目の値が合うか。
fn clone_は範囲を写して_json_を1行だけ出す() {
    // Workdir::new は、空の一時フォルダを作る（名前はテストごとに変える）。
    let dir = Workdir::new("clone_ok");
    // init と範囲 r1 の追加。ぼかしは "0"。戻り値（画素）は使わない。
    init_opaque_with_region(&dir, "0");

    // dir.paint(引数) は、そのフォルダで本物の paint を動かして、結果（終了コードと出力）を返す。&CLONE_SHIFT は、配列を借りて渡す。
    let output = dir.paint(&CLONE_SHIFT);

    // status.code() は終了コード（Option<i32>）。0 は成功。
    assert_eq!(output.status.code(), Some(0));
    // 標準エラーには何も出ない。assert!(条件) は、条件が false なら落ちる。
    assert!(output.stderr.is_empty());
    // from_utf8_lossy は、バイト列を文字にする。lines().count() は、行の数。出力は 1 行だけ。
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    // stdout_json は、標準出力の 1 行を JSON の値（Value）にする補助（説明済み）。
    let line = stdout_json(&output);
    // line["名前"] は、JSON のオブジェクトの項目を取り出す。文字と比べられる。
    assert_eq!(line["command"], "clone");
    assert_eq!(line["dry_run"], false);
    assert_eq!(line["region_id"], "r1");
    // serde_json::json! は、期待する JSON を、書いたとおりに作る。
    assert_eq!(line["source"], serde_json::json!([12.0, 9.0]));
    assert_eq!(line["dest"], serde_json::json!([10.0, 8.0]));
    // JSON の数と、小数の 0.0 を比べる。省いたので 0。
    assert_eq!(line["rotate"], 0.0);
    assert_eq!(line["flip"], "none");
    // init が 1、region add が 2、clone で 3。
    assert_eq!(line["project_revision"], 3);
    // bbox は { x, y, w, h } の JSON。範囲 r1 の窓（x 10〜20・y 8〜16）。
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 10, "y": 8, "w": 10, "h": 8})
    );
    // tiles は、触れるタイルの数。
    assert_eq!(line["tiles"], 1);
    // as_str().map(str::len) は、文字なら、その長さ（説明済み）。blob の名前は BLAKE3 の 16 進で 64 文字。
    assert_eq!(line["blob"].as_str().map(str::len), Some(64));
}

#[test]
// 新しい画像は新しい blob に書かれ、元の blob は残る。ログの op の行は type・seq・image に加えて、rotate と flip を常に書く。範囲は変わらない。
// blob・ログ・project.json に、何が書かれるか。
fn clone_は新しい_blob_とログと_project_json_を書く() {
    let dir = Workdir::new("clone_files");
    init_opaque_with_region(&dir, "0");
    // read_json は、フォルダの中の JSON のファイルを読む補助。写す前の project.json を取っておく。
    let before = dir.read_json(".paint/project.json");
    // blob_names は、blob の名前の並び（Vec<String>）を返す補助（説明済み）。
    let blobs_before = blob_names(&dir);

    // &[ ... ] で、引数をその場で並べて、借りて渡す。--source 12.5,9 のように小数も書ける。--rotate -30 のように負の値も渡せる。
    let output = dir.paint(&[
        "clone", "--region", "r1", "--source", "12.5,9", "--dest", "10,8", "--rotate", "-30",
        "--flip", "vertical",
    ]);

    assert_eq!(output.status.code(), Some(0));
    // blob_name は、標準出力の JSON から、blob の名前を取り出す補助（説明済み）。
    let blob = blob_name(&output);
    // 写したあとの project.json。
    let project = dir.read_json(".paint/project.json");
    // blob.as_str() は、String を &str として借りる（説明済み）。JSON の項目を、続けて ["image"]["blob"] と取り出す。
    assert_eq!(project["image"]["blob"], blob.as_str());
    assert_eq!(project["project_revision"], 3);
    // 範囲の一覧は変わらない。
    assert_eq!(project["regions"], before["regions"]);
    // len() は、並びの長さ。blob は 1 つ増える。
    assert_eq!(blob_names(&dir).len(), blobs_before.len() + 1);
    // contains(&値) は、並びに含まれるか。新しい blob がある。
    assert!(blob_names(&dir).contains(&blob));
    // log_lines は、ログを 1 行ずつ JSON にして、並びで返す補助（説明済み）。pop() は、最後の要素を取り出して返す（Option）。expect で中身を出す。
    let logged = log_lines(&dir).pop().expect("行がある");
    // ログの最後の行が、期待する JSON と等しい。rotate と flip は、常に書く。
    assert_eq!(
        logged,
        serde_json::json!({
            "type": "op", "seq": 3, "op": "clone", "region": "r1",
            "source": [12.5, 9.0], "dest": [10.0, 8.0],
            "rotate": -30.0, "flip": "vertical",
            // json! の中に、変数 blob をそのまま書ける（String が JSON の文字になる）。
            "image": {"blob": blob, "width": 40, "height": 30}
        })
    );
}

#[test]
// 回転も反転もなく、source と dest の差が整数なら、patch --from self と同じ絵になる（blob の名前まで同じ）。ぼかしの有無で試す。
// clone と patch --from self を、同じ状態から動かして、結果を比べる。
fn clone_は回転も反転もなく差が整数なら_patch_self_と同じ絵になる() {
    // 配列の要素を 1 つずつ取り出す。ぼかしなしと、ぼかしありの 2 とおり。
    for feather in ["0", "1.5"] {
        // clone で写す側と、patch --from self で写す側の、2 つの一時フォルダ。
        let by_clone = Workdir::new("clone_same_a");
        let by_patch = Workdir::new("clone_same_b");
        init_opaque_with_region(&by_clone, feather);
        init_opaque_with_region(&by_patch, feather);

        // ran は、成功すると標準出力の JSON を返す（失敗したらテストが落ちる）。
        let cloned = ran(&by_clone, &CLONE_SHIFT);
        // --offset 2,1 は、窓の位置から (2, 1) 先の画素を写す。CLONE_SHIFT の source − dest と同じ。
        let patched = ran(
            &by_patch,
            &[
                "patch", "--region", "r1", "--from", "self", "--offset", "2,1",
            ],
        );

        // blob の名前（画素のハッシュ）が同じなら、画素も同じ。最後の "{feather}" は、失敗したとき出す文。
        assert_eq!(cloned["blob"], patched["blob"], "{feather}");
        assert_eq!(cloned["bbox"], patched["bbox"], "{feather}");
        // exported_pixels は、export して画素を返す補助（説明済み）。
        assert_eq!(exported_pixels(&by_clone), exported_pixels(&by_patch));
    }
}

#[test]
// 窓の中心 (14, 12) のまわりに 90 度回すと、窓の画素 (x, y) には、元の (y + 2, 25 - x) の画素が入る。
// 回した結果の画素が、式のとおりか。
fn clone_は時計回りに_90_度回して写す() {
    let dir = Workdir::new("clone_rotate_90");
    // init と、範囲 r1・r2 の追加。戻り値は、init したときの画素。
    let before = init_with_clone_regions(&dir, "0");

    // --source と --dest が同じ点（14, 12）なら、窓の中心のまわりで回す。
    ran(
        &dir,
        &[
            "clone", "--region", "r2", "--source", "14,12", "--dest", "14,12", "--rotate", "90",
        ],
    );

    let after = exported_pixels(&dir);
    // |x, y| (y + 2, 25 - x) は、クロージャ。窓の画素 (x, y) に入る、元の画素の位置を、組で返す。(10, 8, 18, 16) は、窓の (左, 上, 右, 下)。
    assert_window_copied(&before, &after, (10, 8, 18, 16), |x, y| (y + 2, 25 - x));
}

#[test]
// 90 度を 4 回で、元の画素に戻る（1 回では変わる）。
// 回す → 元と違う。4 回回す → 元に戻る。
fn clone_は_90_度を4回で元に戻る() {
    let dir = Workdir::new("clone_rotate_four");
    let before = init_with_clone_regions(&dir, "0");
    // 同じ引数を、変数に入れて、何度も使う。
    let rotate = [
        "clone", "--region", "r2", "--source", "14,12", "--dest", "14,12", "--rotate", "90",
    ];

    // &rotate は、配列を借りて渡す。
    ran(&dir, &rotate);
    // assert_ne! は、等しくないことを確かめる（説明済み）。1 回では変わる。
    assert_ne!(exported_pixels(&dir), before);
    // _ は、取り出した値を使わない印（説明済み）。回数だけ繰り返す。あと 3 回で、合わせて 4 回。
    for _ in 0..3 {
        ran(&dir, &rotate);
    }

    // 4 回で、init のときの画素に戻る。
    assert_eq!(exported_pixels(&dir), before);
}

#[test]
// 左右の反転は、窓の画素 (x, y) に、元の (29 - x, y) の画素を入れる。上下の反転は (x, 23 - y)（中心は (15, 12)）。
// 左右反転と上下反転を、別のフォルダで試す。
fn clone_は左右と上下に裏返して写す() {
    // 左右の反転の側と、上下の反転の側の、2 つの一時フォルダ。
    let horizontal = Workdir::new("clone_flip_h");
    let vertical = Workdir::new("clone_flip_v");
    // どちらも同じ init の結果なので、画素は 1 つだけ取る。
    let before = init_opaque_with_region(&horizontal, "0");
    init_opaque_with_region(&vertical, "0");

    // 組の配列を、(dir, flip) に分けて 1 つずつ取り出す（説明済み）。&horizontal は、フォルダを借りる。
    for (dir, flip) in [(&horizontal, "horizontal"), (&vertical, "vertical")] {
        ran(
            dir,
            &[
                "clone", "--region", "r1", "--source", "15,12", "--dest", "15,12", "--flip", flip,
            ],
        );
    }

    // 窓の (左, 上, 右, 下)。
    let window = (10, 8, 20, 16);
    // クロージャの本体が長いので、{ } に分けて書く。(29 - x, y) は、左右に反転した元の位置。
    assert_window_copied(&before, &exported_pixels(&horizontal), window, |x, y| {
        (29 - x, y)
    });
    // (x, 23 - y) は、上下に反転した元の位置。
    assert_window_copied(&before, &exported_pixels(&vertical), window, |x, y| {
        (x, 23 - y)
    });
}

#[test]
// 同じ向きの反転を 2 回で、元の画素に戻る（1 回では変わる）。
// 同じ向きに 2 回反転すると、元に戻る。
fn clone_は同じ向きの反転を2回で元に戻る() {
    // 2 つの向きを、1 つずつ試す。
    for flip in ["horizontal", "vertical"] {
        let dir = Workdir::new("clone_flip_twice");
        let before = init_opaque_with_region(&dir, "0");
        // 引数を配列に入れる。flip の値だけ、向きごとに違う。
        let args = [
            "clone", "--region", "r1", "--source", "15,12", "--dest", "15,12", "--flip", flip,
        ];

        ran(&dir, &args);
        // 1 回では変わる。最後の "{flip}" は、失敗したとき出す文。
        assert_ne!(exported_pixels(&dir), before, "{flip}");
        ran(&dir, &args);

        // 2 回で、元に戻る。
        assert_eq!(exported_pixels(&dir), before, "{flip}");
    }
}

#[test]
// 中途半端な回転と小数の位置（補間を使う写し方）でも、範囲とぼかしの外の画素は 1 バイトも変わらない。bbox の中は変わる。
// bbox の外の画素は、1 バイトも変わらない。
fn clone_の範囲の外は変わらない() {
    let dir = Workdir::new("clone_outside");
    let before = init_opaque_with_region(&dir, "1");

    // ran の戻り値（JSON）を受け取る。bbox を使う。
    let line = ran(
        &dir,
        &[
            "clone",
            "--region",
            "r1",
            "--source",
            "20.3,15.7",
            "--dest",
            "14.5,12",
            "--rotate",
            "37",
            "--flip",
            "horizontal",
        ],
    );

    let after = exported_pixels(&dir);
    // &line["bbox"] は、JSON の中の bbox を借りる。
    let bbox = &line["bbox"];
    // 組を 2 つの変数に分ける（説明済み）。as_u64().unwrap_or(0) は、整数なら取り出し、そうでなければ 0（テストの部品なので、落とさない書き方）。
    let (left, top) = (
        bbox["x"].as_u64().unwrap_or(0),
        bbox["y"].as_u64().unwrap_or(0),
    );
    // left + w と top + h は、bbox の右と下（含まない）。
    let (right, bottom) = (
        left + bbox["w"].as_u64().unwrap_or(0),
        top + bbox["h"].as_u64().unwrap_or(0),
    );
    // mut は、あとで書き換える変数。bbox の中で、変わった画素を数える。
    let mut changed = 0;
    // 画像の全部（40×30）を、1 画素ずつ見る。
    for y in 0..30_u32 {
        for x in 0..40_u32 {
            // (left..right).contains(&u64::from(x)) は、x が bbox の横の範囲に入るか。u64::from(x) は、u32 を u64 に広げる（説明済み）。&& は「かつ」。
            let inside =
                (left..right).contains(&u64::from(x)) && (top..bottom).contains(&u64::from(y));
            if inside {
                // != は「等しくない」。usize::from(bool) は、true を 1、false を 0 の数にする。+= は、足して入れ直す。変わった画素の数になる。
                changed += usize::from(pixel_at(&after, 40, x, y) != pixel_at(&before, 40, x, y));
            } else {
                // bbox の外は、1 画素も変わらない。
                assert_eq!(
                    pixel_at(&after, 40, x, y),
                    pixel_at(&before, 40, x, y),
                    "({x}, {y})"
                );
            }
        }
    }
    // bbox の中は、少なくとも 1 画素は変わる。
    assert!(changed > 0);
}

#[test]
// 元の位置が画像の外の画素は塗らない。窓の一部だけが画像に重なる写し方は、重なる所だけ写す（全く重ならないと 2）。
// 元の位置が画像の外なら、その画素は塗らない。
fn clone_は元が画像の外の画素を塗らない() {
    let dir = Workdir::new("clone_partial");
    let before = init_opaque_with_region(&dir, "0");

    ran(
        &dir,
        &[
            "clone", "--region", "r1", "--source", "35,8", "--dest", "10,8",
        ],
    );

    let after = exported_pixels(&dir);
    // コピー元 = コピー先 + 25。x が 15 以上は、元が幅 40 の外なので、元のまま。
    // 窓は x 15 まで（右は含まない）。x が 15 以上の元は、画像の外なので、窓に入れず、元のまま比べる。|x, y| (x + 25, y) は、元の位置を返すクロージャ。
    assert_window_copied(&before, &after, (10, 8, 15, 16), |x, y| (x + 25, y));
}

#[test]
// 画像と重なるかどうかの境目でも、--dry-run と本番は同じ終了コードになる（ぼかしあり）。
// 境目の位置を 1 つずつ動かして、--dry-run と本番の終了コードを比べる。
fn clone_は画像に重なる境目でも_dry_run_と本番が同じ終了コードになる() {
    let dir = Workdir::new("clone_edge");
    init_opaque_with_region(&dir, "1");
    // Vec::new() は、空の Vec。型は、あとで push する値から決まる。
    let mut codes = Vec::new();

    // 15..=26 は 15 から 26 まで（終わりを含む。説明済み）。
    for shift in 15..=26 {
        // format! で、文を組み立てる。{} に、10 - shift の値が入る。
        let source = format!("{},8", 10 - shift);
        // 配列の中に、&source（String を借りた &str）を入れる。
        let args = [
            "clone", "--region", "r1", "--source", &source, "--dest", "10,8",
        ];
        // &args[..] は、配列の全部を並びとして借りる。[a, b].concat() で、2 つの並びをつなぐ（説明済み）。--dry-run を足した引数。
        let dry = dir.paint(&[&args[..], &["--dry-run"]].concat());
        // 足さない引数（本番）。
        let real = dir.paint(&args);

        // --dry-run と本番で、終了コードが同じ。
        assert_eq!(dry.status.code(), real.status.code(), "{shift}");
        // push は、Vec の最後に足す。
        codes.push(real.status.code());
    }

    // ぼかしを含む窓は x 7〜23。-23 より左へ移すと、画像に重ならない。
    // contains(&Some(0)) は、成功（0）があるか。&& で、断られた（2）もあるか。境目をまたいで試せた。
    assert!(codes.contains(&Some(0)) && codes.contains(&Some(2)));
}

#[test]
// --dry-run は何も書かず、command・dry_run・bbox・tiles だけを出す。本番と同じ bbox。
// --dry-run は、何も書かずに、bbox とタイル数だけを出す。
fn clone_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("clone_dry");
    init_opaque_with_region(&dir, "1");
    // dir.file(名前) は、フォルダの中のパス。snapshot は、中身（名前とバイト）を比べられる形にする補助（説明済み）。
    let before = snapshot(&dir.file(".paint"));

    // &CLONE_SHIFT[..] で、配列を並びとして借りて、--dry-run をつなぐ（説明済み）。
    let output = dir.paint(&[&CLONE_SHIFT[..], &["--dry-run"]].concat());

    assert_eq!(output.status.code(), Some(0));
    let line = stdout_json(&output);
    assert_eq!(line["command"], "clone");
    assert_eq!(line["dry_run"], true);
    // get("名前") は、無ければ None。is_none() で、項目が無いことを確かめる（説明済み）。
    assert!(line.get("blob").is_none());
    assert!(line.get("project_revision").is_none());
    // 何も書かれていない。
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // このあと、本番で写して、bbox を比べる。
    let written = ran(&dir, &CLONE_SHIFT);
    // --dry-run と本番で、bbox が同じ。
    assert_eq!(written["bbox"], line["bbox"]);
    assert_eq!(written["tiles"], line["tiles"]);
}

#[test]
// 期待する版が違えば終了コード 4（conflict）で何も書かない（dry-run でも）。合えば通る（init が 1、region add が 2）。
// 版が違えば、終了コード 4 で、何も書かない。
fn clone_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("clone_revision");
    init_opaque_with_region(&dir, "0");
    let before = snapshot(&dir.file(".paint"));

    // extra は、足す引数の並び。[..] の型をそろえるために、&[ ... ][..] と書く（並びを借りたもの）。
    for extra in [
        &["--expected-revision", "9"][..],
        &["--expected-revision", "9", "--dry-run"][..],
    ] {
        // extra は、すでに借りた並びなので、そのままつなぐ。
        let output = dir.paint(&[&CLONE_SHIFT[..], extra].concat());

        // 4 は競合。{extra:?} は、extra を Debug の形で埋める（説明済み）。
        assert_eq!(output.status.code(), Some(4), "{extra:?}");
        // 標準出力には何も出ない。
        assert!(output.stdout.is_empty());
        // error_json は、標準エラーを JSON にする補助（説明済み）。
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 合う版（2）なら通る。
    let output = dir.paint(&[&CLONE_SHIFT[..], &["--expected-revision", "2"]].concat());
    assert_eq!(output.status.code(), Some(0));
}

#[test]
// 引数の誤り・rotate・有限でない値・画像に重ならない元・無い範囲・違う版は、決まった終了コードで何も書かない。本番と --dry-run の両方。
// 表の誤りを、本番と --dry-run の両方で試す。
fn clone_の誤りは終了コードで断り何も書かない() {
    let dir = Workdir::new("clone_bad_args");
    init_opaque_with_region(&dir, "0");
    let before = snapshot(&dir.file(".paint"));

    // 表の組を、(引数, kind) に分けて 1 つずつ取り出す（説明済み）。
    for (args, kind) in BAD_CLONE_ARGS {
        // kind の文字から、期待する終了コードを決める。match は値を返す式。
        let code = match kind {
            // 文字の match。not_found は 3、conflict は 4、それ以外（usage・invalid_input）は 2。
            "not_found" => 3,
            "conflict" => 4,
            _ => 2,
        };
        // &[][..] は、空の並び（説明済み）。足さない（本番）と、--dry-run の両方で試す。
        for extra in [&[][..], &["--dry-run"][..]] {
            // args も extra も、並びを借りたもの。concat でつなぐ。
            let output = dir.paint(&[args, extra].concat());

            // {args:?} は、args を Debug の形で埋める。
            assert_eq!(output.status.code(), Some(code), "{args:?} {extra:?}");
            assert!(output.stdout.is_empty(), "{args:?} {extra:?}");
            assert_eq!(
                error_json(&output)["error"]["kind"],
                kind,
                "{args:?} {extra:?}"
            );
        }
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// --rotate の境目 -360 と 360 は通る。
// 境目の -360 と 360 は、通る。
fn clone_の_rotate_は_360_から_360_まで() {
    let dir = Workdir::new("clone_rotate_range");
    init_opaque_with_region(&dir, "0");

    // 境目の 2 つの値を、1 つずつ試す。
    for rotate in ["-360", "360"] {
        // rotate は &str の変数。そのまま引数に入れる。
        let output = dir.paint(&[&CLONE_SHIFT[..], &["--rotate", rotate]].concat());

        assert_eq!(output.status.code(), Some(0), "{rotate}");
    }
}

#[test]
// .paint が無いと終了コード 3、blob が壊れていると 5、ロック中は 4。どれも何も書かない。
// 3 つの失敗を、別のフォルダで試す。
fn clone_は_paint_が無い_blob_が壊れた_ロック中を断り何も書かない() {
    // init していないフォルダ（.paint が無い）。
    let missing = Workdir::new("clone_missing");
    // 3 は、対象なし。
    assert_eq!(missing.paint(&CLONE_SHIFT).status.code(), Some(3));

    let broken = Workdir::new("clone_corrupt");
    init_opaque_with_region(&broken, "0");
    // remove(0) は、並びの 1 つ目を取り出す（説明済み）。blob の名前。
    let name = blob_names(&broken).remove(0);
    // join は、パスに名前をつなぐ。
    let path = broken.file(".paint/blobs").join(&name);
    // fs::read は、ファイルをバイト列として読む（説明済み）。mut は、書き換えるため。
    let mut bytes = fs::read(&path).expect("読める");
    // ^= は、ビットを反転して入れ直す（説明済み）。blob を 1 ビットだけ壊す。
    bytes[0] ^= 1;
    // fs::write は、バイト列をファイルに書く。壊れた blob を書き戻す。
    fs::write(&path, bytes).expect("書ける");
    let before = snapshot(&broken.file(".paint"));
    // 5 は、blob の中身がハッシュと違う。
    assert_eq!(broken.paint(&CLONE_SHIFT).status.code(), Some(5));
    assert_eq!(snapshot(&broken.file(".paint")), before);

    let locked = Workdir::new("clone_locked");
    init_opaque_with_region(&locked, "0");
    // lock ファイルを開く。
    let lock = fs::File::open(locked.file(".paint/lock")).expect("開ける");
    // lock() は、排他ロックを取る（取れるまで待つ。try_lock は、取れなければすぐ Err）。書く paint が動いている状態の代わり。lock の変数が生きている間は、ロックを持ち続ける。
    lock.lock().expect("ロックを取れる");
    // 4 は、ロックを取れない（競合）。
    assert_eq!(locked.paint(&CLONE_SHIFT).status.code(), Some(4));
}

#[test]
// apply の clone の行は、コマンドを 1 つずつ動かしたのと同じ project.json・ログ・blob を作る。rotate と flip を省くと、0 と none。
// apply でまとめて動かした結果と、コマンドを 1 つずつ動かした結果が、同じ。
fn apply_の_clone_はコマンドを順に動かしたのと同じ結果になる() {
    // apply でまとめて動かす側と、コマンドを 1 つずつ動かす側。
    let together = Workdir::new("clone_apply_a");
    let one_by_one = Workdir::new("clone_apply_b");
    init_opaque_with_region(&together, "1");
    init_opaque_with_region(&one_by_one, "1");
    // write_ops は、フォルダの中に ops.ndjson を書く補助（説明済み）。r##"..."## は、中に " を書ける文字列（説明済み）。NDJSON は 1 行が 1 つの JSON なので、2 行。1 行目は rotate と flip を省いた clone。
    write_ops(
        &together,
        r##"{"op":"clone","region":"r1","source":[12,9],"dest":[10,8]}
{"op":"clone","region":"r1","source":[20.3,15.7],"dest":[14.5,12],"rotate":37.5,"flip":"horizontal"}
"##,
    );

    // apply の結果の 1 行（JSON）。
    let line = ran(&together, &["apply", "ops.ndjson"]);
    // 1 行目と同じ clone を、コマンドで動かす。
    ran(&one_by_one, &CLONE_SHIFT);
    ran(
        &one_by_one,
        &[
            "clone",
            "--region",
            "r1",
            "--source",
            "20.3,15.7",
            "--dest",
            "14.5,12",
            "--rotate",
            "37.5",
            "--flip",
            "horizontal",
        ],
    );

    // project_snapshot は、project.json・ログ・blob をまとめて比べられる形にする補助（説明済み）。
    assert_eq!(project_snapshot(&together), project_snapshot(&one_by_one));
    // 操作は 2 つ。
    assert_eq!(line["ops"], 2);
    // init が 1、region add が 2、clone で 3 と 4。
    assert_eq!(line["project_revision"], 4);
}

#[test]
// apply の --dry-run は何も書かず、clone の範囲（bbox）を出す。
// --dry-run を付けた apply。
fn apply_の_clone_の_dry_run_は何も書かず写す範囲を出す() {
    let dir = Workdir::new("clone_apply_dry");
    init_opaque_with_region(&dir, "0");
    write_ops(
        &dir,
        r##"{"op":"clone","region":"r1","source":[12,9],"dest":[10,8]}
"##,
    );
    let before = snapshot(&dir.file(".paint"));

    let line = ran(&dir, &["apply", "ops.ndjson", "--dry-run"]);

    // JSON の true と比べる。
    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 10, "y": 8, "w": 10, "h": 8})
    );
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// apply の clone の行の誤りは、行番号つきで、引数の誤りなら終了コード 2、無い範囲なら 3 で、何も書かない。
// 行の誤りごとに、終了コードと行番号を確かめる。
fn apply_の_clone_の誤りは行番号つきの終了コードで何も書かない() {
    let dir = Workdir::new("clone_apply_bad");
    init_opaque_with_region(&dir, "0");
    let before = snapshot(&dir.file(".paint"));
    // (行の文字, 期待する終了コード) の組の配列。
    let bad = [
        // rotate が 360 を超える。
        (
            r##"{"op":"clone","region":"r1","source":[12,9],"dest":[10,8],"rotate":361}"##,
            2,
        ),
        // 元が画像の外。
        (
            r##"{"op":"clone","region":"r1","source":[1012,9],"dest":[10,8]}"##,
            2,
        ),
        // flip が知らない名前。
        (
            r##"{"op":"clone","region":"r1","source":[12,9],"dest":[10,8],"flip":"both"}"##,
            2,
        ),
        // rotate が文字。
        (
            r##"{"op":"clone","region":"r1","source":[12,9],"dest":[10,8],"rotate":"90"}"##,
            2,
        ),
        // dest が無い。
        (r##"{"op":"clone","region":"r1","source":[12,9]}"##, 2),
        // 知らない項目。
        (
            r##"{"op":"clone","region":"r1","source":[12,9],"dest":[10,8],"offset":[2,1]}"##,
            2,
        ),
        // 無い範囲。
        (
            r##"{"op":"clone","region":"r9","source":[12,9],"dest":[10,8]}"##,
            3,
        ),
    ];

    // 組を (text, code) に分けて 1 つずつ取り出す。
    for (text, code) in bad {
        // format! の {{ と }} は、{ と } の文字そのもの（説明済み）。1 行目に checkpoint、2 行目に誤りの行を書く。
        write_ops(&dir, &format!("{{\"op\":\"checkpoint\"}}\n{text}\n"));

        let output = dir.paint(&["apply", "ops.ndjson"]);

        assert_eq!(output.status.code(), Some(code), "{text}");
        // 誤りの行番号は 2（clone の行）。
        assert_eq!(error_json(&output)["error"]["line"], 2, "{text}");
        assert_eq!(snapshot(&dir.file(".paint")), before, "{text}");
    }
}

#[test]
// 空のフォルダで `paint apply log.ndjson --blobs <元>/.paint/blobs` を動かすと、project.json・ログ・blob・書き出した画素が、元と同じになる。
// 元のログを、空のフォルダで再生して、結果を比べる。
fn 空のフォルダで_clone_のログを再生すると元と同じになる() {
    // 元のフォルダと、空のフォルダ。
    let original = Workdir::new("clone_replay_original");
    let empty = Workdir::new("clone_replay_empty");
    // init と、範囲 r1・r2 の追加。戻り値は使わない。
    init_with_clone_regions(&original, "1");
    // 回して補間する写し方と、裏返す写し方。
    ran(
        &original,
        &[
            "clone",
            "--region",
            "r1",
            "--source",
            "20.3,15.7",
            "--dest",
            "14.5,12",
            "--rotate",
            "37",
            "--flip",
            "horizontal",
        ],
    );
    ran(
        &original,
        &[
            "clone", "--region", "r2", "--source", "14,12", "--dest", "14,12", "--rotate", "-90",
        ],
    );
    // fs::copy は、ファイルを複製する。元のログだけを、空のフォルダへ。
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson")).expect("複製できる");
    // relative_blobs は、--blobs に渡す、元の blobs への相対パスの文を作る補助（説明済み）。
    let blobs = relative_blobs(&original);

    // replay_args は、apply log.ndjson --blobs <パス> の引数を作る補助（説明済み）。
    let line = ran(&empty, &replay_args(&blobs));
    // どちらも export して、PNG を比べる。
    ran(&original, &["export", "out.png"]);
    ran(&empty, &["export", "out.png"]);

    assert_eq!(project_snapshot(&empty), project_snapshot(&original));
    assert_eq!(
        // read_png は、PNG を読む補助。(幅, 高さ, 画素) の組を返す。
        read_png(&empty.file("out.png")),
        read_png(&original.file("out.png"))
    );
    assert_eq!(line["replay"], true);
    // 操作は、init・region_add 2 つ・clone 2 つの 5 つ。
    assert_eq!(line["ops"], 5);
    // json!([]) は、空の配列。警告が 1 つも無い。
    assert_eq!(line["warnings"], serde_json::json!([]));
}

#[test]
// 旧版の paint が知らない op は、終了コード 2 で止まる（既存の仕組み）。clone の行を知らない版の代わりに、知らない名前の行で確かめる。
// 既存の仕組みを、clone の行でも確かめる。
fn 知らない_op_に変えた_clone_のログの行は終了コード2で止まり何も残さない() {
    let original = Workdir::new("clone_unknown_original");
    let empty = Workdir::new("clone_unknown_empty");
    init_opaque_with_region(&original, "0");
    ran(&original, &CLONE_SHIFT);
    // read_to_string は、ファイルを文字として読む（説明済み）。
    let log = fs::read_to_string(original.file(".paint/log.ndjson")).expect("読める");
    // log.replace(a, b) は、文字の中の a を b に替えた新しい文字を返す（説明済み）。clone の op の名前だけを、知らない名前に替える。
    fs::write(
        empty.file("log.ndjson"),
        log.replace("\"op\":\"clone\"", "\"op\":\"brush\""),
    )
    .expect("書ける");

    let output = empty.paint(&replay_args(&relative_blobs(&original)));

    // ヘッダ・init・region_add・その行の 4 行目で止まる。
    assert_eq!(output.status.code(), Some(2));
    // 止まった行は 4 行目。
    assert_eq!(error_json(&output)["error"]["line"], 4);
    // ! は「でない」。exists() は、あるか。失敗したので、.paint ができない（説明済み）。
    assert!(!empty.file(".paint").exists());
}

// ここから smudge の E2E。

// 左の left_width 列が left、残りが right の画像を init する。
// (width, height): (u32, u32) は、組で受け取って 2 つの名前に分ける引数の書き方（説明済み）。colors: [[u8; 4]; 2] は、4 バイトの色の配列を 2 つ並べた配列（左の色と右の色）。dir は借りる（&Workdir）。
fn init_split(dir: &Workdir, (width, height): (u32, u32), left_width: u32, colors: [[u8; 4]; 2]) {
    // Vec<u8> と型を書くと、collect の集め先が決まる（説明済み）。(0..height) は、行の番号の範囲。
    let pixels: Vec<u8> = (0..height)
        // flat_map は、行ごとに画素の並びを作って、全部をつなげる。|_| は、行の番号を使わない引数。colors[usize::from(x >= left_width)] は、x が left_width 以上かの bool を usize に直して（false は 0、true は 1）、色の番号にする。左の列は colors[0]、右は colors[1]。
        .flat_map(|_| (0..width).map(|x| colors[usize::from(x >= left_width)]))
        // flatten は、4 バイトの配列の並びを、バイトの 1 本の並びにほどく（usecase の smudge.rs で説明済み）。
        .flatten()
        .collect();
    // write_png_sized は、大きさを指定して PNG を書く補助。&dir.file("in.png") は、フォルダの中の in.png の道を借りる。&pixels は Vec を借りて、スライスとして渡す。
    write_png_sized(&dir.file("in.png"), width, height, &pixels);
    // paint init --from in.png を動かして、終了コードが 0（成功）か確かめる。status.code() は Option<i32> なので、Some(0) と比べる（説明済み）。
    assert_eq!(
        dir.paint(&["init", "--from", "in.png"]).status.code(),
        Some(0)
    );
}

// 赤と青の境目の画像（128×41）を init する。
fn init_smudge_canvas(dir: &Workdir) {
    // init_split に、画像の大きさ (128, 41)・左の列数 12・色の配列 [赤, 青] を渡す。
    init_split(dir, (128, 41), 12, [SMUDGE_RED, SMUDGE_BLUE]);
}

// 一色ではない、画素ごとに違う画像（60×40、透明度も混ぜる）を init する。
fn init_patterned(dir: &Workdir) {
    // (0..60 * 40u32) は、0 から 2400 の手前までの範囲（* が .. より先に計算される）。40u32 の u32 は、数に付ける型の印で、この数を u32 にする。それで index も u32 になる。
    let pixels: Vec<u8> = (0..60 * 40u32)
        // flat_map のクロージャは、画素ごとに 4 バイトの配列を返し、全部をつなげて 1 本のバイト列にする（配列を返すので flatten は要らない）。
        .flat_map(|index| {
            // u8::try_from は、入りきるときだけ Ok。index * 37 % 251 は左から順に計算する（説明済み）。
            let value = u8::try_from(index * 37 % 251).unwrap_or(0);
            // 4 つの透明度から、index % 4 番目を選ぶ（説明済み）。
            let alpha = [255, 255, 128, 255][usize::try_from(index % 4).unwrap_or(0)];
            // 最後の式。1 画素の 4 バイトの配列 [赤, 緑, 青, 透明度]。255 - value は u8 の引き算。
            [value, 255 - value, 90, alpha]
        })
        .collect();
    // 60 と 40 は、画像の幅と高さ。
    write_png_sized(&dir.file("in.png"), 60, 40, &pixels);
    assert_eq!(
        dir.paint(&["init", "--from", "in.png"]).status.code(),
        Some(0)
    );
}

// 前と後で、1 つでも違う画素の位置（x, y）。
// 引数は借りたバイト列（&[u8]）。戻り値の Vec<(u32, u32)> は、(x, y) の組の並び。
fn changed_positions(before: &[u8], after: &[u8], width: u32) -> Vec<(u32, u32)> {
    // chunks(4) は、4 バイト（1 画素）ずつに区切る。zip は、前と後を同じ番号どうしで組にする。enumerate は、番号を付ける。形は (番号, (前の画素, 後の画素))（説明済み）。
    before
        .chunks(4)
        .zip(after.chunks(4))
        .enumerate()
        // filter は、条件が true の要素だけ残す。|(_, (old, new))| は、組の中の組を分けて受け取るパターン。_ は番号を使わない。old != new は、4 バイトの画素どうしの比べで、1 つでも違えば true。
        .filter(|(_, (old, new))| old != new)
        // map で、残った要素を変える。|(index, _)| は、番号だけを取り出す。画素の番号から (x, y) にする。
        .map(|(index, _)| {
            // u32::try_from(index) は、usize を u32 に直す。入らなければ unwrap_or(0) で 0（説明済み）。
            let at = u32::try_from(index).unwrap_or(0);
            // at % width は列（x）、at / width は行（y）。整数の割り算は切り捨て。最後の式で、組を返す。
            (at % width, at / width)
        })
        // collect で Vec に集める。集め先は、戻り値の型から決まる。
        .collect()
}

// 前と後で、どれかのチャンネルが threshold 以上違う画素のうち、いちばん右の x。無ければ 0。
// threshold は、「違う」とみなす差の下限（u8）。戻り値は、いちばん右の画素の x。
fn farthest_x(before: &[u8], after: &[u8], width: u32, threshold: u8) -> u32 {
    before
        .chunks(4)
        .zip(after.chunks(4))
        .enumerate()
        // (0..4).any(|c| 条件) は、4 つのチャンネルのどれかが条件を満たせば true。old[c].abs_diff(new[c]) は、差の絶対値（説明済み）。>= threshold は、下限以上か。
        .filter(|(_, (old, new))| (0..4).any(|c| old[c].abs_diff(new[c]) >= threshold))
        // map で、画素の番号を x（番号 % 幅）にする。
        .map(|(index, _)| u32::try_from(index).unwrap_or(0) % width)
        // max() は、最大の x を Option で返す（1 つも無ければ None）。
        .max()
        // unwrap_or(0) で、無ければ 0 にする。最後の式なので、これが戻り値。
        .unwrap_or(0)
}

#[test]
// 成功すると、標準出力に JSON を 1 行だけ出す。fill と同じ項目（region_id は無し）に、点・太さ・strength を足す。
fn smudge_は線に沿って引きのばして_json_を1行だけ出す() {
    // Workdir::new("名前") は、空の一時フォルダを作る（説明済み）。Drop で片付く。
    let dir = Workdir::new("smudge_ok");
    // init_smudge_canvas は、このフォルダで init する補助。&dir は借りて渡す。
    init_smudge_canvas(&dir);

    // dir.paint(&SMUDGE_LINE) で、smudge の引数を付けて paint を動かし、結果（Output）を受ける。
    let output = dir.paint(&SMUDGE_LINE);

    assert_eq!(output.status.code(), Some(0));
    // stderr（標準エラー）が空であること。
    assert!(output.stderr.is_empty());
    // String::from_utf8_lossy は、バイト列を文字にする。lines().count() は、行の数（説明済み）。標準出力は 1 行だけ。
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    // stdout_json は、標準出力の 1 行を JSON として読む補助（Value）。
    let line = stdout_json(&output);
    // line["command"] は、JSON のオブジェクトから項目を取り出す。文字 "smudge" と == で比べられる。
    assert_eq!(line["command"], "smudge");
    assert_eq!(line["dry_run"], false);
    // get("名前") は、項目があれば Some、無ければ None。is_none() で、項目が無いこと（smudge には範囲の id が無い）。
    assert!(line.get("region_id").is_none());
    // serde_json::json!(...) で、期待する JSON を作って比べる（説明済み）。
    assert_eq!(
        line["points"],
        serde_json::json!([[10.5, 20.5], [120.5, 20.5]])
    );
    // line["width"] と 9.0 を比べる。JSON の数と f64 は == で比べられる。
    assert_eq!(line["width"], 9.0);
    assert_eq!(line["strength"], 0.9);
    assert_eq!(line["project_revision"], 2);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 5, "y": 15, "w": 121, "h": 11})
    );
    assert_eq!(line["tiles"], 1);
    // line["blob"].as_str() は、文字なら Some(&str)。.map(str::len) で長さにする（関数の名前をそのまま渡す。説明済み）。BLAKE3 のハッシュは 16 進で 64 文字。
    assert_eq!(line["blob"].as_str().map(str::len), Some(64));
}

#[test]
// 新しい画像は新しい blob に書かれ、元の blob は残る。ログには smudge の行（元の点・太さ・strength・結果の blob）が増え、project.json の image は新しい blob を指す。
fn smudge_は新しい_blob_とログと_project_json_を書く() {
    let dir = Workdir::new("smudge_files");
    init_smudge_canvas(&dir);
    // read_json は、.paint/project.json を JSON として読む Workdir の関数。before に、init 直後の状態を控える。
    let before = dir.read_json(".paint/project.json");
    // blob_names は、blobs フォルダの中のファイル名の一覧（Vec<String>）。
    let blobs_before = blob_names(&dir);

    // 引数を配列で直接書く。&[...] で借りて、&[&str] として渡す。
    let output = dir.paint(&[
        "smudge",
        "--points",
        "10,20 40,8 70,30",
        "--width",
        "7.5",
        "--strength",
        "0.6",
    ]);

    assert_eq!(output.status.code(), Some(0));
    // blob_name は、標準出力の JSON から blob の名前を取り出す補助。
    let blob = blob_name(&output);
    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["project_revision"], 2);
    assert_eq!(project["last_seq"], 2);
    // project["image"]["blob"] は、入れ子の項目を [ ] で順にたどる。blob.as_str() は String を &str にして、JSON の値と比べる。
    assert_eq!(project["image"]["blob"], blob.as_str());
    // assert_ne! は、等しくないことを確かめる（説明済み）。blob の名前が変わった。
    assert_ne!(project["image"]["blob"], before["image"]["blob"]);
    // regions（範囲の一覧）は変わらない。
    assert_eq!(project["regions"], before["regions"]);
    let blobs_after = blob_names(&dir);
    // len() は個数。blob が 1 つ増えた。
    assert_eq!(blobs_after.len(), blobs_before.len() + 1);
    // iter().all(|name| 条件) は、全部の要素が条件を満たせば true。contains(name) は、並びに含まれるか。元の blob が全部残っている。
    assert!(blobs_before.iter().all(|name| blobs_after.contains(name)));
    // log_lines は、log.ndjson を 1 行ずつ JSON にして Vec で返す補助。ヘッダ（0 行目）・init（1 行目）・smudge（2 行目）の 3 行。
    let lines = log_lines(&dir);
    assert_eq!(lines.len(), 3);
    // lines[2] は、3 行目（番号は 0 から）。
    assert_eq!(lines[2]["type"], "op");
    assert_eq!(lines[2]["seq"], 2);
    assert_eq!(lines[2]["op"], "smudge");
    assert_eq!(
        lines[2]["points"],
        serde_json::json!([[10.0, 20.0], [40.0, 8.0], [70.0, 30.0]])
    );
    assert_eq!(lines[2]["width"], 7.5);
    assert_eq!(lines[2]["strength"], 0.6);
    // ログの image は、project.json の image と同じ。
    assert_eq!(lines[2]["image"], project["image"]);
    // smudge の行には region の項目が無い。
    assert!(lines[2].get("region").is_none());
}

#[test]
// D4: 一色の上では、何も変わらない。blob の名前も同じで、書き出した画素も同じ。版とログだけが進む。
fn smudge_は一色の上では変化0で_blob_まで同じ() {
    // 色の配列。要素は [u8; 4]。赤のほかに、半透明（128）と透明（0）の色も入れる。
    let colors = [SMUDGE_RED, [10, 200, 90, 128], [50, 60, 70, 0]];
    // colors.into_iter().enumerate() は、色を 1 つずつ取り出して、番号を付ける。(index, color) に分けて受け取る（説明済み）。
    for (index, color) in colors.into_iter().enumerate() {
        // format!("smudge_flat_{index}") で、番号入りの名前にする（説明済み）。&format!(..) は、作った文字を借りて渡す。
        let dir = Workdir::new(&format!("smudge_flat_{index}"));
        // 左の列数 128 は、画像の幅と同じ。全部が左の色になるので、左も右も同じ色の一色の画像。
        init_split(&dir, (128, 41), 128, [color, color]);
        // exported_pixels は、export した PNG の画素を返す補助。
        let before = exported_pixels(&dir);
        // blob_names(&dir).remove(0) は、並びの 1 つ目を取り出す（説明済み）。init した blob の名前。
        let name = blob_names(&dir).remove(0);

        // ran は、成功するはずのコマンドを動かして、出力の JSON を返す補助（説明済み）。
        let line = ran(&dir, &SMUDGE_LINE);

        // blob の名前が、init のときと同じ。name.as_str() は借りた &str。{color:?} は、落ちたとき、どの色かを出す。
        assert_eq!(line["blob"], name.as_str(), "{color:?}");
        // blob の一覧は、名前 1 つだけのまま。[name] は 1 要素の配列で、Vec と == で比べられる（name は、ここで move される）。
        assert_eq!(blob_names(&dir), [name], "{color:?}");
        // 書き出した画素も同じ。
        assert_eq!(exported_pixels(&dir), before, "{color:?}");
        assert_eq!(line["project_revision"], 2);
    }
}

#[test]
// 赤の色が、線の向きに右へ運ばれる。始まりより左と、筆の半径の外は変わらない。
fn smudge_は色を線の向きへ運ぶ() {
    let dir = Workdir::new("smudge_carry");
    init_smudge_canvas(&dir);
    let before = exported_pixels(&dir);

    ran(&dir, &SMUDGE_LINE);

    let after = exported_pixels(&dir);
    // 線の上の、境目の右の青だった画素が、赤へ寄る（遠くなるほど薄れる）。
    // pixel_at(&after, 128, 25, 20) は、幅 128 の画像の (25, 20) の画素（4 バイトのスライス）を返す補助。境目（x = 12）の右で、青だった所。
    let carried = pixel_at(&after, 128, 25, 20);
    // carried[0] は赤の値。青の元の赤の値（30）より 40 を超えて大きい。{carried:?} は、落ちたとき画素を出す。
    assert!(carried[0] > SMUDGE_BLUE[0] + 40, "{carried:?}");
    // carried[2] は青の値。青の元の値（200）より 40 を超えて小さい。
    assert!(carried[2] < SMUDGE_BLUE[2] - 40, "{carried:?}");
    // carried[3] は透明度。不透明のまま。
    assert_eq!(carried[3], 255);
    // 筆の通り道の外の画素は、元のバイトのまま。
    // for (x, y) in [...] は、組の配列を 1 つずつ回して、2 つの名前に分ける（説明済み）。
    for (x, y) in [(60, 5), (60, 35), (2, 20), (127, 20), (0, 0), (127, 40)] {
        // assert_eq!(左, 右, メッセージ)。2 つの画素（スライス）が等しい。{x} と {y} は、落ちたときの位置。
        assert_eq!(
            pixel_at(&after, 128, x, y),
            pixel_at(&before, 128, x, y),
            "({x}, {y})"
        );
    }
}

#[test]
// D4: strength が大きいほど、色が遠くまで伸びる。
fn smudge_は_strength_が大きいほど遠くまで伸びる() {
    let weak = Workdir::new("smudge_weak");
    let strong = Workdir::new("smudge_strong");
    // reach は、結果を入れていく Vec。要素の型は、push する値（u32）から決まる。
    let mut reach = Vec::new();
    // for (dir, strength) in [(&weak, "0.3"), (&strong, "0.9")] は、(フォルダの借り, 文字) の組の配列を回す。弱い strength と強い strength を、別のフォルダで試す。
    for (dir, strength) in [(&weak, "0.3"), (&strong, "0.9")] {
        // dir は、もう借りた &Workdir なので、& を付けずに渡す。
        init_smudge_canvas(dir);
        let before = exported_pixels(dir);
        // [&SMUDGE_LINE[..5], &["--strength", strength][..]].concat() は、SMUDGE_LINE の先頭 5 つ（--strength の手前まで）に、別の --strength の 2 つをつないだ Vec（説明済み）。
        let args = [&SMUDGE_LINE[..5], &["--strength", strength][..]].concat();
        // ran(dir, &args) で動かす。&args は Vec を借りてスライスにする。
        ran(dir, &args);
        // 赤と青の差は最大 170。その 5% 以上、元の色と違う最も右の画素。
        // farthest_x は、いちばん右の変わった画素の x。9 は「違う」とみなす差の下限。reach.push(..) で Vec に足す。
        reach.push(farthest_x(&before, &exported_pixels(dir), 128, 9));
    }

    // reach[0] は弱い側、reach[1] は強い側の結果。{reach:?} は、Vec を Debug の形で出す。
    assert!(reach[0] > 15, "{reach:?}");
    assert!(reach[1] > reach[0] + 20, "{reach:?}");
}

#[test]
// D4: 筆の半径の外は変化0。画素ごとに違う画像で、直径 8（半径 4）の筆の通り道の外の画素が、8bit で 1 つも変わらない。変わった画素は bbox の中に収まる。
fn smudge_の筆の半径の外は変わらない() {
    let dir = Workdir::new("smudge_outside");
    init_patterned(&dir);
    let before = exported_pixels(&dir);

    // ran(&dir, &[...]) の、引数の配列を直接書く形。
    let line = ran(
        &dir,
        &[
            "smudge",
            "--points",
            "20.5,20.5 40.5,20.5",
            "--width",
            "8",
            "--strength",
            "0.8",
        ],
    );

    // changed_positions(前, 後, 幅) は、変わった画素の (x, y) の一覧を返す補助。
    let moved = changed_positions(&before, &exported_pixels(&dir), 60);
    // !moved.is_empty() は、変わった画素が 1 つは有ること。! は「でない」（説明済み）。
    assert!(!moved.is_empty());
    // 筆の位置は x が 20〜40 に切り下がり、半径 4 の筆の濃さは中心から 4 未満で正。だから x 17〜43、y 17〜23。
    // for (x, y) in moved は、Vec の要素を持ち主ごと取り出して回す。組を 2 つの名前に分ける。
    for (x, y) in moved {
        assert!(
            // (a..=b).contains(&x) は、b を含む範囲（説明済み）。&& は「かつ」。x が 17〜43 で、かつ y が 17〜23。
            (17..=43).contains(&x) && (17..=23).contains(&y),
            "({x}, {y})"
        );
    }
    // bbox は、位置 ±半径 4 に、終わりを含まない 1 を足した四角（x 16〜44、幅 29。y 16〜24、高さ 9）。変わった画素は、この中に収まる。
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 16, "y": 16, "w": 29, "h": 9})
    );
}

#[test]
// bbox は、線を囲む四角に筆の半径を足して、画像に切ったもの。画像の端で切れる。
fn smudge_の_bbox_は画像の端で切れる() {
    let dir = Workdir::new("smudge_clip");
    init_patterned(&dir);

    // 画像は 60×40。x は -10〜58、y は 1〜36 に切り下がり、半径 6 を足すと x -16〜64、y -5〜42。
    let line = ran(
        &dir,
        &[
            "smudge",
            "--points",
            "-9.5,1.5 58.5,36.5",
            "--width",
            "12",
            "--strength",
            "0.5",
            "--dry-run",
        ],
    );

    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 0, "y": 0, "w": 60, "h": 40})
    );
    assert_eq!(line["tiles"], 1);
}

#[test]
// --dry-run は何も書かず、bbox とタイル数だけ出す。本番と同じ bbox。
fn smudge_の_dry_run_は何も書かず_bbox_とタイル数だけ出す() {
    let dir = Workdir::new("smudge_dry");
    init_smudge_canvas(&dir);
    let before = snapshot(&dir.file(".paint"));

    // [&SMUDGE_LINE[..], &["--dry-run"]].concat() は、SMUDGE_LINE の全部に --dry-run をつないだ Vec を作る（[..] は全体のスライス。説明済み）。
    let output = dir.paint(&[&SMUDGE_LINE[..], &["--dry-run"]].concat());

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    let dry = stdout_json(&output);
    assert_eq!(dry["command"], "smudge");
    assert_eq!(dry["dry_run"], true);
    // dry-run の出力には、blob も project_revision も無い（何も書かないので）。
    assert!(dry.get("blob").is_none());
    assert!(dry.get("project_revision").is_none());
    // snapshot は、フォルダの中身の一覧。前と同じ（何も書かれていない）。
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 本番も動かして、dry-run の bbox と tiles が同じか比べる。
    let real = ran(&dir, &SMUDGE_LINE);
    assert_eq!(dry["bbox"], real["bbox"]);
    assert_eq!(dry["tiles"], real["tiles"]);
}

#[test]
// 期待する版が違えば終了コード 4（conflict）で何も書かない。dry-run でも同じ。合えば通る。
fn smudge_は期待する版が違えば終了コード4で何も書かない() {
    let dir = Workdir::new("smudge_revision");
    init_smudge_canvas(&dir);
    let before = snapshot(&dir.file(".paint"));

    // for extra in [a, b] は、追加の引数（スライス）を 1 つずつ回す。&[...][..] は、配列を借りてスライスにそろえる書き方（説明済み）。
    for extra in [
        &["--expected-revision", "9"][..],
        &["--expected-revision", "9", "--dry-run"][..],
    ] {
        // [&SMUDGE_LINE[..], extra].concat() は、SMUDGE_LINE のあとに extra をつないだ Vec。
        let output = dir.paint(&[&SMUDGE_LINE[..], extra].concat());

        // 終了コード 4（競合）。{extra:?} は、落ちたとき、どの追加の引数かを出す。
        assert_eq!(output.status.code(), Some(4), "{extra:?}");
        // 標準出力は空（何も出さない）。
        assert!(output.stdout.is_empty());
        // error_json は、標準エラーの JSON を読む補助。["error"]["kind"] で、エラーの種類を取り出す。
        assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 版 1（init 直後の版）を期待すれば、通る。
    let output = dir.paint(&[&SMUDGE_LINE[..], &["--expected-revision", "1"]].concat());
    assert_eq!(output.status.code(), Some(0));
}

#[test]
// 点が 2 個未満・続けて同じ点・width が 1〜500 の外・strength が 0 以下か 1 超・NaN・計算量の上限超え・画像に届かない、は終了コード 2 で何も書かない。--dry-run でも同じ。
fn smudge_の入力の誤りは終了コード2で何も書かない() {
    let dir = Workdir::new("smudge_bad");
    init_smudge_canvas(&dir);
    let before = snapshot(&dir.file(".paint"));
    // (points, width, strength)。画像は 128×41。
    // bad は、(points, width, strength) の組の配列。どれも断られるはずの入力。
    let bad = [
        // 点が 1 個。
        ("10,10", "5", "0.5"),
        // 続けて同じ点。
        ("10,10 10,10 50,20", "5", "0.5"),
        ("10,10 50,20 50,20", "5", "0.5"),
        // width が 1〜500 の外。
        ("10,10 50,20", "0", "0.5"),
        ("10,10 50,20", "0.99", "0.5"),
        ("10,10 50,20", "500.5", "0.5"),
        ("10,10 50,20", "-3", "0.5"),
        ("10,10 50,20", "NaN", "0.5"),
        // strength が 0 以下か 1 超。
        ("10,10 50,20", "5", "0"),
        ("10,10 50,20", "5", "-0.5"),
        ("10,10 50,20", "5", "1.01"),
        ("10,10 50,20", "5", "NaN"),
        // 点が NaN・無限・座標の上限（1e9）の外。
        ("NaN,10 50,20", "5", "0.5"),
        ("10,inf 50,20", "5", "0.5"),
        ("10,10 5e9,20", "5", "0.5"),
        // 計算量の上限（筆の位置の数 × 筆の四角の画素数が 2^30）超え。直径 500 の四角は 501×501 画素で、筆の位置が 4,277 を超える。
        ("0,5 5000,5", "500", "0.5"),
        // 太さ 1 で長さ 1e9 の線は、dry-run でも終了コード 2（足し算の判定そのものは domain のテストで確かめる）。
        ("0,0 1000000000,0", "1", "0.5"),
        // 変わる所（線を囲む四角に筆の半径を足したもの）が画像に届かない。
        ("500,500 600,500", "5", "0.5"),
        ("-100,20 -50,20", "5", "0.5"),
    ];

    // for (points, width, strength) in bad は、組を 3 つの名前に分けて回す。
    for (points, width, strength) in bad {
        // [&[][..], &["--dry-run"][..]] は、追加の引数なし（空）と --dry-run の 2 通り（説明済み）。
        for extra in [&[][..], &["--dry-run"][..]] {
            // 引数の配列を組み立てる。[&[...][..], extra].concat() で、固定の引数のあとに extra をつなぐ。points・width・strength は &str。
            let args = [
                &[
                    "smudge",
                    "--points",
                    points,
                    "--width",
                    width,
                    "--strength",
                    strength,
                ][..],
                extra,
            ]
            .concat();

            let output = dir.paint(&args);

            // 終了コード 2（入力の誤り）。{args:?} は、落ちたとき、どの引数かを出す。
            assert_eq!(output.status.code(), Some(2), "{args:?}");
            assert!(output.stdout.is_empty(), "{args:?}");
            // kind は invalid_input（入力の誤り）。clap が断る usage とは別。
            assert_eq!(
                error_json(&output)["error"]["kind"],
                "invalid_input",
                "{args:?}"
            );
        }
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 引数が足りない・読めないのは、clap が断る引数の誤り（終了コード 2、kind は usage）。
fn smudge_の引数の欠けと読めない値は終了コード2で何も書かない() {
    let dir = Workdir::new("smudge_usage");
    init_smudge_canvas(&dir);
    let before = snapshot(&dir.file(".paint"));
    // [&[&str]; 6] は、文字の並び（スライス）を 6 つ並べた配列。引数の個数が違っても、同じ型にそろう（説明済み）。
    let cases: [&[&str]; 6] = [
        // --points が無い。
        &["smudge", "--width", "9", "--strength", "0.9"],
        // --width が無い。
        &["smudge", "--points", "1,1 9,9", "--strength", "0.9"],
        // --strength が無い。
        &["smudge", "--points", "1,1 9,9", "--width", "9"],
        // --points が数に読めない（a,b）。
        &[
            "smudge",
            "--points",
            "a,b c,d",
            "--width",
            "9",
            "--strength",
            "0.9",
        ],
        // --width が数に読めない（x）。
        &[
            "smudge",
            "--points",
            "1,1 9,9",
            "--width",
            "x",
            "--strength",
            "0.9",
        ],
        // --strength が数に読めない（x）。
        &[
            "smudge",
            "--points",
            "1,1 9,9",
            "--width",
            "9",
            "--strength",
            "x",
        ],
    ];

    // for args in cases は、スライスを 1 つずつ回す。
    for args in cases {
        // args は &[&str] なので、そのまま dir.paint に渡せる。
        let output = dir.paint(args);

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        // kind は usage（clap が断る、引数の誤り）。
        assert_eq!(error_json(&output)["error"]["kind"], "usage", "{args:?}");
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 点は 1,000 個まで。1,001 個は終了コード 2。端の値（width 1・500、strength 1）は通る。
fn smudge_の点の数の上限は千個で_width_と_strength_の端は通る() {
    let dir = Workdir::new("smudge_limits");
    init_smudge_canvas(&dir);
    // let points = |count: u32| { ... } は、変数に入れたクロージャ。|count: u32| は、引数の型を書いた形。count 個の点を、"x,y x,y ..." の文にして返す。
    let points = |count: u32| {
        // (0..count).map(|index| ...) は、0 から count の手前までの番号 index を、1 つずつ点の文に変える。
        (0..count)
            // format!("{},{}", x, y) は "x,y" の文字にする。2 + index % 2 * 30 は、% と * が先（左から）に計算されるので、2 か 32。3 + index % 14 は、3〜16。
            .map(|index| format!("{},{}", 2 + index % 2 * 30, 3 + index % 14))
            // .collect::<Vec<_>>() で Vec<String> に集める（説明済み）。
            .collect::<Vec<_>>()
            // .join(" ") は、Vec<String> の要素を、空白でつないで 1 つの String にする。これが --points に渡す文。クロージャの最後の式なので、戻り値。
            .join(" ")
    };
    // let dry = |points: &str, width: &str, strength: &str| { ... } は、引数が 3 つで型を書いたクロージャ。--dry-run で動かして、終了コードだけを返す。クロージャは、外の変数（dir）を借りて使える。
    let dry = |points: &str, width: &str, strength: &str| {
        // dir.paint(&[ ... ]) は、引数を配列で書いて借りる。
        dir.paint(&[
            "smudge",
            "--points",
            points,
            "--width",
            width,
            "--strength",
            strength,
            "--dry-run",
        ])
        // .status.code() で、終了コード（Option<i32>）を取り出す。クロージャの最後の式なので、戻り値。
        .status
        .code()
    };

    // &points(1001) は、1,001 個の点の文字（String）を借りて、&str として渡す。点が 1,001 個なので、終了コード 2。
    assert_eq!(dry(&points(1001), "1", "0.5"), Some(2));
    // 1,000 個なら通る（終了コード 0）。
    assert_eq!(dry(&points(1000), "1", "0.5"), Some(0));
    // width 1 と strength 1 は、端の値で通る。
    assert_eq!(dry("10,10 50,20", "1", "1"), Some(0));
    // width 500 と、ごく小さい strength も通る。
    assert_eq!(dry("10,10 50,20", "500", "0.0001"), Some(0));
}

#[test]
// プロジェクトが無ければ 3、blob が壊れていれば 5、書く側が排他ロックを持っていれば 4。
fn smudge_は_paint_が無い_blob_が壊れた_ロック中を断り何も書かない() {
    // init しない（.paint が無い）フォルダで動かす。終了コード 3（対象なし）。
    let missing = Workdir::new("smudge_missing");
    assert_eq!(missing.paint(&SMUDGE_LINE).status.code(), Some(3));

    let broken = Workdir::new("smudge_corrupt");
    init_smudge_canvas(&broken);
    // init した blob の名前を取り出す。
    let name = blob_names(&broken).remove(0);
    // broken.file(".paint/blobs").join(&name) は、道（PathBuf）に名前をつなげる。blob のファイルの道。
    let path = broken.file(".paint/blobs").join(&name);
    // fs::read は、ファイルをバイト列（Vec<u8>）で読む。mut は、書き換えるため。
    let mut bytes = fs::read(&path).expect("読める");
    // bytes[0] ^= 1 は、最初のバイトのビットを反転する（説明済み）。ハッシュが合わなくなる。
    bytes[0] ^= 1;
    // fs::write(道, 中身) で、壊した中身を書き戻す。
    fs::write(&path, bytes).expect("書ける");
    // 壊したあとの .paint の中身を控える。
    let before = snapshot(&broken.file(".paint"));
    let output = broken.paint(&SMUDGE_LINE);
    // blob の中身がハッシュと違うので、終了コード 5。
    assert_eq!(output.status.code(), Some(5));
    // 何も書かれていない。
    assert_eq!(snapshot(&broken.file(".paint")), before);

    let locked = Workdir::new("smudge_locked");
    init_smudge_canvas(&locked);
    // lock ファイルを開く（説明済み）。
    let lock = fs::File::open(locked.file(".paint/lock")).expect("開ける");
    // lock() は、排他ロックを取る（説明済み）。lock の変数が生きている間は、ロックを持ち続ける。書く paint は取れず、終了コード 4。
    lock.lock().expect("ロックを取れる");
    assert_eq!(locked.paint(&SMUDGE_LINE).status.code(), Some(4));
}

#[test]
// apply の smudge の行は、コマンドを 1 つずつ動かしたのと同じ project.json・ログ・blob を作る。
fn apply_の_smudge_はコマンドを順に動かしたのと同じ結果になる() {
    // together は apply でまとめて動かす側、one_by_one はコマンドを 1 つずつ動かす側。
    let together = Workdir::new("smudge_apply_a");
    let one_by_one = Workdir::new("smudge_apply_b");
    init_smudge_canvas(&together);
    init_smudge_canvas(&one_by_one);
    // write_ops(&dir, 文) は、ops.ndjson に文を書く補助。r##"..."## の中は、1 行 1 操作の JSON（NDJSON）。
    write_ops(
        &together,
        r##"{"op":"smudge","points":[[10.5,20.5],[60.5,20.5]],"width":9,"strength":0.9}
{"op":"smudge","points":[[60,30],[20,10],[100,25]],"width":15,"strength":0.5}
"##,
    );

    // apply ops.ndjson で、2 つの操作をまとめて動かす。結果の 1 行（JSON）を line に受ける。
    let line = ran(&together, &["apply", "ops.ndjson"]);
    // 同じ 2 つの操作を、smudge コマンドで 1 つずつ動かす。1 つ目。
    ran(
        &one_by_one,
        &[
            "smudge",
            "--points",
            "10.5,20.5 60.5,20.5",
            "--width",
            "9",
            "--strength",
            "0.9",
        ],
    );
    // 2 つ目。
    ran(
        &one_by_one,
        &[
            "smudge",
            "--points",
            "60,30 20,10 100,25",
            "--width",
            "15",
            "--strength",
            "0.5",
        ],
    );

    // project_snapshot は、.paint の中身から views と lock を除いた一覧（説明済み）。まとめた結果と、1 つずつの結果が同じ。
    assert_eq!(project_snapshot(&together), project_snapshot(&one_by_one));
    // ops は 2 つ。
    assert_eq!(line["ops"], 2);
    // 版は init の 1 から 2 つ進んで 3。
    assert_eq!(line["project_revision"], 3);
    // steps[1] は 2 つ目の操作。line は、ops.ndjson の行番号（2 行目）。
    assert_eq!(line["steps"][1]["line"], 2);
}

#[test]
// apply の --dry-run は何も書かず、操作の範囲を出す。
fn apply_の_smudge_の_dry_run_は何も書かず筆の範囲を出す() {
    let dir = Workdir::new("smudge_apply_dry");
    init_smudge_canvas(&dir);
    // ops.ndjson に 1 行（1 つの操作）を書く。
    write_ops(
        &dir,
        r##"{"op":"smudge","points":[[10.5,20.5],[120.5,20.5]],"width":9,"strength":0.9}
"##,
    );
    let before = snapshot(&dir.file(".paint"));

    // ran で、apply の --dry-run を動かす（説明済み）。
    let line = ran(&dir, &["apply", "ops.ndjson", "--dry-run"]);

    // dry_run は true。
    assert_eq!(line["dry_run"], true);
    assert_eq!(
        line["bbox"],
        serde_json::json!({"x": 5, "y": 15, "w": 121, "h": 11})
    );
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// apply の smudge の行の誤り（項目の欠け・形の違う値・知らない項目・入力の誤り）は、行番号つきの終了コード 2 で、何も書かない。
fn apply_の_smudge_の誤りは行番号つきの終了コード2で何も書かない() {
    let dir = Workdir::new("smudge_apply_bad");
    init_smudge_canvas(&dir);
    let before = snapshot(&dir.file(".paint"));
    // bad は、誤りの行（&str）の配列。どれも 1 か所だけ誤っている。
    let bad = [
        // strength が無い。
        r##"{"op":"smudge","points":[[10,10],[50,20]],"width":5}"##,
        // width が無い。
        r##"{"op":"smudge","points":[[10,10],[50,20]],"strength":0.5}"##,
        // width が文字。
        r##"{"op":"smudge","points":[[10,10],[50,20]],"width":"5","strength":0.5}"##,
        // 点が 3 つの数（[x, y] でない）。
        r##"{"op":"smudge","points":[[10,10,1],[50,20]],"width":5,"strength":0.5}"##,
        // 知らない項目（widths は stroke の名前）。
        r##"{"op":"smudge","points":[[10,10],[50,20]],"widths":[5],"strength":0.5}"##,
        // 点が 1 個。
        r##"{"op":"smudge","points":[[10,10]],"width":5,"strength":0.5}"##,
        // 同じ点が続く。
        r##"{"op":"smudge","points":[[10,10],[10,10]],"width":5,"strength":0.5}"##,
        // width が 500 を超える。
        r##"{"op":"smudge","points":[[10,10],[50,20]],"width":501,"strength":0.5}"##,
        // strength が 0。
        r##"{"op":"smudge","points":[[10,10],[50,20]],"width":5,"strength":0}"##,
        // 筆が画像の外。
        r##"{"op":"smudge","points":[[500,500],[600,500]],"width":5,"strength":0.5}"##,
    ];

    // for text in bad は、誤りの行を 1 つずつ回す。
    for text in bad {
        // write_ops で、1 行目に正しい行（checkpoint）、2 行目に誤りの行を置いたファイルを書く。{{ と }} は、{ と } の文字そのもの（説明済み）。\" は、文字列の中の " 。
        write_ops(&dir, &format!("{{\"op\":\"checkpoint\"}}\n{text}\n"));

        // apply ops.ndjson を動かす。
        let output = dir.paint(&["apply", "ops.ndjson"]);

        assert_eq!(output.status.code(), Some(2), "{text}");
        // error_json(&output)["error"]["line"] は、誤りの行番号。JSON の数 2 と比べる。
        assert_eq!(error_json(&output)["error"]["line"], 2, "{text}");
        // 何も書かれていない。
        assert_eq!(snapshot(&dir.file(".paint")), before, "{text}");
    }
}

#[test]
// 空のフォルダで `paint apply log.ndjson --blobs <元>/.paint/blobs` を動かすと、project.json・ログ・blob・書き出した画素が、元と同じになる。
fn 空のフォルダで_smudge_のログを再生すると元と同じになる() {
    // original は元のフォルダ、empty は再生先の空のフォルダ。
    let original = Workdir::new("smudge_replay_original");
    let empty = Workdir::new("smudge_replay_empty");
    // 画素ごとに違う画像で始める。
    init_patterned(&original);
    // 1 つ目の smudge（折れ線）。
    ran(
        &original,
        &[
            "smudge",
            "--points",
            "6,14 14,4 26,16 44,6",
            "--width",
            "11",
            "--strength",
            "0.85",
        ],
    );
    // 2 つ目の smudge（strength 1 は端の値）。
    ran(
        &original,
        &[
            "smudge",
            "--points",
            "10,30 50,32",
            "--width",
            "4.5",
            "--strength",
            "1",
        ],
    );
    // fs::copy(元, 先) は、ファイルを複製する。original の log.ndjson を empty に置く。expect で Err なら落とす。
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson")).expect("複製できる");
    // relative_blobs は、empty から original の blobs へ行く相対パスを作る補助（説明済み）。
    let blobs = relative_blobs(&original);

    // replay_args(&blobs) は、apply log.ndjson --blobs <道> の引数 4 つ（[&str; 4]）を作る補助。
    let line = ran(&empty, &replay_args(&blobs));
    // 元と再生した側の、両方で export して PNG を書き出す。
    ran(&original, &["export", "out.png"]);
    ran(&empty, &["export", "out.png"]);

    // project.json・ログ・blob が同じ。
    assert_eq!(project_snapshot(&empty), project_snapshot(&original));
    // read_png は (幅, 高さ, 画素) の組を返すので、組どうしを比べる。
    assert_eq!(
        read_png(&empty.file("out.png")),
        read_png(&original.file("out.png"))
    );
    // line["replay"] は true。
    assert_eq!(line["replay"], true);
    // 操作は、init と smudge 2 つの 3 つ。
    assert_eq!(line["ops"], 3);
    // 警告は空の配列。json!([]) は、空の JSON の配列。
    assert_eq!(line["warnings"], serde_json::json!([]));
}

#[test]
// 旧版の paint が知らない op は、終了コード 2 で止まる（既存の仕組み）。smudge の行を知らない版の代わりに、知らない名前の行で確かめる。
fn 知らない_op_に変えた_smudge_のログの行は終了コード2で止まり何も残さない() {
    let original = Workdir::new("smudge_unknown_original");
    let empty = Workdir::new("smudge_unknown_empty");
    init_smudge_canvas(&original);
    ran(&original, &SMUDGE_LINE);
    // fs::read_to_string は、ファイルを文字で読む。
    let log = fs::read_to_string(original.file(".paint/log.ndjson")).expect("読める");
    // log.replace(前, 後) は、文字を置き換えた新しい String を返す。文字列の中の " は \" と書く。op の名前を、知らない名前（finger）に変えたログを書く。
    fs::write(
        empty.file("log.ndjson"),
        log.replace("\"op\":\"smudge\"", "\"op\":\"finger\""),
    )
    .expect("書ける");

    // replay_args(&relative_blobs(&original)) で、再生の引数を作る。
    let output = empty.paint(&replay_args(&relative_blobs(&original)));

    assert_eq!(output.status.code(), Some(2));
    // ヘッダ・init・その行の 3 行目で止まる。
    assert_eq!(error_json(&output)["error"]["line"], 3);
    // !empty.file(".paint").exists() は、.paint が無いこと（説明済み）。
    assert!(!empty.file(".paint").exists());
}

// ここから、曲線の直線の数・太さの個数・座標の上限の E2E。

// x を ±1,000,000,000（座標の上限）に交互に振り、y を 0 から増やした、1,000 個の点（"x,y x,y ..."）。続けて同じ点にならず、点の数の上限には収まるが、曲線を割った直線は巨大になる。
// 引数は無く、-> String で文字列（持ち主のある文字）を返す。下の式の最後（; なし）が戻り値。
fn ping_pong_points() -> String {
    // 0..1000_i64 は 0 から 999 までの範囲。_i64 は、数を i64（負の数も入る 64 ビットの整数）と決める書き方（region.rs の _u32 と同じ）。map で番号 index ごとに文字を作り、最後に 1 つの文字につなぐ。
    (0..1000_i64)
        .map(|index| {
            // |index| { ... } は、{ } で書いたクロージャ（説明済み）。let x = if 条件 { 値 } else { 値 }; は、if が値になる形（stroke.rs で説明済み）。偶数番目は上限、奇数番目は負の上限。1_000_000_000 の _ は桁の区切り（color.rs で説明済み）。
            let x = if index % 2 == 0 {
                1_000_000_000
            } else {
                -1_000_000_000
            };
            // format! は文字を組み立てるマクロ。{x} と {index} は、変数の値をそのまま埋める。"x,y" の形の文字になる。クロージャの最後の式（; なし）なので、これが map の値。
            format!("{x},{index}")
        })
        // collect::<Vec<_>>() は、集め先を Vec と書く（::<型> は project_json.rs で説明済み。_ は中の型を Rust に決めさせる）。ここは Vec<String>。
        // join(" ") は、Vec<String> の要素を空白でつないで 1 つの String にする（説明済み）。
        .collect::<Vec<_>>()
        .join(" ")
}

// ping_pong_points と同じ点を、JSON の配列（[[x,y],...]）の文にする。
// -> String は、持ち主のある文字列を返す型。
fn ping_pong_json() -> String {
    // ping_pong_points() が返した "x,y x,y ..." を、メソッドをつなげて加工する。
    let pairs = ping_pong_points()
        // split(' ') は、空白 1 文字（' ' はシングルクォートで 1 文字を書く）で区切って、部分の文字（&str）を 1 つずつ出す。
        .split(' ')
        // 各部分 "x,y" を "[x,y]" にする。format! の中の [ ] は、ただの文字。
        .map(|pair| format!("[{pair}]"))
        // collect と join は上と同じ形。ここは "," でつなぐので、"[x,y],[x,y],..." になる。
        .collect::<Vec<_>>()
        .join(",");
    // 最後の式。全体を [ ] で包んで、JSON の配列の文字にする。
    format!("[{pairs}]")
}

// 引数と apply の 1 行を、本番と --dry-run の両方で動かし、全部が invalid_input（終了コード 2）で、何も書かず、すぐ（10 秒以内）止まることを確かめる。
// dir: &Workdir は、Workdir を借りる。args: &[&str] は、文字（&str）の並びを借りる型。op: &str は、借りた文字。戻り値が無い関数（() を返す）。
fn assert_refused_quickly(dir: &Workdir, args: &[&str], op: &str) {
    // snapshot は、フォルダの中身（名前とバイト）を比べられる形にする補助（説明済み）。&dir.file(..) は、道を借りて渡す。あとで同じか比べる。
    let before = snapshot(&dir.file(".paint"));
    // Instant::now() は、いまの時刻。あとの started.elapsed() で、ここからの経過時間が分かる。
    let started = Instant::now();

    // for 変数 in [A, B] は、配列の要素を 1 つずつ取り出して繰り返す。&[][..] は、空の並び（要素が 0 個の &[&str]）、&["--dry-run"][..] は、1 個だけの並び。どちらも [..] を付けて、型を &[&str] にそろえる。1 周目は本番、2 周目は --dry-run。
    for extra in [&[][..], &["--dry-run"][..]] {
        // [args, extra].concat() は、2 つの並びを 1 つの Vec<&str> につなぐ（説明済み）。& で借りて、dir.paint の引数の &[&str] にする。
        let output = dir.paint(&[args, extra].concat());
        // status.code() は終了コード（Option<i32>。シグナルで終わると None）。Some(2) は、コードが 2。3 つ目の引数は、落ちたときに出す文（{extra:?} は Debug の形で埋める）。
        assert_eq!(output.status.code(), Some(2), "{extra:?}");
        // stdout は、標準出力のバイト列。is_empty() は、空なら true。何も出していないことを確かめる。
        assert!(output.stdout.is_empty(), "{extra:?}");
        // error_json は、標準エラーを JSON の値（Value）にする補助（説明済み）。["error"]["kind"] で、入れ子の値を取り出し、文字 "invalid_input" と比べる（Value は文字と == で比べられる）。assert_eq! の引数を、1 行に 1 つずつ書いた形。
        assert_eq!(
            error_json(&output)["error"]["kind"],
            "invalid_input",
            "{extra:?}"
        );

        // write_ops は、ops.ndjson を書く補助（説明済み）。format!("{op}\n") は、op の文の後ろに改行（\n）を足した文字。& で借りて渡す。
        write_ops(dir, &format!("{op}\n"));
        // &["apply", "ops.ndjson"][..] は、文字の配列を並びとして借りる（上の &["--dry-run"][..] と同じ）。それと extra を concat でつなぐ。
        let applied = dir.paint(&[&["apply", "ops.ndjson"][..], extra].concat());
        // 上の output と同じ確かめ。apply でも、終了コードが 2。
        assert_eq!(applied.status.code(), Some(2), "apply {extra:?}");
        // 上と同じ形。apply の標準エラーも、kind が invalid_input。
        assert_eq!(
            error_json(&applied)["error"]["kind"],
            "invalid_input",
            "apply {extra:?}"
        );
    }

    // started.elapsed() は、started からの経過時間（Duration）。Duration::from_secs(10) は 10 秒。比べて、10 秒より短いか。
    assert!(started.elapsed() < Duration::from_secs(10));
    // もう一度 snapshot して、最初の before と同じか。Vec どうしを assert_eq! で比べる（何も書いていない）。
    assert_eq!(snapshot(&dir.file(".paint")), before);
}

#[test]
// 座標が上限の点を 1,000 個行き来させる stroke は、曲線を割った直線が 65,536 本を超えるので、終了コード 2 ですぐ止まる（コマンド・--dry-run・apply）。
fn stroke_は座標が上限の点を行き来させると直線が多すぎて終了コード2ですぐ止まる() {
    // Workdir::new(名前) は、空の一時フォルダを作る（説明済み）。init_back は、40×20 の画像を init する補助（説明済み）。
    let dir = Workdir::new("limit_stroke_curve");
    init_back(&dir);
    // format!(書式, 値) の書式の {} に、あとの引数（ping_pong_json() の文）が入る。{{ と }} は { と } の 1 文字（ops_json.rs で説明済み）。r##"..."## は、中に " や # を書ける文字列（説明済み）。
    let op = format!(
        r##"{{"op":"stroke","points":{},"widths":[1],"color":"#ff0000","feather":0}}"##,
        ping_pong_json()
    );

    // 引数は 3 つ。&dir は Workdir を借りる。&[ ... ] は、文字の配列を借りて &[&str] にする（配列の要素 &ping_pong_points() は、返ってきた String を借りた形で、&str として使える）。&op は、op（String）を借りる。
    assert_refused_quickly(
        &dir,
        &[
            "stroke",
            "--points",
            &ping_pong_points(),
            "--width",
            "1",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        &op,
    );
}

#[test]
// smudge も同じ。
fn smudge_は座標が上限の点を行き来させると直線が多すぎて終了コード2ですぐ止まる() {
    let dir = Workdir::new("limit_smudge_curve");
    // init_smudge_canvas は、smudge 用の画像を init する補助（説明済み）。op の作り方は、上の stroke と同じ形。
    init_smudge_canvas(&dir);
    let op = format!(
        r##"{{"op":"smudge","points":{},"width":5,"strength":0.5}}"##,
        ping_pong_json()
    );

    assert_refused_quickly(
        &dir,
        &[
            "smudge",
            "--points",
            &ping_pong_points(),
            "--width",
            "5",
            "--strength",
            "0.5",
        ],
        &op,
    );
}

#[test]
// region add --smooth も同じ（閉じた輪の合計）。
fn region_add_の_smooth_は座標が上限の点を行き来させると直線が多すぎて終了コード2ですぐ止まる() {
    let dir = Workdir::new("limit_smooth_curve");
    // init_wide は、幅の広い画像を init する補助（説明済み）。r#"..."# は、中に " を書ける文字列（説明済み）。{{ と }} は { と } の 1 文字なので、入れ子の JSON の { } が、そのまま文字になる。
    init_wide(&dir);
    let op = format!(
        r#"{{"op":"region_add","region":{{"polygon":{},"feather":0,"smooth":true}}}}"#,
        ping_pong_json()
    );

    assert_refused_quickly(
        &dir,
        &[
            "region",
            "add",
            "--polygon",
            &ping_pong_points(),
            "--feather",
            "0",
            "--smooth",
        ],
        &op,
    );
}

#[test]
// 太さ（--width、apply の widths）は 1,000 個まで。1,000 個は通り、1,001 個は終了コード 2 で、何も書かない。
fn stroke_の太さは千個まで() {
    let dir = Workdir::new("limit_widths");
    init_back(&dir);
    let before = snapshot(&dir.file(".paint"));
    // クロージャ。引数の型は : で書く（|count: usize|）。vec!["1"; count] は、"1" を count 個並べた Vec<&str>。join(",") でつなぐと、"1,1,1,..."。
    let widths = |count: usize| vec!["1"; count].join(",");
    // クロージャを変数 command に入れる（説明済み）。外の dir と widths を借りて使う。{ } のブロックで、最後の式が戻り値。count は太さの個数、extra は追加の引数（--dry-run なら入れる）。
    let command = |count: usize, extra: &[&str]| {
        // クロージャ widths を、関数と同じ形で呼ぶ。text は String。
        let text = widths(count);
        dir.paint(
            // &text は、String を借りて &str にする（文字の配列の中に並べる）。&[ &[...][..], extra ].concat() は、固定の引数と extra をつなぐ形（assert_refused_quickly と同じ）。
            &[
                &[
                    "stroke",
                    "--points",
                    "8,10 32,10",
                    "--width",
                    &text,
                    "--color",
                    "#ff0000",
                    "--feather",
                    "0",
                ][..],
                extra,
            ]
            .concat(),
        )
        // paint の結果から、終了コード（Option<i32>）だけを取り出して、クロージャの戻り値にする。
        .status
        .code()
    };
    // command と同じ形のクロージャ。こちらは、ops.ndjson に stroke の 1 行を書いて、apply で動かす。
    let apply = |count: usize, extra: &[&str]| {
        write_ops(
            &dir,
            &format!(
                r##"{{"op":"stroke","points":[[8,10],[32,10]],"widths":[{}],"color":"#ff0000","feather":0}}"##,
                // format! の {} に、widths(count) の文（"1,1,1,..."）が入る。
                widths(count)
            ),
        );
        dir.paint(&[&["apply", "ops.ndjson"][..], extra].concat())
            .status
            .code()
    };

    // &["--dry-run"][..] は、1 個の文字の配列を、並びとして借りた形（&[&str]）。変数 dry に入れて、何度も使う。
    let dry = &["--dry-run"][..];
    // command(個数, 追加の引数) は、終了コード（Option<i32>）を返す。Some(0) は成功。1000 個は通る。
    assert_eq!(command(1000, dry), Some(0));
    // Some(2) は、入力の誤り。1001 個は断られる。
    assert_eq!(command(1001, dry), Some(2));
    assert_eq!(apply(1000, dry), Some(0));
    assert_eq!(apply(1001, dry), Some(2));
    // &[] は、空の並び（追加の引数なし = 本番）。型は、クロージャの引数 extra: &[&str] から決まる。
    assert_eq!(command(1001, &[]), Some(2));
    assert_eq!(apply(1001, &[]), Some(2));
    // 断られた 4 回では、何も書いていない（before と同じ）。
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // 最後に、本番で 1000 個を動かすと成功（Some(0)）する。
    assert_eq!(command(1000, &[]), Some(0));
}

#[test]
// gradient の start・end の座標は、絶対値が 1,000,000,000（region add と同じ上限）まで。ちょうどは通り、超えると終了コード 2。
fn gradient_の座標は上限ちょうどまで通り超えると終了コード2() {
    let dir = Workdir::new("limit_gradient_coord");
    // init_with_whole は、範囲 r1（画像全体）を足した画像を作る補助（説明済み）。
    init_with_whole(&dir);
    let before = snapshot(&dir.file(".paint"));
    // どちらも、終了コードだけを返す。
    let command = |start: &str, end: &str, extra: &[&str]| {
        // args と points は、文字の配列（[&str; 5] と [&str; 4]）。points の start と end は、クロージャの引数（&str）なので、配列の要素の型がそろう。
        let args = ["gradient", "--region", "r1", "--colors", "#ff0000 #0000ff"];
        let points = ["--start", start, "--end", end];
        // &args[..] は、配列の全部を並びとして借りる（説明済み）。3 つの並びを concat で 1 つの Vec<&str> につなぎ、& で借りて dir.paint に渡す。
        dir.paint(&[&args[..], &points[..], extra].concat())
            .status
            .code()
    };
    // format! の {start} と {end} は、変数をそのまま埋める。[{start}] で JSON の配列になる（例: [-1000000001,10]）。{{ と }} は { と } の 1 文字。
    let apply = |start: &str, end: &str, extra: &[&str]| {
        write_ops(
            &dir,
            &format!(
                r##"{{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"shape":"linear","start":[{start}],"end":[{end}]}}"##
            ),
        );
        dir.paint(&[&["apply", "ops.ndjson"][..], extra].concat())
            .status
            .code()
    };

    // dry は、--dry-run だけの並び（&[&str]）。作り方は、上の stroke の太さのテストと同じ。
    let dry = &["--dry-run"][..];
    // for extra in [dry, &[][..]] は、dry（--dry-run）と、空の並び（本番）を 1 つずつ取り出す（&[][..] は、型を dry と同じ &[&str] にそろえた空の並び）。
    for extra in [dry, &[][..]] {
        // ここから 4 つは、start・end の x または y が、上限 1,000,000,000 を 1 だけ超える（command は引数、apply は ops.ndjson の 1 行）。Some(2) は、入力の誤り。
        assert_eq!(command("0.5,10", "1000000001,10", extra), Some(2));
        assert_eq!(command("0.5,1000000001", "39.5,10", extra), Some(2));
        assert_eq!(apply("-1000000001,10", "39.5,10", extra), Some(2));
        assert_eq!(apply("0.5,10", "39.5,-1000000001", extra), Some(2));
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // ちょうど上限は通る。
    // ちょうど上限（負も）は、--dry-run なら Some(0)（成功）。
    assert_eq!(command("-1000000000,10", "1000000000,10", dry), Some(0));
    // apply でも、同じ。assert_eq! の引数を、1 行に 1 つずつ書いた形（長いので rustfmt が折り返す）。
    assert_eq!(
        apply("-1000000000,10", "1000000000,-1000000000", dry),
        Some(0)
    );
    // 最後に、本番（&[]）でも通る。
    assert_eq!(command("-1000000000,10", "1000000000,10", &[]), Some(0));
}

#[test]
// clone の source・dest の座標も同じ。移した四角は画像に重なる差（10, 1）にしてあるので、座標の上限だけで断られる。rotate は上限の対象外。
fn clone_の座標は上限ちょうどまで通り超えると終了コード2() {
    let dir = Workdir::new("limit_clone_coord");
    // init_opaque_with_region は、不透明な画像と範囲 r1 を作る補助（説明済み）。
    init_opaque_with_region(&dir, "0");
    let before = snapshot(&dir.file(".paint"));
    // このクロージャは、Output（終了コード・標準出力・標準エラー）をそのまま返す。stroke の command と違い、.status.code() を付けない。
    let command = |source: &str, dest: &str, extra: &[&str]| {
        dir.paint(
            &[
                // [..] は、配列の全部を並びとして借りる（説明済み）。source と dest は、クロージャの引数の文字（&str）。
                &[
                    "clone", "--region", "r1", "--source", source, "--dest", dest,
                ][..],
                extra,
            ]
            .concat(),
        )
    };
    // command と同じ形のクロージャで、ops.ndjson に clone の 1 行を書いて apply で動かす。Output を返す。
    let apply = |source: &str, dest: &str, extra: &[&str]| {
        write_ops(
            &dir,
            &format!(r#"{{"op":"clone","region":"r1","source":[{source}],"dest":[{dest}]}}"#),
        );
        dir.paint(&[&["apply", "ops.ndjson"][..], extra].concat())
    };

    let dry = &["--dry-run"][..];
    for extra in [dry, &[][..]] {
        // source が上限を超える。
        // over は Output。status.code() と error_json で、続けて確かめる。
        let over = command("1000000001,9", "999999991,8", extra);
        assert_eq!(over.status.code(), Some(2), "{extra:?}");
        // Value の入れ子の値を、文字と比べる（上と同じ形）。
        assert_eq!(error_json(&over)["error"]["kind"], "invalid_input");
        // dest が上限を超える。
        assert_eq!(
            // クロージャの戻り値（Output）から、そのまま .status.code() をつなぐ。
            command("1000000000,9", "1000000001,8", extra).status.code(),
            Some(2),
            "{extra:?}"
        );
        // apply でも、負の側も断る。
        assert_eq!(
            // apply でも、負の側が上限を超えたら、Some(2)。
            apply("-1000000001,9", "-1000000011,8", extra).status.code(),
            Some(2),
            "{extra:?}"
        );
    }
    assert_eq!(snapshot(&dir.file(".paint")), before);
    // ちょうど上限は通る。
    assert_eq!(
        // ちょうど上限は、--dry-run なら通る（Some(0)）。
        command("1000000000,9", "999999990,8", dry).status.code(),
        Some(0)
    );
    assert_eq!(
        // apply でも、負の側のちょうど上限は通る。
        apply("-999999990,9", "-1000000000,8", dry).status.code(),
        Some(0)
    );
    assert_eq!(
        // 本番（&[]）でも通る。
        command("1000000000,9", "999999990,8", &[]).status.code(),
        Some(0)
    );
}

#[test]
// ログの stroke の行の点が行き来して直線が多すぎるとき、太さが 1,001 個のとき、再生は終了コード 2 で止まり、何も残さない。
fn ログの_stroke_の直線が多すぎるか太さが千個を超えると再生は終了コード2で止まる() {
    // original は、元になるプロジェクト。ran(dir, 引数) は、paint を動かして成功を確かめる補助（説明済み）。ここでは、返ってくる JSON は使わない。
    let original = Workdir::new("limit_replay_original");
    init_back(&original);
    ran(
        &original,
        &[
            "stroke",
            "--points",
            "8,10 32,10",
            "--width",
            "4",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
    );
    // fs::read_to_string は、ファイルの中身を String で読む（Err なら expect で止まる）。original.file(名前) は、一時フォルダの中の道（説明済み）。
    let log = fs::read_to_string(original.file(".paint/log.ndjson")).expect("読める");
    // log.lines() は行ごとに分ける（説明済み）。map(str::to_string) は、借りた行（&str）から String を作る関数を、名前だけ渡す書き方（Vec::len と同じ）。collect で Vec<String>（型は左）。mut は、あとで lines[2] を入れ替えるため。
    let mut lines: Vec<String> = log.lines().map(str::to_string).collect();
    // lines[2] は 3 行目（番号は 0 から）。serde_json::from_str は、文字を JSON の値（Value）に読む（説明済み）。型は左の : Value で決まる。&lines[2] は、その行を借りる。
    let stroke: Value = serde_json::from_str(&lines[2]).expect("JSON");
    // 上と同じ形。&ping_pong_json() は、返ってきた String を借りる。
    let points: Value = serde_json::from_str(&ping_pong_json()).expect("JSON");
    // json!(式) は、値を JSON の値（Value）にするマクロ（説明済み）。vec![1; 1001] は 1 を 1001 個並べた Vec で、JSON の配列になる。
    let widths = serde_json::json!(vec![1; 1001]);
    // (点, 太さ) の組。どちらか片方だけを、上限を超える値に替える。
    // [(A, B), (C, D)] は、組の配列。stroke["widths"] は、Value から入れ子の値を借りて取り出す。clone() で複製して、持ち主のある Value にする（stroke は、あとでも使うため）。
    let cases = [
        (points, stroke["widths"].clone()),
        (stroke["points"].clone(), widths),
    ];

    // 組の配列を、points と widths の 2 つの変数に分けて 1 組ずつ取り出す（持ち主ごと取り出す）。同じ名前の変数を作るので、上の points と widths は隠れる（説明済み）。
    for (points, widths) in cases {
        // stroke を複製して、書き換えられる（mut）変数 broken にする。
        let mut broken = stroke.clone();
        // Value の添字に代入して、JSON の項目を入れ替える（broken が mut だから書ける）。points は持ち主ごと渡る。
        broken["points"] = points;
        broken["widths"] = widths;
        // to_string() は、JSON の値を 1 行の文字にする。Vec の 3 つ目の要素を、その文字に入れ替える（lines が mut の Vec だから書ける）。
        lines[2] = broken.to_string();
        // empty は、プロジェクトの無い空のフォルダ。ここへログを置いて、再生する。
        let empty = Workdir::new("limit_replay_empty");
        // fs::write(道, 中身) は、ファイルに書く。lines.join("\n") は、行を改行でつなぐ（Vec<String> の join。説明済み）。+ "\n" は、String のあとに &str をつなぐ（右が &str なら + が使える）。最後に改行を足す。
        fs::write(empty.file("log.ndjson"), lines.join("\n") + "\n").expect("書ける");

        // relative_blobs は、元の blobs の場所を文字にする補助、replay_args は、再生の引数 4 つの配列を作る補助（どちらも説明済み）。&replay_args(..) で、配列を借りて &[&str] にする。
        let output = empty.paint(&replay_args(&relative_blobs(&original)));

        // {broken} は、Value を文に埋める（JSON の文字になる）。落ちたときに、どの行を壊したか分かる。
        assert_eq!(output.status.code(), Some(2), "{broken}");
        // error.line は、行のあるエラーの、何行目か（説明済み）。Value は、整数 3 とも assert_eq! で比べられる。
        assert_eq!(error_json(&output)["error"]["line"], 3);
        // ! と exists() は説明済み。失敗したので、.paint ができていない。
        assert!(!empty.file(".paint").exists());
    }
}
