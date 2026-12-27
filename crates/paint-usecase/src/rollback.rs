// crate:: は、このクレートの一番上から数えたパス（checkpoint.rs で説明済み）。
use crate::checkpoint::{Planned, Saved, planned};
use crate::error::Error;
// 画素の長さの計算と、ハッシュの確かめは、export・fill・view・pick と同じ部品を使う。
use crate::export::{expected_len, verified_image};
use crate::record::{ensure_expected_revision, record_with};
use crate::store::{Checkpoint, LogLine, Project, ProjectReader, Store};

// rollback の頼み方。checkpoint は戻し先のチェックポイントの id（cp-0001 など）、expected_revision は指定されたときだけ、いまの project_revision と合うか確かめる。
pub struct RollbackRequest {
    pub checkpoint: String,
    pub expected_revision: Option<u64>,
}

/// 指定したチェックポイントの状態（画像と範囲の一覧）へ戻す。履歴は追記だけで、既存のチェックポイントは消さず、戻した状態を新しい id のチェックポイントにする（戻し元の id は `restored_from` に残す）。
/// 次の範囲の番号（`next_region`）は戻さない。戻して消えた範囲の id を、あとから足した範囲が名乗らないため。project_revision と last_seq は上がる。
/// 戻し先の画像の blob は、書く前に読んでハッシュを確かめる（無い・壊れているものを指す project.json を書かないため）。
/// # Errors
/// プロジェクトか、チェックポイントか、その blob が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、project.json が壊れているとき・番号があふれるとき（1）、保存に失敗したとき。どれも、何も書かない。
// `&mut (impl Store + ProjectReader)` は、「書く約束（Store）と読む約束（ProjectReader）の両方を満たす値」を、書き換える借り方で受け取る、の意味。+ で約束を並べる。
pub fn rollback(
    store: &mut (impl Store + ProjectReader),
    request: &RollbackRequest,
) -> Result<Saved, Error> {
    // ? は、失敗ならその場で関数を抜けて Err を返す（checkpoint.rs で説明済み）。
    let project = store.read_project()?;
    // 版とチェックポイントを確かめて、新しい id を決める。ここで失敗すれば、何も書かない。
    let plan = plan(&project, request)?;
    // 戻し先（複製）。blob を読んで、ハッシュまで確かめてある。クロージャが持ち去って使う。
    let target = restorable(store, &project, &request.checkpoint)?;
    // ログの行・編集のクロージャが、それぞれ持ち去る複製。
    let id = plan.id.clone();
    let restored = target.id.clone();
    let line_image = target.image.clone();
    let line_restored = target.id.clone();
    let edit_id = plan.id.clone();

    // record_with へ渡すのは、保存の窓口・元の project・書く blob の一覧（戻すだけなので空 `&[]`）・編集のクロージャ・ログの行を作るクロージャ。
    let next = record_with(
        store,
        &project,
        &[],
        // 編集は、画像と範囲の一覧を戻し先のものにして、戻した状態のチェックポイントを足す。next_region・チェックポイントの一覧は、そのまま（足すだけ）。
        // 戻した状態のチェックポイントは、戻し先の画像と範囲を複製し、seq と版は、操作のあとの値（next）から取る。変数を先に作ってから、next を書き換える（宣言 → 実行の順）。
        // `|next| { ... }` はクロージャ。引数 next は、通し番号と版を進めたあとの project（書き換える借り方）。外の変数（target・edit_id・restored）は、ここへ持ち込まれる（`move` を書かなくても、使う値は 1 回きりなので持ち去られる）。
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
        // 2 つ目のクロージャは、記録の通し番号 seq を受け取って、ログの 1 行（LogLine::Rollback）を作って返す。
        |seq| LogLine::Rollback {
            id,
            image: line_image,
            restored_from: line_restored,
            seq,
        },
    )?;

    // 返すのは、戻した画像の blob の名前・新しい id・進めたあとの版。`Ok(...)` で成功を包む。
    Ok(Saved {
        blob: next.image.blob,
        id: plan.id,
        project_revision: next.project_revision,
    })
}

/// 戻したときの新しい id と、影響する範囲（画像の全体）だけを返す。何も書かない。版・チェックポイント・戻し先の blob の確かめ（読んでハッシュまで見る）は、本番と同じ（本番が 5 や 3 で断るものを、dry-run が通さないため）。
/// # Errors
/// `rollback` と同じ（書き込みの失敗を除く）。
pub fn rollback_preview(
    source: &impl ProjectReader,
    request: &RollbackRequest,
) -> Result<Planned, Error> {
    let project = source.read_project()?;
    let planned = plan(&project, request)?;
    // 戻し先の blob も、本番と同じに読んで確かめる（無ければ 3、ハッシュ違いは 5）。読むだけで、何も書かない。
    restorable(source, &project, &request.checkpoint)?;

    Ok(planned)
}

// 戻し先を探して、その画像の blob を読み、ハッシュを確かめてから返す。
// blob を読む前に、あるべき長さ（幅×高さ×4）を決める。長さが違うファイルは、読む側が先に断る（無ければ終了コード3、中身が違えば終了コード5）。
fn restorable(
    store: &impl ProjectReader,
    project: &Project,
    id: &str,
) -> Result<Checkpoint, Error> {
    let target = find(project, id)?;
    let expected = expected_len(&target.image)?;
    let pixels = store.read_blob(&target.image.blob, expected)?;
    // 画素の BLAKE3 が名前と合うかを確かめる。画像そのものは、ここでは使わない。
    verified_image(&target.image, pixels)?;

    Ok(target)
}

// 戻し先を id で探して、複製を返す。無ければ「対象なし」（終了コード3）。diff も使う。
pub(crate) fn find(project: &Project, id: &str) -> Result<Checkpoint, Error> {
    project
        .checkpoints
        // iter() は並びを順に借りる。find は条件に合う最初の 1 つを Option で返す。cloned は借りた値を複製して Option<Checkpoint> にする。
        // ok_or_else は、None のときだけ（遅れて）エラーを作って Result にする。
        .iter()
        .find(|checkpoint| checkpoint.id == id)
        .cloned()
        .ok_or_else(|| Error::NotFound(format!("チェックポイント {id} がありません")))
}

// 版と戻し先を確かめてから、新しい id と範囲を決める。dry-run と本番の両方が、同じ確かめを通る。
fn plan(project: &Project, request: &RollbackRequest) -> Result<Planned, Error> {
    ensure_expected_revision(project, request.expected_revision)?;
    find(project, &request.checkpoint)?;
    // 宣言 → 実行 → 戻り値の順を守るため、id の決定は planned に分けた（checkpoint と同じ）。
    planned(project)
}

#[cfg(test)]
mod tests {
    use super::{RollbackRequest, rollback, rollback_preview};
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, LogLine, Project, ProjectReader, Region, Store};
    use paint_domain::hash::blake3_hex;
    use std::collections::BTreeMap;

    // 保存の偽物。blob は名前から画素を引く表で持つ。呼ばれた段の記録と、書かれた行と project も持つ。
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

    // 1×1 画素の画像。赤の値 value で、blob の名前（BLAKE3）も決まる。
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

    // いまの画像は赤 20、範囲は r1 と r2、次の範囲の番号は 3。チェックポイントは、cp-0001（赤 10、範囲は r1 だけ）と cp-0002（赤 20、r1 と r2）。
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

        // r2 は戻して消えたが、次の番号は 3 のまま。
        let project = store.project.expect("書かれている");
        assert_eq!(project.next_region, 3);
        assert!(project.regions.iter().all(|region| region.id != "r2"));
    }

    #[test]
    fn 戻し先の_blob_を読んで確かめてから_ログと_project_json_だけ書く() {
        let mut store = stored();

        rollback(&mut store, &request("cp-0001")).expect("戻せる");

        // 画像の blob は、もうある（新しい blob は書かない）。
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
    fn dry_run_は何も書かず_新しい_id_と画像全体の範囲を返す() {
        let store = stored();

        let planned = rollback_preview(&store, &request("cp-0001")).expect("決められる");

        assert_eq!(planned.id, "cp-0003");
        let bbox = planned.preview.bbox;
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (0, 0, 1, 1));
        assert_eq!(planned.preview.tiles, 1);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn dry_run_でも戻し先の_blob_が無ければ対象なし_壊れていればハッシュ不一致で断る() {
        let mut missing = stored();
        missing.blobs.remove(&image(10).blob);
        let mut broken = stored();
        broken.blobs.insert(image(10).blob, pixels(11));

        let missing_result = rollback_preview(&missing, &request("cp-0001"));
        let broken_result = rollback_preview(&broken, &request("cp-0001"));

        assert!(matches!(missing_result, Err(Error::NotFound(_))));
        assert!(matches!(broken_result, Err(Error::HashMismatch(_))));
        assert!(broken.calls.is_empty() && broken.lines.is_empty());
        // 戻し先でない cp-0002 の blob は見ない（壊れていても、cp-0002 への dry-run には関係しない）。
        assert!(rollback_preview(&broken, &request("cp-0002")).is_ok());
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
