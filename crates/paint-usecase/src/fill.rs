use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::record::{NewBlob, ensure_expected_revision, record};
use crate::region::RegionPreview;
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
use paint_domain::fill::{Rgba, fill_image};
use paint_domain::hash::blake3_hex;
use paint_domain::region::{region_bounds, region_mask, tile_count};

pub struct Fill {
    pub color: Rgba,
    pub expected_revision: Option<u64>,
    pub region: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Filled {
    pub blob: String,
    pub preview: RegionPreview,
    pub project_revision: u64,
}

/// 範囲を単色で塗って、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、project.json が壊れているとき（1）、保存に失敗したとき。
pub fn fill(store: &mut (impl Store + ProjectReader), request: &Fill) -> Result<Filled, Error> {
    let project = store.read_project()?;
    let region = find_region(&project, request)?;
    let preview = preview_of(&project, &region)?;
    let expected = expected_len(&project.image)?;
    let pixels = store.read_blob(&project.image.blob, expected)?;
    let image = verified_image(&project.image, pixels)?;
    let mask = region_mask(
        &region.polygon,
        region.feather,
        project.image.width,
        project.image.height,
    )
    .map_err(|error| stored_error(&region, &format!("{error:?}")))?;
    let filled = fill_image(&image, &mask, request.color)
        .map_err(|error| Error::Internal(format!("塗った画像を作れません: {error:?}")))?;
    let hash = blake3_hex(filled.pixels());
    let reference = ImageRef {
        blob: hash.clone(),
        height: project.image.height,
        width: project.image.width,
    };
    let line_image = reference.clone();
    let (color, id) = (request.color, region.id);

    let next = record(
        store,
        &project,
        &[NewBlob {
            hash: &hash,
            pixels: filled.pixels(),
        }],
        reference,
        |seq| LogLine::Fill {
            color,
            image: line_image,
            region: id,
            seq,
        },
    )?;

    Ok(Filled {
        blob: hash,
        preview,
        project_revision: next.project_revision,
    })
}

/// 塗ったときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `fill` と同じ（blob と書き込みの失敗を除く）。
pub fn fill_preview(source: &impl ProjectReader, request: &Fill) -> Result<RegionPreview, Error> {
    let project = source.read_project()?;
    let region = find_region(&project, request)?;

    preview_of(&project, &region)
}

fn find_region(project: &Project, request: &Fill) -> Result<Region, Error> {
    ensure_expected_revision(project, request.expected_revision)?;
    lookup(project, &request.region)
}

fn lookup(project: &Project, id: &str) -> Result<Region, Error> {
    project
        .regions
        .iter()
        .find(|region| region.id == id)
        .cloned()
        .ok_or_else(|| Error::NotFound(format!("範囲 {id} がありません")))
}

fn preview_of(project: &Project, region: &Region) -> Result<RegionPreview, Error> {
    let bounds = region_bounds(
        &region.polygon,
        region.feather,
        project.image.width,
        project.image.height,
    )
    .map_err(|error| stored_error(region, &format!("{error:?}")))?;
    let Some(bbox) = bounds else {
        return Err(stored_error(region, "画像の外です"));
    };

    Ok(RegionPreview {
        bbox,
        tiles: tile_count(bbox),
    })
}

fn stored_error(region: &Region, reason: &str) -> Error {
    Error::Internal(format!(
        "project.json の範囲 {} を使えません: {reason}",
        region.id
    ))
}

#[cfg(test)]
mod tests {
    use super::{Fill, fill, fill_preview};
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
    use paint_domain::hash::blake3_hex;
    use std::cell::Cell;

    const WIDTH: u32 = 8;
    const HEIGHT: u32 = 6;

    #[derive(Default)]
    struct FakeStore {
        blob: Vec<u8>,
        blob_reads: Cell<u32>,
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
        put: Vec<(String, Vec<u8>)>,
    }

    impl ProjectReader for FakeStore {
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            self.blob_reads.set(self.blob_reads.get() + 1);
            Ok(self.blob.clone())
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project
                .clone()
                .ok_or_else(|| Error::NotFound("project.json".to_string()))
        }
    }

    impl Store for FakeStore {
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            self.calls.push("truncate");
            Ok(())
        }

        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.calls.push("log");
            self.lines.push(line.clone());
            Ok(())
        }

        fn commit(&mut self) -> Result<(), Error> {
            self.calls.push("commit");
            Ok(())
        }

        fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
            self.calls.push("blob");
            self.put.push((hash.to_string(), pixels.to_vec()));
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.calls.push("project");
            self.project = Some(project.clone());
            Ok(())
        }
    }

    fn original() -> Vec<u8> {
        [50, 60, 70, 255].repeat((WIDTH * HEIGHT) as usize)
    }

    fn stored_with(regions: Vec<Region>) -> FakeStore {
        let blob = original();
        FakeStore {
            project: Some(Project {
                image: ImageRef {
                    blob: blake3_hex(&blob),
                    height: HEIGHT,
                    width: WIDTH,
                },
                last_seq: 2,
                project_revision: 3,
                regions,
            }),
            blob,
            ..FakeStore::default()
        }
    }

    fn r1() -> Region {
        Region {
            feather: 0.0,
            id: "r1".to_string(),
            polygon: vec![(2.0, 1.0), (6.0, 1.0), (6.0, 4.0), (2.0, 4.0)],
        }
    }

    fn red(region: &str) -> Fill {
        Fill {
            color: [255, 0, 0, 255],
            expected_revision: None,
            region: region.to_string(),
        }
    }

    #[test]
    fn 塗ると_blob_ログ_project_の順に書き画像は新しい_blob_になる() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        assert_eq!(store.calls, ["truncate", "blob", "log", "project"]);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (3, 4));
        assert_eq!(filled.project_revision, 4);
        assert_eq!(project.image.blob, filled.blob);
        assert_eq!((project.image.width, project.image.height), (WIDTH, HEIGHT));
        assert_eq!(project.regions, vec![r1()]);
    }

    #[test]
    fn 新しい_blob_の名前は画素の_blake3_で中身は範囲の中だけ塗られている() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        let (name, pixels) = store.put.first().expect("blob が書かれた").clone();
        assert_eq!(name, blake3_hex(&pixels));
        assert_eq!(name, filled.blob);
        assert_eq!(pixels.len(), original().len());
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = ((y * WIDTH + x) * 4) as usize;
                let inside = (2..6).contains(&x) && (1..4).contains(&y);
                let expected: [u8; 4] = if inside {
                    [255, 0, 0, 255]
                } else {
                    [50, 60, 70, 255]
                };
                assert_eq!(pixels[at..at + 4], expected, "({x}, {y})");
            }
        }
    }

    #[test]
    fn ログの行は範囲の_id_と色と結果の画像と通し番号を持つ() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        assert_eq!(
            store.lines,
            [LogLine::Fill {
                color: [255, 0, 0, 255],
                image: ImageRef {
                    blob: filled.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                region: "r1".to_string(),
                seq: 3,
            }]
        );
    }

    #[test]
    fn 結果の範囲はぼかしを含む_bbox_とタイルの数() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        assert_eq!(
            (
                filled.preview.bbox.x,
                filled.preview.bbox.y,
                filled.preview.bbox.width,
                filled.preview.bbox.height
            ),
            (2, 1, 4, 3)
        );
        assert_eq!(filled.preview.tiles, 1);
    }

    #[test]
    fn 知らない範囲は対象なしで何も書かない() {
        let mut store = stored_with(vec![r1()]);

        let result = fill(&mut store, &red("r9"));

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かず_blob_も読まない() {
        let mut store = stored_with(vec![r1()]);
        let request = Fill {
            expected_revision: Some(9),
            ..red("r1")
        };

        let result = fill(&mut store, &request);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
        assert_eq!(store.blob_reads.get(), 0);
    }

    #[test]
    fn 期待する版が合えば塗れる() {
        let mut store = stored_with(vec![r1()]);
        let request = Fill {
            expected_revision: Some(3),
            ..red("r1")
        };

        let result = fill(&mut store, &request);

        assert!(result.is_ok());
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored_with(vec![r1()]);
        store.blob[0] ^= 1;

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 保存されている範囲が壊れていれば内部エラーで何も書かない() {
        let broken = Region {
            polygon: vec![(1.0, 1.0), (2.0, 2.0), (3.0, 3.0)],
            ..r1()
        };
        let mut store = stored_with(vec![broken]);

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 保存されている範囲が画像の外なら内部エラーで何も書かない() {
        let outside = Region {
            polygon: vec![(100.0, 100.0), (120.0, 100.0), (120.0, 120.0)],
            ..r1()
        };
        let mut store = stored_with(vec![outside]);

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プロジェクトが無ければ対象なし() {
        let mut store = FakeStore::default();

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに_bbox_とタイルの数を返す() {
        let store = stored_with(vec![r1()]);

        let preview = fill_preview(&store, &red("r1")).expect("返る");

        assert_eq!((preview.bbox.x, preview.bbox.width), (2, 4));
        assert_eq!(preview.tiles, 1);
        assert_eq!(store.blob_reads.get(), 0);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プレビューも知らない範囲と違う版は断る() {
        let store = stored_with(vec![r1()]);
        let request = Fill {
            expected_revision: Some(9),
            ..red("r1")
        };

        assert!(matches!(
            fill_preview(&store, &red("r2")),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            fill_preview(&store, &request),
            Err(Error::Conflict(_))
        ));
    }
}
