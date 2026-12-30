// apply は、操作の並びを続けて実行し、全部成功か全部なしにするユースケース。操作の計算は op.rs（単独のコマンドと同じ）。
use crate::error::Error;
use crate::op::{Op, run_op};
use crate::record::ensure_expected_revision;
use crate::region::RegionPreview;
use crate::staging::{Changes, MAX_STAGED_BYTES, Staging};
use crate::store::{Project, ProjectReader, Store};
use paint_domain::region::{Bounds, tile_count};

// 数の中の _ は、読みやすくする区切り。
const MAX_OPS: usize = 10_000;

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

// --dry-run の見積もり。
impl Applied {
    #[must_use]
    /// 全部の操作が影響する範囲を含む 1 つの長方形と、そのタイルの数。操作が無ければ None。
    pub fn preview(&self) -> Option<RegionPreview> {
        self.steps
            .iter()
            .map(|step| step.bbox)
            // reduce は、2 つずつ union でまとめて 1 つにする。並びが空なら None。
            .reduce(union)
            .map(|bbox| RegionPreview {
                bbox,
                tiles: tile_count(bbox),
            })
    }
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
    let plan = run_all(store, request, MAX_STAGED_BYTES)?;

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
    let plan = run_all(source, request, MAX_STAGED_BYTES)?;

    Ok(plan.applied)
}

// 全部の操作を、メモリにためる層の上で実行する。
fn run_all(
    source: &impl ProjectReader,
    request: &ApplyRequest,
    staged_limit: usize,
) -> Result<Planned, ApplyError> {
    let before = read_expected(source, request.expected_revision)?;
    // let mut は、あとで書き換える変数。
    let mut staging = Staging::new(source).limited(staged_limit);
    let mut steps = Vec::new();
    for numbered in within_limit(&request.ops)? {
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

// &[NumberedOp] は、並びの一部を借りる型（スライス）。上限内なら、受け取ったものをそのまま返す。
fn within_limit(ops: &[NumberedOp]) -> Result<&[NumberedOp], ApplyError> {
    // get(番号) は、その番号の要素があれば Some。番号は 0 からなので、あれば上限を超えている。
    match ops.get(MAX_OPS) {
        Some(over) => Err(ApplyError {
            error: Error::InvalidInput(format!("操作は {MAX_OPS} 個までです")),
            line: Some(over.line),
        }),
        None => Ok(ops),
    }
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

// 2 つの長方形を両方含む、いちばん小さい長方形。min は小さい方、max は大きい方。
fn union(a: Bounds, b: Bounds) -> Bounds {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);

    Bounds {
        height: bottom - y,
        width: right - x,
        x,
        y,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Applied, ApplyRequest, NumberedOp, Step, apply, apply_preview, run_all, within_limit,
    };
    use crate::error::Error;
    // { } の中の名前を並べて、まとめて使えるようにする。stroke_op を足した。
    // gradient_op と region_op を足した。
    // use の { } の中身が長いので、折り返してある（clone_op を足した）。clone_op は、clone の操作を作る補助。
    // smudge_op を足した（op.rs のテストの補助）。
    use crate::op::tests::{
        MemoryStore, RED, all_ops, clone_op, gradient_op, region_op, smudge_op, stored, stroke_op,
    };
    use crate::op::{Op, run_op};
    use crate::staging::Staging;
    use crate::store::{LogLine, Project, ProjectReader, Store};
    use paint_domain::region::Bounds;
    use std::cell::Cell;

    // 偽の保存先。2 回目から後の read_project は版を進めて返し、実行中にほかが書き換えた状況を作る。
    // Cell は、& で借りたままでも中の値を入れ替えられる入れ物。read_project が &self なので使う。
    struct Moving {
        inner: Crashing,
        reads: Cell<usize>,
    }

    impl ProjectReader for Moving {
        fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            self.inner.read_blob(hash, expected_len)
        }

        fn read_project(&self) -> Result<Project, Error> {
            let mut project = self.inner.read_project()?;
            // get で今の値を読み、replace で新しい値を入れて古い値を受け取る。
            if self.reads.replace(self.reads.get() + 1) > 0 {
                project.project_revision += 1;
            }
            Ok(project)
        }
    }

    impl Store for Moving {
        fn discard_unconfirmed(&mut self, last_seq: u64) -> Result<(), Error> {
            self.inner.discard_unconfirmed(last_seq)
        }

        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.inner.append_log(line)
        }

        fn commit(&mut self) -> Result<(), Error> {
            self.inner.commit()
        }

        fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
            self.inner.put_blob(hash, pixels)
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.inner.write_project(project)
        }
    }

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
    // apply で 2 つまとめて実行した結果と、run_op で 1 つずつ実行した結果が同じになる。
    fn stroke_もまとめて実行した結果は_1つずつ実行した結果と同じになる() {
        let mut together = stored();
        let mut one_by_one = stored();

        let applied =
            // vec![a, b] は Vec を作るマクロ。同じ操作を 2 回並べる。
            apply(&mut together, &request(vec![stroke_op(), stroke_op()])).expect("実行できる");
        // 1 つずつ実行する（2 回）。
        run_op(&mut one_by_one, &stroke_op()).expect("実行できる");
        run_op(&mut one_by_one, &stroke_op()).expect("実行できる");

        assert_eq!(together, one_by_one);
        // steps[1] は 2 番目の結果（番号は 0 から）。name は操作の名前。
        assert_eq!(applied.steps[1].name, "stroke");
    }

    #[test]
    fn clone_もまとめて実行した結果は_1つずつ実行した結果と同じになる() {
        // vec![...] で、操作の並び（Vec<Op>）を作る。範囲を足してから、clone を 2 回。
        let ops = vec![region_op(Some("r1")), clone_op(), clone_op()];
        // まとめて実行する側と、1 つずつ実行する側を、同じ状態の保存先で作る（mut は説明済み）。
        let mut together = stored();
        let mut one_by_one = stored();

        // ops.clone() は、持ち主のある複製。あとで同じ ops を使うので、複製を渡す。
        let applied = apply(&mut together, &request(ops.clone())).expect("実行できる");
        // &ops は、並びを借りる。for は、借りた要素を 1 つずつ取り出す。
        for op in &ops {
            // 1 つずつ実行する。op は &Op（借りたまま渡せる）。
            run_op(&mut one_by_one, op).expect("実行できる");
        }

        // 保存先どうしが同じ（説明済み）。
        assert_eq!(together, one_by_one);
        // steps[2] は 3 つ目（番号は 0 から）。操作の名前は "clone"。
        assert_eq!(applied.steps[2].name, "clone");
    }

    #[test]
    // smudge を 2 回まとめて実行した結果が、1 つずつ実行した結果と同じ。名前の _ は、日本語のテスト名の区切り。
    fn smudge_もまとめて実行した結果は_1つずつ実行した結果と同じになる() {
        // together はまとめて、one_by_one は 1 つずつ動かす側の保存先。
        let mut together = stored();
        let mut one_by_one = stored();

        let applied =
            // apply は、操作の並びをまとめて実行する（全部成功か、全部なし）。request(vec![..]) は、操作の並びから頼み方を作るこのファイルの補助。
            apply(&mut together, &request(vec![smudge_op(), smudge_op()])).expect("実行できる");
        // 1 つずつ動かす側は、run_op を 2 回呼ぶ。
        run_op(&mut one_by_one, &smudge_op()).expect("実行できる");
        run_op(&mut one_by_one, &smudge_op()).expect("実行できる");

        // まとめた結果と、1 つずつの結果の保存先が同じ。
        assert_eq!(together, one_by_one);
        // steps[1] は、2 つ目の操作の結果。name が "smudge"。
        assert_eq!(applied.steps[1].name, "smudge");
    }

    // 範囲を足してから、gradient を 2 回続けて塗る。
    #[test]
    fn gradient_もまとめて実行した結果は_1つずつ実行した結果と同じになる() {
        // vec![ ... ] で Op の並びを作る。Some("r1") は、範囲の id を指定する（Option の「ある」）。
        let ops = vec![region_op(Some("r1")), gradient_op(), gradient_op()];
        let mut together = stored();
        let mut one_by_one = stored();

        // ops.clone() は並びの複製（あとで ops をもう一度使うため）。apply は、まとめて実行する。
        let applied = apply(&mut together, &request(ops.clone())).expect("実行できる");
        // for op in &ops は、並びを借りて 1 つずつ取り出す。1 つずつ run_op で実行する。
        for op in &ops {
            run_op(&mut one_by_one, op).expect("実行できる");
        }

        // まとめて実行しても、1 つずつ実行しても、保存先の中身は同じ。
        assert_eq!(together, one_by_one);
        // steps[2] は 3 つ目の操作（番号は 0 から数える）。その名前は gradient。
        assert_eq!(applied.steps[2].name, "gradient");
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
    fn 見積もりの範囲は全部の操作の範囲を含む長方形で_タイルはその中だけ数える() {
        let step = |x, y, width, height| Step {
            bbox: Bounds {
                height,
                width,
                x,
                y,
            },
            id: None,
            line: 1,
            name: "fill",
        };
        let applied = Applied {
            project: stored().read_project().expect("ある"),
            steps: vec![step(300, 2, 10, 10), step(1, 600, 2, 2)],
        };

        let preview = applied.preview().expect("ある");
        let empty = Applied {
            steps: Vec::new(),
            ..applied
        };

        assert_eq!(
            preview.bbox,
            Bounds {
                height: 600,
                width: 309,
                x: 1,
                y: 2
            }
        );
        assert_eq!(preview.tiles, 6);
        assert_eq!(empty.preview(), None);
    }

    #[test]
    fn 実行の途中で_project_json_が変わったら競合で何も書かない() {
        let mut store = Moving {
            inner: Crashing {
                calls: Vec::new(),
                inner: stored(),
            },
            reads: Cell::new(0),
        };

        let failed = apply(&mut store, &request(all_ops())).expect_err("失敗する");

        assert!(matches!(failed.error, Error::Conflict(_)));
        assert_eq!(failed.line, None);
        assert!(store.inner.calls.is_empty());
    }

    #[test]
    fn ためる画像が上限を超える操作の行で引数エラーになる() {
        let store = stored();
        let ops = request(all_ops());

        // err() は、Err の中身を Some にする。成功の型に Debug が無くて expect_err を使えないため。47 は 3 行目で超える大きさ。
        let failed = run_all(&store, &ops, 47).err().expect("失敗する");
        let fits = run_all(&store, &ops, 1024);

        assert!(matches!(failed.error, Error::InvalidInput(_)));
        assert_eq!(failed.line, Some(3));
        assert!(fits.is_ok());
    }

    #[test]
    fn 同じ_blob_は_1_回だけ数える() {
        let store = stored();
        let mut staging = Staging::new(&store).limited(4);

        let first = staging.put_blob("a", &[0; 4]);
        let again = staging.put_blob("a", &[0; 4]);
        let other = staging.put_blob("b", &[0; 1]);

        assert_eq!((first, again), (Ok(()), Ok(())));
        assert!(matches!(other, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn 操作は_1_万個までで_超えた行を返す() {
        let mark = Op::Checkpoint {
            id: None,
            name: None,
        };
        // vec![値; 個数] は、同じ値を個数だけ並べる。
        let marks = request(vec![mark; 10_001]);
        let mut store = stored();

        let failed = apply(&mut store, &marks).expect_err("失敗する");
        // [..10_000] は先頭からの 1 万個。<[型]>::len は、スライスの長さを返す関数の名指し。
        let fits = within_limit(&marks.ops[..10_000]).map(<[NumberedOp]>::len);

        assert!(matches!(failed.error, Error::InvalidInput(_)));
        assert_eq!(failed.line, Some(10_001));
        assert_eq!(fits, Ok(10_000));
        assert_eq!(store, stored());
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
