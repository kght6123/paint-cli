// replay は、ログ（log.ndjson）を空の場所で再生するユースケース。操作は apply と同じ op.rs で実行する。
use crate::apply::{Applied, ApplyError, Step};
use crate::error::Error;
use crate::init::start;
use crate::op::{Op, load_image, run_op};
use crate::staging::{MAX_STAGED_BYTES, Staging};
use crate::store::{BlobSource, ImageRef, Project, ProjectReader, Store};
use paint_domain::image::MAX_BYTES;
use paint_domain::patch::MAX_EXTERNAL_BYTES;
use paint_domain::region::Bounds;

#[derive(Clone, Debug, PartialEq)]
// ログの init の行。
pub struct LoggedInit {
    pub image: ImageRef,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
// ログの op の行。image は、その操作のあとの画像（region_add の行には無い）。
pub struct LoggedOp {
    pub image: Option<ImageRef>,
    pub line: usize,
    pub op: Op,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
// 読み終えたログ。skipped_line は、改行で終わらないので飛ばした最後の行の番号。
pub struct ReplayLog {
    pub init: LoggedInit,
    pub input_blake3: String,
    pub ops: Vec<LoggedOp>,
    pub skipped_line: Option<usize>,
}

// <'a> は借りる長さの名前。中の 2 つの借用は、この長さだけ有効。
pub struct ReplayRequest<'a> {
    pub app_version: &'a str,
    pub log: &'a ReplayLog,
}

#[derive(Clone, Debug, PartialEq)]
// 計算した画像（画素のハッシュ・幅・高さ）がログと違った操作。別の環境では各チャンネル ±1 まで違ってよいので、止めない。
pub struct Warning {
    pub actual: ImageRef,
    pub expected: ImageRef,
    pub line: usize,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replayed {
    pub applied: Applied,
    pub warnings: Vec<Warning>,
}

// 中身の無い型。--dry-run で、何も無い保存先の代わりにする。
struct Empty;

impl ProjectReader for Empty {
    fn read_blob(&self, hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
        Err(Error::NotFound(format!("blob {hash} がありません")))
    }

    fn read_project(&self) -> Result<Project, Error> {
        Err(Error::NotFound("project.json がありません".to_string()))
    }
}

/// ログを作成中の保存先で再生し、全部成功したら確定（commit）する。
/// # Errors
/// blob が無い（3）か中身が違う（5）とき、操作が失敗するとき、保存に失敗したとき。確定しないので、何も残らない。
pub fn replay(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    request: &ReplayRequest<'_>,
) -> Result<Replayed, ApplyError> {
    let replayed = run(store, source, request)?;

    store.commit()?;

    Ok(replayed)
}

/// 本番と同じ計算をするが、何も書かない（--dry-run）。
/// # Errors
/// `replay` と同じ（保存の失敗は除く）。
pub fn replay_preview(
    source: &impl BlobSource,
    request: &ReplayRequest<'_>,
) -> Result<Replayed, ApplyError> {
    preview(source, request, MAX_STAGED_BYTES)
}

// ためてよい画像の合計を引数に取る版。本番は blob をそのまま保存先へ書くので、ここでは使われない blob を捨てながら進める。
fn preview(
    source: &impl BlobSource,
    request: &ReplayRequest<'_>,
    staged_limit: usize,
) -> Result<Replayed, ApplyError> {
    let empty = Empty;
    // メソッドを . でつなぐと、上限を変え、捨てるモードにした Staging が 1 つ返る（どちらも self を受け取って新しい値を返す）。
    let mut staging = Staging::new(&empty).limited(staged_limit).discarding();

    run(&mut staging, source, request)
}

// init を再生してから、操作を順に再生する。失敗には、その行の番号を付ける。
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
    // vec![値] は、その値を 1 つ持つ Vec。
    let mut steps = vec![first];
    let mut warnings = Vec::new();
    for logged in &log.ops {
        let (step, warning) = replay_op(store, source, logged).map_err(|error| ApplyError {
            error,
            line: Some(logged.line),
        })?;
        steps.push(step);
        // extend に Option を渡すと、Some のときだけ 1 つ足される。
        warnings.extend(warning);
    }
    let project = store.read_project()?;

    Ok(Replayed {
        applied: Applied { project, steps },
        warnings,
    })
}

// 入力の画像を取り込んで、init と同じ中身を作る（確定はしない）。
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

// ヘッダが記録した入力と、init の画像が同じかを確かめる（違えば終了コード 5）。
fn check_input(input_blake3: &str, image: &ImageRef) -> Result<(), Error> {
    if input_blake3 != image.blob {
        return Err(Error::HashMismatch(
            "ヘッダの input_blake3 と init の画像の blob が違います".to_string(),
        ));
    }

    Ok(())
}

// --blobs の場所から、大きさとハッシュを確かめて入力の画像を読む。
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

// 1 つの操作を再生して、画像（ハッシュ・幅・高さ）をログと比べる。
fn replay_op(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    logged: &LoggedOp,
) -> Result<(Step, Option<Warning>), Error> {
    let (bbox, id) = run_logged(store, source, &logged.op)?;
    let actual = store.read_project()?.image;
    // as_ref は Option<T> を Option<&T> にする。filter は条件が false なら None にする。map は Some の中身を変える。
    let warning = logged
        .image
        .as_ref()
        // filter の引数は && の借用なので、** で 2 回たどって中身どうしを比べる。== は全部のフィールドを比べる。
        .filter(|image| **image != actual)
        .map(|image| Warning {
            actual,
            expected: image.clone(),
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

// 外部の画像を先に取り込んでから、操作を実行する。
fn run_logged(
    store: &mut (impl Store + ProjectReader),
    source: &impl BlobSource,
    op: &Op,
) -> Result<(Bounds, Option<String>), Error> {
    import_external(store, source, op)?;

    run_op(store, op)
}

// patch_external の元の画像を --blobs の場所から確かめて読み、新しい保存先の blobs に入れる。
fn import_external(store: &mut impl Store, source: &impl BlobSource, op: &Op) -> Result<(), Error> {
    // let 形 = 値 else { } は、ほかの op なら何もしないで抜ける。.. は残りのフィールドを見ない。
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
    use super::{
        LoggedInit, LoggedOp, ReplayLog, ReplayRequest, Warning, preview, replay, replay_preview,
    };
    use crate::error::Error;
    // stroke_op を足した。
    // gradient_op を足した。
    // use の { } が長いので折り返してある（clone_op を足した）。
    // smudge_op を足した。
    use crate::op::tests::{
        MemoryStore, all_ops, clone_op, gradient_op, region_op, smudge_op, stored, stroke_op,
    };
    use crate::op::{Op, run_op};
    // ProjectReader は、読む約束。トレイトのメソッド（read_project）を呼ぶには、その約束を use で取り込む。
    use crate::store::{BlobSource, ImageRef, LogLine, ProjectReader};
    use std::collections::BTreeMap;

    // 名前なしのフィールドを 1 つ持つ型。self.0 で中身を取り出す。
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

    // 操作を順に実行した元の保存先。&[Op] は、Op の並びの借用（Vec も配列も &v で渡せる）。
    fn recorded(ops: &[Op]) -> MemoryStore {
        let mut store = stored();
        for op in ops {
            run_op(&mut store, op).expect("実行できる");
        }
        store
    }

    // すべての操作を実行した元の保存先。
    fn original() -> MemoryStore {
        // all_ops() は Vec を返す。& を付けて借りて、&[Op] として渡す。
        recorded(&all_ops())
    }

    // 範囲を 1 つ作ってから、色を変えながら塗る操作の並び。塗るたびに別の画像（別の blob）になる。
    fn repainting(times: u8) -> Vec<Op> {
        // 0..times は 0 から times 未満の範囲。map は各要素を Fill の操作に変える。u8 は 0〜255 の整数なので、255 - step はあふれない。
        let fills = (0..times).map(|step| Op::Fill {
            color: [step, 255 - step, 0, 255],
            region: "r1".to_string(),
        });

        // once は要素 1 つだけの並び。chain で後ろに fills をつなぎ、collect で Vec にする（戻り値の型から決まる）。
        std::iter::once(region_op(Some("r1")))
            .chain(fills)
            .collect()
    }

    fn read_log(store: &MemoryStore) -> ReplayLog {
        read_log_of(store, all_ops())
    }

    // 保存先のログの行（ヘッダと init を除く）を、再生する操作の並びにする。行番号は通し番号 + 1（1 行目はヘッダ）。
    // read_log の、操作の並びを引数で受け取る版。
    fn read_log_of(store: &MemoryStore, ops: Vec<Op>) -> ReplayLog {
        let ops = store.lines[2..]
            .iter()
            .zip(ops)
            // zip は 2 つの並びを組にする。2.. は 2 から始まる終わりの無い範囲。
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
            // Clone の形も、image だけを取り出す。| で並べた腕は、どれでも同じ式を実行する（説明済み）。
            | LogLine::Clone { image, .. }
            | LogLine::Fill { image, .. }
            | LogLine::Filter { image, .. }
            // Gradient の形も、image だけを取り出す。| で並べた腕は、どれでも同じ式を実行する（説明済み）。
            | LogLine::Gradient { image, .. }
            | LogLine::Init { image, .. }
            | LogLine::PatchExternal { image, .. }
            | LogLine::PatchSelf { image, .. }
            | LogLine::Rollback { image, .. }
            // Smudge の行も、できた画像を持つ。| でつないだ形は、どれでも同じ腕になる（説明済み）。{ image, .. } は、image だけ取り出して、残りの項目は使わない。
            | LogLine::Smudge { image, .. }
            // stroke の行も、できた画像を持つ。| でつないだ形は、どれでも同じ腕になる。
            | LogLine::Stroke { image, .. } => Some(image.clone()),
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
    // stroke を 1 つ記録した保存先のログを、空の保存先で再生して、同じ結果になるか確かめる。
    fn stroke_のログを空の保存先で再生すると元と同じになる() {
        // &[x] は、1 つだけの配列を借りたもの。
        let first = recorded(&[stroke_op()]);
        let log = read_log_of(&first, vec![stroke_op()]);
        // default() は、空の保存先（全部の項目が既定値）。
        let mut again = MemoryStore::default();

        let replayed =
            // Blobs(...) は、blob の表を包んだタプル構造体（上で説明済み）。clone で複製して渡す。
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        // 元の保存先には、init で入れた外部の画像の blob が余分にあるので、ログと project.json と画像の blob を比べる。
        // read_project は Result を返す。expect で中身を取り出し、.image でその項目を取る。
        let image = first.read_project().expect("読める").image;
        assert_eq!(again.lines, first.lines);
        assert_eq!(again.read_project(), first.read_project());
        // get は Option を返す。同じ名前の blob が、どちらにも同じ中身であるか。
        assert_eq!(again.blobs.get(&image.blob), first.blobs.get(&image.blob));
        // [] は空の配列。警告が 1 つも無い。
        assert_eq!(replayed.warnings, []);
        assert_eq!(replayed.applied.steps[1].name, "stroke");
    }

    #[test]
    fn clone_のログを空の保存先で再生すると元と同じになる() {
        // 範囲を足して clone を 1 つ。vec![...] は Vec を作る（説明済み）。
        let ops = vec![region_op(Some("r1")), clone_op()];
        // recorded は、操作を実行して、できた保存先を返す補助（gradient と同じ）。
        let first = recorded(&ops);
        // ops は、ここで渡す（持ち去られる）。
        let log = read_log_of(&first, ops);
        // 空の保存先。ここへ再生する。
        let mut again = MemoryStore::default();

        let replayed =
            // Blobs(...) は、blob の表を包んだタプル構造体（説明済み）。clone で複製して渡す。
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        // read_project は Result を返す。expect で中身を取り出し、.image でその項目を取る（説明済み）。
        let image = first.read_project().expect("読める").image;
        // ログの行が、元と同じ。
        assert_eq!(again.lines, first.lines);
        assert_eq!(again.read_project(), first.read_project());
        // get は Option を返す。同じ名前の blob が、どちらにも同じ中身であるか。
        assert_eq!(again.blobs.get(&image.blob), first.blobs.get(&image.blob));
        // [] は空の配列。警告が 1 つも無い。
        assert_eq!(replayed.warnings, []);
        // steps[2] は 3 つ目。
        assert_eq!(replayed.applied.steps[2].name, "clone");
    }

    #[test]
    // smudge の操作を記録して、そのログを空の保存先で再生する。名前の後ろの _ は、日本語のテスト名の区切り。
    fn smudge_のログを空の保存先で再生すると元と同じになる() {
        // ops は、操作 1 つの Vec。vec![x] は、要素 1 つの Vec。
        let ops = vec![smudge_op()];
        // recorded は、操作を 1 つずつ run_op で動かした保存先を返す補助（このファイルの上のほう）。&ops は Vec を借りて、&[Op] として渡す。
        let first = recorded(&ops);
        // read_log_of は、保存先のログの行と操作から、再生に使うログ（ReplayLog）を作る補助。ops は Vec のまま渡す（move されるので、このあと ops は使えない）。
        let log = read_log_of(&first, ops);
        // 空の保存先に再生する。MemoryStore::default() は、空の偽の保存先（Default。説明済み）。
        let mut again = MemoryStore::default();

        // replay は、ログを空の保存先に再生する。Blobs(first.blobs.clone()) は、元の保存先の blob を複製して、読む元にする（Blobs は、このファイルのテスト用の型）。&request(&log) は、ログから頼み方を作って借りる。
        let replayed =
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        // read_project().expect(..).image で、元の画像の参照を取り出す。
        let image = first.read_project().expect("読める").image;
        // ログの行が、元と同じ（Vec<LogLine> どうしの比べ）。
        assert_eq!(again.lines, first.lines);
        // project.json も、元と同じ。read_project の結果（Result）どうしを比べる。
        assert_eq!(again.read_project(), first.read_project());
        // 画像の画素（blob の中身）も、元と同じ。get(&名前) は Option<&Vec<u8>>。
        assert_eq!(again.blobs.get(&image.blob), first.blobs.get(&image.blob));
        // 警告が 1 つも無い。[] は空の配列で、Vec と比べられる。
        assert_eq!(replayed.warnings, []);
        // steps[1] は、2 番目の操作（0 番目は init）。name が "smudge"。
        assert_eq!(replayed.applied.steps[1].name, "smudge");
    }

    // 範囲を足して gradient を塗り、そのログを空の保存先で再生する。
    #[test]
    fn gradient_のログを空の保存先で再生すると元と同じになる() {
        let ops = vec![region_op(Some("r1")), gradient_op()];
        // recorded は、操作を実行して、できた保存先を返す補助の関数。
        let first = recorded(&ops);
        // read_log_of は、保存先のログを、操作の並びと合わせて読み直す補助の関数。ops を渡す（持ち去る）。
        let log = read_log_of(&first, ops);
        // MemoryStore::default() は、空のメモリ上の保存先。
        let mut again = MemoryStore::default();

        // 再生は、blob の元（Blobs）と、ログを読んだ頼み方を渡す。`let 名前 =` のあとで行を折っているのは、cargo fmt が長い行を折るため。
        let replayed =
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        // .image は project.json の画像の参照。
        let image = first.read_project().expect("読める").image;
        // ログの行・project.json・できた画像の blob が、元と再生したあとで同じ。get は、名前から blob を探す（無ければ None）。
        assert_eq!(again.lines, first.lines);
        assert_eq!(again.read_project(), first.read_project());
        assert_eq!(again.blobs.get(&image.blob), first.blobs.get(&image.blob));
        // [] は空の並び。警告が 1 つも無い。
        assert_eq!(replayed.warnings, []);
        assert_eq!(replayed.applied.steps[2].name, "gradient");
    }

    #[test]
    fn 画素のハッシュがログと違えば止めずに警告にする() {
        let first = original();
        let mut log = read_log(&first);
        let image = log.ops[2].image.as_mut().expect("fill の行");
        let actual = image.clone();
        image.blob = "0".repeat(64);
        let expected = image.clone();
        let mut again = MemoryStore::default();

        let replayed =
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        assert_eq!(
            replayed.warnings,
            [Warning {
                actual,
                expected,
                line: 5,
                seq: 4,
            }]
        );
        assert_eq!(again, first);
    }

    #[test]
    fn ハッシュが同じでも幅か高さがログと違えば警告にする() {
        let first = original();
        let mut log = read_log(&first);
        let width = log.ops[2].image.as_mut().expect("fill の行");
        width.width += 1;
        let height = log.ops[3].image.as_mut().expect("patch_self の行");
        height.height += 1;
        let mut again = MemoryStore::default();

        let replayed =
            replay(&mut again, &Blobs(first.blobs.clone()), &request(&log)).expect("再生できる");

        // Vec<_> の _ は、要素の型をコンパイラに推論させる書き方。警告を (行, 幅の差, 高さの差) の組にする。
        let lines: Vec<_> = replayed
            .warnings
            .iter()
            .map(|warning| {
                (
                    warning.line,
                    warning.expected.width - warning.actual.width,
                    warning.expected.height - warning.actual.height,
                )
            })
            .collect();
        assert_eq!(lines, [(5, 1, 0), (6, 0, 1)]);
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
            // find_map は、Some を返した最初の値を取り出す。| は「どれかの形」。
            .find_map(|logged| match &logged.op {
                Op::PatchExternal { source, .. } => Some(source.blob.clone()),
                Op::Checkpoint { .. }
                // Clone も、貼る外部の画像を持たない。{ .. } は、中を見ない（説明済み）。
                | Op::Clone { .. }
                | Op::Fill { .. }
                | Op::Filter { .. }
                // gradient も、貼る外部の画像を持たない。
                | Op::Gradient { .. }
                | Op::PatchSelf { .. }
                | Op::RegionAdd { .. }
                | Op::Rollback { .. }
                // Smudge も、貼る外部の画像を持たない（stroke と同じ）。| でつないだ形は、どれでも同じ腕。
                | Op::Smudge { .. }
                // stroke は、貼る外部の画像を持たない。
                | Op::Stroke { .. } => None,
            })
            .expect("貼る操作がある");

        for (hash, line) in [(input, 2), (external, 7)] {
            let mut missing = first.blobs.clone();
            missing.remove(&hash);
            let mut broken = first.blobs.clone();
            // ^= 1 は、最初のバイトの 1 ビットを反転して壊す。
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

    #[test]
    fn 操作ごとに別の画像ができる長いログは_本番が通れば_preview_も上限に当たらず通る() {
        // 40 回塗ると、init と合わせて画像が 41 枚（別の blob）できる。
        let first = recorded(&repainting(40));
        let log = read_log_of(&first, repainting(40));
        let source = Blobs(first.blobs.clone());
        let mut again = MemoryStore::default();

        let replayed = replay(&mut again, &source, &request(&log)).expect("本番は通る");
        // 4×3 の画像は 48 バイト。200 バイトでは 5 枚目で上限を超える。
        let previewed = preview(&source, &request(&log), 200).expect("見積もりも通る");

        assert_eq!(previewed, replayed);
        assert_eq!(replayed.applied.steps.len(), 42);
    }
}
