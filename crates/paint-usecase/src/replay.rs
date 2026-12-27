use crate::apply::{Applied, ApplyError, Step};
use crate::error::Error;
use crate::init::start;
use crate::op::{Op, load_image, run_op};
use crate::staging::Staging;
use crate::store::{BlobSource, ImageRef, Project, ProjectReader, Store};
use paint_domain::image::MAX_BYTES;
use paint_domain::patch::MAX_EXTERNAL_BYTES;
use paint_domain::region::Bounds;

#[derive(Clone, Debug, PartialEq)]
pub struct LoggedInit {
    pub image: ImageRef,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoggedOp {
    pub image: Option<ImageRef>,
    pub line: usize,
    pub op: Op,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayLog {
    pub init: LoggedInit,
    pub input_blake3: String,
    pub ops: Vec<LoggedOp>,
    pub skipped_line: Option<usize>,
}

pub struct ReplayRequest<'a> {
    pub app_version: &'a str,
    pub log: &'a ReplayLog,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub actual: String,
    pub expected: String,
    pub line: usize,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replayed {
    pub applied: Applied,
    pub warnings: Vec<Warning>,
}

struct Empty;

impl ProjectReader for Empty {
    fn read_blob(&self, hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
        Err(Error::NotFound(format!("blob {hash} がありません")))
    }

    fn read_project(&self) -> Result<Project, Error> {
        Err(Error::NotFound("project.json がありません".to_string()))
    }
}

pub fn replay(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    request: &ReplayRequest<'_>,
) -> Result<Replayed, ApplyError> {
    let replayed = run(store, source, request)?;

    store.commit()?;

    Ok(replayed)
}

pub fn replay_preview(
    source: &impl BlobSource,
    request: &ReplayRequest<'_>,
) -> Result<Replayed, ApplyError> {
    let empty = Empty;
    let mut staging = Staging::new(&empty);

    run(&mut staging, source, request)
}

fn run(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    request: &ReplayRequest<'_>,
) -> Result<Replayed, ApplyError> {
    let log = request.log;
    let first = replay_init(store, source, request).map_err(|error| ApplyError {
        error,
        line: Some(log.init.line),
    })?;
    let mut steps = vec![first];
    let mut warnings = Vec::new();
    for logged in &log.ops {
        let (step, warning) = replay_op(store, source, logged).map_err(|error| ApplyError {
            error,
            line: Some(logged.line),
        })?;
        steps.push(step);
        warnings.extend(warning);
    }
    let project = store.read_project()?;

    Ok(Replayed {
        applied: Applied { project, steps },
        warnings,
    })
}

fn replay_init(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    request: &ReplayRequest<'_>,
) -> Result<Step, Error> {
    let init = &request.log.init;
    check_input(&request.log.input_blake3, &init.image)?;
    start_project(store, source, request.app_version, &init.image).map(|project| Step {
        bbox: Bounds {
            height: project.image.height,
            width: project.image.width,
            x: 0,
            y: 0,
        },
        id: None,
        line: init.line,
        name: "init",
    })
}

fn check_input(input_blake3: &str, image: &ImageRef) -> Result<(), Error> {
    if input_blake3 != image.blob {
        return Err(Error::HashMismatch(
            "ヘッダの input_blake3 と init の画像の blob が違います".to_string(),
        ));
    }

    Ok(())
}

fn start_project(
    store: &mut impl Store,
    source: &impl BlobSource,
    app_version: &str,
    reference: &ImageRef,
) -> Result<Project, Error> {
    let image = load_image(reference, MAX_BYTES, |hash, len| {
        source.read_source(hash, len)
    })?;

    start(store, app_version, &image)
}

fn replay_op(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    logged: &LoggedOp,
) -> Result<(Step, Option<Warning>), Error> {
    let (bbox, id) = run_logged(store, source, &logged.op)?;
    let actual = store.read_project()?.image.blob;
    let warning = logged
        .image
        .as_ref()
        .filter(|image| image.blob != actual)
        .map(|image| Warning {
            actual,
            expected: image.blob.clone(),
            line: logged.line,
            seq: logged.seq,
        });
    let step = Step {
        bbox,
        id,
        line: logged.line,
        name: logged.op.name(),
    };

    Ok((step, warning))
}

fn run_logged(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    op: &Op,
) -> Result<(Bounds, Option<String>), Error> {
    import_external(store, source, op)?;

    run_op(store, op)
}

fn import_external(store: &mut impl Store, source: &impl BlobSource, op: &Op) -> Result<(), Error> {
    let Op::PatchExternal {
        source: reference, ..
    } = op
    else {
        return Ok(());
    };
    let image = load_image(reference, MAX_EXTERNAL_BYTES, |hash, len| {
        source.read_source(hash, len)
    })?;

    store.put_blob(&reference.blob, image.pixels())
}

#[cfg(test)]
mod tests {
    use super::{LoggedInit, LoggedOp, ReplayLog, ReplayRequest, Warning, replay, replay_preview};
    use crate::error::Error;
    use crate::op::tests::{MemoryStore, all_ops, stored};
    use crate::op::{Op, run_op};
    use crate::store::{BlobSource, ImageRef, LogLine};
    use std::collections::BTreeMap;

    struct Blobs(BTreeMap<String, Vec<u8>>);

    impl BlobSource for Blobs {
        fn read_source(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            let pixels = self
                .0
                .get(hash)
                .ok_or_else(|| Error::NotFound("blob".to_string()))?;
            if pixels.len() != expected_len {
                return Err(Error::HashMismatch("長さ".to_string()));
            }
            Ok(pixels.clone())
        }
    }

    fn original() -> MemoryStore {
        let mut store = stored();
        for op in all_ops() {
            run_op(&mut store, &op).expect("実行できる");
        }
        store
    }

    fn read_log(store: &MemoryStore) -> ReplayLog {
        let ops = store.lines[2..]
            .iter()
            .zip(all_ops())
            .zip(2..)
            .map(|((line, op), seq)| LoggedOp {
                image: logged_image(line),
                line: usize::try_from(seq).expect("小さい") + 1,
                op,
                seq,
            })
            .collect();
        let image = logged_image(&store.lines[1]).expect("init の行は画像を持つ");

        ReplayLog {
            input_blake3: image.blob.clone(),
            init: LoggedInit { image, line: 2 },
            ops,
            skipped_line: None,
        }
    }

    fn logged_image(line: &LogLine) -> Option<ImageRef> {
        match line {
            LogLine::Checkpoint { image, .. }
            | LogLine::Fill { image, .. }
            | LogLine::Init { image, .. }
            | LogLine::PatchExternal { image, .. }
            | LogLine::PatchSelf { image, .. }
            | LogLine::Rollback { image, .. } => Some(image.clone()),
            LogLine::Header { .. } | LogLine::RegionAdd { .. } => None,
        }
    }

    fn request(log: &ReplayLog) -> ReplayRequest<'_> {
        ReplayRequest {
            app_version: "test",
            log,
        }
    }

    #[test]
    fn 空の保存先でログを再生すると_project_json_もログも_blob_も元と同じになる() {
        let first = original();
        let log = read_log(&first);
        let mut again = MemoryStore::default();

        let replayed =
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        assert_eq!(again, first);
        assert_eq!(replayed.warnings, []);
        assert_eq!(replayed.applied.steps.len(), 9);
        assert_eq!(replayed.applied.steps[0].name, "init");
        assert_eq!(replayed.applied.steps[8].id.as_deref(), Some("r3"));
    }

    #[test]
    fn 画素のハッシュがログと違えば止めずに警告にする() {
        let first = original();
        let mut log = read_log(&first);
        let image = log.ops[2].image.as_mut().expect("fill の行");
        let actual = std::mem::replace(&mut image.blob, "0".repeat(64));
        let mut again = MemoryStore::default();

        let replayed =
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        assert_eq!(
            replayed.warnings,
            [Warning {
                actual,
                expected: "0".repeat(64),
                line: 5,
                seq: 4,
            }]
        );
        assert_eq!(again, first);
    }

    #[test]
    fn 入力か外部の画像の_blob_が無ければ対象なし_中身が違えばハッシュ不一致() {
        let first = original();
        let log = read_log(&first);
        let input = log.init.image.blob.clone();
        let external = log
            .ops
            .iter()
            .find_map(|logged| match &logged.op {
                Op::PatchExternal { source, .. } => Some(source.blob.clone()),
                Op::Checkpoint { .. }
                | Op::Fill { .. }
                | Op::PatchSelf { .. }
                | Op::RegionAdd { .. }
                | Op::Rollback { .. } => None,
            })
            .expect("貼る操作がある");

        for (hash, line) in [(input, 2), (external, 7)] {
            let mut missing = first.blobs.clone();
            missing.remove(&hash);
            let mut broken = first.blobs.clone();
            broken.get_mut(&hash).expect("ある")[0] ^= 1;

            let not_found = replay(&mut MemoryStore::default(), &Blobs(missing), &request(&log))
                .expect_err("失敗する");
            let mismatch = replay(&mut MemoryStore::default(), &Blobs(broken), &request(&log))
                .expect_err("失敗する");

            assert!(matches!(not_found.error, Error::NotFound(_)));
            assert!(matches!(mismatch.error, Error::HashMismatch(_)));
            assert_eq!((not_found.line, mismatch.line), (Some(line), Some(line)));
        }
    }

    #[test]
    fn ヘッダの入力のハッシュが_init_と違えばハッシュ不一致で何も書かない() {
        let first = original();
        let log = ReplayLog {
            input_blake3: "0".repeat(64),
            ..read_log(&first)
        };
        let mut again = MemoryStore::default();

        let failed =
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect_err("失敗する");

        assert!(matches!(failed.error, Error::HashMismatch(_)));
        assert_eq!(again, MemoryStore::default());
    }

    #[test]
    fn replay_の_preview_は保存先が無くても本番と同じ結果を返す() {
        let first = original();
        let log = read_log(&first);
        let source = Blobs(first.blobs.clone());
        let mut again = MemoryStore::default();

        let previewed = replay_preview(&source, &request(&log)).expect("見積もれる");
        let replayed = replay(&mut again, &source, &request(&log)).expect("再生できる");

        assert_eq!(previewed, replayed);
    }
}
