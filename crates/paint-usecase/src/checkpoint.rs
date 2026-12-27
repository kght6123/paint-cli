use crate::error::Error;
use crate::record::{ensure_expected_revision, record_with};
use crate::region::RegionPreview;
use crate::store::{Checkpoint, LogLine, Project, ProjectReader, Store, checkpoint_number};
use paint_domain::region::{Bounds, tile_count};

const MAX_NAME_CHARS: usize = 100;

pub struct CheckpointRequest {
    pub expected_revision: Option<u64>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub id: String,
    pub preview: RegionPreview,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub blob: String,
    pub id: String,
    pub project_revision: u64,
}

/// いまの状態（画像と範囲の一覧）を、新しい id（cp-0001 の形）のチェックポイントとして残す。画像と範囲は変わらず、チェックポイントの一覧が 1 つ増える。保存の順番は `record_with` のとおり（blob は書かない）。project_revision と last_seq は上がる。
/// # Errors
/// プロジェクトが無いとき（3）、`expected_revision` が違うとき（4）、名前が不正なとき（2）、project.json が壊れているとき・番号があふれるとき（1）、保存に失敗したとき。
pub fn checkpoint(
    store: &mut (impl Store + ProjectReader),
    request: &CheckpointRequest,
) -> Result<Saved, Error> {
    let project = store.read_project()?;
    let planned = plan(&project, request)?;
    let id = planned.id.clone();
    let edit_id = planned.id.clone();
    let name = request.name.clone();
    let edit_name = request.name.clone();
    let image = project.image.clone();

    let next = record_with(
        store,
        &project,
        &[],
        |next| {
            let made = snapshot(next, edit_id, edit_name, None);
            next.checkpoints.push(made);
        },
        |seq| LogLine::Checkpoint {
            id,
            image,
            name,
            seq,
        },
    )?;

    Ok(Saved {
        blob: next.image.blob,
        id: planned.id,
        project_revision: next.project_revision,
    })
}

/// 作ったときの id と、影響する範囲（画像の全体）だけを返す。何も書かない。確かめは、本番と同じ。
/// # Errors
/// `checkpoint` と同じ（書き込みの失敗を除く）。
pub fn checkpoint_preview(
    source: &impl ProjectReader,
    request: &CheckpointRequest,
) -> Result<Planned, Error> {
    let project = source.read_project()?;

    plan(&project, request)
}

pub(crate) fn snapshot(
    next: &Project,
    id: String,
    name: Option<String>,
    restored_from: Option<String>,
) -> Checkpoint {
    Checkpoint {
        id,
        image: next.image.clone(),
        name,
        project_revision: next.project_revision,
        regions: next.regions.clone(),
        restored_from,
        seq: next.last_seq,
    }
}

pub(crate) fn planned(project: &Project) -> Result<Planned, Error> {
    let bbox = Bounds {
        height: project.image.height,
        width: project.image.width,
        x: 0,
        y: 0,
    };

    Ok(Planned {
        id: next_id(&project.checkpoints)?,
        preview: RegionPreview {
            bbox,
            tiles: tile_count(bbox),
        },
    })
}

fn plan(project: &Project, request: &CheckpointRequest) -> Result<Planned, Error> {
    ensure_expected_revision(project, request.expected_revision)?;
    check_name(request.name.as_deref())?;
    planned(project)
}

fn next_id(checkpoints: &[Checkpoint]) -> Result<String, Error> {
    let largest = checkpoints
        .iter()
        .filter_map(|checkpoint| checkpoint_number(&checkpoint.id))
        .max()
        .unwrap_or(0);
    let next = largest
        .checked_add(1)
        .ok_or_else(|| Error::Internal("チェックポイントの番号があふれました".to_string()))?;

    Ok(format!("cp-{next:04}"))
}

fn check_name(name: Option<&str>) -> Result<(), Error> {
    let bad = name.is_some_and(|text| {
        text.trim().is_empty()
            || text.chars().count() > MAX_NAME_CHARS
            || text.chars().any(char::is_control)
    });
    if bad {
        return Err(Error::InvalidInput(format!(
            "名前は 1 文字以上 {MAX_NAME_CHARS} 文字以下にしてください（空白だけ・改行などの制御文字は使えません）"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{CheckpointRequest, checkpoint, checkpoint_preview};
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, LogLine, Project, ProjectReader, Region, Store};

    #[derive(Default)]
    struct FakeStore {
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
    }

    impl ProjectReader for FakeStore {
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            Err(Error::NotFound("blob".to_string()))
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

    fn image() -> ImageRef {
        ImageRef {
            blob: "image".to_string(),
            height: 300,
            width: 600,
        }
    }

    fn region(id: &str) -> Region {
        Region {
            feather: 1.0,
            id: id.to_string(),
            polygon: vec![(1.0, 1.0), (5.0, 1.0), (5.0, 5.0)],
        }
    }

    fn stored() -> FakeStore {
        FakeStore {
            project: Some(Project {
                checkpoints: Vec::new(),
                image: image(),
                last_seq: 4,
                next_region: 2,
                project_revision: 7,
                regions: vec![region("r1")],
            }),
            ..FakeStore::default()
        }
    }

    fn request() -> CheckpointRequest {
        CheckpointRequest {
            expected_revision: None,
            name: Some("下書き".to_string()),
        }
    }

    #[test]
    fn いまの画像と範囲を_cp_0001_として残し版と通し番号が上がる() {
        let mut store = stored();

        let saved = checkpoint(&mut store, &request()).expect("残せる");

        assert_eq!(saved.id, "cp-0001");
        assert_eq!(saved.blob, "image");
        assert_eq!(saved.project_revision, 8);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (5, 8));
        assert_eq!(
            project.checkpoints,
            [Checkpoint {
                id: "cp-0001".to_string(),
                image: image(),
                name: Some("下書き".to_string()),
                project_revision: 8,
                regions: vec![region("r1")],
                restored_from: None,
                seq: 5,
            }]
        );
        assert_eq!(project.image, image());
        assert_eq!(project.regions, [region("r1")]);
        assert_eq!(project.next_region, 2);
    }

    #[test]
    fn 画像は変わらないので_blob_は書かず_ログとプロジェクトだけ書く() {
        let mut store = stored();

        checkpoint(&mut store, &request()).expect("残せる");

        assert_eq!(store.calls, ["truncate", "log", "project"]);
    }

    #[test]
    fn ログの行は_id_と名前とそのときの画像と通し番号を持つ() {
        let mut store = stored();

        checkpoint(&mut store, &request()).expect("残せる");

        assert_eq!(
            store.lines,
            [LogLine::Checkpoint {
                id: "cp-0001".to_string(),
                image: image(),
                name: Some("下書き".to_string()),
                seq: 5,
            }]
        );
    }

    #[test]
    fn 続けて残すと_id_は増えて前のチェックポイントも残る() {
        let mut store = stored();
        let unnamed = CheckpointRequest {
            expected_revision: None,
            name: None,
        };

        checkpoint(&mut store, &request()).expect("残せる");
        let second = checkpoint(&mut store, &unnamed).expect("残せる");

        assert_eq!(second.id, "cp-0002");
        let ids: Vec<String> = store
            .project
            .expect("書かれている")
            .checkpoints
            .into_iter()
            .map(|checkpoint| checkpoint.id)
            .collect();
        assert_eq!(ids, ["cp-0001", "cp-0002"]);
    }

    #[test]
    fn 期待する版が違えば競合で何も書かない() {
        let mut store = stored();
        let stale = CheckpointRequest {
            expected_revision: Some(6),
            name: None,
        };

        let result = checkpoint(&mut store, &stale);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 名前が空白だけ_長すぎる_制御文字入りなら入力の誤りで何も書かない() {
        let too_long = "あ".repeat(101);
        for bad in [" ", "", too_long.as_str(), "a\nb", "a\u{7f}b"] {
            let mut store = stored();
            let request = CheckpointRequest {
                expected_revision: None,
                name: Some(bad.to_string()),
            };

            let result = checkpoint(&mut store, &request);

            assert!(matches!(result, Err(Error::InvalidInput(_))), "{bad:?}");
            assert!(store.calls.is_empty());
        }
    }

    #[test]
    fn 名前は100文字ちょうどまで通る() {
        let mut store = stored();
        let request = CheckpointRequest {
            expected_revision: None,
            name: Some("あ".repeat(100)),
        };

        assert!(checkpoint(&mut store, &request).is_ok());
    }

    #[test]
    fn プロジェクトが無ければ対象なしになる() {
        let mut store = FakeStore::default();

        let result = checkpoint(&mut store, &request());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn dry_run_は何も書かず_次の_id_と画像全体の_bbox_とタイルの数を返す() {
        let store = stored();

        let planned = checkpoint_preview(&store, &request()).expect("決められる");

        assert_eq!(planned.id, "cp-0001");
        let bbox = planned.preview.bbox;
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (0, 0, 600, 300));
        assert_eq!(planned.preview.tiles, 6);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn dry_run_も版と名前を本番と同じに確かめる() {
        let store = stored();
        let stale = CheckpointRequest {
            expected_revision: Some(1),
            name: None,
        };
        let bad_name = CheckpointRequest {
            expected_revision: None,
            name: Some(String::new()),
        };

        assert!(matches!(
            checkpoint_preview(&store, &stale),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            checkpoint_preview(&store, &bad_name),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn 番号があふれるなら内部エラーで何も書かない() {
        let mut store = stored();
        if let Some(project) = store.project.as_mut() {
            project.checkpoints.push(Checkpoint {
                id: format!("cp-{}", u64::MAX),
                image: image(),
                name: None,
                project_revision: 1,
                regions: Vec::new(),
                restored_from: None,
                seq: 1,
            });
        }

        let result = checkpoint(&mut store, &request());

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
    }
}
