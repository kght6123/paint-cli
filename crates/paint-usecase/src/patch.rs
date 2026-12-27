use crate::error::Error;
use crate::fill::{Filled, Target, apply_to_region, image_error, preview_for_region};
use crate::region::RegionPreview;
use crate::store::{LogLine, ProjectReader, Store};
use paint_domain::patch::patch_self as patch_self_image;

pub struct PatchSelf {
    pub expected_revision: Option<u64>,
    pub offset: (i32, i32),
    pub region: String,
}

/// 範囲の窓に、画像の中の別の場所の画素を重ねて、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、project.json が壊れているとき（1）、保存に失敗したとき。
pub fn patch_self(
    store: &mut (impl Store + ProjectReader),
    request: &PatchSelf,
) -> Result<Filled, Error> {
    let offset = request.offset;
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    apply_to_region(
        store,
        target,
        |image, mask| patch_self_image(image, mask, offset).map_err(image_error),
        |image, region, seq| LogLine::PatchSelf {
            image,
            offset,
            region,
            seq,
        },
    )
}

/// 貼ったときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `patch_self` と同じ（blob と書き込みの失敗を除く）。
pub fn patch_self_preview(
    source: &impl ProjectReader,
    request: &PatchSelf,
) -> Result<RegionPreview, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    preview_for_region(source, target)
}

#[cfg(test)]
mod tests {
    use super::{PatchSelf, patch_self, patch_self_preview};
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
        let mut pixels = Vec::new();
        for _ in 0..HEIGHT {
            for x in 0..WIDTH {
                let value = u8::try_from(x * 10 + 10).unwrap_or(0);
                pixels.extend_from_slice(&[value, 0, 0, 255]);
            }
        }
        pixels
    }

    fn stored() -> FakeStore {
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
                regions: vec![Region {
                    feather: 0.0,
                    id: "r1".to_string(),
                    polygon: vec![(1.0, 1.0), (4.0, 1.0), (4.0, 4.0), (1.0, 4.0)],
                }],
            }),
            blob,
            ..FakeStore::default()
        }
    }

    fn request(region: &str) -> PatchSelf {
        PatchSelf {
            expected_revision: None,
            offset: (3, 0),
            region: region.to_string(),
        }
    }

    #[test]
    fn 貼ると_blob_ログ_project_の順に書き画像は新しい_blob_になる() {
        let mut store = stored();

        let done = patch_self(&mut store, &request("r1")).expect("貼れる");

        assert_eq!(store.calls, ["truncate", "blob", "log", "project"]);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (3, 4));
        assert_eq!(done.project_revision, 4);
        assert_eq!(project.image.blob, done.blob);
        assert_eq!(project.regions.len(), 1);
    }

    #[test]
    fn 新しい_blob_はコピー先だけがコピー元の画素になる() {
        let mut store = stored();

        let done = patch_self(&mut store, &request("r1")).expect("貼れる");

        let (name, pixels) = store.put.first().expect("blob が書かれた").clone();
        assert_eq!(name, blake3_hex(&pixels));
        assert_eq!(name, done.blob);
        let before = original();
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = ((y * WIDTH + x) * 4) as usize;
                let inside = (1..4).contains(&x) && (1..4).contains(&y);
                let source = if inside { at + 12 } else { at };
                assert_eq!(pixels[at..at + 4], before[source..source + 4], "({x}, {y})");
            }
        }
    }

    #[test]
    fn ログの行は範囲の_id_と_offset_と結果の画像と通し番号を持つ() {
        let mut store = stored();

        let done = patch_self(&mut store, &request("r1")).expect("貼れる");

        assert_eq!(
            store.lines,
            [LogLine::PatchSelf {
                image: ImageRef {
                    blob: done.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                offset: (3, 0),
                region: "r1".to_string(),
                seq: 3,
            }]
        );
    }

    #[test]
    fn 知らない範囲は対象なしで何も書かない() {
        let mut store = stored();

        let result = patch_self(&mut store, &request("r9"));

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かず_blob_も読まない() {
        let mut store = stored();
        let wrong = PatchSelf {
            expected_revision: Some(9),
            ..request("r1")
        };

        let result = patch_self(&mut store, &wrong);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
        assert_eq!(store.blob_reads.get(), 0);
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに_bbox_とタイルの数を返す() {
        let store = stored();

        let preview = patch_self_preview(&store, &request("r1")).expect("返る");

        assert_eq!((preview.bbox.x, preview.bbox.y), (1, 1));
        assert_eq!((preview.bbox.width, preview.bbox.height), (3, 3));
        assert_eq!(preview.tiles, 1);
        assert_eq!(store.blob_reads.get(), 0);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プレビューも知らない範囲と違う版は断る() {
        let store = stored();
        let wrong = PatchSelf {
            expected_revision: Some(9),
            ..request("r1")
        };

        assert!(matches!(
            patch_self_preview(&store, &request("r2")),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            patch_self_preview(&store, &wrong),
            Err(Error::Conflict(_))
        ));
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored();
        store.blob[0] ^= 1;

        let result = patch_self(&mut store, &request("r1"));

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(store.calls.is_empty());
    }
}
