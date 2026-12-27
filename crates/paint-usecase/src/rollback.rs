use crate::checkpoint::{Planned, Saved, planned};
use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::record::{ensure_expected_revision, record_with};
use crate::store::{Checkpoint, LogLine, Project, ProjectReader, Store};

pub struct RollbackRequest {
    pub checkpoint: String,
    pub expected_revision: Option<u64>,
}

/// 指定したチェックポイントの状態（画像と範囲の一覧）へ戻す。履歴は追記だけで、既存のチェックポイントは消さず、戻した状態を新しい id のチェックポイントにする（戻し元の id は `restored_from` に残す）。
/// 次の範囲の番号（`next_region`）は戻さない。戻して消えた範囲の id を、あとから足した範囲が名乗らないため。project_revision と last_seq は上がる。
/// 戻し先の画像の blob は、書く前に読んでハッシュを確かめる（無い・壊れているものを指す project.json を書かないため）。
/// # Errors
/// プロジェクトか、チェックポイントか、その blob が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、project.json が壊れているとき・番号があふれるとき（1）、保存に失敗したとき。どれも、何も書かない。
pub fn rollback(
    store: &mut (impl Store + ProjectReader),
    request: &RollbackRequest,
) -> Result<Saved, Error> {
    let project = store.read_project()?;
    let plan = plan(&project, request)?;
    let target = restorable(store, &project, &request.checkpoint)?;
    let id = plan.id.clone();
    let restored = target.id.clone();
    let line_image = target.image.clone();
    let line_restored = target.id.clone();
    let edit_id = plan.id.clone();

    let next = record_with(
        store,
        &project,
        &[],
        |next| {
            let made = Checkpoint {
                id: edit_id,
                image: target.image.clone(),
                name: None,
                project_revision: next.project_revision,
                regions: target.regions.clone(),
                restored_from: Some(restored),
                seq: next.last_seq,
            };
            next.image = target.image;
            next.regions = target.regions;
            next.checkpoints.push(made);
        },
        |seq| LogLine::Rollback {
            id,
            image: line_image,
            restored_from: line_restored,
            seq,
        },
    )?;

    Ok(Saved {
        blob: next.image.blob,
        id: plan.id,
        project_revision: next.project_revision,
    })
}

/// 戻したときの新しい id と、影響する範囲（画像の全体）だけを返す。blob は読まず、何も書かない。版とチェックポイントの確かめは、本番と同じ。
/// # Errors
/// `rollback` と同じ（blob と書き込みの失敗を除く）。
pub fn rollback_preview(
    source: &impl ProjectReader,
    request: &RollbackRequest,
) -> Result<Planned, Error> {
    let project = source.read_project()?;

    plan(&project, request)
}

fn restorable(
    store: &impl ProjectReader,
    project: &Project,
    id: &str,
) -> Result<Checkpoint, Error> {
    let target = find(project, id)?;
    let expected = expected_len(&target.image)?;
    let pixels = store.read_blob(&target.image.blob, expected)?;
    verified_image(&target.image, pixels)?;

    Ok(target)
}

pub(crate) fn find(project: &Project, id: &str) -> Result<Checkpoint, Error> {
    project
        .checkpoints
        .iter()
        .find(|checkpoint| checkpoint.id == id)
        .cloned()
        .ok_or_else(|| Error::NotFound(format!("チェックポイント {id} がありません")))
}

fn plan(project: &Project, request: &RollbackRequest) -> Result<Planned, Error> {
    ensure_expected_revision(project, request.expected_revision)?;
    find(project, &request.checkpoint)?;
    planned(project)
}

#[cfg(test)]
mod tests {
    use super::{RollbackRequest, rollback, rollback_preview};
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, LogLine, Project, ProjectReader, Region, Store};
    use paint_domain::hash::blake3_hex;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct FakeStore {
        blobs: BTreeMap<String, Vec<u8>>,
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
    }

    impl ProjectReader for FakeStore {
        fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            let bytes = self
                .blobs
                .get(hash)
                .cloned()
                .ok_or_else(|| Error::NotFound("blob".to_string()))?;
            if bytes.len() != expected_len {
                return Err(Error::HashMismatch("長さ".to_string()));
            }
            Ok(bytes)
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

        fn put_blob(&mut self, _hash: &str, _pixels: &[u8]) -> Result<(), Error> {
            self.calls.push("blob");
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.calls.push("project");
            self.project = Some(project.clone());
            Ok(())
        }
    }

    fn pixels(value: u8) -> Vec<u8> {
        vec![value, 0, 0, 255]
    }

    fn image(value: u8) -> ImageRef {
        ImageRef {
            blob: blake3_hex(&pixels(value)),
            height: 1,
            width: 1,
        }
    }

    fn region(id: &str) -> Region {
        Region {
            feather: 1.0,
            id: id.to_string(),
            polygon: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)],
        }
    }

    fn checkpoint(id: &str, value: u8, regions: Vec<Region>) -> Checkpoint {
        Checkpoint {
            id: id.to_string(),
            image: image(value),
            name: None,
            project_revision: 3,
            regions,
            restored_from: None,
            seq: 3,
        }
    }

    fn stored() -> FakeStore {
        let mut blobs = BTreeMap::new();
        blobs.insert(image(10).blob, pixels(10));
        blobs.insert(image(20).blob, pixels(20));
        FakeStore {
            blobs,
            project: Some(Project {
                checkpoints: vec![
                    checkpoint("cp-0001", 10, vec![region("r1")]),
                    checkpoint("cp-0002", 20, vec![region("r1"), region("r2")]),
                ],
                image: image(20),
                last_seq: 6,
                next_region: 3,
                project_revision: 9,
                regions: vec![region("r1"), region("r2")],
            }),
            ..FakeStore::default()
        }
    }

    fn request(id: &str) -> RollbackRequest {
        RollbackRequest {
            checkpoint: id.to_string(),
            expected_revision: None,
        }
    }

    #[test]
    fn 戻すと画像と範囲の一覧が戻し先のものになり版と通し番号が上がる() {
        let mut store = stored();

        let saved = rollback(&mut store, &request("cp-0001")).expect("戻せる");

        assert_eq!(saved.blob, image(10).blob);
        assert_eq!(saved.project_revision, 10);
        let project = store.project.expect("書かれている");
        assert_eq!(project.image, image(10));
        assert_eq!(project.regions, [region("r1")]);
        assert_eq!((project.last_seq, project.project_revision), (7, 10));
    }

    #[test]
    fn 戻した状態は新しい_id_のチェックポイントになり戻し元と既存のものが残る() {
        let mut store = stored();
        let before = store.project.clone().expect("ある").checkpoints;

        let saved = rollback(&mut store, &request("cp-0001")).expect("戻せる");

        assert_eq!(saved.id, "cp-0003");
        let checkpoints = store.project.expect("書かれている").checkpoints;
        assert_eq!(checkpoints[..2], before[..]);
        assert_eq!(
            checkpoints[2],
            Checkpoint {
                id: "cp-0003".to_string(),
                image: image(10),
                name: None,
                project_revision: 10,
                regions: vec![region("r1")],
                restored_from: Some("cp-0001".to_string()),
                seq: 7,
            }
        );
    }

    #[test]
    fn 次の範囲の番号は戻さず_戻して消えた範囲の_id_は使い回されない() {
        let mut store = stored();

        rollback(&mut store, &request("cp-0001")).expect("戻せる");

        let project = store.project.expect("書かれている");
        assert_eq!(project.next_region, 3);
        assert!(project.regions.iter().all(|region| region.id != "r2"));
    }

    #[test]
    fn 戻し先の_blob_を読んで確かめてから_ログと_project_json_だけ書く() {
        let mut store = stored();

        rollback(&mut store, &request("cp-0001")).expect("戻せる");

        assert_eq!(store.calls, ["truncate", "log", "project"]);
    }

    #[test]
    fn ログの行は新しい_id_と戻し元と戻した画像と通し番号を持つ() {
        let mut store = stored();

        rollback(&mut store, &request("cp-0002")).expect("戻せる");

        assert_eq!(
            store.lines,
            [LogLine::Rollback {
                id: "cp-0003".to_string(),
                image: image(20),
                restored_from: "cp-0002".to_string(),
                seq: 7,
            }]
        );
    }

    #[test]
    fn 無いチェックポイントは対象なしで何も書かない() {
        let mut store = stored();

        for id in ["cp-0009", "", "r1"] {
            let result = rollback(&mut store, &request(id));

            assert!(matches!(result, Err(Error::NotFound(_))), "{id:?}");
        }
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かない() {
        let mut store = stored();
        let stale = RollbackRequest {
            checkpoint: "cp-0001".to_string(),
            expected_revision: Some(8),
        };

        let result = rollback(&mut store, &stale);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 戻し先の_blob_が無ければ対象なし_壊れていればハッシュ不一致で何も書かない() {
        let mut missing = stored();
        missing.blobs.remove(&image(10).blob);
        let mut broken = stored();
        broken.blobs.insert(image(10).blob, pixels(11));

        let gone = rollback(&mut missing, &request("cp-0001"));
        let bad = rollback(&mut broken, &request("cp-0001"));

        assert!(matches!(gone, Err(Error::NotFound(_))));
        assert!(matches!(bad, Err(Error::HashMismatch(_))));
        assert!(missing.calls.is_empty());
        assert!(broken.calls.is_empty());
    }

    #[test]
    fn プロジェクトが無ければ対象なしになる() {
        let mut store = FakeStore::default();

        let result = rollback(&mut store, &request("cp-0001"));

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn dry_run_は何も書かず_blob_も読まず_新しい_id_と画像全体の範囲を返す() {
        let mut store = stored();
        store.blobs.clear();

        let planned = rollback_preview(&store, &request("cp-0001")).expect("決められる");

        assert_eq!(planned.id, "cp-0003");
        let bbox = planned.preview.bbox;
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (0, 0, 1, 1));
        assert_eq!(planned.preview.tiles, 1);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn dry_run_も版と戻し先を本番と同じに確かめる() {
        let store = stored();
        let stale = RollbackRequest {
            checkpoint: "cp-0001".to_string(),
            expected_revision: Some(1),
        };

        assert!(matches!(
            rollback_preview(&store, &stale),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            rollback_preview(&store, &request("cp-0009")),
            Err(Error::NotFound(_))
        ));
    }
}
