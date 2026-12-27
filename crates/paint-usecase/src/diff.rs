use crate::codec::ImageCodec;
use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::rollback::find;
use crate::store::{ImageRef, ProjectReader, Region};
use paint_domain::diff::{DiffImages, compare};
use paint_domain::image::Image;
use paint_domain::region::{Bounds, tile_count};

pub struct DiffRequest {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RegionChanges {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffSide {
    pub blob: String,
    pub height: u32,
    pub id: String,
    pub project_revision: u64,
    pub width: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffInfo {
    pub bbox: Option<Bounds>,
    pub canvas_height: u32,
    pub canvas_width: u32,
    pub changed_pixels: u64,
    pub from: DiffSide,
    pub max_channel_diff: [u8; 4],
    pub project_revision: u64,
    pub regions: RegionChanges,
    pub tiles: u64,
    pub to: DiffSide,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffPngs {
    pub absdiff: Vec<u8>,
    pub after: Vec<u8>,
    pub before: Vec<u8>,
    pub bbox: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedDiff {
    pub dir: String,
    pub info: DiffInfo,
}

pub trait DiffSink {
    /// 4 枚の画像を保存して、置いたフォルダ（プロジェクトからの相対パス）を返す。
    /// # Errors
    /// 保存できなかったとき。
    fn save_diff(&self, pngs: &DiffPngs, info: &DiffInfo) -> Result<String, Error>;
}

/// 2 つのチェックポイントを比べる。読む約束（`ProjectReader`）と記録の約束（`DiffSink`）だけを受け取るので、プロジェクトは書き換えられない。
/// 大きさが違うときは、大きいほうの台紙に左上を合わせ、画像の外は透明として比べる（`paint_domain::diff`）。
/// # Errors
/// プロジェクトか、チェックポイントか、その blob が無いとき（3）、blob の中身がハッシュと違うとき（5）、台紙が大きすぎるとき（2）、project.json が壊れているとき・保存に失敗したとき（1）。
pub fn diff(
    source: &impl ProjectReader,
    codec: &impl ImageCodec,
    sink: &impl DiffSink,
    request: &DiffRequest,
) -> Result<SavedDiff, Error> {
    let project = source.read_project()?;
    let from = find(&project, &request.from)?;
    let to = find(&project, &request.to)?;
    let before = load(source, &from.image)?;
    let after = load(source, &to.image)?;
    let compared = compare(&before, &after)?;
    let pngs = encode(codec, &compared.images)?;
    let info = DiffInfo {
        bbox: compared.bbox,
        canvas_height: compared.canvas_height,
        canvas_width: compared.canvas_width,
        changed_pixels: compared.changed_pixels,
        from: side(&from.id, from.project_revision, &from.image),
        max_channel_diff: compared.max_channel_diff,
        project_revision: project.project_revision,
        regions: region_changes(&from.regions, &to.regions),
        tiles: compared.bbox.map_or(0, tile_count),
        to: side(&to.id, to.project_revision, &to.image),
    };
    let dir = sink.save_diff(&pngs, &info)?;

    Ok(SavedDiff { dir, info })
}

fn load(source: &impl ProjectReader, reference: &ImageRef) -> Result<Image, Error> {
    let expected = expected_len(reference)?;
    let pixels = source.read_blob(&reference.blob, expected)?;

    verified_image(reference, pixels)
}

fn encode(codec: &impl ImageCodec, images: &DiffImages) -> Result<DiffPngs, Error> {
    Ok(DiffPngs {
        absdiff: codec.encode(&images.absdiff)?,
        after: codec.encode(&images.after)?,
        before: codec.encode(&images.before)?,
        bbox: codec.encode(&images.bbox)?,
    })
}

fn side(id: &str, project_revision: u64, image: &ImageRef) -> DiffSide {
    DiffSide {
        blob: image.blob.clone(),
        height: image.height,
        id: id.to_string(),
        project_revision,
        width: image.width,
    }
}

fn region_changes(from: &[Region], to: &[Region]) -> RegionChanges {
    let find_in = |list: &[Region], id: &str| list.iter().find(|region| region.id == id).cloned();

    RegionChanges {
        added: to
            .iter()
            .filter(|region| find_in(from, &region.id).is_none())
            .map(|region| region.id.clone())
            .collect(),
        changed: to
            .iter()
            .filter(|region| find_in(from, &region.id).is_some_and(|old| old != **region))
            .map(|region| region.id.clone())
            .collect(),
        removed: from
            .iter()
            .filter(|region| find_in(to, &region.id).is_none())
            .map(|region| region.id.clone())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::{DiffInfo, DiffPngs, DiffRequest, DiffSink, diff};
    use crate::codec::ImageCodec;
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, Project, ProjectReader, Region};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    struct FakeCodec;

    struct FakeSource {
        blobs: BTreeMap<String, Vec<u8>>,
        project: Project,
    }

    struct FakeSink {
        fail: bool,
        saved: RefCell<Vec<(DiffPngs, DiffInfo)>>,
    }

    impl ImageCodec for FakeCodec {
        fn decode(&self, _bytes: &[u8]) -> Result<Image, Error> {
            Err(Error::Internal("diff では使わない".to_string()))
        }

        fn encode(&self, image: &Image) -> Result<Vec<u8>, Error> {
            let mut bytes = vec![
                image.width().to_le_bytes()[0],
                image.height().to_le_bytes()[0],
            ];
            bytes.extend_from_slice(image.pixels());
            Ok(bytes)
        }
    }

    impl ProjectReader for FakeSource {
        fn read_blob(&self, hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            self.blobs
                .get(hash)
                .cloned()
                .ok_or_else(|| Error::NotFound("blob".to_string()))
        }

        fn read_project(&self) -> Result<Project, Error> {
            Ok(self.project.clone())
        }
    }

    impl DiffSink for FakeSink {
        fn save_diff(&self, pngs: &DiffPngs, info: &DiffInfo) -> Result<String, Error> {
            if self.fail {
                return Err(Error::Internal("保存できません".to_string()));
            }
            self.saved.borrow_mut().push((pngs.clone(), info.clone()));
            Ok(format!(".paint/diffs/{}_{}", info.from.id, info.to.id))
        }
    }

    fn pixels(red: u8, count: usize) -> Vec<u8> {
        (0..count).flat_map(|_| [red, 0, 0, 255]).collect()
    }

    fn reference(pixels: &[u8], width: u32, height: u32) -> ImageRef {
        ImageRef {
            blob: blake3_hex(pixels),
            height,
            width,
        }
    }

    fn region(id: &str, feather: f64) -> Region {
        Region {
            feather,
            id: id.to_string(),
            polygon: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)],
        }
    }

    fn checkpoint(id: &str, image: ImageRef, regions: Vec<Region>, revision: u64) -> Checkpoint {
        Checkpoint {
            id: id.to_string(),
            image,
            name: None,
            project_revision: revision,
            regions,
            restored_from: None,
            seq: revision,
        }
    }

    fn source() -> FakeSource {
        let small = pixels(10, 2);
        let strong = pixels(90, 2);
        let large = pixels(10, 6);
        let mut blobs = BTreeMap::new();
        for bytes in [&small, &strong, &large] {
            blobs.insert(blake3_hex(bytes), bytes.clone());
        }
        let checkpoints = vec![
            checkpoint(
                "cp-0001",
                reference(&small, 2, 1),
                vec![region("r1", 0.0), region("r2", 0.0)],
                3,
            ),
            checkpoint(
                "cp-0002",
                reference(&strong, 2, 1),
                vec![region("r1", 2.0), region("r3", 0.0)],
                5,
            ),
            checkpoint("cp-0003", reference(&large, 3, 2), Vec::new(), 7),
        ];

        FakeSource {
            blobs,
            project: Project {
                checkpoints,
                image: reference(&strong, 2, 1),
                last_seq: 9,
                next_region: 4,
                project_revision: 9,
                regions: Vec::new(),
            },
        }
    }

    fn sink() -> FakeSink {
        FakeSink {
            fail: false,
            saved: RefCell::new(Vec::new()),
        }
    }

    fn request(from: &str, to: &str) -> DiffRequest {
        DiffRequest {
            from: from.to_string(),
            to: to.to_string(),
        }
    }

    #[test]
    fn 画素の違いと範囲の違いと両側の情報を返し_4枚の画像を記録する() {
        let sink = sink();

        let saved = diff(&source(), &FakeCodec, &sink, &request("cp-0001", "cp-0002")).unwrap();

        assert_eq!(saved.dir, ".paint/diffs/cp-0001_cp-0002");
        assert_eq!(saved.info.changed_pixels, 2);
        assert_eq!(saved.info.max_channel_diff, [80, 0, 0, 0]);
        assert_eq!(saved.info.tiles, 1);
        assert_eq!((saved.info.canvas_width, saved.info.canvas_height), (2, 1));
        assert_eq!(saved.info.regions.added, vec!["r3".to_string()]);
        assert_eq!(saved.info.regions.removed, vec!["r2".to_string()]);
        assert_eq!(saved.info.regions.changed, vec!["r1".to_string()]);
        assert_eq!(saved.info.from.id, "cp-0001");
        assert_eq!(saved.info.from.project_revision, 3);
        assert_eq!(saved.info.to.project_revision, 5);
        assert_eq!(saved.info.project_revision, 9);
        let calls = sink.saved.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, saved.info);
        assert!(!calls[0].0.before.is_empty() && !calls[0].0.bbox.is_empty());
    }

    #[test]
    fn 同じチェックポイントどうしなら差は無い() {
        let saved = diff(
            &source(),
            &FakeCodec,
            &sink(),
            &request("cp-0002", "cp-0002"),
        )
        .unwrap();

        assert_eq!(saved.info.changed_pixels, 0);
        assert_eq!(saved.info.bbox, None);
        assert_eq!(saved.info.tiles, 0);
        assert_eq!(saved.info.regions.changed, Vec::<String>::new());
    }

    #[test]
    fn 大きさが違えば台紙は大きいほうで_大きさの違いも情報に出る() {
        let saved = diff(
            &source(),
            &FakeCodec,
            &sink(),
            &request("cp-0001", "cp-0003"),
        )
        .unwrap();

        assert_eq!((saved.info.canvas_width, saved.info.canvas_height), (3, 2));
        assert_eq!((saved.info.from.width, saved.info.to.width), (2, 3));
        assert_eq!(saved.info.changed_pixels, 4);
    }

    #[test]
    fn 無いチェックポイントは対象なしで_何も保存しない() {
        for (from, to) in [("cp-0009", "cp-0001"), ("cp-0001", "cp-0009")] {
            let sink = sink();

            let result = diff(&source(), &FakeCodec, &sink, &request(from, to));

            assert!(matches!(result, Err(Error::NotFound(_))));
            assert!(sink.saved.borrow().is_empty());
        }
    }

    #[test]
    fn blob_が無ければ対象なし_壊れていればハッシュ不一致() {
        let mut missing = source();
        missing.blobs.clear();
        let mut broken = source();
        for bytes in broken.blobs.values_mut() {
            bytes[0] ^= 1;
        }

        let missing_result = diff(
            &missing,
            &FakeCodec,
            &sink(),
            &request("cp-0001", "cp-0002"),
        );
        let broken_result = diff(&broken, &FakeCodec, &sink(), &request("cp-0001", "cp-0002"));

        assert!(matches!(missing_result, Err(Error::NotFound(_))));
        assert!(matches!(broken_result, Err(Error::HashMismatch(_))));
    }

    #[test]
    fn 保存に失敗すればそのエラーを返す() {
        let sink = FakeSink {
            fail: true,
            saved: RefCell::new(Vec::new()),
        };

        let result = diff(&source(), &FakeCodec, &sink, &request("cp-0001", "cp-0002"));

        assert!(matches!(result, Err(Error::Internal(_))));
    }
}
