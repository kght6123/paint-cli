// apply は、操作の並びを続けて実行し、全部成功か全部なしにするユースケース。操作の計算は op.rs（単独のコマンドと同じ）。
use crate::error::Error;
use crate::op::{Op, run_op};
use crate::record::ensure_expected_revision;
use crate::staging::{Changes, Staging};
use crate::store::{Project, ProjectReader, Store};
use paint_domain::region::Bounds;

#[derive(Clone, Debug, PartialEq)]
// 操作と、ファイルの何行目かの組。エラーに行番号を付けるために持つ。
pub struct NumberedOp {
    pub line: usize,
    pub op: Op,
}

pub struct ApplyRequest {
    pub expected_revision: Option<u64>,
    pub ops: Vec<NumberedOp>,
}

#[derive(Clone, Debug, PartialEq)]
// 実行した操作 1 つの結果。
pub struct Step {
    pub bbox: Bounds,
    pub id: Option<String>,
    pub line: usize,
    pub name: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub project: Project,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
// エラーと、その行。操作の前の確かめ（版など）で失敗したときは、行は None。
pub struct ApplyError {
    pub error: Error,
    pub line: Option<usize>,
}

// 実行し終えて、まだ書いていない状態。
struct Planned {
    applied: Applied,
    before: Project,
    changes: Changes,
}

// From を実装すると、? が Error を ApplyError に変えてくれる。
impl From<Error> for ApplyError {
    fn from(error: Error) -> Self {
        Self { error, line: None }
    }
}

/// 操作を順に実行する。全部成功したときだけ、まとめて書く。
/// # Errors
/// どれかの操作が失敗したとき（何も書かない。`line` はその行）、`expected_revision` が違うとき（4）、保存に失敗したとき。
pub fn apply(
    store: &mut (impl Store + ProjectReader),
    request: &ApplyRequest,
) -> Result<Applied, ApplyError> {
    let plan = run_all(store, request)?;

    plan.changes.write(store, &plan.before)?;

    Ok(plan.applied)
}

/// 本番と同じ計算をするが、何も書かない（--dry-run）。
/// # Errors
/// `apply` と同じ（保存の失敗は除く）。
pub fn apply_preview(
    source: &impl ProjectReader,
    request: &ApplyRequest,
) -> Result<Applied, ApplyError> {
    let plan = run_all(source, request)?;

    Ok(plan.applied)
}

// 全部の操作を、メモリにためる層の上で実行する。
fn run_all(source: &impl ProjectReader, request: &ApplyRequest) -> Result<Planned, ApplyError> {
    let before = read_expected(source, request.expected_revision)?;
    // let mut は、あとで書き換える変数。
    let mut staging = Staging::new(source);
    let mut steps = Vec::new();
    for numbered in &request.ops {
        // map_err は、Err の中身だけを変える。ここで行番号を付ける。失敗したら ? で抜けるので、staging は捨てられて何も書かれない。
        let step = run_step(&mut staging, numbered).map_err(|error| ApplyError {
            error,
            line: Some(numbered.line),
        })?;
        steps.push(step);
    }
    let project = staging.read_project()?;

    Ok(Planned {
        applied: Applied { project, steps },
        before,
        changes: staging.into_changes(),
    })
}

fn read_expected(source: &impl ProjectReader, expected: Option<u64>) -> Result<Project, Error> {
    let project = source.read_project()?;
    ensure_expected_revision(&project, expected)?;

    Ok(project)
}

fn run_step(
    store: &mut (impl Store + ProjectReader),
    numbered: &NumberedOp,
) -> Result<Step, Error> {
    let (bbox, id) = run_op(store, &numbered.op)?;

    Ok(Step {
        bbox,
        id,
        line: numbered.line,
        name: numbered.op.name(),
    })
}

#[cfg(test)]
mod tests {
    use super::{ApplyRequest, NumberedOp, apply, apply_preview};
    use crate::error::Error;
    use crate::op::tests::{MemoryStore, RED, all_ops, stored};
    use crate::op::{Op, run_op};
    use crate::store::{LogLine, Project, ProjectReader, Store};

    struct Crashing {
        calls: Vec<&'static str>,
        inner: MemoryStore,
    }

    impl ProjectReader for Crashing {
        fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            self.inner.read_blob(hash, expected_len)
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.inner.read_project()
        }
    }

    impl Store for Crashing {
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            self.calls.push("truncate");
            Ok(())
        }

        fn append_log(&mut self, _line: &LogLine) -> Result<(), Error> {
            self.calls.push("log");
            Ok(())
        }

        fn commit(&mut self) -> Result<(), Error> {
            Ok(())
        }

        fn put_blob(&mut self, _hash: &str, _pixels: &[u8]) -> Result<(), Error> {
            self.calls.push("blob");
            Ok(())
        }

        fn write_project(&mut self, _project: &Project) -> Result<(), Error> {
            self.calls.push("project");
            Err(Error::Internal("書けません".to_string()))
        }
    }

    fn request(ops: Vec<Op>) -> ApplyRequest {
        let ops = ops
            .into_iter()
            .enumerate()
            .map(|(index, op)| NumberedOp {
                line: index + 1,
                op,
            })
            .collect();

        ApplyRequest {
            expected_revision: None,
            ops,
        }
    }

    #[test]
    fn まとめて実行した結果は_1つずつ実行した結果と同じになる() {
        let mut together = stored();
        let mut one_by_one = stored();

        let applied = apply(&mut together, &request(all_ops())).expect("実行できる");
        for op in all_ops() {
            run_op(&mut one_by_one, &op).expect("実行できる");
        }

        assert_eq!(together, one_by_one);
        assert_eq!(Ok(applied.project), together.read_project());
        assert_eq!(applied.steps.len(), 8);
        assert_eq!(applied.steps[7].id.as_deref(), Some("r3"));
        assert_eq!(applied.steps[7].name, "region_add");
        assert_eq!(applied.steps[7].line, 8);
    }

    #[test]
    fn 途中の行で失敗したら_project_json_もログも_blob_も変えない() {
        let mut store = stored();
        let mut ops = all_ops();
        ops.push(Op::Fill {
            color: RED,
            region: "r99".to_string(),
        });

        let failed = apply(&mut store, &request(ops)).expect_err("失敗する");

        assert_eq!(failed.line, Some(9));
        assert!(matches!(failed.error, Error::NotFound(_)));
        assert_eq!(store, stored());
    }

    #[test]
    fn 書く順番は切り詰め_blob_ログ_最後に_project_json_を1回だけ() {
        let mut store = Crashing {
            calls: Vec::new(),
            inner: stored(),
        };

        let failed = apply(&mut store, &request(all_ops())).expect_err("失敗する");
        let mut grouped = store.calls.clone();
        grouped.dedup();

        assert_eq!(failed.line, None);
        assert_eq!(grouped, ["truncate", "blob", "log", "project"]);
        assert_eq!(store.calls.iter().filter(|call| **call == "log").count(), 8);
        assert_eq!(store.calls.last(), Some(&"project"));
        assert_eq!(store.inner, stored());
    }

    #[test]
    fn 操作が無ければ何も書かない() {
        let mut store = stored();

        let applied = apply(&mut store, &request(Vec::new())).expect("成功する");

        assert!(applied.steps.is_empty());
        assert_eq!(store, stored());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かず行番号は付かない() {
        let mut store = stored();
        let stale = ApplyRequest {
            expected_revision: Some(9),
            ..request(all_ops())
        };

        let failed = apply(&mut store, &stale).expect_err("失敗する");

        assert!(matches!(failed.error, Error::Conflict(_)));
        assert_eq!(failed.line, None);
        assert_eq!(store, stored());
    }

    #[test]
    fn preview_は本番と同じ結果を返して何も書かない() {
        let store = stored();
        let mut written = stored();

        let previewed = apply_preview(&store, &request(all_ops())).expect("見積もれる");
        let applied = apply(&mut written, &request(all_ops())).expect("実行できる");

        assert_eq!(previewed, applied);
        assert_eq!(store, stored());
    }
}
