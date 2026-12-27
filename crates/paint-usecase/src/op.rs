use crate::checkpoint::{CheckpointRequest, checkpoint, planned};
use crate::error::Error;
use crate::export::verified_image;
use crate::fill::{Fill, fill};
use crate::patch::{PatchExternal, PatchSelf, patch_external, patch_self};
use crate::region::{RegionAdd, region_add, region_id};
use crate::rollback::{RollbackRequest, rollback};
use crate::store::{ImageRef, ProjectReader, Store};
use paint_domain::fill::Rgba;
use paint_domain::image::Image;
use paint_domain::patch::{MAX_EXTERNAL_BYTES, Place};
use paint_domain::region::{Bounds, Point};

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Checkpoint {
        id: Option<String>,
        name: Option<String>,
    },
    Fill {
        color: Rgba,
        region: String,
    },
    PatchExternal {
        place: Place,
        region: String,
        source: ImageRef,
    },
    PatchSelf {
        offset: (i32, i32),
        region: String,
    },
    RegionAdd {
        feather: f64,
        id: Option<String>,
        polygon: Vec<Point>,
    },
    Rollback {
        id: Option<String>,
        restored_from: String,
    },
}

impl Op {
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Checkpoint { .. } => "checkpoint",
            Self::Fill { .. } => "fill",
            Self::PatchExternal { .. } => "patch_external",
            Self::PatchSelf { .. } => "patch_self",
            Self::RegionAdd { .. } => "region_add",
            Self::Rollback { .. } => "rollback",
        }
    }
}

pub fn run_op(
    store: &mut (impl Store + ProjectReader),
    op: &Op,
) -> Result<(Bounds, Option<String>), Error> {
    match op {
        Op::Checkpoint { id, name } => run_checkpoint(store, id.as_deref(), name.clone()),
        Op::Fill { color, region } => {
            let request = Fill {
                color: *color,
                expected_revision: None,
                region: region.clone(),
            };
            Ok((fill(store, &request)?.preview.bbox, None))
        }
        Op::PatchExternal {
            place,
            region,
            source,
        } => run_patch_external(store, *place, region.clone(), source),
        Op::PatchSelf { offset, region } => {
            let request = PatchSelf {
                expected_revision: None,
                offset: *offset,
                region: region.clone(),
            };
            Ok((patch_self(store, &request)?.preview.bbox, None))
        }
        Op::RegionAdd {
            feather,
            id,
            polygon,
        } => {
            let request = RegionAdd {
                expected_revision: None,
                feather: *feather,
                polygon: polygon.clone(),
            };
            run_region_add(store, id.as_deref(), &request)
        }
        Op::Rollback { id, restored_from } => {
            run_rollback(store, id.as_deref(), restored_from.clone())
        }
    }
}

fn run_checkpoint(
    store: &mut (impl Store + ProjectReader),
    id: Option<&str>,
    name: Option<String>,
) -> Result<(Bounds, Option<String>), Error> {
    let next = planned(&store.read_project()?)?;
    let request = CheckpointRequest {
        expected_revision: None,
        name,
    };
    ensure_id(id, &next.id)?;

    checkpoint(store, &request).map(|saved| (next.preview.bbox, Some(saved.id)))
}

fn run_rollback(
    store: &mut (impl Store + ProjectReader),
    id: Option<&str>,
    restored_from: String,
) -> Result<(Bounds, Option<String>), Error> {
    let next = planned(&store.read_project()?)?;
    let request = RollbackRequest {
        checkpoint: restored_from,
        expected_revision: None,
    };
    ensure_id(id, &next.id)?;

    rollback(store, &request).map(|saved| (next.preview.bbox, Some(saved.id)))
}

fn run_region_add(
    store: &mut (impl Store + ProjectReader),
    id: Option<&str>,
    request: &RegionAdd,
) -> Result<(Bounds, Option<String>), Error> {
    let next = region_id(store.read_project()?.next_region);
    ensure_id(id, &next)?;

    region_add(store, request).map(|added| (added.preview.bbox, Some(added.region_id)))
}

fn run_patch_external(
    store: &mut (impl Store + ProjectReader),
    place: Place,
    region: String,
    source: &ImageRef,
) -> Result<(Bounds, Option<String>), Error> {
    let external = load_image(source, MAX_EXTERNAL_BYTES, |hash, len| {
        store.read_blob(hash, len)
    })?;
    let request = PatchExternal {
        expected_revision: None,
        external: &external,
        place,
        region,
    };

    Ok((patch_external(store, &request)?.preview.bbox, None))
}

fn ensure_id(given: Option<&str>, assigned: &str) -> Result<(), Error> {
    if let Some(given) = given
        && given != assigned
    {
        return Err(Error::InvalidInput(format!(
            "id が採番と違います（指定 {given}、次の番号は {assigned}）。id を省くか、合わせてください"
        )));
    }

    Ok(())
}

pub(crate) fn load_image(
    reference: &ImageRef,
    limit: usize,
    read: impl FnOnce(&str, usize) -> Result<Vec<u8>, Error>,
) -> Result<Image, Error> {
    let is_hash = reference.blob.len() == 64
        && reference
            .blob
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if !is_hash {
        return Err(Error::InvalidInput(
            "画像の blob は、16 進の小文字 64 桁で指定してください".to_string(),
        ));
    }
    let len = Image::byte_len(reference.width, reference.height)?;
    if len > limit {
        return Err(Error::InvalidInput(format!(
            "画像が大きすぎます（{len} バイト、上限 {limit} バイト）"
        )));
    }
    let pixels = read(&reference.blob, len)?;

    verified_image(reference, pixels)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{Op, run_op};
    use crate::checkpoint::{CheckpointRequest, checkpoint};
    use crate::error::Error;
    use crate::fill::{Fill, fill};
    use crate::init::init;
    use crate::patch::{PatchExternal, PatchSelf, patch_external, patch_self};
    use crate::region::{RegionAdd, region_add};
    use crate::rollback::{RollbackRequest, rollback};
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;
    use paint_domain::patch::Place;
    use std::collections::BTreeMap;

    const POLYGON: [(f64, f64); 4] = [(0.5, 0.5), (3.5, 0.5), (3.5, 2.5), (0.5, 2.5)];
    pub(crate) const RED: [u8; 4] = [255, 0, 0, 255];
    const PLACE: Place = Place {
        h: 2,
        w: 2,
        x: 1,
        y: 0,
    };

    #[derive(Clone, Default, PartialEq, Debug)]
    pub(crate) struct MemoryStore {
        blobs: BTreeMap<String, Vec<u8>>,
        lines: Vec<LogLine>,
        project: Option<Project>,
    }

    impl ProjectReader for MemoryStore {
        fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            let pixels = self
                .blobs
                .get(hash)
                .ok_or_else(|| Error::NotFound("blob".to_string()))?;
            assert_eq!(pixels.len(), expected_len);
            Ok(pixels.clone())
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project
                .clone()
                .ok_or_else(|| Error::NotFound("project.json".to_string()))
        }
    }

    impl Store for MemoryStore {
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            Ok(())
        }

        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.lines.push(line.clone());
            Ok(())
        }

        fn commit(&mut self) -> Result<(), Error> {
            Ok(())
        }

        fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
            self.blobs.insert(hash.to_string(), pixels.to_vec());
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.project = Some(project.clone());
            Ok(())
        }
    }

    fn source() -> Image {
        Image::new(2, 2, [0, 255, 0, 255].repeat(4)).expect("作れる")
    }

    fn source_ref() -> ImageRef {
        ImageRef {
            blob: blake3_hex(source().pixels()),
            height: 2,
            width: 2,
        }
    }

    pub(crate) fn stored() -> MemoryStore {
        let mut store = MemoryStore::default();
        let pixels = (0..48).collect();
        let image = Image::new(4, 3, pixels).expect("作れる");
        init(&mut store, "test", &image).expect("init できる");
        store
            .put_blob(&source_ref().blob, source().pixels())
            .expect("入る");
        store
    }

    pub(crate) fn region_op(id: Option<&str>) -> Op {
        Op::RegionAdd {
            feather: 0.5,
            id: id.map(str::to_string),
            polygon: POLYGON.to_vec(),
        }
    }

    pub(crate) fn all_ops() -> Vec<Op> {
        vec![
            region_op(Some("r1")),
            Op::Checkpoint {
                id: Some("cp-0001".to_string()),
                name: Some("前".to_string()),
            },
            Op::Fill {
                color: RED,
                region: "r1".to_string(),
            },
            Op::PatchSelf {
                offset: (1, 0),
                region: "r1".to_string(),
            },
            Op::PatchExternal {
                place: PLACE,
                region: "r1".to_string(),
                source: source_ref(),
            },
            region_op(None),
            Op::Rollback {
                id: Some("cp-0002".to_string()),
                restored_from: "cp-0001".to_string(),
            },
            region_op(Some("r3")),
        ]
    }

    fn run_commands(store: &mut MemoryStore) {
        let add = RegionAdd {
            expected_revision: None,
            feather: 0.5,
            polygon: POLYGON.to_vec(),
        };
        let mark = CheckpointRequest {
            expected_revision: None,
            name: Some("前".to_string()),
        };
        let paint = Fill {
            color: RED,
            expected_revision: None,
            region: "r1".to_string(),
        };
        let copy = PatchSelf {
            expected_revision: None,
            offset: (1, 0),
            region: "r1".to_string(),
        };
        let external = source();
        let paste = PatchExternal {
            expected_revision: None,
            external: &external,
            place: PLACE,
            region: "r1".to_string(),
        };
        let back = RollbackRequest {
            checkpoint: "cp-0001".to_string(),
            expected_revision: None,
        };

        region_add(store, &add).expect("範囲");
        checkpoint(store, &mark).expect("チェックポイント");
        fill(store, &paint).expect("塗る");
        patch_self(store, &copy).expect("写す");
        patch_external(store, &paste).expect("貼る");
        region_add(store, &add).expect("範囲");
        rollback(store, &back).expect("戻す");
        region_add(store, &add).expect("範囲");
    }

    #[test]
    fn 操作を順に実行した結果は_コマンドを順に実行した結果と同じになる() {
        let mut by_op = stored();
        let mut by_command = stored();

        let ids: Vec<Option<String>> = all_ops()
            .iter()
            .map(|op| run_op(&mut by_op, op).expect("実行できる").1)
            .collect();
        run_commands(&mut by_command);

        assert_eq!(by_op, by_command);
        assert_eq!(ids[6].as_deref(), Some("cp-0002"));
        assert_eq!(ids[7].as_deref(), Some("r3"));
    }

    #[test]
    fn 指定した_id_が採番と違えば引数エラーで何も書かない() {
        let wrong = [
            region_op(Some("r2")),
            Op::Checkpoint {
                id: Some("cp-0002".to_string()),
                name: None,
            },
            Op::Rollback {
                id: Some("cp-0009".to_string()),
                restored_from: "cp-0001".to_string(),
            },
        ];

        for op in wrong {
            let mut store = stored();
            let before = store.clone();

            let failed = run_op(&mut store, &op).expect_err("失敗する");

            assert!(matches!(failed, Error::InvalidInput(_)));
            assert_eq!(store, before);
        }
    }

    #[test]
    fn patch_external_の元の画像が_blobs_に無いか大きすぎるか名前が変なら断る() {
        let paste = |source: ImageRef| {
            let mut store = stored();
            run_op(&mut store, &region_op(None)).expect("範囲");
            let op = Op::PatchExternal {
                place: PLACE,
                region: "r1".to_string(),
                source,
            };
            run_op(&mut store, &op).expect_err("失敗する")
        };
        let unknown = ImageRef {
            blob: "0".repeat(64),
            ..source_ref()
        };
        let huge = ImageRef {
            height: 8192,
            width: 8192,
            ..source_ref()
        };
        let strange = ImageRef {
            blob: "../project.json".to_string(),
            ..source_ref()
        };

        assert!(matches!(paste(unknown), Error::NotFound(_)));
        assert!(matches!(paste(huge), Error::InvalidInput(_)));
        assert!(matches!(paste(strange), Error::InvalidInput(_)));
    }
}
