use crate::fs_io::{io_error, sync_parent, write_atomic};
use paint_usecase::diff::{DiffInfo, DiffPngs, DiffSide};
use paint_usecase::error::Error;
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::Path;

/// diff の 4 枚の画像を、.paint/diffs/<from>_<to>/ に書いて、そのフォルダ（プロジェクトからの相対パス）を返す。
/// 画像は 1 枚ずつ、一時ファイル経由の rename で書く（半分の画像は見えない）。project.json・log.ndjson・blobs は書かない。
/// # Errors
/// diffs か、その中のフォルダがリンクなどのとき（`Error::Internal`）、書けないとき。
pub fn save_diff_in(paint_dir: &Path, pngs: &DiffPngs, info: &DiffInfo) -> Result<String, Error> {
    let diffs = paint_dir.join("diffs");
    let name = format!("{}_{}", info.from.id, info.to.id);
    let target = diffs.join(&name);
    ensure_dir(&diffs)?;
    ensure_dir(&target)?;

    for (file, bytes) in [
        ("absdiff.png", &pngs.absdiff),
        ("after.png", &pngs.after),
        ("before.png", &pngs.before),
        ("bbox.png", &pngs.bbox),
    ] {
        write_atomic(&target.join(file), bytes)?;
    }
    Ok(format!(".paint/diffs/{name}"))
}

#[must_use]
/// 標準に出す 1 行の中身。dir は `save_diff_in` が返したフォルダ。bbox は、変わった画素が無ければ null。
pub fn diff_json(dir: &str, info: &DiffInfo) -> Value {
    let max = info.max_channel_diff;

    json!({
        "command": "diff",
        "from": side_json(&info.from),
        "to": side_json(&info.to),
        "project_revision": info.project_revision,
        "size_changed": info.from.width != info.to.width || info.from.height != info.to.height,
        "canvas": { "width": info.canvas_width, "height": info.canvas_height },
        "changed_pixels": info.changed_pixels,
        "bbox": info.bbox.map(|bbox| json!({ "x": bbox.x, "y": bbox.y, "w": bbox.width, "h": bbox.height })),
        "tiles": info.tiles,
        "max_channel_diff": { "r": max[0], "g": max[1], "b": max[2], "a": max[3] },
        "regions": {
            "added": info.regions.added,
            "changed": info.regions.changed,
            "removed": info.regions.removed,
        },
        "images": {
            "before": format!("{dir}/before.png"),
            "after": format!("{dir}/after.png"),
            "absdiff": format!("{dir}/absdiff.png"),
            "bbox": format!("{dir}/bbox.png"),
        },
    })
}

fn side_json(side: &DiffSide) -> Value {
    json!({
        "checkpoint_id": side.id,
        "project_revision": side.project_revision,
        "width": side.width,
        "height": side.height,
        "blob": side.blob,
    })
}

fn ensure_dir(path: &Path) -> Result<(), Error> {
    create_dir_if_missing(path)?;

    ensure_plain_dir(path)
}

fn create_dir_if_missing(path: &Path) -> Result<(), Error> {
    match fs::create_dir(path) {
        Ok(()) => sync_parent(path).map_err(|error| io_error("diffs を同期できません", &error)),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(io_error("diffs を作れません", &error)),
    }
}

fn ensure_plain_dir(path: &Path) -> Result<(), Error> {
    let meta =
        fs::symlink_metadata(path).map_err(|error| io_error("diffs を調べられません", &error))?;
    if !meta.is_dir() {
        return Err(Error::Internal(format!(
            "{} はフォルダではなくリンクなどです（.paint の外を指せてしまうので使いません）",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{diff_json, save_diff_in};
    use crate::test_dir::TestDir;
    use paint_usecase::Bounds;
    use paint_usecase::diff::{DiffInfo, DiffPngs, DiffSide, RegionChanges};
    use paint_usecase::error::Error;
    use serde_json::json;
    use std::fs;

    fn side(id: &str, width: u32, revision: u64) -> DiffSide {
        DiffSide {
            blob: "abc".to_string(),
            height: 1,
            id: id.to_string(),
            project_revision: revision,
            width,
        }
    }

    fn info() -> DiffInfo {
        DiffInfo {
            bbox: Some(Bounds {
                height: 1,
                width: 2,
                x: 3,
                y: 4,
            }),
            canvas_height: 5,
            canvas_width: 6,
            changed_pixels: 2,
            from: side("cp-0001", 2, 3),
            max_channel_diff: [1, 2, 3, 4],
            project_revision: 9,
            regions: RegionChanges {
                added: vec!["r3".to_string()],
                changed: Vec::new(),
                removed: vec!["r2".to_string()],
            },
            tiles: 1,
            to: side("cp-0002", 3, 5),
        }
    }

    fn pngs(tag: u8) -> DiffPngs {
        DiffPngs {
            absdiff: vec![tag, 1],
            after: vec![tag, 2],
            before: vec![tag, 3],
            bbox: vec![tag, 4],
        }
    }

    #[test]
    fn 画像を_diffs_の_from_to_フォルダに4枚書き_同じ組を比べ直せば同じ場所を上書きする() {
        let dir = TestDir::new("diff-save");

        let first = save_diff_in(dir.path(), &pngs(1), &info()).unwrap();
        let second = save_diff_in(dir.path(), &pngs(2), &info()).unwrap();

        assert_eq!(first, ".paint/diffs/cp-0001_cp-0002");
        assert_eq!(second, first);
        let target = dir.path().join("diffs/cp-0001_cp-0002");
        assert_eq!(fs::read(target.join("before.png")).unwrap(), vec![2, 3]);
        assert_eq!(fs::read(target.join("bbox.png")).unwrap(), vec![2, 4]);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 4);
        assert_eq!(fs::read_dir(dir.path().join("diffs")).unwrap().count(), 1);
    }

    #[test]
    fn diffs_や_from_to_がリンクなら内部エラーで断る() {
        let dir = TestDir::new("diff-link");
        let outside = TestDir::new("diff-link-outside");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("diffs")).unwrap();

        let result = save_diff_in(dir.path(), &pngs(1), &info());

        assert!(matches!(result, Err(Error::Internal(_))));
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);

        let dir = TestDir::new("diff-link2");
        fs::create_dir(dir.path().join("diffs")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("diffs/cp-0001_cp-0002"))
            .unwrap();

        let result = save_diff_in(dir.path(), &pngs(1), &info());

        assert!(matches!(result, Err(Error::Internal(_))));
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn 標準に出す_json_は両側の情報_差_範囲の違い_画像のパスを持つ() {
        let line = diff_json(".paint/diffs/cp-0001_cp-0002", &info());

        assert_eq!(
            line,
            json!({
                "command": "diff",
                "from": { "checkpoint_id": "cp-0001", "project_revision": 3, "width": 2, "height": 1, "blob": "abc" },
                "to": { "checkpoint_id": "cp-0002", "project_revision": 5, "width": 3, "height": 1, "blob": "abc" },
                "project_revision": 9,
                "size_changed": true,
                "canvas": { "width": 6, "height": 5 },
                "changed_pixels": 2,
                "bbox": { "x": 3, "y": 4, "w": 2, "h": 1 },
                "tiles": 1,
                "max_channel_diff": { "r": 1, "g": 2, "b": 3, "a": 4 },
                "regions": { "added": ["r3"], "changed": [], "removed": ["r2"] },
                "images": {
                    "before": ".paint/diffs/cp-0001_cp-0002/before.png",
                    "after": ".paint/diffs/cp-0001_cp-0002/after.png",
                    "absdiff": ".paint/diffs/cp-0001_cp-0002/absdiff.png",
                    "bbox": ".paint/diffs/cp-0001_cp-0002/bbox.png"
                }
            })
        );
    }

    #[test]
    fn 変わった画素が無ければ_bbox_は_null_で_大きさが同じなら_size_changed_は偽() {
        let mut same = info();
        same.bbox = None;
        same.to.width = 2;

        let line = diff_json("x", &same);

        assert_eq!(line["bbox"], json!(null));
        assert_eq!(line["size_changed"], json!(false));
    }
}
