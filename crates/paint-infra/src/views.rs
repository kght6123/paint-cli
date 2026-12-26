use crate::fs_io::{io_error, write_atomic};
use paint_usecase::error::Error;
use paint_usecase::view::ViewInfo;
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

// viewport_id の番号を取り合ったとき、次の番号を試す回数の上限。これを超えるのは、普通ではない（番号の名前がリンクで埋められている、など）。
const MAX_CLAIMS: u32 = 1000;

/// view の画像（PNG）と記録（JSON）を、.paint/views/ に書く。新しい viewport_id（vp-0001 のような名前）を返す。
/// 番号は、画像のファイル（vp-XXXX.png）を「新しく作る」ことで確保する。同時に動く別の paint とは、取り合いになったほうが次の番号に進む。
/// 書く順番は、画像 → 記録（vp-XXXX.json）。記録があれば、できあがっているとみなせる。画像だけが残っているのは、途中で落ちたもの。
/// # Errors
/// views がリンクのとき（`Error::Internal`）、書けないとき。書きかけの画像は残さない。
pub fn save_view_in(paint_dir: &Path, png: &[u8], info: &ViewInfo) -> Result<String, Error> {
    let dir = views_dir(paint_dir)?;
    let start = next_number(&dir)?;
    let (id, file) = claim_png(&dir, start)?;
    let record = record_bytes(&id, info)?;

    write_view(
        file,
        png,
        &dir.join(format!("{id}.png")),
        &dir.join(format!("{id}.json")),
        &record,
    )?;
    Ok(id)
}

#[must_use]
/// 記録（と、標準出力に出す行）の中身。どの画像から、どう頼まれて、どう計算したか。origin は、viewport_to_canvas の原点（余白込みの範囲の左上）。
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
fn claim_png(dir: &Path, start: u32) -> Result<(String, File), Error> {
    for number in start..start.saturating_add(MAX_CLAIMS) {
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
    Err(Error::Conflict(
        "view の番号を確保できませんでした".to_string(),
    ))
}

// views フォルダを、無ければ作る。リンクやフォルダでないものは断る（リンクの先、.paint の外に書かないため）。
fn views_dir(paint_dir: &Path) -> Result<PathBuf, Error> {
    let dir = paint_dir.join("views");
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(io_error("views を作れません", &error)),
    }
    // symlink_metadata は、リンクを辿らずに調べる。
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

// 画像を全部書いて同期してから、記録を書く（記録は一時ファイル経由の rename で、半分の記録は見えない）。失敗したら、確保した画像を消す。
fn write_view(
    mut file: File,
    png: &[u8],
    png_path: &Path,
    json_path: &Path,
    record: &[u8],
) -> Result<(), Error> {
    let context = format!("{} に書けません", png_path.display());
    let result = file
        .write_all(png)
        .and_then(|()| file.sync_all())
        .map_err(|error| io_error(&context, &error))
        .and_then(|()| write_atomic(json_path, record));

    if result.is_err() {
        let _ = fs::remove_file(png_path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{claim_png, save_view_in, view_json, view_number, write_view};
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use paint_usecase::view::{ViewInfo, ViewRequest};
    use paint_usecase::{Bbox, Sampling, ViewPlan};
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;
    use std::thread;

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

        let (id, _file) = claim_png(&dir.path().join("views"), 1).expect("取れる");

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
    fn 記録を書けなければ確保した画像も残さない() {
        let dir = TestDir::new("views_rollback");
        let views = dir.path().join("views");
        fs::create_dir(&views).expect("作れる");
        let (id, file) = claim_png(&views, 1).expect("取れる");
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
        let (id, _file) = claim_png(&views, 1).expect("取れる");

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
