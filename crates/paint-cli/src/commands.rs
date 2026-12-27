// crate:: は、このクレート（paint-cli）の一番上から数えたパス。
use crate::failure::Failure;
// paint-cli は、本物の部品（paint-infra）を選んで usecase に渡す場所。read_file_limited は、読む前にファイルの大きさを見る。
use paint_infra::fs_io::{is_inside, read_file_limited, write_atomic};
use paint_infra::fs_store::{FsReader, FsStore};
use paint_infra::png_codec::PngCodec;
use paint_infra::views::view_json;
// decode メソッドを使うには、その trait を use で読み込んでおく必要がある。
use paint_usecase::codec::ImageCodec;
// 出力先の誤りを、paint-usecase の Error（入力の誤り）にするために使う。
use paint_usecase::MAX_BYTES;
use paint_usecase::error::Error;
use paint_usecase::export::export;
use paint_usecase::init::init;
use paint_usecase::pick::{PickResult, pick};
use paint_usecase::store::Project;
use paint_usecase::view::{ViewRequest, view};
use paint_usecase::{Bbox, Sampling};
// json! で標準出力に出す1行を作る。
use serde_json::{Value, json};
use std::path::Path;

// --from に渡せる PNG ファイルの大きさの上限。
// --from に渡せる PNG ファイルの大きさの上限。意味は MAX_BYTES（画素列＝幅×高さ×4 の上限）とは違うが、同じ 512 MiB にそろえる。値は MAX_BYTES から作り、2か所に同じ数を書かない。u64::try_from は、usize を u64 に直す（入らなければ最大値）。const では try_from を使えないので、関数にしている。
fn max_input_bytes() -> u64 {
    u64::try_from(MAX_BYTES).unwrap_or(u64::MAX)
}

/// paint init --from <PNG>: PNG を読んで、いまのフォルダに .paint/ を作る。
/// # Errors
/// 入力が無い（3）、PNG として読めない（2）、すでに .paint がある（4）、保存に失敗（1）。
// 順番は、入力を読む → PNG を読む → 保存を組み立てる（一時フォルダ）→ 確定（.paint）。入力の失敗では何も作らず、保存の途中の失敗でも .paint は残らない。
pub fn run_init(from: &Path) -> Result<(), Failure> {
    // ? は、Err ならその場で返す。エラーは From で Failure に変わる。
    let bytes = read_file_limited(from, max_input_bytes())?;
    // PngCodec は中身の無い型。PngCodec.decode(...) で、そのまま呼べる。
    let image = PngCodec.decode(&bytes)?;
    // Path::new(".") は、いまのフォルダ。すでに .paint があれば、ここで競合（終了コード4）になる。この時点では一時フォルダに組み立てるだけで、確定は init の最後（commit）。
    let mut store = FsStore::create(Path::new("."))?;

    // env!("CARGO_PKG_VERSION") は、ビルドのときに Cargo.toml の version を文字として埋める。ログのヘッダの「アプリの版」になる。
    let project = init(&mut store, env!("CARGO_PKG_VERSION"), &image)?;

    // 結果は標準出力に1行の JSON で出す（画像そのものは出さない）。
    // println! は標準出力に1行出す（eprintln! の標準エラーでないほう）。
    println!("{}", init_line(&project));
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
    match parts.as_deref() {
        Some([x, y, w, h]) => Ok(Bbox {
            h: *h,
            w: *w,
            x: *x,
            y: *y,
        }),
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
        Some([x, y]) => Ok((*x, *y)),
        Some(_) | None => Err(format!(
            "x,y の2つの0以上の整数をカンマで区切って指定してください（受け取った値: {text}）"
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
    Ok(())
}

#[cfg(test)]
mod tests {
    // テストでは、組み立てた JSON を、書いたとおりの json! と比べる。
    use super::{
        init_line, max_input_bytes, parse_bbox, parse_point, parse_sampling, pick_line, round6,
    };
    use paint_usecase::Picked;
    use paint_usecase::pick::PickResult;
    use paint_usecase::store::{ImageRef, Project};
    use paint_usecase::{Bbox, Sampling};
    use serde_json::json;

    #[test]
    // 536_870_912 は 512 × 1024 × 1024。
    fn 入力の上限は画素列の上限と同じ値から作る() {
        assert_eq!(max_input_bytes(), 536_870_912);
    }

    #[test]
    fn init_の結果の行は_blob_と大きさと版を持つ() {
        let project = Project {
            image: ImageRef {
                blob: "abc".to_string(),
                height: 3,
                width: 2,
            },
            last_seq: 1,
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
}
