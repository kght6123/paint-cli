use crate::fs_io::{io_error, read_file_limited, sync_parent, write_atomic};
use crate::fs_store::is_older_than;
use paint_usecase::error::Error;
use paint_usecase::view::ViewInfo;
use paint_usecase::view_map::ViewMap;
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

// 記録の無い画像を「途中で落ちたもの」とみなす時間。1 時間。確保したあと書き始めるまで止まっている別の paint の画像を、掃除が消してしまわないよう、十分に長くしている（write_view も、消されていないかを最後に確かめる）。
const UNFINISHED_AFTER: Duration = Duration::from_secs(3600);

// view の記録（JSON）を読む大きさの上限。記録は数百バイトなので、十分に大きく取る。
const MAX_RECORD_BYTES: u64 = 65_536;

// viewport_id の番号を取り合ったとき、次の番号を試す回数の上限。これを超えるのは、普通ではない（番号の名前がリンクで埋められている、など）。
const MAX_CLAIMS: u32 = 1000;

/// view の画像（PNG）と記録（JSON）を、.paint/views/ に書く。新しい viewport_id（vp-0001 のような名前）を返す。
/// 番号は、画像のファイル（vp-XXXX.png）を「新しく作る」ことで確保する。同時に動く別の paint とは、取り合いになったほうが次の番号に進む。
/// 書く順番は、画像 → 記録（vp-XXXX.json）。記録があれば、できあがっているとみなせる。画像だけが残っているのは、途中で落ちたもの。
/// 書く前に、記録が無いまま古くなった画像（途中で落ちたもの）があれば消す。
/// # Errors
/// views がリンクのとき（`Error::Internal`）、番号を確保できないとき（`Error::Internal`）、書けないとき。書きかけの画像は残さない。
pub fn save_view_in(paint_dir: &Path, png: &[u8], info: &ViewInfo) -> Result<String, Error> {
    let dir = views_dir(paint_dir)?;
    let start = next_number(&dir)?;
    let (id, file) = claim_png(&dir, start, MAX_CLAIMS)?;
    let record = record_bytes(&id, info)?;
    // 自分の番号を確保してから掃除する（消した番号を、自分が再び使わないため）。
    remove_unfinished(&dir);

    write_view(
        file,
        png,
        &dir.join(format!("{id}.png")),
        &dir.join(format!("{id}.json")),
        &record,
    )?;
    Ok(id)
}

/// --view の記録（.paint/views/vp-XXXX.json）を読んで、座標の変換に要る原点と倍率を返す。絵（project.json と blob）は見ない。
/// # Errors
/// id が vp- と数字だけの形でないとき、記録が無いとき（`Error::NotFound`）、記録が壊れているとき（`Error::Internal`）。
pub fn load_view_map(project_dir: &Path, id: &str) -> Result<ViewMap, Error> {
    let name = format!("{id}.json");
    // vp- と数字だけの名前でなければ、ファイルを探さずに断る（.paint の外を指す名前を通さない）。
    if view_number(&name).is_none() {
        return Err(Error::NotFound(format!(
            "--view {id} は、view の id の形（vp-0003）ではありません。paint view が返す viewport_id を書いてください"
        )));
    }
    let path = project_dir.join(".paint").join("views").join(&name);
    let bytes = read_file_limited(&path, MAX_RECORD_BYTES).map_err(|error| match error {
        Error::NotFound(_) => Error::NotFound(format!(
            "view {id} の記録がありません。paint view で作った viewport_id を書いてください"
        )),
        Error::Conflict(message)
        | Error::HashMismatch(message)
        | Error::Internal(message)
        | Error::InvalidInput(message) => Error::Internal(message),
    })?;
    let broken = || Error::Internal(format!("view {id} の記録が壊れています"));
    let record: Value = serde_json::from_slice(&bytes).map_err(|_| broken())?;
    let numbers = [
        &record["origin"]["x"],
        &record["origin"]["y"],
        &record["scale_x"],
        &record["scale_y"],
    ]
    .map(Value::as_f64);

    match numbers {
        [Some(x), Some(y), Some(scale_x), Some(scale_y)] => {
            ViewMap::new((x, y), (scale_x, scale_y))
        }
        _ => None,
    }
    .ok_or_else(broken)
}

#[must_use]
/// 記録（と、標準出力に出す行）の中身。どの画像から、どう頼まれて、どう計算したか。origin は、viewport_to_canvas の原点（余白込みの範囲の左上）。
/// origin.x/y は padded_bbox.x/y と同じ値。座標の変換（canvas = origin + viewport / scale）には origin を使う。padded_bbox は、切り出した範囲の幅と高さ（w, h）を見るためのもの。
pub fn view_json(id: &str, info: &ViewInfo) -> Value {
    let request = &info.request;
    let plan = &info.plan;

    json!({
        "command": "view",
        "viewport_id": id,
        "image": format!(".paint/views/{id}.png"),
        "blob": info.blob,
        "project_revision": info.project_revision,
        "bbox": { "x": request.bbox.x, "y": request.bbox.y, "w": request.bbox.w, "h": request.bbox.h },
        "context_pad": request.context_pad,
        "padded_bbox": { "x": plan.src.x, "y": plan.src.y, "w": plan.src.w, "h": plan.src.h },
        "origin": { "x": plan.src.x, "y": plan.src.y },
        "scale": request.scale,
        "max_side": request.max_side,
        "sampling": request.sampling.name(),
        "out_width": plan.out_w,
        "out_height": plan.out_h,
        "scale_x": plan.scale_x,
        "scale_y": plan.scale_y,
    })
}

// 画像のファイルを、新しく作って確保する。同じ名前がすでにあれば（他の paint が先に取った、リンクが置いてある、など）、次の番号を試す。
// create_new(true) は、同じ名前がすでにあれば失敗する。リンクがあっても、その先は開かない（リンクの先に書かない）。
fn claim_png(dir: &Path, start: u32, attempts: u32) -> Result<(String, File), Error> {
    for number in start..start.saturating_add(attempts) {
        let id = format!("vp-{number:04}");
        let opened = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(format!("{id}.png")));
        match opened {
            Ok(file) => return Ok((id, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_error("view の画像を作れません", &error)),
        }
    }
    // 終了コード4（競合）は、ロックを取れないときの意味。番号が埋まっているのは、保存の中身の異常なので、内部エラー（1）にする。
    Err(Error::Internal(
        "view の番号を確保できませんでした（vp-XXXX の名前が使われすぎています）".to_string(),
    ))
}

// views フォルダを、無ければ作る。作ったら親（.paint）も同期して、フォルダの名前を残す。
fn create_views_dir(paint_dir: &Path) -> Result<PathBuf, Error> {
    let dir = paint_dir.join("views");
    match fs::create_dir(&dir) {
        // 作ったら、親（.paint）の側も同期して、フォルダの名前を残す。
        Ok(()) => sync_parent(&dir).map_err(|error| io_error("views を同期できません", &error))?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(io_error("views を作れません", &error)),
    }
    Ok(dir)
}

// views フォルダを、無ければ作る。リンクやフォルダでないものは断る（リンクの先、.paint の外に書かないため）。
fn views_dir(paint_dir: &Path) -> Result<PathBuf, Error> {
    let dir = create_views_dir(paint_dir)?;
    // symlink_metadata は、リンクを辿らずに調べる。
    // ここで調べてから、あとでファイルを作るまでの間に、views をリンクに差し替えられる余地は残る（調べと使うの間の隙間。TOCTOU）。.paint の中は、この paint を動かす本人だけが書く前提なので、ここでは防がない。
    let meta =
        fs::symlink_metadata(&dir).map_err(|error| io_error("views を調べられません", &error))?;
    if !meta.is_dir() {
        return Err(Error::Internal(format!(
            "{} はフォルダではなくリンクなどです（.paint の外を指せてしまうので使いません）",
            dir.display()
        )));
    }
    Ok(dir)
}

// いま使われている一番大きい番号 + 1。vp-数字.png と vp-数字.json だけを数える（一時ファイルなどは数えない）。
fn next_number(dir: &Path) -> Result<u32, Error> {
    let entries = fs::read_dir(dir).map_err(|error| io_error("views を読めません", &error))?;
    let max = entries
        .filter_map(Result::ok)
        .filter_map(|entry| view_number(&entry.file_name().to_string_lossy()))
        .max()
        .unwrap_or(0);
    Ok(max.saturating_add(1))
}

// 記録の JSON のバイト列（最後に改行）。
fn record_bytes(id: &str, info: &ViewInfo) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec(&view_json(id, info))
        .map_err(|error| Error::Internal(format!("view の記録を作れません: {error}")))?;
    bytes.push(b'\n');
    Ok(bytes)
}

// vp-0001.png や vp-0001.json の名前から番号を取り出す。それ以外の名前は None。
fn view_number(name: &str) -> Option<u32> {
    let stem = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".json"))?;
    let digits = stem.strip_prefix("vp-")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

// 記録（vp-XXXX.json）が無いまま、UNFINISHED_AFTER（1 時間）以上たった画像（vp-XXXX.png）を消す。途中で落ちた paint が残したもの。失敗しても気にしない（掃除は、できればやる程度）。
// 通常のファイルだけを消す（リンクは触らない）。新しいものは、いま書いている最中の別の paint のものかもしれないので消さない。
fn remove_unfinished(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        // 名前が vp-数字.png で、同じ番号の json が無い。
        let unfinished = name.ends_with(".png")
            && view_number(&name).is_some()
            && !path.with_extension("json").exists();
        let old = fs::symlink_metadata(&path)
            .is_ok_and(|meta| meta.file_type().is_file() && is_older_than(&meta, UNFINISHED_AFTER));
        if unfinished && old {
            let _ = fs::remove_file(&path);
        }
    }
}

// 画像を全部書いて同期してから、記録を書く（記録は一時ファイル経由の rename で、半分の記録は見えない）。失敗したら、確保した画像を消す。
fn write_view(
    mut file: File,
    png: &[u8],
    png_path: &Path,
    json_path: &Path,
    record: &[u8],
) -> Result<(), Error> {
    let context = format!("{} に書けません", png_path.display());
    // 画像を書いて同期し、画像の名前（フォルダの中の項目）も同期してから、記録を書く。
    let result = file
        .write_all(png)
        .and_then(|()| file.sync_all())
        .and_then(|()| sync_parent(png_path))
        .map_err(|error| io_error(&context, &error))
        .and_then(|()| write_atomic(json_path, record))
        // 記録を書いたあとに、画像が残っているかを確かめる。消されていたら、画像の無い記録を残さないために、書いた記録も消してエラーにする。
        .and_then(|()| ensure_png_remains(png_path));

    // drop(file) は、ファイルを今ここで閉じる（持ち主の file を手放す）。開いたままだと消せない環境（Windows など）があるので、消す前に閉じる。
    drop(file);
    if result.is_err() {
        for path in [png_path, json_path] {
            let _ = fs::remove_file(path);
        }
    }
    result
}

// 確保した画像が、まだ通常のファイルとして残っているか。掃除などで消えていたら内部エラー（1）。
fn ensure_png_remains(png_path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(png_path) {
        Ok(meta) if meta.file_type().is_file() => Ok(()),
        Ok(_) | Err(_) => Err(Error::Internal(format!(
            "{} が消えました（書いている間に、別の paint の掃除に消された可能性があります）",
            png_path.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{claim_png, load_view_map, save_view_in, view_json, view_number, write_view};
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use paint_usecase::view::{ViewInfo, ViewRequest};
    use paint_usecase::{Bbox, Sampling, ViewPlan};
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;
    use std::thread;
    use std::time::{Duration, SystemTime};

    fn info() -> ViewInfo {
        let src = Bbox {
            h: 2,
            w: 4,
            x: 3,
            y: 5,
        };
        ViewInfo {
            blob: "abc".to_string(),
            plan: ViewPlan {
                out_h: 4,
                out_w: 8,
                scale_x: 2.0,
                scale_y: 2.0,
                src,
            },
            project_revision: 7,
            request: ViewRequest {
                bbox: Bbox {
                    h: 1,
                    w: 2,
                    x: 4,
                    y: 5,
                },
                context_pad: 1,
                max_side: 1092,
                sampling: Sampling::Nearest,
                scale: 2.0,
            },
        }
    }

    fn names(dir: &Path) -> BTreeSet<String> {
        fs::read_dir(dir)
            .unwrap_or_else(|error| panic!("読めません: {error}"))
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn 最初の記録は_vp_0001_で画像と記録の2つができる() {
        let dir = TestDir::new("views_first");

        let id = save_view_in(dir.path(), b"PNGDATA", &info()).expect("書ける");

        assert_eq!(id, "vp-0001");
        let views = dir.path().join("views");
        assert_eq!(
            names(&views),
            BTreeSet::from(["vp-0001.json".to_string(), "vp-0001.png".to_string()])
        );
        assert_eq!(
            fs::read(views.join("vp-0001.png")).expect("読める"),
            b"PNGDATA"
        );
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(views.join("vp-0001.json")).expect("読める"))
                .expect("JSON");
        assert_eq!(record, view_json("vp-0001", &info()));
    }

    #[test]
    fn 続けて書くと番号が増える() {
        let dir = TestDir::new("views_next");

        let first = save_view_in(dir.path(), b"a", &info()).expect("書ける");
        let second = save_view_in(dir.path(), b"b", &info()).expect("書ける");

        assert_eq!((first.as_str(), second.as_str()), ("vp-0001", "vp-0002"));
    }

    #[test]
    fn 記録の中身は座標の変換に要る値をすべて持つ() {
        let line = view_json("vp-0001", &info());

        assert_eq!(line["viewport_id"], "vp-0001");
        assert_eq!(line["image"], ".paint/views/vp-0001.png");
        assert_eq!(line["origin"], serde_json::json!({ "x": 3, "y": 5 }));
        assert_eq!(
            line["padded_bbox"],
            serde_json::json!({ "x": 3, "y": 5, "w": 4, "h": 2 })
        );
        assert_eq!(
            line["bbox"],
            serde_json::json!({ "x": 4, "y": 5, "w": 2, "h": 1 })
        );
        assert_eq!(
            (line["scale_x"].as_f64(), line["scale_y"].as_f64()),
            (Some(2.0), Some(2.0))
        );
        assert_eq!(
            (line["out_width"].as_u64(), line["out_height"].as_u64()),
            (Some(8), Some(4))
        );
        assert_eq!(line["sampling"], "nearest");
        assert_eq!(line["project_revision"], 7);
        assert_eq!(line["blob"], "abc");
    }

    #[test]
    fn 記録から原点と倍率を読んで座標を絵の座標に直せる() {
        let dir = TestDir::new("views_load");
        let paint_dir = dir.path().join(".paint");
        fs::create_dir_all(&paint_dir).expect("作れる");
        save_view_in(&paint_dir, b"PNG", &info()).expect("書ける");

        let map = load_view_map(dir.path(), "vp-0001").expect("読める");

        // 原点 (3,5)、倍率 (2,2)。
        assert_eq!(map.point((6.0, 4.0)), (6.0, 7.0));
    }

    #[test]
    fn 形の違う_id_と無い_id_は_not_found_で壊れた記録は_internal() {
        let dir = TestDir::new("views_load_error");
        let views = dir.path().join(".paint/views");
        fs::create_dir_all(&views).expect("作れる");
        fs::write(views.join("vp-0002.json"), "{}").expect("書ける");

        for id in ["vp-x", "../vp-0001", "vp-0001", "vp-0003"] {
            assert!(matches!(
                load_view_map(dir.path(), id),
                Err(Error::NotFound(_))
            ));
        }
        assert!(matches!(
            load_view_map(dir.path(), "vp-0002"),
            Err(Error::Internal(_))
        ));
    }

    #[test]
    fn 同時に書いても番号は重ならず全部の記録が残る() {
        let dir = TestDir::new("views_concurrent");
        let root = dir.path().to_path_buf();

        // 8 本のスレッドが、それぞれ 5 回書く。画像の中身は「スレッド番号-回数」にして、番号と中身が食い違わないことを確かめる。
        let handles: Vec<_> = (0..8)
            .map(|thread_no| {
                let root = root.clone();
                thread::spawn(move || {
                    (0..5)
                        .map(|count| {
                            let body = format!("{thread_no}-{count}");
                            let id = save_view_in(&root, body.as_bytes(), &info())
                                .unwrap_or_else(|e| panic!("{e}"));
                            (id, body)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let saved: Vec<(String, String)> = handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_else(|_| panic!("スレッドが落ちた")))
            .collect();

        let ids: BTreeSet<&String> = saved.iter().map(|(id, _)| id).collect();
        assert_eq!(saved.len(), 40);
        assert_eq!(ids.len(), 40);
        for (id, body) in &saved {
            let views = root.join("views");
            assert_eq!(
                fs::read(views.join(format!("{id}.png"))).expect("読める"),
                body.as_bytes()
            );
            assert!(views.join(format!("{id}.json")).is_file());
        }
        assert_eq!(names(&root.join("views")).len(), 80);
    }

    #[test]
    fn views_がリンクなら断って先に何も書かない() {
        let dir = TestDir::new("views_link_dir");
        let outside = TestDir::new("views_link_dir_outside");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("views")).expect("作れる");

        let result = save_view_in(dir.path(), b"x", &info());

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(names(outside.path()).is_empty());
    }

    #[test]
    fn 画像の名前にリンクが置いてあっても先に書かず次の番号を使う() {
        let dir = TestDir::new("views_link_png");
        let outside = TestDir::new("views_link_png_outside");
        fs::create_dir(dir.path().join("views")).expect("作れる");
        let target = outside.path().join("victim.png");
        // リンクの先は、まだ無いファイル（ぶら下がったリンク）。開くと、先に作られてしまう。
        std::os::unix::fs::symlink(&target, dir.path().join("views/vp-0001.png")).expect("作れる");

        let (id, _file) = claim_png(&dir.path().join("views"), 1, 1000).expect("取れる");

        assert_eq!(id, "vp-0002");
        assert!(!target.exists());
    }

    #[test]
    fn 画像だけが残った未完了の番号は飛ばして次を使い残りは触らない() {
        let dir = TestDir::new("views_orphan");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");
        fs::write(views.join("vp-0003.png"), b"half").expect("書ける");

        let id = save_view_in(dir.path(), b"new", &info()).expect("書ける");

        assert_eq!(id, "vp-0004");
        assert_eq!(
            fs::read(views.join("vp-0003.png")).expect("読める"),
            b"half"
        );
        assert!(!views.join("vp-0003.json").exists());
        assert!(views.join("vp-0004.json").is_file());
    }

    #[test]
    // 3 つの番号がすべて使われていて、試す回数も 3 回だけ。取れずに内部エラー（1）で止まる（競合の 4 ではない）。
    fn 番号を確保できなければ内部エラーになる() {
        let dir = TestDir::new("views_claim_full");
        for number in 1..=3 {
            fs::write(dir.path().join(format!("vp-{number:04}.png")), b"x").expect("書ける");
        }

        let result = claim_png(dir.path(), 1, 3);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    // 画像の更新時刻を age_secs 秒前にする。
    fn age(path: &Path, age_secs: u64) {
        let file = fs::File::options()
            .write(true)
            .open(path)
            .unwrap_or_else(|error| panic!("開けません: {error}"));
        file.set_modified(SystemTime::now() - Duration::from_secs(age_secs))
            .unwrap_or_else(|error| panic!("時刻を変えられません: {error}"));
    }

    #[test]
    // 記録が無く 2 時間たった画像は、途中で落ちたもの。次の記録のときに消える。番号は戻らない（次は vp-0004）。
    fn 記録の無い古い画像は次の記録のときに消える() {
        let dir = TestDir::new("views_sweep");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");
        fs::write(views.join("vp-0003.png"), b"half").expect("書ける");
        age(&views.join("vp-0003.png"), 7200);

        let id = save_view_in(dir.path(), b"new", &info()).expect("書ける");

        assert_eq!(id, "vp-0004");
        assert!(!views.join("vp-0003.png").exists());
    }

    #[test]
    // 掃除の境目は 1 時間。59 分たった画像は、まだ書いている最中かもしれないので残り、61 分たった画像は消える。
    fn 掃除の境目は1時間で59分は残り61分は消える() {
        let dir = TestDir::new("views_sweep_border");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");
        fs::write(views.join("vp-0001.png"), b"a").expect("書ける");
        fs::write(views.join("vp-0002.png"), b"b").expect("書ける");
        age(&views.join("vp-0001.png"), 59 * 60);
        age(&views.join("vp-0002.png"), 61 * 60);

        save_view_in(dir.path(), b"new", &info()).expect("書ける");

        assert!(views.join("vp-0001.png").is_file());
        assert!(!views.join("vp-0002.png").exists());
    }

    #[test]
    // 確保した画像が掃除などで消えていたら、消えたハンドルに書いても記録は作らない（画像の無い記録を残さない）。内部エラー（1）。
    fn 確保した画像が消えていたら記録を残さず内部エラーになる() {
        let dir = TestDir::new("views_png_vanished");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");
        let (id, file) = claim_png(&views, 1, 1000).expect("取れる");
        let png = views.join(format!("{id}.png"));
        fs::remove_file(&png).expect("消せる");

        let result = write_view(file, b"png", &png, &views.join(format!("{id}.json")), b"{}");

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(names(&views).is_empty());
    }

    #[test]
    // 古くても、記録がある画像は完成品。新しくて記録の無い画像は、書いている最中かもしれない。どちらも消さない。リンクも消さない。
    fn 完成した画像と新しい画像とリンクは消さない() {
        let dir = TestDir::new("views_sweep_keep");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");
        fs::write(views.join("vp-0001.png"), b"done").expect("書ける");
        fs::write(views.join("vp-0001.json"), b"{}").expect("書ける");
        age(&views.join("vp-0001.png"), 7200);
        fs::write(views.join("vp-0002.png"), b"fresh").expect("書ける");
        std::os::unix::fs::symlink(dir.path().join("nowhere"), views.join("vp-0003.png"))
            .expect("作れる");

        save_view_in(dir.path(), b"new", &info()).expect("書ける");

        assert!(views.join("vp-0001.png").is_file());
        assert!(views.join("vp-0002.png").is_file());
        assert!(fs::symlink_metadata(views.join("vp-0003.png")).is_ok());
    }

    #[test]
    fn 記録を書けなければ確保した画像も残さない() {
        let dir = TestDir::new("views_rollback");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");
        let (id, file) = claim_png(&views, 1, 1000).expect("取れる");
        // 記録の置き場所が無いフォルダの中。記録は書けない。
        let missing = views.join("missing/vp-0001.json");

        let result = write_view(
            file,
            b"png",
            &views.join(format!("{id}.png")),
            &missing,
            b"{}",
        );

        assert!(result.is_err());
        assert!(names(&views).is_empty());
    }

    #[test]
    fn 番号を確保しただけの状態では画像だけがあって記録は無い() {
        let dir = TestDir::new("views_order");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");

        // 番号を確保しただけの状態（落ちたときの姿）。画像はあるが、記録は無い。
        let (id, _file) = claim_png(&views, 1, 1000).expect("取れる");

        assert!(views.join(format!("{id}.png")).is_file());
        assert!(!views.join(format!("{id}.json")).exists());
    }

    #[test]
    fn 番号になるのは_vp_数字_の_png_と_json_だけ() {
        assert_eq!(view_number("vp-0001.png"), Some(1));
        assert_eq!(view_number("vp-12345.json"), Some(12345));
        for name in [
            "vp-0001.png.tmp-1-1",
            "vp-0001.json.tmp-1-1",
            "vp-.png",
            "vp-x1.png",
            "vp-0001.txt",
            "xp-0001.png",
            "vp-99999999999.png",
        ] {
            assert_eq!(view_number(name), None, "{name}");
        }
    }
}
